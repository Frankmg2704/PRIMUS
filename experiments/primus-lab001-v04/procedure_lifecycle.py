"""Candidate validation, promotion, contradiction, and revision lifecycle."""
from __future__ import annotations

from dataclasses import dataclass, field
from enum import Enum
from typing import Any, Sequence

from applicability import ConservativeDecisionTree
from graph_model import (
    GraphTask, ProcedureCandidate, bind_procedure, derive_candidate,
    execute_plan, is_procedure_in_scope, is_incident_procedure_in_scope,
    make_task,
)

class ProcedureStatus(str, Enum):
    CANDIDATE = "candidate"
    VALIDATED = "validated"
    PROMOTED = "promoted"
    REJECTED = "rejected"
    CONTESTED = "contested"
    SUPERSEDED = "superseded"



def is_task_in_scope(task: GraphTask) -> bool:
    """Dispatch simulator ground truth by declared task family."""
    if task.family == "order_flow":
        return is_procedure_in_scope(task)
    if task.family == "incident_flow":
        return is_incident_procedure_in_scope(task)
    return False


@dataclass
class ProcedureRecord:
    procedure: ProcedureCandidate
    version: int = 1
    status: ProcedureStatus = ProcedureStatus.CANDIDATE
    parent_version: int | None = None
    validation_report: ValidationReport | None = None
    contradiction_evidence: list[str] = field(default_factory=list)
    audit_history: list[str] = field(default_factory=list)

    @property
    def answer_search_eligible(self) -> bool:
        return self.status == ProcedureStatus.PROMOTED


@dataclass(frozen=True)
class ValidationReport:
    tasks: int
    predicted_applicable: int
    true_applicable: int
    applicability_precision: float | None
    applicability_recall: float | None
    abstention_precision: float | None
    abstention_recall: float | None
    execution_successes: int
    budget_violations: int
    passed: bool


def validate_candidate(
    record: ProcedureRecord,
    applicability: ConservativeDecisionTree,
    validation_tasks: Sequence[GraphTask],
    min_applicable_trials: int = 2,
    min_recall: float = 0.80,
) -> ValidationReport:
    if record.status != ProcedureStatus.CANDIDATE:
        raise ValueError("only a candidate procedure can enter validation")
    if not validation_tasks:
        raise ValueError("validation split cannot be empty")

    predicted_positive = 0
    true_positive = 0
    eligible = 0
    negative = 0
    correct_negative = 0
    execution_successes = 0
    budget_violations = 0

    for task in validation_tasks:
        expected = is_task_in_scope(task)
        predicted = applicability.predict(task.features)
        if expected:
            eligible += 1
        else:
            negative += 1

        if predicted is True:
            predicted_positive += 1
            if expected:
                true_positive += 1
            try:
                plan = bind_procedure(record.procedure, task)
                outcome = execute_plan(task, plan)
            except (TypeError, ValueError):
                outcome = ExecutionOutcome(False, "procedure_binding_failed", 0, 0)
            if outcome.success:
                execution_successes += 1
            if outcome.attempted_steps > task.action_budget:
                budget_violations += 1
        else:
            if not expected:
                correct_negative += 1

    precision = true_positive / predicted_positive if predicted_positive else None
    recall = true_positive / eligible if eligible else None
    abstention_count = len(validation_tasks) - predicted_positive
    abstention_precision = (
        correct_negative / abstention_count if abstention_count else None
    )
    abstention_recall = correct_negative / negative if negative else None

    passed = (
        predicted_positive >= min_applicable_trials
        and precision == 1.0
        and recall is not None and recall >= min_recall
        and abstention_recall == 1.0
        and execution_successes == predicted_positive
        and budget_violations == 0
    )
    report = ValidationReport(
        tasks=len(validation_tasks),
        predicted_applicable=predicted_positive,
        true_applicable=eligible,
        applicability_precision=precision,
        applicability_recall=recall,
        abstention_precision=abstention_precision,
        abstention_recall=abstention_recall,
        execution_successes=execution_successes,
        budget_violations=budget_violations,
        passed=passed,
    )
    record.validation_report = report
    record.status = ProcedureStatus.VALIDATED if passed else ProcedureStatus.REJECTED
    record.audit_history.append("validation_passed" if passed else "validation_rejected")
    return report


def promote_candidate(record: ProcedureRecord) -> None:
    if record.status != ProcedureStatus.VALIDATED or record.validation_report is None:
        raise ValueError("only a validated procedure can be promoted")
    if not record.validation_report.passed:
        raise ValueError("validation report did not pass the promotion gate")
    record.status = ProcedureStatus.PROMOTED
    record.audit_history.append("procedure_promoted")


def mark_contested(record: ProcedureRecord, evidence_id: str) -> None:
    if not evidence_id.strip():
        raise ValueError("contradiction evidence ID cannot be empty")
    if record.status not in {ProcedureStatus.PROMOTED, ProcedureStatus.VALIDATED}:
        raise ValueError("only a validated/promoted procedure can be contested")
    record.contradiction_evidence.append(evidence_id)
    record.status = ProcedureStatus.CONTESTED
    record.audit_history.append(f"procedure_contested:{evidence_id}")


def create_revision(previous: ProcedureRecord, candidate: ProcedureCandidate) -> ProcedureRecord:
    if previous.status not in {
        ProcedureStatus.PROMOTED, ProcedureStatus.CONTESTED, ProcedureStatus.REJECTED
    }:
        raise ValueError("only an existing terminal/active version can be revised")
    if previous.procedure.family != candidate.family:
        raise ValueError("procedure revision cannot change family")
    previous.status = ProcedureStatus.SUPERSEDED
    previous.audit_history.append("procedure_superseded")
    return ProcedureRecord(
        procedure=candidate,
        version=previous.version + 1,
        parent_version=previous.version,
        status=ProcedureStatus.CANDIDATE,
        audit_history=[f"revision_created_from_v{previous.version}"],
    )


def evaluate_blind_holdout(
    record: ProcedureRecord,
    applicability: ConservativeDecisionTree,
    holdout_tasks: Sequence[GraphTask],
) -> dict[str, Any]:
    """Read-only holdout measurement. It cannot alter, validate, or promote memory."""
    if not record.answer_search_eligible:
        raise ValueError("only a promoted procedure can be evaluated on blind holdout")
    predicted = 0
    correct = 0
    successes = 0
    for task in holdout_tasks:
        if applicability.predict(task.features) is True:
            predicted += 1
            if is_task_in_scope(task):
                correct += 1
            try:
                if execute_plan(task, bind_procedure(record.procedure, task)).success:
                    successes += 1
            except (TypeError, ValueError):
                pass
    return {
        "tasks": len(holdout_tasks),
        "procedure_attempts": predicted,
        "correct_applicability": correct,
        "execution_successes": successes,
        "procedure_status_after_evaluation": record.status.value,
        "holdout_used_for_updates": False,
    }


def build_applicability_model(training_tasks: Sequence[GraphTask]) -> ConservativeDecisionTree:
    return ConservativeDecisionTree.fit([
        (task.features, is_task_in_scope(task)) for task in training_tasks
    ])


def run_development_pilot(seed: int = 4201, count: int = 60) -> dict[str, Any]:
    training = [make_task("train", index, seed) for index in range(count)]
    eligible_training = [task for task in training if is_procedure_in_scope(task)]
    candidate = derive_candidate(eligible_training)
    record = ProcedureRecord(candidate)
    applicability = build_applicability_model(training)

    validation = [make_task("validation", index, seed + 1) for index in range(count // 2)]
    report = validate_candidate(record, applicability, validation)
    if not report.passed:
        return {"candidate_status": record.status.value, "validation": report.__dict__}

    promote_candidate(record)
    holdout = [make_task("holdout", index, seed + 2) for index in range(count)]
    evaluation = evaluate_blind_holdout(record, applicability, holdout)
    return {
        "candidate_status": record.status.value,
        "parent_episode_count": len(candidate.parent_episode_ids),
        "validation": report.__dict__,
        "blind_holdout": evaluation,
        "seed": seed,
        "counts": {"training": len(training), "validation": len(validation), "holdout": len(holdout)},
    }



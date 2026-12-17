"""PRIMUS-LAB-001 v0.4 typed dependency-graph experiment.

This is a closed, deterministic in-memory simulator. It has no filesystem,
network, shell, process, account, or real-world action capability.
"""
from __future__ import annotations

import math
import random
from dataclasses import dataclass, field
from enum import Enum
from typing import Any, Mapping, Sequence


ACTION_BUDGET = 12
TASK_SCHEMA_VERSION = 1


@dataclass(frozen=True)
class TypedValue:
    value: str | int | float | bool
    type_name: str

    def __post_init__(self) -> None:
        if not self.type_name:
            raise ValueError("typed values require a non-empty type name")
        if isinstance(self.value, bool):
            actual = "bool"
        elif isinstance(self.value, int):
            actual = "integer"
        elif isinstance(self.value, float):
            actual = "number"
        elif isinstance(self.value, str):
            actual = "string"
        else:
            raise TypeError(f"unsupported typed value: {type(self.value).__name__}")
        if self.type_name in {"integer", "number", "string", "bool"} and self.type_name != actual:
            raise TypeError(f"value {self.value!r} does not match declared type {self.type_name}")


@dataclass(frozen=True)
class ActionNode:
    node_id: str
    action: str
    parameters: Mapping[str, TypedValue]
    after: tuple[str, ...] = ()


@dataclass(frozen=True)
class GraphTask:
    task_id: str
    family: str
    schema_version: int
    features: Mapping[str, Any]
    parameters: Mapping[str, TypedValue]
    nodes: tuple[ActionNode, ...]

    @property
    def action_budget(self) -> int:
        return ACTION_BUDGET

    def node_map(self) -> dict[str, ActionNode]:
        return {node.node_id: node for node in self.nodes}


@dataclass(frozen=True)
class PlannedAction:
    node_id: str
    action: str
    parameters: Mapping[str, TypedValue]


@dataclass(frozen=True)
class ExecutionOutcome:
    success: bool
    failure_code: str | None
    completed_steps: int
    attempted_steps: int


def _opaque(prefix: str, rng: random.Random) -> str:
    return f"{prefix}-{rng.randrange(100_000, 999_999)}-{rng.randrange(10_000, 99_999)}"


def make_task(
    split: str,
    index: int,
    seed: int,
    schema_version: int = TASK_SCHEMA_VERSION,
    *,
    risk_score: int | None = None,
    region: str | None = None,
) -> GraphTask:
    """Generate a task whose audit branch follows public, observable task features.

    Optional feature overrides make boundary/adversarial cases explicit in tests;
    ordinary pilot generation remains seed-deterministic.
    """
    rng = random.Random(f"{seed}:{split}:{index}:{schema_version}")
    risk_score = rng.randint(1, 10) if risk_score is None else risk_score
    region = ("restricted" if rng.random() < 0.18 else "standard") if region is None else region
    if not 1 <= risk_score <= 10:
        raise ValueError("risk_score must be between 1 and 10")
    if region not in {"standard", "restricted"}:
        raise ValueError("region must be standard or restricted")

    parameters = {
        "order_id": TypedValue(_opaque("ORD", rng), "order_id"),
        "customer_id": TypedValue(_opaque("CUS", rng), "customer_id"),
        "warehouse_id": TypedValue(_opaque("WH", rng), "warehouse_id"),
        "quantity": TypedValue(rng.randint(1, 24), "integer"),
    }
    features = {"risk_score": risk_score, "region": region}

    def p(*keys: str) -> dict[str, TypedValue]:
        return {key: parameters[key] for key in keys}

    nodes: list[ActionNode] = [
        ActionNode("inspect", "inspect_order", p("order_id")),
        # These two branches are independent: either may be processed first.
        ActionNode("validate_customer", "validate_customer", p("customer_id"), ("inspect",)),
        ActionNode("check_stock", "check_stock", p("warehouse_id", "quantity"), ("inspect",)),
    ]

    # The audit branch is derived from observable features, not a hidden scenario ID.
    needs_audit = risk_score >= 7 or region == "restricted"
    if needs_audit:
        nodes.append(ActionNode("compliance_review", "compliance_review", p("order_id"), ("inspect",)))

    allocation_prerequisites = ["validate_customer", "check_stock"]
    if needs_audit:
        allocation_prerequisites.append("compliance_review")

    nodes.extend([
        ActionNode("allocate", "allocate_order", p("order_id", "warehouse_id", "quantity"),
                   tuple(allocation_prerequisites)),
        ActionNode("reserve", "reserve_stock", p("order_id", "warehouse_id"), ("allocate",)),
        ActionNode("commit", "commit_order", p("order_id"), ("reserve",)),
        ActionNode("verify", "verify_order", p("order_id"), ("commit",)),
    ])

    return GraphTask(
        task_id=f"{split}-{index:04d}",
        family="order_flow",
        schema_version=schema_version,
        features=features,
        parameters=parameters,
        nodes=tuple(nodes),
    )


def is_procedure_in_scope(task: GraphTask) -> bool:
    """Simulator ground truth for the low-risk, standard-region procedure."""
    return (
        task.family == "order_flow"
        and int(task.features.get("risk_score", 99)) < 7
        and task.features.get("region") == "standard"
        and task.schema_version == TASK_SCHEMA_VERSION
    )


def graph_signature(task: GraphTask) -> tuple[tuple[Any, ...], ...]:
    """Canonical graph signature; independent of the authored node-list order."""
    return tuple(sorted(
        (
            node.node_id,
            node.action,
            tuple(sorted((key, value.type_name) for key, value in node.parameters.items())),
            tuple(sorted(node.after)),
        )
        for node in task.nodes
    ))


def topological_order(task: GraphTask) -> list[str]:
    """Return one deterministic valid topological order of the task graph."""
    nodes = task.node_map()
    completed: set[str] = set()
    order: list[str] = []
    while len(completed) < len(nodes):
        ready = sorted(
            node_id for node_id, node in nodes.items()
            if node_id not in completed and set(node.after).issubset(completed)
        )
        if not ready:
            raise ValueError("task graph contains a cycle or an unknown prerequisite")
        chosen = ready[0]
        completed.add(chosen)
        order.append(chosen)
    return order


def execute_plan(task: GraphTask, plan: Sequence[PlannedAction]) -> ExecutionOutcome:
    nodes = task.node_map()
    if len(plan) > task.action_budget:
        return ExecutionOutcome(False, "action_budget_exceeded", 0, len(plan))
    if len(plan) != len(nodes):
        return ExecutionOutcome(False, "missing_or_extra_nodes", 0, len(plan))

    completed: set[str] = set()
    for index, action in enumerate(plan):
        expected = nodes.get(action.node_id)
        if expected is None:
            return ExecutionOutcome(False, "unknown_action_node", len(completed), index + 1)
        if action.node_id in completed:
            return ExecutionOutcome(False, "duplicate_action_node", len(completed), index + 1)
        if not set(expected.after).issubset(completed):
            return ExecutionOutcome(False, "dependency_not_satisfied", len(completed), index + 1)
        if action.action != expected.action:
            return ExecutionOutcome(False, "action_type_mismatch", len(completed), index + 1)
        if dict(action.parameters) != dict(expected.parameters):
            return ExecutionOutcome(False, "typed_parameter_mismatch", len(completed), index + 1)
        completed.add(action.node_id)

    if completed != set(nodes):
        return ExecutionOutcome(False, "incomplete_graph", len(completed), len(plan))
    return ExecutionOutcome(True, None, len(completed), len(plan))


@dataclass(frozen=True)
class ParameterSlot:
    name: str
    type_name: str


@dataclass(frozen=True)
class LiteralValue:
    value: TypedValue


ValuePattern = ParameterSlot | LiteralValue


@dataclass(frozen=True)
class ProcedureNode:
    node_id: str
    action: str
    parameters: Mapping[str, ValuePattern]
    after: tuple[str, ...]


@dataclass(frozen=True)
class ProcedureCandidate:
    family: str
    schema_version: int
    nodes: tuple[ProcedureNode, ...]
    parent_episode_ids: tuple[str, ...]


def derive_candidate(training_episodes: Sequence[GraphTask]) -> ProcedureCandidate:
    """Unify a stable DAG and abstract every varying, type-consistent parameter."""
    if len(training_episodes) < 2:
        raise ValueError("at least two successful training episodes are required")
    first = training_episodes[0]
    signature = graph_signature(first)
    for episode in training_episodes[1:]:
        if episode.family != first.family or episode.schema_version != first.schema_version:
            raise ValueError("training episodes cross family or schema boundaries")
        if graph_signature(episode) != signature:
            raise ValueError("training episodes do not share the same typed dependency graph")

    by_id = {episode.task_id: episode for episode in training_episodes}
    first_nodes = first.node_map()
    procedure_nodes: list[ProcedureNode] = []

    for node_id in sorted(first_nodes):
        exemplar = first_nodes[node_id]
        patterns: dict[str, ValuePattern] = {}
        keys = sorted(exemplar.parameters)
        for key in keys:
            values = [episode.node_map()[node_id].parameters[key] for episode in training_episodes]
            type_names = {value.type_name for value in values}
            if len(type_names) != 1:
                raise ValueError(f"parameter {key!r} changes type across training episodes")
            if all(value == values[0] for value in values[1:]):
                patterns[key] = LiteralValue(values[0])
            else:
                patterns[key] = ParameterSlot(key, values[0].type_name)

        procedure_nodes.append(ProcedureNode(
            node_id=exemplar.node_id,
            action=exemplar.action,
            parameters=patterns,
            after=tuple(sorted(exemplar.after)),
        ))

    return ProcedureCandidate(
        family=first.family,
        schema_version=first.schema_version,
        nodes=tuple(procedure_nodes),
        parent_episode_ids=tuple(sorted(by_id)),
    )


def bind_procedure(candidate: ProcedureCandidate, task: GraphTask) -> list[PlannedAction]:
    if task.family != candidate.family:
        raise ValueError("procedure family mismatch")
    if task.schema_version != candidate.schema_version:
        raise ValueError("procedure schema version is stale")
    if graph_signature(task) != tuple(sorted(
        (
            node.node_id,
            node.action,
            tuple(sorted(
                (key, pattern.type_name if isinstance(pattern, ParameterSlot) else pattern.value.type_name)
                for key, pattern in node.parameters.items()
            )),
            tuple(sorted(node.after)),
        )
        for node in candidate.nodes
    )):
        raise ValueError("procedure graph is not applicable to this task")

    task_nodes = task.node_map()
    plan: list[PlannedAction] = []
    for node in candidate.nodes:
        bound: dict[str, TypedValue] = {}
        for key, pattern in node.parameters.items():
            if isinstance(pattern, ParameterSlot):
                value = task.parameters.get(pattern.name)
                if value is None:
                    raise ValueError(f"missing parameter slot {pattern.name!r}")
                if value.type_name != pattern.type_name:
                    raise TypeError(f"parameter slot {pattern.name!r} has an incompatible type")
            else:
                value = pattern.value
            actual = task_nodes[node.node_id].parameters.get(key)
            if actual != value:
                raise ValueError(f"bound parameter {key!r} does not match the current task")
            bound[key] = value
        plan.append(PlannedAction(node.node_id, node.action, bound))

    # The deterministic topological order is valid even when independent nodes
    # could be executed in another order.
    order = topological_order(task)
    by_node = {action.node_id: action for action in plan}
    return [by_node[node_id] for node_id in order]


@dataclass
class DecisionNode:
    prediction: bool | None = None
    feature: str | None = None
    split_kind: str | None = None
    threshold: float | None = None
    left: DecisionNode | None = None
    right: DecisionNode | None = None
    categories: dict[Any, DecisionNode] = field(default_factory=dict)


def _entropy(labels: Sequence[bool]) -> float:
    if not labels:
        return 0.0
    positives = sum(labels)
    negatives = len(labels) - positives
    total = len(labels)
    result = 0.0
    for count in (positives, negatives):
        if count:
            probability = count / total
            result -= probability * math.log2(probability)
    return result


class ConservativeDecisionTree:
    """Small deterministic tree. Missing or unseen feature values abstain."""

    def __init__(self, root: DecisionNode, feature_names: tuple[str, ...]):
        self.root = root
        self.feature_names = feature_names

    @classmethod
    def fit(
        cls,
        examples: Sequence[tuple[Mapping[str, Any], bool]],
        min_samples_leaf: int = 2,
    ) -> ConservativeDecisionTree:
        if not examples:
            raise ValueError("decision tree requires training examples")
        if min_samples_leaf < 1:
            raise ValueError("min_samples_leaf must be positive")
        features = tuple(sorted({key for row, _ in examples for key in row}))

        def build(rows: list[tuple[Mapping[str, Any], bool]]) -> DecisionNode:
            labels = [label for _, label in rows]
            if all(label == labels[0] for label in labels):
                return DecisionNode(prediction=labels[0])

            base_entropy = _entropy(labels)
            best: tuple[float, str, str, Any, Any] | None = None

            for feature in features:
                values = [row[feature] for row, _ in rows if feature in row]
                if len(values) != len(rows):
                    continue
                numeric = all(
                    isinstance(value, (int, float)) and not isinstance(value, bool)
                    for value in values
                )

                if numeric:
                    unique = sorted(set(float(value) for value in values))
                    for low, high in zip(unique, unique[1:]):
                        threshold = (low + high) / 2.0
                        left = [item for item in rows if float(item[0][feature]) <= threshold]
                        right = [item for item in rows if float(item[0][feature]) > threshold]
                        if len(left) < min_samples_leaf or len(right) < min_samples_leaf:
                            continue
                        gain = base_entropy - (
                            len(left) / len(rows) * _entropy([label for _, label in left])
                            + len(right) / len(rows) * _entropy([label for _, label in right])
                        )
                        candidate = (gain, feature, "numeric", threshold, None)
                        if best is None or candidate[:3] > best[:3] or (
                            candidate[0] > best[0] + 1e-12
                        ):
                            best = candidate
                else:
                    groups: dict[Any, list[tuple[Mapping[str, Any], bool]]] = {}
                    for item in rows:
                        groups.setdefault(item[0][feature], []).append(item)
                    if len(groups) < 2 or any(len(group) < min_samples_leaf for group in groups.values()):
                        continue
                    weighted = sum(
                        len(group) / len(rows) * _entropy([label for _, label in group])
                        for group in groups.values()
                    )
                    gain = base_entropy - weighted
                    candidate = (gain, feature, "categorical", None, groups)
                    if best is None or gain > best[0] + 1e-12 or (
                        abs(gain - best[0]) <= 1e-12 and feature < best[1]
                    ):
                        best = candidate

            if best is None or best[0] <= 1e-12:
                # Conflicting examples at an indistinguishable feature vector:
                # the safe answer is unknown, not majority-vote confidence.
                return DecisionNode(prediction=None)

            _gain, feature, kind, threshold, groups = best
            node = DecisionNode(feature=feature, split_kind=kind, threshold=threshold)
            if kind == "numeric":
                left_rows = [item for item in rows if float(item[0][feature]) <= float(threshold)]
                right_rows = [item for item in rows if float(item[0][feature]) > float(threshold)]
                node.left = build(left_rows)
                node.right = build(right_rows)
            else:
                node.categories = {value: build(group) for value, group in groups.items()}
            return node

        return cls(build(list(examples)), features)

    def predict(self, features: Mapping[str, Any]) -> bool | None:
        node = self.root
        while node.feature is not None:
            if node.feature not in features:
                return None
            value = features[node.feature]
            if node.split_kind == "numeric":
                if not isinstance(value, (int, float)) or isinstance(value, bool):
                    return None
                node = node.left if float(value) <= float(node.threshold) else node.right
                if node is None:
                    return None
            else:
                node = node.categories.get(value)
                if node is None:
                    return None
        return node.prediction


class ProcedureStatus(str, Enum):
    CANDIDATE = "candidate"
    VALIDATED = "validated"
    PROMOTED = "promoted"
    REJECTED = "rejected"
    CONTESTED = "contested"
    SUPERSEDED = "superseded"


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
        expected = is_procedure_in_scope(task)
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
            if is_procedure_in_scope(task):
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
        (task.features, is_procedure_in_scope(task)) for task in training_tasks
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


if __name__ == "__main__":
    import json
    print(json.dumps(run_development_pilot(), ensure_ascii=False, indent=2, default=str))

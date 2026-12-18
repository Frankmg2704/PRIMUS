"""Typed task graphs, execution, and generic procedure abstraction."""
from __future__ import annotations

import random
from dataclasses import dataclass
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
    features = {"risk_score": risk_score, "region": region, "context_nonce": _opaque("CTX", rng)}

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



def make_incident_task(
    split: str,
    index: int,
    seed: int,
    schema_version: int = TASK_SCHEMA_VERSION,
    *,
    severity: int | None = None,
    environment: str | None = None,
) -> GraphTask:
    """Generate an incident-response DAG, structurally distinct from order flow."""
    rng = random.Random(f"incident:{seed}:{split}:{index}:{schema_version}")
    severity = rng.randint(1, 5) if severity is None else severity
    environment = (
        "production" if rng.random() < 0.35 else "sandbox"
    ) if environment is None else environment
    if not 1 <= severity <= 5:
        raise ValueError("severity must be between 1 and 5")
    if environment not in {"sandbox", "production"}:
        raise ValueError("environment must be sandbox or production")

    parameters = {
        "incident_id": TypedValue(_opaque("INC", rng), "incident_id"),
        "service_id": TypedValue(_opaque("SVC", rng), "service_id"),
        "host_id": TypedValue(_opaque("HOST", rng), "host_id"),
        "impact_count": TypedValue(rng.randint(1, 500), "integer"),
    }
    features = {"severity": severity, "environment": environment, "context_nonce": _opaque("CTX", rng)}

    def p(*keys: str) -> dict[str, TypedValue]:
        return {key: parameters[key] for key in keys}

    nodes = [
        ActionNode("acknowledge", "acknowledge_incident", p("incident_id")),
        ActionNode("classify", "classify_impact", p("incident_id", "impact_count"),
                   ("acknowledge",)),
        # Containment and snapshot collection are independent after classification.
        ActionNode("contain", "contain_service", p("service_id", "host_id"),
                   ("classify",)),
        ActionNode("snapshot", "capture_state_snapshot", p("host_id"),
                   ("classify",)),
    ]
    requires_forensics = severity >= 4 or environment == "production"
    if requires_forensics:
        nodes.append(ActionNode(
            "preserve_evidence", "preserve_incident_evidence",
            p("incident_id", "host_id"), ("snapshot",),
        ))
    remediation_prerequisites = ["contain", "snapshot"]
    if requires_forensics:
        remediation_prerequisites.append("preserve_evidence")
    nodes.extend([
        ActionNode("remediate", "apply_recovery", p("service_id"),
                   tuple(remediation_prerequisites)),
        ActionNode("verify", "verify_service_health", p("service_id"),
                   ("remediate",)),
        ActionNode("close", "close_incident", p("incident_id"), ("verify",)),
    ])
    return GraphTask(
        task_id=f"{split}-incident-{index:04d}",
        family="incident_flow",
        schema_version=schema_version,
        features=features,
        parameters=parameters,
        nodes=tuple(nodes),
    )


def is_incident_procedure_in_scope(task: GraphTask) -> bool:
    """Ground truth for routine, low-severity sandbox incident handling."""
    return (
        task.family == "incident_flow"
        and int(task.features.get("severity", 99)) <= 3
        and task.features.get("environment") == "sandbox"
        and task.schema_version == TASK_SCHEMA_VERSION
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



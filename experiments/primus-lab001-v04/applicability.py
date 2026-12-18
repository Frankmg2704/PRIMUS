"""Deterministic conservative applicability decision tree."""
from __future__ import annotations

import math
from dataclasses import dataclass, field
from typing import Any, Mapping, Sequence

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



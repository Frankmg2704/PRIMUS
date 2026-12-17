# PRIMUS-LAB-001 v0.4 — typed graph and validation slice

**Status:** Initial simulator-only implementation; not yet integrated with the Rust persistence CLI.  
**Scope:** deterministic, model-free, in-memory sandbox only.

This slice introduces typed dependency graphs, multiple parameter slots, a conservative generic decision tree for applicability, and candidate → validation → promotion lifecycle gates. It deliberately has no access to host files, shell, processes, network, accounts, or external actions.

## Run locally

```powershell
python -m unittest discover -s experiments/primus-lab001-v04 -p "test_*.py" -v
python experiments/primus-lab001-v04/graph_lab.py
```

## What is tested

- DAG execution with two independent action branches and a conditional compliance branch.
- Multiple typed parameters (`order_id`, `customer_id`, `warehouse_id`, `quantity`) abstracted into reusable slots, with fresh-value rebinding.
- A generic decision tree trained on positive and negative scope examples; missing and unseen feature values abstain.
- A separate validation gate before a candidate can be promoted.
- Contested and superseded procedure lifecycle states.
- A read-only blind holdout evaluation that cannot update procedure state.

The applicability labels and the simulator task world remain hand-specified ground truth. This is an experiment in general procedure representation and conservative applicability learning, not proof of autonomous discovery or general intelligence.

The next step is to replace the in-memory lifecycle record with real evidence/procedure records through the Rust CLI and verify persistence, contradiction, supersession and JSONL restart behaviour.

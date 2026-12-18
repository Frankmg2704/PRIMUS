#!/usr/bin/env python3
"""CLI entry point for the modular PRIMUS-LAB-001 simulator."""
import argparse
import sys

from lab001_model import *
from lab001_memory import *
from lab001_report import *


def main() -> int:
    parser = argparse.ArgumentParser(description="Run deterministic PRIMUS-LAB-001 procedure-transfer pilot.")
    parser.add_argument("--exe", required=True, help="Path to the built PRIMUS CLI executable.")
    parser.add_argument("--output", required=True, help="Empty output directory for manifests and results.")
    parser.add_argument("--train-per-family", type=int, default=20)
    parser.add_argument("--holdout-per-family", type=int, default=20)
    parser.add_argument("--seed", type=int, default=4201)
    args = parser.parse_args()
    try:
        output = run_pilot(args)
    except Exception as exc:
        print(f"PRIMUS-LAB-001 FAILED: {exc}", file=sys.stderr)
        return 1
    print(f"PRIMUS-LAB-001 PASSED: {output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

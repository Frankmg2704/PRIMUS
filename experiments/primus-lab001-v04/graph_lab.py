"""Public compatibility facade for PRIMUS-LAB-001 v0.4."""
from __future__ import annotations

import json

from graph_model import *
from applicability import *
from procedure_lifecycle import *


if __name__ == "__main__":
    print(json.dumps(run_development_pilot(), ensure_ascii=False, indent=2, default=str))

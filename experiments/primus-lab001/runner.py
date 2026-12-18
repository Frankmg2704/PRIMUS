"""Public compatibility facade for the LAB-001 v0.3 runner."""
from runner_core import *
from runner_eval import *
from runner_main import main, run_pilot

if __name__ == "__main__":
    raise SystemExit(main())

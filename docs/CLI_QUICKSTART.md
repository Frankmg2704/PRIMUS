# PRIMUS desktop CLI — quickstart

**Build:** Windows x86-64  
**Branch:** `prototype/desktop-core`  
**Status:** early feasibility prototype; not yet an autonomous AI assistant.

## 1. Run PRIMUS

Download the `primus-windows-x86_64` artifact from the [successful Windows CI run](https://github.com/Frankmg2704/PRIMUS/actions/runs/50079376240), extract `primus.exe`, and open PowerShell in that folder.

No Rust installation is needed to run the prebuilt executable.

Initialize the default database:

```powershell
.\primus.exe init
```

On Windows, the default database is:

```text
%LOCALAPPDATA%\PRIMUS\primus.db
```

PRIMUS creates the directory and database automatically. You can choose another database file with the global `--db` option:

```powershell
.\primus.exe --db "D:\PRIMUS\test.db" init
```

## 2. Save a knowledge record

```powershell
.\primus.exe add --kind fact --status provisional --source "manual:test" "PRIMUS puede conservar conocimientos entre sesiones."
```

The command prints the record ID. Keep it if you later want to inspect or supersede that record.

Supported kinds: `fact`, `episode`, `procedure`, and `question`.

**Legacy v1 CLI values:** `verified`, `corroborated`, `provisional`, `hypothesis`, `disputed`, `obsolete`, and `unknown`.

These are compatibility labels from the feasibility spike, not the final epistemic model. Schema v2 (ADR-0006) separates claim support, object lifecycle, and evidence trust. During migration, legacy labels without recoverable evidence are conservatively mapped to `candidate`; `disputed` maps to `contested`, and `obsolete` maps to `archived`. The original label is retained for audit. A status supplied in the CLI is not independently verified by PRIMUS.

## 3. Search and inspect

```powershell
.\primus.exe search "conservar conocimientos"
.\primus.exe show <RECORD_ID>
.\primus.exe doctor
```

Search is local FTS5 lexical retrieval. It works without an LLM or internet connection. `doctor` prints the schema version and SQLite integrity result.

## 4. Record a correction without deleting history

Use the previous record ID in `--supersedes`:

```powershell
.\primus.exe add --kind fact --status verified --source "manual:correction" --supersedes <PREVIOUS_RECORD_ID> "La afirmación corregida y respaldada por evidencia."
```

This creates a new record and preserves the previous one. The label `verified` is user-supplied in this prototype; it is not automatically validated.

## 5. Validate the reference PC

From a PowerShell window in the repository folder, run:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\validate-windows.ps1 -ExePath "C:\path\to\primus.exe"
```

The script uses temporary databases, leaves your main PRIMUS database untouched, and writes `primus-local-validation.json`. It records CPU, RAM, GPU names when available, executable/database sizes, add/search timings, and SQLite integrity. Send that JSON report back for analysis. It does not yet sample per-process peak RAM or CPU utilization.

## 6. Important limitations

- This is the model-free memory/CLI foundation, **not the complete PRIMUS learning system**.
- Qwen3.5-0.8B, llama.cpp, embeddings, curiosity scheduling, reflection, and autonomous action are not included.
- The executable is built for 64-bit Windows. It has passed GitHub-hosted Windows CI smoke tests but has not yet been measured on the reference H81M-CT / i3-4170 PC.
- The database is ordinary SQLite and is **not encrypted**. Do not store passwords, API keys, or other secrets in it.
- Back up the database before experimenting with important information.

See [the test report](PROTOTYPE_TEST_REPORT.md) for verified results and outstanding hardware checks.

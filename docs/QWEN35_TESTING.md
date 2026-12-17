# PRIMUS + Qwen3.5-0.8B — Windows CPU test

This bundle runs PRIMUS and starts/stops its pinned llama.cpp CPU runtime automatically. No Ollama, LM Studio, Python, Rust, or manually configured server is required. llama.cpp is packaged as a companion executable beside `primus.exe`, not statically linked into the Rust binary; PRIMUS owns its startup, localhost connection, and shutdown.

## Hardware profile

Test target: Windows x64, CPU-only. The initial reference profile is Intel Core i3-4170 (2 cores / 4 threads), 8 GB RAM. The Radeon R7 200 is not used for inference.

Defaults are deliberately conservative: 2 CPU threads, 2,048 context tokens, 128 maximum generated tokens. Model load time, generation speed, and peak RAM must be measured on the reference PC; GitHub-hosted CI does not establish those values.

## 1. Extract the application bundle

Extract the downloaded `primus-qwen35-windows-x64-cpu` ZIP into a folder. Keep `primus.exe`, `llama-server.exe`, and the llama.cpp DLL files together.

## Desktop installer layout

The Windows desktop installer keeps the model separate from the application. Copy the GGUF file to:

```text
%LOCALAPPDATA%\\PRIMUS\\models\\Qwen3.5-0.8B-Q4_K_M.gguf
```

On first launch, use **Abrir modelos** in PRIMUS to open that folder. The model selector scans it for `.gguf` files. The GUI invokes the installed `primus-core.exe`; the standalone CLI bundle described below continues to use `primus.exe`. No PowerShell window is needed for normal desktop use.

## 2. Download the model

Open PowerShell in the extracted folder and run:

```powershell
powershell -ExecutionPolicy Bypass -File .\download-qwen35-model.ps1
```

The script downloads `Qwen3.5-0.8B-Q4_K_M.gguf` (about 542 MB) into `models\` and checks its GGUF header and approximate size. The model is not bundled into the application ZIP, so it can be replaced without replacing PRIMUS.

Model source: https://huggingface.co/axteam/Qwen3.5-0.8B-GGUF

## 3. Start PRIMUS

```powershell
.\primus.exe chat --model ".\models\Qwen3.5-0.8B-Q4_K_M.gguf"
```

PRIMUS opens its local SQLite memory at `%LOCALAPPDATA%\PRIMUS\primus.db`, starts `llama-server.exe` bound only to `127.0.0.1` with `--jinja` to apply Qwen's embedded chat template, loads the GGUF model on CPU, and connects through the local chat-completions interface. It shuts down llama.cpp when you type `/salir` or close the session.

Commands inside the chat:
- `/ayuda` — show commands.
- `/reiniciar` — clear the current in-memory conversation context; saved episodes remain.
- `/salir` — end the session and stop llama.cpp.

To compare four CPU threads:

```powershell
.\primus.exe chat --model ".\models\Qwen3.5-0.8B-Q4_K_M.gguf" --threads 4
```

To lower output length:

```powershell
.\primus.exe chat --model ".\models\Qwen3.5-0.8B-Q4_K_M.gguf" --context 2048 --max-tokens 96
```

The server log is written to `%TEMP%\primus-llama-<port>.log`.

## 4. What PRIMUS remembers

Each user/assistant turn is saved as an episodic record in SQLite. Episodes are explicitly marked as model-generated, unverified conversation context; PRIMUS never automatically promotes an answer from Qwen to trusted knowledge.

The chat retrieves relevant active claims only through PRIMUS's evidence-gated `answer-search` path. Candidate, contested, refuted, and unreviewed records are not inserted as trusted facts. Conversation episodes may be used only for continuity and are labeled as unverified.

To test evidence-backed recall, create a fact and explicitly review its evidence using the existing CLI:

```powershell
.\primus.exe add --kind fact --source "manual:test" "El idioma de respuesta preferido para esta prueba es español."
```

Copy the generated claim ID, then add evidence:

```powershell
.\primus.exe evidence-add --origin user_input --source-family "owner-confirmation" --locator "manual:test" --title "Confirmación del usuario" --excerpt "El idioma de respuesta preferido para esta prueba es español."
```

Copy the generated evidence ID and link/review it:

```powershell
.\primus.exe evidence-link CLAIM_ID EVIDENCE_ID --relation supports
.\primus.exe evidence-review EVIDENCE_ID --trust-zone curated --reason "Confirmado manualmente por el usuario para la prueba."
```

Now start chat and ask a question that includes the terms `idioma` and `español`, for example: “¿Qué idioma de respuesta preferido aparece en mi memoria?”. The retrieval layer should supply the curated claim as memory context.

## 5. Initial test checklist

1. Model loads without error.
2. Ask in Spanish: “Preséntate como PRIMUS y explica qué puedes hacer en esta versión”.
3. Ask a short follow-up and confirm the previous turn remains in the current session context.
4. Exit with `/salir`; verify the server process closes.
5. Restart PRIMUS and ask about the prior topic to test episode retrieval. Episodes are continuity hints, not trusted facts.
6. Add/review the sample Spanish preference above and verify evidence-gated memory recall.
7. Compare `--threads 2` and `--threads 4`, recording startup time, response time, CPU responsiveness, and peak RAM.
8. Run `primus.exe doctor` after chat and confirm SQLite integrity.

## Important limitations

- Qwen3.5-0.8B is a small language model. This test validates local inference and memory integration, not autonomous learning or general reasoning.
- This GGUF is text-only; no vision encoder is included.
- This version does not browse the Internet, execute tools, or take external actions.
- Model answers remain unverified until independently reviewed.
- The SQLite database and JSONL exports are not encrypted. Do not store passwords or secrets.
- Do not set a 262K context on the 8 GB PC. Keep the initial test at 2K; compare 4K only after resource measurements.

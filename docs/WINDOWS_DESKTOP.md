# PRIMUS Windows desktop application

The first desktop slice reuses the existing Rust CLI and managed llama.cpp runtime rather than rewriting the memory or inference engine.

- Native Windows GUI shell (WinForms), no PowerShell window during normal use.
- Discovers GGUF files in %LOCALAPPDATA%\PRIMUS\models.
- Settings for 1–4 CPU threads, 512–8192 context tokens, approximate words per delivery (50–1000), and total response word limit (100–3000).
- Long responses are delivered progressively; defaults are about 400 words per delivery and 1,200 words total.
- The dedicated **Detener respuesta** control cancels the active completion while keeping the model loaded; **Detener modelo** unloads the runtime.
- Chat process receives explicit paths to the installed Rust core and llama-server.
- Inno Setup packages the GUI, PRIMUS core, llama.cpp executable and runtime DLLs.
- Start Menu and optional Desktop shortcuts; uninstall support.
- The model remains outside the installer so users can replace it independently.

Data paths:
- Application: %ProgramFiles%\PRIMUS\
- Models: %LOCALAPPDATA%\PRIMUS\models\
- SQLite: %LOCALAPPDATA%\PRIMUS\primus.db
- Settings: %LOCALAPPDATA%\PRIMUS\desktop.conf

## Validation record

Windows CI run [50164192246](https://github.com/Frankmg2704/PRIMUS/actions/runs/50164192246) passed:
- Rust format, unit tests, Clippy, and release build.
- WinForms GUI compilation and noninteractive initialization.
- Pinned llama.cpp CPU runtime download and version check.
- Inno Setup installer compilation.
- Silent installation and checks that `PRIMUS.exe`, `primus-core.exe`, and `llama-server.exe` are present.
- Execution of the installed core help and llama-server version commands.
- Silent uninstall and removal of the application directory.
- Installer artifact upload (SHA-256: `bf908906d393563a1419d4d25cc2f301e28fd4fd82d7eaa305a195cf8006aea5`).

The GUI and core use distinct filenames because Windows file systems are case-insensitive. The model remains user-managed and is not part of the installer.

CI does not validate actual Qwen inference, model performance, or interactive usability on the reference PC. Manual installation and inference tests on the H81M-CT / i3-4170 / 8 GB machine remain mandatory before a stable release.

## Acceptance and release candidate validation

The manual hardware acceptance checklist is maintained in [TEST_PLAN_WINDOWS.md](TEST_PLAN_WINDOWS.md). It covers clean install, GGUF discovery, loading, Spanish chat, same-session context, persistent episodes after restart, settings, process shutdown, offline operation, invalid models, and uninstall/data preservation.

The source tree now enforces a maximum of 500 lines per Rust, C#, and PowerShell source file through `scripts/check-line-limits.ps1`. The memory core and local LLM adapter are split into responsibility-based implementation units without changing their public entry points.

The Windows workflow also offers an opt-in `run_qwen_inference` dispatch input. Enabling it downloads the Qwen GGUF and runs an actual CPU inference, checks the expected response marker, verifies the conversation episode remains searchable after the process exits, and runs SQLite integrity validation. This longer test is intentionally not part of every normal push build.


## Regression checks added after manual Qwen test

- Chat request contains exactly one `system` message, at index 0; retrieved memory and episodic context are merged into that message.
- Conversation history remains ordered after the system message, followed by the current user turn.
- A non-system role returned by the retrieval-context builder is rejected rather than silently serialized.
- Desktop process stdout/stderr are decoded as UTF-8 so Spanish accents and ñ survive the Rust-to-WinForms pipe.
- Default completion budget is 384 tokens (previously 128); input context remains configurable and defaults to 2048 tokens.


## Bounded long-response delivery

The chat controller reads the model's finish reason and only requests another segment when the model reports a length-limited completion. It keeps the original request, completed headings, and a bounded tail of the previous segment rather than replaying the whole transcript. It removes a detected repeated prefix, caps each delivery and the total response, enforces a maximum of eight model calls and a total deadline, and stores the assembled delivered answer as one unverified conversation episode. If the model's finish reason is unknown, it stops conservatively rather than guessing that more content is needed.


## Bounded long-response delivery

The chat controller reads the model's finish reason and only requests another segment when the model reports a length-limited completion. It keeps the original request, completed headings, and a bounded tail of the previous segment rather than replaying the whole transcript. It removes a detected repeated prefix, caps each delivery and the total response, enforces a maximum of eight model calls and a total deadline, and stores the assembled delivered answer as one unverified conversation episode. If the model's finish reason is unknown, it stops conservatively rather than guessing that more content is needed.

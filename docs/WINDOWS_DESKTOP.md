# PRIMUS Windows desktop application

The first desktop slice reuses the existing Rust CLI and managed llama.cpp runtime rather than rewriting the memory or inference engine.

- Native Windows GUI shell (WinForms), no PowerShell window during normal use.
- Discovers GGUF files in %LOCALAPPDATA%\PRIMUS\models.
- Settings for 1–4 CPU threads and 512–8192 context tokens.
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

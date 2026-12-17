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

CI validates compilation and packaging, not actual inference or GUI behavior on the reference PC. Manual installation tests remain mandatory before a stable release.

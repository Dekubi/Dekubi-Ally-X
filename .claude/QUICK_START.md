# Quick start

## Build / test

```powershell
cargo build --workspace                 # debug
cargo build --release -p dekubi-ally    # release (dekubi-x.exe)
powershell -ExecutionPolicy Bypass -File scripts\build.ps1   # + "Dekubi X.exe"
cargo test --workspace --locked
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Toolchain pinned in `rust-toolchain.toml` (1.98.1, msvc). CI runs fmt,
clippy, tests on `windows-latest` plus an asset-policy check.

## Run

```powershell
powershell -ExecutionPolicy Bypass -File scripts\play.ps1 -Game "<project folder>\Dekubi Ally X\game_scarlett_master.exe"
```

Env vars are `DEKUBI_*` (were `VICTORY_*`). Cache/data: `%LOCALAPPDATA%\DekubiX\`.

## Helpers (owner's PC)

```powershell
# Gemini, read-only, report to the notes folder
<notes folder>\launch_gemini.ps1

# Ollama draft (prompt < 45K chars)
python <notes folder>\ollama_draft.py <task.txt> [ctx...] --out <ans.md>
```

WSL from Git Bash: prefix `MSYS_NO_PATHCONV=1`. Long builds in background.

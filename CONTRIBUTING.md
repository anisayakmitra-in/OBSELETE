# Contributing to OBSELETE

Thank you for contributing to OBSELETE!

## Repository Layout

- `stage0/` — Zero-dependency Rust Stage-0 compiler, VM, and binary emitters (`cork`, `obs`).
- `vault/` — Standard library modules written in `.obs`.
- `examples/` — End-to-end proof programs compiled to `.nox` and `.non`.
- `editors/vscode/` — VS Code syntax highlighting extension.
- `docs/` — Language specification (`SPEC.md`) and Wasm playground (`index.html`).

## Running Tests Locally

1. Run the Stage-0 unit and integration suite:
   ```powershell
   cd stage0
   cargo test
   cargo build --release
   ```
2. Run the 22-step native verification waveform from the repository root:
   ```powershell
   .\stage0\target\release\cork.exe --flow cork.flow
   ```
3. Verify strict AST density checks when adding new modules:
   ```powershell
   .\stage0\target\release\cork.exe --deny-density examples\wasm_math.obs
   ```

## Guidelines

- Prefer small, focused pull requests with tests in `stage0/tests/` for any compiler or semantic changes.
- Keep `stage0/` free of external crate dependencies.
- Document any new `.obs` syntax or primitives in `docs/SPEC.md`.

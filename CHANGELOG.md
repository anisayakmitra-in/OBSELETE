# Changelog

All notable changes to OBSELETE are documented in this file.

## [0.0.4] - 2026-12-08

### Added
- **Language Expansion:** Multi-file `use` imports (`vault::*` and relative paths with `as` aliasing), `spin`/`while`, `scan .. over`/`for`, `break`/`continue`, `..` ranges, `canon`/`const`, `axiom`/`type`, bitwise (`&`, `|`, `^`, `<<`) and compound assignment (`+=`, `-=`, `*=`, `/=`, `%=`) operators, `form` literals and `impl` blocks, `prism` ADTs with payloads and exhaustive `match`, `?` propagation, closures, `Vec<T>`, `Map<K, V>`, `Option<T>`, `Result<T, E>`, `dhar`/`single`/`sink` floats, `///` doc comments, and `test :: "<name>"` blocks.
- **Runtime & Host Capabilities:** Full VM value model with delta-history checkpoints (`step_back`), deterministic actors (`actor`, `spawn`, `send`, `msg`), genuine linear `q_alloc`/`q_measure`, and capability-gated host I/O (`@FsCap`, `@NetworkCap`, `@ProcessCap`, `json_parse`, `json_stringify`, `crypto_sha256`, `crypto_random_bytes`, `time_now_ms`).
- **Codegen Targets:** Multi-function WebAssembly `.non` emitter with locals, control flow, memory/data segments, and zero-import `--wasm-abi pandora`; multi-function Windows x86_64 PE32+ `.nox` emitter with `.text`, `.rdata`, and `.idata` (`kernel32.dll`).
- **IDE & CLI Tooling:** Structured `OBS-Exxxx` diagnostics with source carets and `--json` envelopes, `cork check`, `cork ast`, `cork symbols`, `cork fmt` (`--check`, `--write`), `cork lint` (`OBS-W0002` unused locals), `cork test`, `cork lsp` (stdio JSON-RPC 2.0), and VS Code LSP/snippet/grammar integration under `editors/vscode/`.
- **Standard Library & Examples:** Added `vault/json.obs` and `vault/map.obs` (17 `vault/` modules total), Padora/Etas examples and apps (`examples/padora_policy.obs`, `examples/padora_wasm_gene.obs`, `examples/etas_lsp_preview.obs`, `apps/padora_gateway.obs`, `apps/etas_workspace.obs`), and expanded `benchmarks/suite.obs`.
- **Verification:** Added 4-tier opaque-box E2E test suite (`e2e/`) and expanded Rust unit/integration suites under `stage0/tests/`.

### Changed
- Split Stage-0 binaries into `stage0/src/bin/cork.rs` and `stage0/src/bin/obs.rs` with unified `0.0.4` version reporting and real sequential `.flow` execution (`cork --flow`).
- Upgraded all 15 existing `vault/` modules to canonical M2-M3 OBSELETE with `test ::` coverage and zero `--deny-density` false positives.
- Calibrated `stage0/src/slop_filter.rs` to qualify distinct call targets while still rejecting forwarding-chain slop (`OBS-E0301`).
- Synchronized `docs/SPEC.md`, `docs/SPECIFICATION.md`, `docs/index.html`, `README.md`, `ARCHITECTURE.md`, `cork.flow`, and `.github/workflows/ci.yml` with v0.0.4 behavior.

# OBSELETE E2E Test Infrastructure (`TEST_INFRA.md`)

> **Design Goal:** Zero-coupling, requirement-driven, opaque-box end-to-end verification of OBSELETE (`cork` and `obs` CLIs, `.obs` programs, `.flow` waveforms, `.non` Wasm binaries, `.nox` PE32+ binaries, JSON envelopes, and `cork lsp` stdio JSON-RPC 2.0) across all 18 features (F1–F18) in `PROJECT.md`.

---

## 1. Opaque-Box Isolation Principles

1. **Zero Internal Rust Dependencies:**
   - The `e2e/` suite NEVER imports, links, or inspects `obselete::*` Rust modules or internal AST/VM structs.
   - Every assertion observes only external interfaces:
     - Process exit codes (`ExitCode`)
     - `stdout` and `stderr` streams
     - Structured JSON envelopes (`--json`, `--diagnostic-format json`)
     - Interactive stdin/stdout protocols (`cork --live`, `cork lsp` `Content-Length` JSON-RPC 2.0 frames)
     - Filesystem side effects in isolated scratch directories under `e2e/.tmp/<test-id>/`
     - Live execution of generated `.non` Wasm binaries via `node` (`WebAssembly.instantiate`) and `.nox` Windows PE32+ executables via direct subprocess invocation
     - External CLI checks (`git check-ignore`, `cargo build --manifest-path stage0/Cargo.toml`) for F1 hygiene tests
2. **Read-Only Repository Source Trees:**
   - `e2e/` tests NEVER modify, create, or delete files inside `stage0/`, `vault/`, `examples/`, `benchmarks/`, `apps/`, `tools/`, `editors/`, or `docs/`.
   - Mutable tests copy fixtures into per-test scratch directories under `e2e/.tmp/<test-id>/` (cleaned up automatically unless `-KeepTmp` is passed).
3. **PowerShell 5.1 & Zero-NPM Compatibility:**
   - `e2e/run_e2e.ps1` and `e2e/helpers/E2E.Common.ps1` target **Windows PowerShell 5.1** (no PS 7-only operators such as `??`, `?:`, `&&`, `||`, or `-AsHashtable`).
   - `e2e/helpers/wasm_runner.js` and `e2e/helpers/lsp_client.js` use only Node.js built-in APIs (`fs`, `path`, `child_process`, `Buffer`, `WebAssembly`) with zero external `npm` packages.

---

## 2. Directory Layout

```text
e2e/
├── TEST_INFRA.md                     # Authoritative E2E infrastructure specification
├── run_e2e.ps1                       # PowerShell 5.1 entrypoint (-Tier, -Filter, -Stage, -BinDir, -Build, -KeepTmp, -VerboseOutput, -JsonOut)
├── helpers/
│   ├── E2E.Common.ps1                # Process runner, JSON envelope checker, PE32+ header verifier, scratch dir manager, ps_check & tcp_localhost
│   ├── wasm_runner.js                # Node.js WebAssembly.instantiate runner (--abi default & --abi pandora)
│   └── lsp_client.js                 # Node.js stdio JSON-RPC 2.0 Content-Length client
├── tier1/                            # 90 Feature Coverage tests (5 per feature F01..F18)
│   ├── manifest.json
│   └── f01_hygiene/ .. f18_docs_ci/
├── tier2/                            # 90 Boundary & Corner tests (5 per feature F01..F18)
│   ├── manifest.json
│   └── f01_hygiene/ .. f18_docs_ci/
├── tier3/                            # 20 Cross-Feature Pairwise Interaction tests (T3-01..T3-20)
│   ├── manifest.json
│   └── cases/
└── tier4/                            # 10 Real-World Application Scenarios (T4-01..T4-10)
    ├── manifest.json
    └── s01_padora_cap_app/ .. s10_self_host_verify/
```

---

## 3. Running the Suite

```powershell
# Run all 210 tests (Final Milestone / Full Verification)
powershell -ExecutionPolicy Bypass -File e2e/run_e2e.ps1 -Tier all -Stage final

# Incremental Milestone Gating (e.g. baseline, M1, M2, M3, M4, M5, M6)
powershell -ExecutionPolicy Bypass -File e2e/run_e2e.ps1 -Tier 1 -Stage baseline
powershell -ExecutionPolicy Bypass -File e2e/run_e2e.ps1 -Tier 1 -Stage M1

# Run a single tier or filter by feature / test ID
powershell -ExecutionPolicy Bypass -File e2e/run_e2e.ps1 -Tier 3
powershell -ExecutionPolicy Bypass -File e2e/run_e2e.ps1 -Filter "T1-F13"
powershell -ExecutionPolicy Bypass -File e2e/run_e2e.ps1 -Filter "pandora" -VerboseOutput

# Specify prebuilt binaries or build release binaries automatically
powershell -ExecutionPolicy Bypass -File e2e/run_e2e.ps1 -BinDir stage0/target/release -JsonOut e2e/.tmp/report.json
powershell -ExecutionPolicy Bypass -File e2e/run_e2e.ps1 -Build -Tier all -Stage final
```

### Binary Auto-Discovery Order (when `-BinDir` is omitted)
1. `stage0/target/release` (if both `cork.exe` and `obs.exe` exist)
2. `stage0/target/debug` (if both exist)
3. `bin/` (if both exist; logs a warning about potentially stale binaries)
4. If `-Build` is passed (or no binaries are found), runs `cargo build --release --manifest-path stage0/Cargo.toml` and uses `stage0/target/release`.

---

## 4. Runner Adapters (`E2E.Common.ps1`)

| Runner | Purpose | Mechanism |
|---|---|---|
| `cli` | CLI invocations (`cork`, `obs`, `cargo`, `git`) | Direct `System.Diagnostics.Process` invocation; supports multi-command sequences, `stdin`, `env`, `work_in_tmp`, `copy_dir`, exit code, stdout/stderr substring/regex/order, JSON envelope checks, and output file checks. |
| `wasm` | Wasm `.non` compilation & execution | Compiles via `obs build ... -o out.non`, verifies `\0asm` magic, executes via `node e2e/helpers/wasm_runner.js` under `--abi default` or `--abi pandora` (0 imports, `memory`, `pandora_alloc`, `pandora_run`). |
| `native_nox` | Windows PE32+ `.nox` compilation & execution | Compiles via `obs build ... -o out.nox`, verifies `MZ` + `PE\0\0` + `0x8664` + `0x020B` headers, executes `.nox` directly as a child process, checks exit code & stdout. |
| `lsp` | `cork lsp` stdio JSON-RPC 2.0 sessions | Executes `node e2e/helpers/lsp_client.js` using strict `Content-Length` framing, per-step timeouts, interleaved `publishDiagnostics` notification queues, and clean `shutdown`/`exit`. |
| `live` | Stateful `L.I.V.E.` REPL sessions | Streams ordered commands to `cork --live` stdin, strips ANSI escapes, checks ordered outputs, timeline depth, rewind state restoration, and clean exit. |
| `tcp_localhost` | `@NetworkCap` loopback tests | Starts an ephemeral `127.0.0.1:<free_port>` `.NET TcpListener` in a PowerShell background runspace, substitutes `{PORT}` into a scratch `.obs` fixture, runs `cork`, and shuts down cleanly. |
| `ps_check` | Repo/artifact/spec invariants | Executes read-only PowerShell verification for Cargo zero-deps, `.gitignore`, VS Code grammars/manifests, `vault/` standalone & `--deny-density` sweeps, doc link/watermark/version parity, and CI parity. |

---

## 5. Coverage Matrix (210 Total Tests)

| Tier | Scope | Count | Minimum Required |
|---|---|---|---|
| **Tier 1** | Feature Coverage (`F1`–`F18`, 5 per feature: 15 `baseline` + 75 `M1`–`M6`) | **90** | >= 90 |
| **Tier 2** | Boundary & Corner Cases (`F1`–`F18`, 5 per feature) | **90** | >= 90 |
| **Tier 3** | Cross-Feature Pairwise Interactions (`T3-01`..`T3-20`) | **20** | >= 18 |
| **Tier 4** | Real-World Application Scenarios (`T4-01`..`T4-10`) | **10** | >= 9 |
| **Total** | Full Opaque-Box Suite (`F1`–`F18` + `F19`) | **210** | >= 207 |

# OBSELETE

[![OBSELETE CI](https://github.com/anisayakmitra-in/OBSELETE/actions/workflows/ci.yml/badge.svg)](https://github.com/anisayakmitra-in/OBSELETE/actions)
[![Release v0.0.4](https://img.shields.io/github/v/release/anisayakmitra-in/OBSELETE?color=success&label=release)](https://github.com/anisayakmitra-in/OBSELETE/releases/tag/v0.0.4)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

```text
   ____  ____  _____ ______ __    ________________
  / __ \/ __ )/ ___// ____// /   / ____/_  __/ ____/
 / / / / __  /\__ \/ __/  / /   / __/   / / / __/   
/ /_/ / /_/ /___/ / /___ / /___/ /___  / / / /___   
\____/_____//____/_____//_____/_____/ /_/ /_____/   
```

OBSELETE is a systems programming language built around affine linear capabilities, direct Windows PE32+ (`.nox`) and WebAssembly (`.non`) binary emission, and native `.flow` orchestration.

The Stage-0 toolchain (`stage0/`) compiles in zero-dependency Rust 2024. It powers capability-governed runtimes like Padora and IDE tooling like Etas without pulling external crates.

---

## Core Capabilities (v0.0.4)

* **Zero-Dependency Stage-0 (`stage0/`):** Pure Rust `std` compiler, bytecode VM, JSON parser, SHA-256, LSP server, formatter, and binary emitters with empty `[dependencies]` in [`stage0/Cargo.toml`](stage0/Cargo.toml).
* **Full Language & Module System:** Multi-file `use` imports (`vault::*` and relative paths), `form` structs, `impl` methods, `prism` ADTs, `match` destructuring, `?` propagation, `spin`/`scan` loops, `canon`/`axiom`, closures, `Vec<T>`, `Map<K, V>`, and deterministic actors (`actor`, `spawn`, `send`, `msg`).
* **Affine Linear Capability Checking (`@Cap`, `>>`):** Static enforcement of single consumption, no use-after-move, branch-consistent consumption, and capability-gated host I/O (`@FsCap`, `@NetworkCap`, `@ProcessCap`, `qubit`).
* **Direct Binary Synthesis (`obs build`):** Zero-linker Windows x86_64 PE32+ (`.nox` importing `kernel32.dll`) and multi-function WebAssembly (`.non`, including zero-import `--wasm-abi pandora`).
* **IDE & Quality Tooling:** Built-in `cork lsp` (JSON-RPC 2.0), `cork fmt` (`--check`), `cork lint` (`OBS-W0002` unused bindings + `--deny-density` `OBS-E0301`), `cork test` (`test ::` suites), structured `--json` diagnostics (`OBS-Exxxx`), and stateful `cork --live` time-travel debugging.
* **Native Waveform Orchestration (`cork.flow`):** Sequential `.flow` build and test pipelines without YAML or TOML.

---

## Toolchain At A Glance

| Command | Purpose | Example |
| :--- | :--- | :--- |
| **`cork <file.obs>`** | Compile and execute in the delta-history VM | `cork examples/padora_policy.obs` |
| **`cork check / ast / symbols`** | Validate types/linear rules or emit JSON AST/symbols | `cork check --json examples/hello.obs` |
| **`cork fmt`** | Canonical comment-preserving formatter (`--check`, `--write`) | `cork fmt --check vault/` |
| **`cork lint`** | Unused binding (`OBS-W0002`) and AST density checks | `cork lint --json examples/hello.obs` |
| **`cork test`** | Run native `test ::` blocks across files or directories | `cork test vault/` |
| **`cork lsp`** | Start stdio JSON-RPC 2.0 language server (`obselete-lsp`) | `cork lsp` |
| **`cork --flow`** | Run `.flow` automation pipelines (`--dry-run` supported) | `cork --flow cork.flow` |
| **`cork --live`** | Launch stateful L.I.V.E. time-travel REPL | `cork --live` |
| **`cork shade`** | Inline expression and snippet evaluation | `cork shade "apex :: () => quant { out 42; }"` |
| **`obs build`** | Direct PE32+ (`.nox`) or Wasm (`.non`, `--wasm-abi pandora`) emitter | `obs build examples/hello.obs -o hello.nox` |

---

## Getting Started

### Build Stage-0 from Source

```powershell
cargo test --manifest-path stage0/Cargo.toml
cargo build --release --manifest-path stage0/Cargo.toml
.\stage0\target\release\cork.exe --flow cork.flow
.\stage0\target\release\cork.exe test vault/
.\stage0\target\release\cork.exe test examples/
```

### Pre-Compiled Release Binaries & Checksums

Download `cork.exe`, `obs.exe`, `compiler.nox`, `compiler.non`, `obselete-syntax-0.0.1.vsix`, and `SHA256SUMS.txt` from [GitHub Releases v0.0.4](https://github.com/anisayakmitra-in/OBSELETE/releases/tag/v0.0.4), then verify digests:

```powershell
Get-FileHash cork.exe, obs.exe, compiler.nox, compiler.non -Algorithm SHA256
```

### Live WebAssembly Playground

Inspect the browser playground in [`docs/index.html`](docs/index.html) or open the hosted [Live WebAssembly Playground](https://anisayakmitra-in.github.io/OBSELETE/).

---

## Language Syntax Sample

```obselete
use vault::json;
use vault::crypto;

form PolicyGrant {
    actor_id: strand,
    budget: quant,
}

test :: "grant_digest" {
    digest := crypto::sha256_digest("padora:grant:42");
    guard(str_len(digest) == 64, "SHA-256 hex length mismatch");
}

apex :: () => quant {
    with @FsCap as fs {
        guard(fs_exists(fs, "cork.flow"), "Workspace manifest missing");
        _ := fs >> scrub;
    }
    grant := PolicyGrant { actor_id: "worker", budget: 42 };
    payload := json::encode_kv(grant.actor_id, grant.budget);
    guard(str_contains(payload, "42") && leaks() == 0, "Invariant failure");
    out 0;
}
```

See [`docs/SPEC.md`](docs/SPEC.md) for the complete grammar, linear rules, and CLI contracts, and [`ARCHITECTURE.md`](ARCHITECTURE.md) for compiler internals.

---

## Standard Library, Examples & Applications

* **Standard Library (`vault/` — 17 modules):** `actor.obs`, `buffer.obs`, `crypto.obs`, `elf.obs`, `io.obs`, `json.obs`, `live.obs`, `lsp.obs`, `map.obs`, `math.obs`, `os.obs`, `quantum.obs`, `result.obs`, `strand.obs`, `time.obs`, `vector.obs`, `verify.obs`.
* **Examples (`examples/`):** `hello.obs`, `file_copy.obs`, `wasm_math.obs`, `padora_policy.obs`, `padora_wasm_gene.obs` (`--wasm-abi pandora`), `etas_lsp_preview.obs`.
* **Applications & Benchmarks:** [`apps/vault_gate.obs`](apps/vault_gate.obs), [`apps/padora_gateway.obs`](apps/padora_gateway.obs), [`apps/etas_workspace.obs`](apps/etas_workspace.obs), [`benchmarks/suite.obs`](benchmarks/suite.obs), [`tools/pack.obs`](tools/pack.obs), and self-hosted core [`compiler.obs`](compiler.obs).

---

## Editor Support

VS Code and Cursor language support (`cork lsp` integration, snippets, formatting, and TextMate grammars for `.obs` and `.flow`) lives in [`editors/vscode/README.md`](editors/vscode/README.md).

```powershell
code --install-extension obselete-syntax-0.0.1.vsix
```

---

## Stage-0 Package Contract (EGM)

* **Interface:** CLI entrypoints `[stage0/src/bin/cork.rs:main]`, `[stage0/src/bin/obs.rs:main]`, `[stage0/src/cli.rs:run_with_tool]`; compiler/VM API `[stage0/src/modules.rs:check_project_with_imports]`, `[stage0/src/vm.rs:run_vm_with_args]`, `[stage0/src/lsp.rs:run_lsp_stdio]`, `[stage0/src/fmt.rs:format_source]`, `[stage0/src/test_runner.rs:run_tests_on_paths]`, `[stage0/src/wasm_emitter.rs:emit_wasm_with_abi]`, `[stage0/src/native_emitter.rs:emit_pe_exe]`.
* **Invariants:** Zero external Cargo dependencies; backward compatibility with `--legacy-syntax`; every `vault/*.obs` and `examples/*.obs` passes `cork fmt --check`, `cork lint`, and `cork --deny-density`.
* **Side Effects:** `obs build` writes `.non`/`.nox` artifacts to `-o`; `cork --flow cork.flow` builds gitignored `compiler.nox` and `compiler.non` in the repository root.
* **Verification:** `cargo test --manifest-path stage0/Cargo.toml`

---

## Contributing & License

See [`CONTRIBUTING.md`](CONTRIBUTING.md) and [`CHANGELOG.md`](CHANGELOG.md). Licensed under the MIT License ([`LICENSE`](LICENSE)).

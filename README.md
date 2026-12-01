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

OBSELETE is a systems programming language with affine linear capability types, direct PE32+ (`.nox`) and WebAssembly (`.non`) binary emission, and native `.flow` workflow orchestration.

It bootstraps from a zero-dependency Rust Stage-0 compiler (`stage0/`) into a self-hosted core (`compiler.obs`) and standard library (`vault/`).

---

## Core Verified Capabilities vs. Experimental Roadmap

### Core Verified Capabilities (Tested in CI)
* **Stage-0 Bootstrap (`stage0/`):** Zero-dependency Rust compiler & VM building `cork.exe` and `obs.exe` from source.
* **Affine Linear Capability Checking (`@T`, `>>`):** Compile-time enforcement of single consumption, no use-after-move, branch-consistent consumption across `if`/`else`, and rejection of linear fields inside non-linear `form` structs.
* **Direct Binary Synthesis (`obs build`):** Zero-linker Windows PE32+ (`.nox`) and WebAssembly (`.non`) binary emission.
* **Native Waveform Orchestration (`cork.flow`):** 22-step verification pipeline without YAML or TOML.
* **Opt-In AST Density Lint (`--deny-density`):** Warns on low-density boilerplate by default; fails compilation when `--deny-density` is passed.

### Experimental / Roadmap
* **Quantum No-Cloning Simulation (`vault/quantum.obs`):** Classical VM simulation of qubit linear tokens (`@QubitToken`); not real quantum hardware execution.
* **Adjoint Time-Travel (`vault/live.obs`, `cork --live`):** Experimental VM snapshot/rewind harness.
* **Toy Clock-Mixed Entropy (`vault/crypto.obs`):** `nyx()` is non-cryptographic clock-mixed entropy for demos/tests only, not a CSPRNG.

---

## Toolchain At A Glance

| Command | Purpose | Example |
| :--- | :--- | :--- |
| **`cork`** | Runtime VM, `.flow` orchestrator, and evaluator | `cork --flow cork.flow` |
| **`cork shade`** | Rapid inline expression/function evaluation | `cork shade "apex :: () => quant { out 42; }"` |
| **`obs build`** | Direct PE32+ (`.nox`) / Wasm (`.non`) emitter | `obs build examples/hello.obs -o hello.nox` |

Legacy `--emit-nox` and `--emit-non` flags remain supported as deprecated aliases.

---

## Getting Started

### Option 1: Build Stage-0 from Source
```powershell
cd stage0
cargo test
cargo build --release
cd ..
.\stage0\target\release\cork.exe --flow cork.flow
```

### Option 2: Download Pre-Compiled Release Binaries & Verify SHA-256
Download `cork.exe`, `obs.exe`, `compiler.nox`, `compiler.non`, `obselete-syntax-0.0.1.vsix`, and `SHA256SUMS.txt` from [GitHub Releases v0.0.4](https://github.com/anisayakmitra-in/OBSELETE/releases/tag/v0.0.4), then verify checksums in PowerShell:

```powershell
Get-FileHash cork.exe, obs.exe, compiler.nox, compiler.non -Algorithm SHA256
```

Compare the output hashes against `SHA256SUMS.txt`.

### Live WebAssembly Playground
Run OBSELETE in your browser at the [Live WebAssembly Playground](https://anisayakmitra-in.github.io/OBSELETE/).

---

## Language Syntax Sample

```obselete
// Capability-checked routine using @FsCap, >> scrub, and guard
copy_with_cap :: (src: strand, dst: strand, cap: @FsCap, allow_write: bool) => quant {
    src_chan := acheron(src);
    dst_chan := acheron(dst);
    guard(src_chan != "" && dst_chan != "", "I/O endpoints must resolve");

    if allow_write {
        wiped := cap >> scrub;
        out wiped + 1;
    } else {
        aborted := cap >> scrub;
        out aborted;
    }
}

apex :: () => quant {
    guard(leaks() == 0, "Zero memory leak invariant violated");
    out 42 + reclaim();
}
```

See [`docs/SPEC.md`](docs/SPEC.md) for the full EBNF grammar, linear type rules, and bootstrap specification.

---

## Standard Library & Examples

* **`vault/`:** `math.obs`, `strand.obs`, `buffer.obs`, `crypto.obs` (toy entropy), `time.obs`, `io.obs`, `actor.obs`, `quantum.obs`, `live.obs`, `elf.obs`, `vector.obs`, `result.obs`, `os.obs`, `verify.obs`, `lsp.obs`.
* **`examples/`:** `hello.obs` (PE32+ & Wasm minimal target), `file_copy.obs` (`@FsCap` error-path safety), `wasm_math.obs` (deterministic recursive GCD).
* **`benchmarks/suite.obs`**, **`tools/pack.obs`**, **`apps/vault_gate.obs`**.

---

## Editor Support

VS Code syntax highlighting for `.obs` and `.flow` files lives in `editors/vscode/`. Build or install the `.vsix` package with:

```powershell
code --install-extension obselete-syntax-0.0.1.vsix
```

---

## Contributing & License

See [`CONTRIBUTING.md`](CONTRIBUTING.md) and [`CHANGELOG.md`](CHANGELOG.md). Licensed under the MIT License ([LICENSE](LICENSE)).

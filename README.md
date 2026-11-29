# OBSELETE

[![OBSELETE CI](https://github.com/anisayakmitra-in/OBSELETE/actions/workflows/ci.yml/badge.svg)](https://github.com/anisayakmitra-in/OBSELETE/actions)
[![Release v0.0.4](https://img.shields.io/github/v/release/anisayakmitra-in/OBSELETE?color=success&label=release)](https://github.com/anisayakmitra-in/OBSELETE/releases/tag/v0.0.4)
[![Self-Hosted](https://img.shields.io/badge/toolchain-100%25%20self--hosted-blue)](https://github.com/anisayakmitra-in/OBSELETE)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

```text
   ____  ____  _____ ______ __    ________________
  / __ \/ __ )/ ___// ____// /   / ____/_  __/ ____/
 / / / / __  /\__ \/ __/  / /   / __/   / / / __/   
/ /_/ / /_/ /___/ / /___ / /___/ /___  / / / /___   
\____/_____//____/_____//_____/_____/ /_/ /_____/   
```

OBSELETE is a self-hosted systems language and compiler toolchain. It runs with zero external runtime dependencies. No LLVM. No C runtime. No Rust. Just raw bytes compiled straight into standalone executables.

The language combines affine linear capabilities, AST information density validation, direct PE32+ and WebAssembly binary generation, and an adjoint reverse-execution engine.

---

## What Makes It Different

Most systems languages compromise somewhere. Rust buys safety with complex borrow checkers and slow builds. C gives you raw speed while trusting you not to shoot your foot off. 

OBSELETE takes a different path:

* **Zero-Linker Direct Code Generation:** The compiler synthesizes bare-metal Windows PE32+ (`.nox`) and WebAssembly (`.non`) binaries directly from the AST. You do not need MSVC, GCC, or an external linker installed.
* **Affine Linear Capabilities:** Functions that touch disk or networks require an explicit token (like `linear FsCap`). The type system guarantees single consumption at compile time. No leaked handles. No covert channels.
* **Anti-Slop Density Filter:** Code with an AST information ratio below 0.20 fails compilation. If a file is just boilerplate indirection or dead wrapper code, the compiler stops and tells you to refactor before moving forward.
* **Adjoint Time-Travel Stepper:** Linear state changes can be mathematically reversed. The runtime tracks coordinate snapshots with `wept()`, letting you step backward through execution history to find bugs.
* **Pure Native Orchestration (`cork.flow`):** We replaced YAML and TOML configurations with sovereign waveform scripts parsed directly by the runtime kernel.

---

## Toolchain At A Glance

| Binary | Name | Purpose | Example |
| :--- | :--- | :--- | :--- |
| **`cork`** | Core Orchestration & Runtime Kernel | Project runner, flow executor, and pipeline driver | `cork --flow cork.flow` |
| **`obs`** | OBSELETE Binary Synthesizer | Direct machine code emitter for native targets | `obs --emit-nox app.nox main.obs` |
| **`shade`** | Structured Dynamic Engine | Five-stage rapid syntax and VM verification | `shade "ani apex() -> quant { emit 42; }"` |

---

## Getting Started

### 1. Download Pre-Compiled Binaries
Head over to the [GitHub Releases v0.0.4](https://github.com/anisayakmitra-in/OBSELETE/releases/tag/v0.0.4) page and grab:
* `cork.exe` (Main CLI, runner & orchestrator)
* `obs.exe` (Direct binary synthesizer)
* `compiler.nox` (Self-hosted PE32+ compiler)
* `compiler.non` (WebAssembly build)
* `obselete-syntax-0.0.1.vsix` (VS Code syntax extension)

Drop the executables into your `PATH` or invoke them directly from your project directory.

### 2. Run the Waveform Pipeline
Execute the full native verification pipeline across the entire standard library:

```powershell
cork --flow cork.flow
```

The pipeline executes 22 distinct stages including math verification, capability boundaries, actor routing, quantum simulation, data structures, formal verification, and self-hosted binary compilation.

### 3. Immediate Evaluation & Live Web Playground
Test an expression on the spot without saving a file:

```powershell
cork --shade "ani apex() -> quant { emit 100 + 42; }"
```

Or run code directly in your browser with zero installation on the [Live WebAssembly Playground](https://anisayakmitra-in.github.io/OBSELETE/).

---

## Standard Library Modules (`vault/`)

The standard library lives in `vault/` and is written entirely in `.obs` source code:

* **`vault/math.obs`**: Fast exponentiation, greatest common divisors, and prime testing.
* **`vault/strand.obs`**: Sequential Text Range & Address Node Descriptors (UTF-8 strings).
* **`vault/buffer.obs`**: Linear memory frames and secure state zeroization (`lethes`).
* **`vault/crypto.obs`**: Clock-mixed entropy synthesis (`nyx`) and chaos perturbations.
* **`vault/time.obs`**: Processor nociception cycle counting (`pain`) and telemetry spans.
* **`vault/io.obs`**: Capability-secured FFI syscall boundaries crossing via `acheron`.
* **`vault/actor.obs`**: Sovereign actor routing and reversible adjoint state transitions.
* **`vault/quantum.obs`**: Superposition modeling with compile-time No-Cloning invariants.
* **`vault/live.obs`**: Invertible vector checkpoints and interactive state rewind.
* **`vault/elf.obs`**: Direct Linux ELF64 binary header synthesis without external linkers.
* **`vault/vector.obs`**: Dynamic resizable vectors with geometric growth and bounds checking.
* **`vault/result.obs`**: Sum-type error envelopes (`StatusOk`, `StatusErr`) for panic-free recovery.
* **`vault/os.obs`**: Operating system syscall abstractions and linear capability gating.
* **`vault/verify.obs`**: Formal range invariant proofs and compile-time bounds elimination.
* **`vault/lsp.obs`**: Language Server Protocol JSON-RPC framing and diagnostic encoding.
* **`benchmarks/suite.obs`**: Instruction cycle cost, allocation scavenging, and zero-leak benchmarks.
* **`tools/pack.obs`**: Sovereign module packaging and cryptographic distribution bundles.
* **`apps/vault_gate.obs`**: Zero-trust security gate showcase application.

---

## Language Syntax Sample

Here is a capability-checked routine using linear tokens, invariant assertions, and hardware memory zeroization:

```obselete
// Secure buffer processing with linear capability enforcement
form BufferState {
    slot_id: quant,
    byte_count: quant,
}

ani process_secure_buffer(endpoint: strand, cap: linear FsCap) -> quant {
    let ffi_channel: strand = acheron(endpoint);
    lament(ffi_channel != "", "FFI boundary endpoint must resolve");

    // lethes securely scrubs and consumes the linear token
    let sanitized_code = lethes(cap);
    let cycle_cost: quant = pain();

    emit sanitized_code + cycle_cost;
}

ani apex() -> quant {
    let entropy: quant = nyx();
    let perturbed: quant = chaos(entropy);
    lament(perturbed != entropy, "Perturbation entropy invariant failed");

    let residual_leaks: quant = tears();
    lament(residual_leaks == 0, "Zero memory leak invariant violated");

    emit 42;
}
```

---

## Anti-Slop Density Metric

OBSELETE measures the semantic density of your AST at compile time:

$$\text{Density} = \frac{\text{Unique State Transitions}}{\text{Total AST Nodes}} \ge 0.20$$

If code contains repeated empty wrappers or vacuous indirection, compilation rejects the source before code generation:

```text
=== Stage 2.5: Anti-Slop AST Density Analysis ===
  [OK] AST Information Density: 0.24 (Total Nodes: 101, Unique Transitions: 24)
```

---

## Editor Support

Syntax highlighting for `.obs` and `.flow` files is available for Visual Studio Code via `editors/vscode`:
* Full keyword recognition (`ani`, `form`, `prism`, `strand`, `linear`, `quant`).
* Bracket matching, comment toggling, and scope formatting.
* All 28 built-in primordials highlighted (`acheron`, `nyx`, `lethes`, `ash`, `pain`, `lament`, etc.).

Install the pre-built VSIX package directly from the command line:

```powershell
code --install-extension editors/vscode/obselete-syntax-0.0.1.vsix
```

---

## License

Licensed under the MIT License. See [LICENSE](LICENSE) for details.

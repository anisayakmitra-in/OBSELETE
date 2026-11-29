# OBSELETE Architectural Specification & Engineering Design

```text
   ____  ____  _____ ______ __    ________________
  / __ \/ __ )/ ___// ____// /   / ____/_  __/ ____/
 / / / / __  /\__ \/ __/  / /   / __/   / / / __/   
/ /_/ / /_/ /___/ / /___ / /___/ /___  / / / /___   
\____/_____//____/_____//_____/_____/ /_/ /_____/   
```

This document details the engineering principles, memory invariants, binary synthesis pipelines, and operational constraints powering OBSELETE v0.0.4.

---

## 1. Core Philosophy: The Zero-Compromise Stack

Most programming languages accept trade-offs as inevitable facts of life. If you want safety, you accept borrow-checker friction or garbage collection pauses. If you want small binaries, you write manual C and pray you don't corrupt the heap.

OBSELETE rejects this false dichotomy through six concrete structural pillars:

```text
+------------------------------------------------------------------------+
|                        OBSELETE Surface Code                           |
+-----------------------------------+------------------------------------+
                                    |
                                    v
+------------------------------------------------------------------------+
|                         The Omni-Core Engine                           |
|                                                                        |
|  [1. Anti-Slop Filter]    ---> Checks AST Shannon & Kolmogorov Entropy |
|  [2. Capability Guard]    ---> Validates unforgeable Linear I/O Tokens |
|  [3. Direct Synthesizer]  ---> Generates machine code without linkers  |
|  [4. Sovereign Waveform]  ---> Pure native orchestration runner        |
|  [5. Reversible Runtime]  ---> Inverts linear state transitions        |
|  [6. Bounded Sandbox]     ---> Graceful degradation for edge cases     |
+-----------------------------------+------------------------------------+
                                    |
                                    v
+------------------------------------------------------------------------+
|       Provably Safe, Backward-Steppable, Zero-Waste Machine Code       |
+------------------------------------------------------------------------+
```

---

## 2. Zero-Trust Linear Capabilities

Traditional operating systems grant ambient authority. Once a process launches, any function inside that binary can attempt to open files, bind network sockets, or leak sensitive keys.

OBSELETE enforces capability security directly in the type system:

1. **Explicit Tokens:** No function can access disk or network without an explicit linear capability argument:
   ```obselete
   ani fs_dispatch_write(path: strand, data: strand, cap: linear FsCap) -> quant {
       let endpoint = acheron(path);
       let scrubbed = lethes(cap);
       emit scrubbed + 1;
   }
   ```
2. **Single-Consumption Rule:** Linear values must be consumed exactly once. If you assign a linear value to a variable and fail to pass it to a consuming routine (or return it via `emit`), the compiler rejects the program with a `LinearValueNotConsumed` error.
3. **Hardware Zeroization (`lethes`):** When a linear token finishes its operational lifecycle, it passes into the `lethes` primordial. This zeroes the underlying resource descriptor in silicon before relinquishing execution.

---

## 3. Anti-Slop AST Information Density

Large language models and copy-paste development often produce bloated code: endless shallow abstraction layers, one-line wrapper functions, and empty syntactic rituals.

OBSELETE fights this at the parser boundary. The compiler calculates the information density of every compilation unit:

$$\text{Density}(AST) = \frac{\text{Unique State Transitions}}{\text{Total AST Nodes}} \ge 0.20$$

* **Total Nodes:** Every identifier, literal, operator, and statement counts as a syntactic node.
* **Unique Transitions:** Discrete semantic actions (arithmetic operators, capability handoffs, invariant traps, distinct literals).
* **The Rule:** If a file introduces dozens of boilerplate nodes while only shuffling data through identical calls, its density score drops below `0.20`. The compiler halts immediately:

```text
=== Stage 2.5: Anti-Slop AST Density Analysis ===
  [REJECTED] Anti-Slop Violation: Low information density (0.14 < 0.20): bloated forwarding/slop detected
```

This rule keeps our entire standard library concise, fast, and readable.

---

## 4. Direct Machine Code Synthesis (Zero Linker)

Standard toolchains drag hundreds of megabytes of external dependencies behind them. Compiling a "hello world" in modern environments often requires LLVM, MSVC, or GCC just to assemble machine instructions.

OBSELETE eliminates external linkers completely. The binary synthesizer emits machine code directly:

### Standalone PE32+ (`.nox`)
* Emits a valid Windows Portable Executable 32-bit Plus (PE32+ 64-bit) header entirely from scratch.
* Constructs the DOS stub, PE signature, COFF File Header, Optional Header (Magic `0x20B`), and section table (`.text`, `.rdata`, `.data`).
* Sets machine architecture directly to `IMAGE_FILE_MACHINE_AMD64` (`0x8664`).
* Zero external linker invocations. The `.nox` file executes natively on Windows silicon out of the box.

### Universal Edge Sandbox (`.non`)
* Emits a standard WebAssembly binary container with magic header `\0asm` (`0x00 0x61 0x73 0x6D`) and version `1`.
* Synthesizes type, function, memory, export, and code sections in pure binary format.
* Runs in cloud edge sandboxes and browser WebAssembly runtimes without modification.

---

## 5. Adjoint Time-Travel Reversible Execution

Tracking down tricky bugs usually requires restarting the program, adding logs, and hoping the issue reproduces.

OBSELETE approaches debugging from an adjoint mathematical perspective:

* Linear operations have knowable, invertible memory footprints.
* The runtime tracks snapshot checkpoints using `wept()`.
* When a fault occurs or an engineer steps backward in `cork --live`, the virtual machine executes the inverse sequence of linear transitions.
* `tears()` verifies residual leak counts after rewind, ensuring memory returns to its exact prior state.

---

## 6. Standard Library Vault Topology

The standard library lives under `vault/` and follows strict modular boundaries:

| Module | Source | Semantic Domain | Primary Invariants |
| :--- | :--- | :--- | :--- |
| **Math** | `vault/math.obs` | Pure numerical algorithms | GCD, fast exponentiation, prime verification |
| **Strand** | `vault/strand.obs` | UTF-8 text processing | Sequential Text Range & Address Node Descriptors |
| **Buffer** | `vault/buffer.obs` | Linear memory allocation | Hard memory zeroization via `lethes` |
| **Crypto** | `vault/crypto.obs` | Entropy synthesis | Clock-mixed Galois xorshift (`nyx`) & chaos injection |
| **Time** | `vault/time.obs` | Execution telemetry | Processor nociception (`pain`) & cycle accounting |
| **I/O** | `vault/io.obs` | FFI & capability boundary | Linear `FsCap` validation & `acheron` syscall crossing |
| **Actor** | `vault/actor.obs` | Concurrent message routing | Deterministic mailbox hash slots & watchdog heartbeats |
| **Quantum** | `vault/quantum.obs` | Superposition mechanics | Hadamard normalization & compile-time No-Cloning |
| **Live** | `vault/live.obs` | Adjoint runtime harness | Checkpoint coordinate snapshots & stack rewind |
| **ELF** | `vault/elf.obs` | Linux binary synthesis | Bare-metal ELF64 header generation & page alignment |
| **Vector** | `vault/vector.obs` | Dynamic resizable arrays | Geometric memory doubling & continuous bounds check |
| **Result** | `vault/result.obs` | Sum-type error envelopes | Panic-free error handling & fallback recovery |
| **OS** | `vault/os.obs` | System call abstractions | Virtual page offsets & linear capability gating |
| **Verify** | `vault/verify.obs` | Formal invariant checking | Compile-time range proofs & bounds check elimination |
| **LSP** | `vault/lsp.obs` | Language Server Protocol | JSON-RPC framing & packed diagnostic encoding |
| **Benchmarks** | `benchmarks/suite.obs` | Performance telemetry | Cycle cost nociception & memory leak assertions |
| **Packager** | `tools/pack.obs` | Sovereign packaging | Cryptographic bundle manifests & distribution archives |
| **Showcase** | `apps/vault_gate.obs` | Zero-trust application | Integrated security gate combining all vault capabilities |

---

## 7. Fast Linear Orchestration Waveforms (`.flow`)

Build scripts should not require bloated YAML interpreters or brittle external configuration languages. 

OBSELETE introduces `.flow` waveforms:

```obselete
flow obselete {
    step verify_eval {
        action: "cork --shade \"ani apex() -> quant { emit 42; }\""
    }
    step verify_vault_math {
        action: "cork vault/math.obs"
    }
    step verify_vault_io {
        action: "cork vault/io.obs"
    }
    step self_host {
        action: "cork compiler.obs"
    }
    step build_native {
        src: "compiler.obs"
        target: "compiler.nox"
    }
}
```

The runtime executes all 22 pipeline stages sequentially, streaming process output in real time and aborting immediately if any invariant fails. No YAML parser. No TOML runtime. 100% native syntax.

---

## 8. Summary of Fundamental Types

* **`quant`**: 64-bit signed integer scalar representation.
* **`strand`**: Monotonic UTF-8 byte sequence and spatial address descriptor.
* **`tik`**: 1-bit discrete Boolean truth state (`tik` vs `bhool`).
* **`dhar`**: 64-bit IEEE 754 double-precision floating-point real scalar.
* **`qubit`**: Hardware-modeled superposition state verified with compile-time No-Cloning.
* **`linear T`**: Affine single-consumption token enforcing exact resource disposal.

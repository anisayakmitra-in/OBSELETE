# OBSELETE Architectural Specification & Engineering Design

```text
   ____  ____  _____ ______ __    ________________
  / __ \/ __ )/ ___// ____// /   / ____/_  __/ ____/
 / / / / __  /\__ \/ __/  / /   / __/   / / / __/   
/ /_/ / /_/ /___/ / /___ / /___/ /___  / / / /___   
\____/_____//____/_____//_____/_____/ /_/ /_____/   
```

This document details the compiler pipeline, linear capability enforcement, VM architecture, native/Wasm emitters, and standard library layout for OBSELETE v0.0.4.

---

## 1. Stage-0 Compiler & Runtime Pipeline

Stage-0 (`stage0/`) is written in zero-dependency Rust 2024. JSON parsing, SHA-256 hashing, JSON-RPC 2.0 LSP framing, Wasm binary encoding, and Windows PE32+ code generation all run on pure `std`.

```text
Source (.obs) -> Module Loader -> Lexer (Span) -> Error-Recovering Parser (AST)
                                                        |
        +-----------------------------------------------+-------------------+
        v                                                                   v
  Slop/Density & Lint                                            Semantic & Linear Checker
  (slop_filter.rs)                                               (semantic.rs, types.rs)
        |                                                                   |
        +--> JSON Diagnostics / LSP (`cork lsp`)                            v
        +--> Canonical Formatter (`cork fmt`)                    TypedProgram / SymbolTable
                                                                            |
                             +----------------------+-----------------------+---------------+
                             v                      v                                       v
                      Bytecode Compiler      Wasm Emitter (`.non`)                 PE32+ Emitter (`.nox`)
                      & Delta-History VM     (default & `--wasm-abi pandora`)      (.rdata + kernel32.dll IAT)
                      (vm.rs, actors, I/O)
```

---

## 2. Zero-Trust Affine Linear Capabilities

Traditional processes inherit ambient OS authority. Any function can open files or touch sockets unless blocked externally.

OBSELETE moves capability checks into the type system (`stage0/src/capabilities.rs`, `stage0/src/semantic.rs`):

1. **Explicit capability tokens:** Host primitives require explicit linear tokens (`@FsCap`, `@NetworkCap`, `@ProcessCap`) acquired via `with @Cap as x { ... }` or passed as function arguments:
   ```obselete
   fs_dispatch_write :: (path: strand, data: strand, cap: @FsCap) => quant {
       written := fs_write(cap, path, data);
       _ := cap >> scrub;
       out written;
   }
   ```
2. **Exact-once consumption:** Assigning a linear binding and exiting scope without consuming it triggers `OBS-E0201`. Reusing a consumed binding triggers `OBS-E0202`.
3. **Branch consistency:** Both arms of an `if`/`else` or `match` expression must leave outer linear bindings in matching consumption states.
4. **Linear containment:** Non-linear `form` structs cannot store linear fields (`@Cap` or `qubit`).
5. **Explicit zeroization (`scrub`):** `cap >> scrub` (or `lethes(cap)`) consumes the linear token statically and clears the underlying VM slot.

---

## 3. AST Density & Static Lint (`slop_filter.rs`)

Long forwarding chains add boilerplate without computation. `stage0/src/slop_filter.rs:analyze_slop` measures the ratio of distinct semantic transitions (operators, control flow, distinct call targets, type declarations, capability operations) to total AST nodes:

$$\text{Density}(\text{AST}) = \frac{\text{Unique Operations}}{\text{Total AST Nodes}} \ge 0.20$$

By default, low-density files emit warning `OBS-W0001`. Passing `--deny-density` turns low density into hard error `OBS-E0301`. `cork lint` (`stage0/src/slop_filter.rs:collect_lint_warnings`) also flags unread local bindings with `OBS-W0002` unless prefixed with `_`.

---

## 4. Direct Binary Synthesis (`.non` & `.nox`)

### WebAssembly (`.non`, `stage0/src/wasm_emitter.rs`)
* Emits `\0asm` version 1 modules supporting multiple functions, locals, `if`/`else`, `spin` loops, calls, `memory`, and data segments via `emit_wasm_with_abi`.
* **`--wasm-abi default`:** Exports `memory` and top-level functions (`apex`/`nexus`/`main` exported as `main`).
* **`--wasm-abi pandora`:** Emits zero-import sandbox modules exporting `memory`, `pandora_alloc(i32) -> i32`, and `pandora_run(i32, i32) -> i64` (packed `(ptr << 32) | len`) for host runtimes like Padora / `wasmi`.

### Standalone Windows PE32+ (`.nox`, `stage0/src/native_emitter.rs`)
* Synthesizes DOS stub, PE signature, COFF header (`IMAGE_FILE_MACHINE_AMD64`, `0x8664`), Optional Header (`0x020B`), `.text` (RX), `.rdata` (R string table), and `.idata` (RW IAT importing `ExitProcess`, `GetStdHandle`, and `WriteFile` from `kernel32.dll`).
* Compiles multi-function calls, `rbp`-relative locals, `+`/`-`/`*`/`/`/`%`, comparisons, `if`/`else`, `spin` loops, and `io_println` with zero external linkers.

---

## 5. Bytecode VM, Actors & Delta-History Rewind

* **Value Model (`stage0/src/bytecode.rs`, `stage0/src/vm.rs`):** Supports `Int`, `Float`, `Bool`, `Str`, `Struct`, `Enum`, `Vec`, `Map`, `Closure`, `Actor`, and `Qubit` with checked arithmetic and explicit heap reclamation (`reclaim()`, `leaks()`).
* **Deterministic Actors:** `actor`, `spawn`, `send`, and `msg` run through deterministic VM mailbox scheduling while preserving linear qubit and capability safety across message sends.
* **Delta-History Time Travel (`stage0/src/live.rs`):** `LiveSession` persists bindings across turns and records delta checkpoints so `step_back` / `rewind` restores prior VM state without $O(N^2)$ stack cloning.

---

## 6. Built-In IDE Tooling (`cork lsp`, `cork fmt`, `cork test`)

* **LSP Server (`stage0/src/lsp.rs`):** Implements stdio JSON-RPC 2.0 (`Content-Length` framing) with in-memory document overlays (`stage0/src/modules.rs:check_source_with_overlay`) supporting `publishDiagnostics`, `hover` (including `///` doc comments and linear status), same-file and cross-file `definition`, `documentSymbol`, `completion`, and `formatting`.
* **Canonical Formatter (`stage0/src/fmt.rs`):** Lossless token-and-trivia formatter shared directly by `cork fmt` and `cork lsp` `textDocument/formatting`, preserving `//`, `///`, and nested `/* /* */ */` block comments.
* **Test Runner (`stage0/src/test_runner.rs`):** Executes `test :: "<name>" { ... }` blocks and `test_*` functions with captured VM stdout so `--json` output remains valid.

---

## 7. Standard Library (`vault/` — 17 Modules)

| Module | Source | Domain & Key Capabilities |
| :--- | :--- | :--- |
| **Actor** | [`vault/actor.obs`](vault/actor.obs) | `VaultWorker` actor, `spawn`/`send`, mailbox routing, adjoint stepper |
| **Buffer** | [`vault/buffer.obs`](vault/buffer.obs) | `MemoryFrame` impl, `region` blocks, `scrub_slice`, zero-leak checks |
| **Crypto** | [`vault/crypto.obs`](vault/crypto.obs) | Real `crypto_sha256`, `crypto_random_bytes`, `hmac_like_tag`, `nyx()` toy entropy |
| **ELF** | [`vault/elf.obs`](vault/elf.obs) | `Elf64Header` layout, magic byte verification, little-endian helpers |
| **I/O** | [`vault/io.obs`](vault/io.obs) | `@FsCap`-gated `fs_read`/`fs_write`/`fs_exists`/`fs_list_dir` wrappers |
| **JSON** | [`vault/json.obs`](vault/json.obs) | `JsonDoc`, `JsonKind`, `json_parse`/`json_stringify`, map encoding |
| **Live** | [`vault/live.obs`](vault/live.obs) | `SnapshotFrame`, `TraceEvent` prism, checkpoint folding, `tears()` checks |
| **LSP** | [`vault/lsp.obs`](vault/lsp.obs) | `LspSeverity`, JSON-RPC `Content-Length` framing, diagnostic encoding |
| **Map** | [`vault/map.obs`](vault/map.obs) | `Map<strand, quant>` builders, `Option` lookups, key metrics |
| **Math** | [`vault/math.obs`](vault/math.obs) | `Vec2`, `vec2_dot`, `vec2_mag_sq`, `gcd`, `pow_mod`, `abs_val` |
| **OS** | [`vault/os.obs`](vault/os.obs) | `@ProcessCap`-gated `os_cwd`, `os_env`, `os_args`, `process_run` wrappers |
| **Quantum** | [`vault/quantum.obs`](vault/quantum.obs) | `q_alloc`/`q_measure` linear qubit sampling and Hadamard simulation |
| **Result** | [`vault/result.obs`](vault/result.obs) | `VaultOutcome`, `checked_div`, `?` error propagation, `Option`/`Result` unwrapping |
| **Strand** | [`vault/strand.obs`](vault/strand.obs) | `StrandView`, `TextMatch`, `split_csv`, `normalize_tag`, `str_*` helpers |
| **Time** | [`vault/time.obs`](vault/time.obs) | `ExecutionProfile`, monotonic `i64` `time_now_ms()`, cycle delta accounting |
| **Vector** | [`vault/vector.obs`](vault/vector.obs) | Packed bounds helpers and dynamic `Vec<quant>` map/sum statistics |
| **Verify** | [`vault/verify.obs`](vault/verify.obs) | `ProofStatus`, `prove_slice_bounds`, `verify_checksum_vec` range proofs |

Additional proof programs live in [`examples/`](examples/), [`apps/`](apps/), [`benchmarks/suite.obs`](benchmarks/suite.obs), [`tools/pack.obs`](tools/pack.obs), and [`compiler.obs`](compiler.obs).

---

## 8. Fast Linear Orchestration Waveforms (`.flow`)

```obselete
flow obselete {
    step verify_eval {
        action: "cork shade \"apex :: () => quant { out 42; }\""
    }
    step verify_vault_math {
        action: "cork vault/math.obs"
    }
    step run_obs_tests {
        action: "cork test examples/"
    }
    step build_native {
        target: "compiler.nox"
        src: "compiler.obs"
    }
}
```

`cork --flow` (`stage0/src/flow.rs:execute_flow`) preserves step and key order, unescapes quoted strings properly, and halts on the first failing step.

---

## 9. Architecture Verification Contract (EGM)

* **Interface:** All compiler/VM/LSP/codegen submodules re-exported by `[stage0/src/lib.rs]`.
* **Invariants:** `[stage0/Cargo.toml]` maintains empty `[dependencies]`. Linear capability rules in `[stage0/src/semantic.rs]` apply identically across direct CLI runs, `cork test`, `cork lsp`, and `cork --live`.
* **Side Effects:** `emit_pe_exe` and `emit_wasm_with_abi` return byte buffers in memory; file output is confined to `cli.rs` (`-o`), `cork fmt --write`, and explicit `@FsCap` `fs_write` calls.
* **Verification:** `cargo test --manifest-path stage0/Cargo.toml`

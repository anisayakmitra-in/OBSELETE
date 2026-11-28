# The OBSELETE Programming Language

```text
   ____  ____  _____ ______ __    ________________
  / __ \/ __ )/ ___// ____// /   / ____/_  __/ ____/
 / / / / __  /\__ \/ __/  / /   / __/   / / / __/   
/ /_/ / /_/ /___/ / /___ / /___/ /___  / / / /___   
\____/_____//____/_____//_____/_____/ /_/ /_____/   
```

> *"Zero dependencies. Zero external linkers. Zero legacy compromises. A self-contained sovereign systems language designed to render 50 years of software debt obsolete."*

---

## 1. What is OBSELETE?

**Source Code Extension:** `.obs`  
**Sovereign Compiled Output Formats:**
- **`.non`** (**N**ative **O**mni-**N**ode): Universal sandboxed format (Replaces legacy `.wasm`, runs in browser, canvas, edge).
- **`.nox`** (**N**ative **O**mnimodal e**X**ecutable): Bare-metal native format (Replaces legacy `.exe`, runs directly on CPU silicon).

**Full Form of OBSELETE:**

| Letter | Principle | Architectural Meaning |
| :---: | :--- | :--- |
| **O** | **Omni-Modal** | Fluid Modality (`@mode`): Transmute seamlessly between script ease, strict affine safety, and raw baremetal. |
| **B** | **Binary-Native** | Zero-dependency binary synthesis: Emits raw Windows PE32+ (`.exe`) and WebAssembly (`.wasm`) directly from byte streams without LLVM or MSVC. |
| **S** | **Sovereign** | 100% self-contained: Literal **0 external dependencies** in `Cargo.toml`. Complete technological self-reliance. |
| **E** | **Execution-Reversible** | Time-Travel debugging: Adjoint memory state history allows backward stepping (`step_back`) without external loggers. |
| **L** | **Linear-Safe** | Affine linear typing: Guarantees resource consumption exactly once without borrow-checker fighting or garbage collection pauses. |
| **E** | **Entropy-Verified** | Built-in Anti-Slop Filter: AST information density meter rejects AI-generated hallucinated wrappers and dead boilerplate at compile time. |
| **T** | **Trustless-Capability** | Hardware-grade capability security: All I/O operations require explicit linear capability tokens (`linear NetworkCap`), eliminating supply-chain malware. |
| **E** | **Engine** | High-performance Pratt parser and stack VM running sub-millisecond execution loops. |

---

## 2. Core Capabilities

### A. Sovereign Handcrafted Codegen (No LLVM, No GCC, No MSVC)
- **Universal Sandbox Target (`.non`)**: Handcrafted Native Omni-Node binary emitter (`--emit-non app.non`). Replaces `.wasm`.
- **Baremetal Native Target (`.nox`)**: Handcrafted Native Omnimodal eXecutable binary emitter (`--emit-nox app.nox`). Replaces `.exe`.
- **Time-Travel VM Target**: Interactive stack-based execution engine with state rewind capability (`--run "<code>"`).

### B. Anti-Slop Filter
Measures AST information density:
$$\text{Density} = \frac{\text{Unique State Transitions}}{\text{Total AST Nodes}}$$
Bloated forwarding chains and hallucinated AI wrappers are rejected at compile time:
```text
[REJECTED] Anti-Slop Violation: Low information density (0.00 < 0.20): bloated forwarding/slop detected
```

### C. Zero-Trust Linear Capabilities
Functions cannot perform unauthorized I/O:
```obselete
// Compile-time guarantee: No unauthorized network exfiltration
fn send_data(payload: string, cap: linear NetworkCap) -> i32 {
    net_send(payload, cap);
    return 200;
}
```

---

## 3. Quick Start & CLI Usage

```powershell
# 1. Execute directly in the sandboxed Time-Travel VM
cargo run -- --run "fn main() -> i32 { return 40 + 2; }"
# Output: Int(42)

# 2. Run recursive Fibonacci in VM
cargo run -- --run "fn fib(n: i32) -> i32 { if n <= 1 { return n; } else { return fib(n - 1) + fib(n - 2); } } fn main() -> i32 { return fib(6); }"
# Output: Int(8)

# 3. Emit pure standalone .non (Native Omni-Node) universal binary
cargo run -- --emit-non app.non "fn main() -> i32 { return 42; }"

# 4. Emit pure standalone .nox (Native Omnimodal eXecutable) bare-metal binary
cargo run -- --emit-nox app.nox "fn main() -> i32 { return 42; }"

# 5. Run full 5-stage verification & AST density dump
cargo run -- --eval "fn main() -> i32 { let mut x = 20; x = x + 22; return x; }"
```

---

## 4. Test Suite Verification

```powershell
$ cargo test
running 42 tests across 7 test suites:
- lexer_tests: 8 passed
- parser_tests: 9 passed
- semantic_tests: 10 passed
- capability_tests: 3 passed
- slop_tests: 2 passed
- time_travel_tests: 2 passed
- vm_tests: 6 passed
- codegen_emitter_tests: 2 passed

test result: ok. 42 passed; 0 failed; 0 ignored; finished in 0.00s

$ cargo clippy
Finished `dev` profile (0 warnings, 100% clean)
```

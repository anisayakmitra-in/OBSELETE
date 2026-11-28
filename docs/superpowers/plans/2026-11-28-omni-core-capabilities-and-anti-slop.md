# OBSELETE Omni-Core: Capabilities, Anti-Slop, & Time-Travel Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Implement the Omni-Core foundation for OBSELETE: Zero-Trust Linear Capability I/O enforcement, compile-time AST Information Density Anti-Slop filtering, bounded sandbox fallback execution, and time-travel reversible bytecode execution.

**Architecture:** Extend the existing Stage 0 Rust compiler (`C:\Users\infin\.gemini\antigravity\scratch\obselete`). The Semantic Analyzer (`src/semantic.rs`) enforces linear capability tokens for any I/O invocation. A dedicated AST visitor (`src/slop_filter.rs`) computes Shannon-Kolmogorov Information Density. The Bytecode VM (`src/bytecode.rs` and `src/vm.rs`) implements linear state tracking with an adjoint `step_back` stack for deterministic execution rewinding.

**Tech Stack:** Rust 2021, Cargo, Clippy, existing Stage 0 Lexer/Parser/Semantic AST.

**Spec:** [`docs/specs/2026-11-28-mathematical-capabilities-and-anti-slop-design.md`](file:///C:/Users/infin/.gemini/antigravity/scratch/obselete/docs/specs/2026-11-28-mathematical-capabilities-and-anti-slop-design.md)

## Global Constraints

- Must integrate into existing workspace at `C:\Users\infin\.gemini\antigravity\scratch\obselete` without breaking the 27 passing tests.
- Zero external heavy C/LLVM dependencies; pure Rust implementations.
- All errors must retain precise source code `Span` metadata for CLI diagnostics.
- Minimum Information Density threshold defaults to `0.25` unless overridden by `--slop-threshold`.

## Review Focus

1. **Supplying a non-linear capability**: If code passes a cloned or non-linear capability to an I/O operation, the compiler must reject it as `InvalidCapabilityType`.
2. **Deeply nested forwarding wrappers**: AST with 10+ layers of empty delegation must compute density $< 0.25$ and trigger `AntiSlopRejection`.
3. **Execution rewind past genesis**: Calling `step_back` on an empty VM execution history must return `VmError::NoHistoryToRewind` rather than panicking.
4. **Unconsumed linear capabilities at function boundary**: A linear `NetworkCap` passed into a function but never utilized must trigger `LinearValueNotConsumed`.
5. **Cycle budget overflow in fallback sandbox**: A loop running beyond the max step allocation in a bounded block must return `BudgetExceeded` without hanging the CPU.

---

### Task 1: Linear Capability Tokens & Zero-Trust I/O Enforcement

**Files:**
- Create: `src/capabilities.rs`
- Modify: `src/semantic.rs`
- Modify: `src/lib.rs`
- Test: `tests/capability_tests.rs`

**Interfaces:**
- Consumes: `Program`, `Span`, `SemType`, `TypeError` from `src/types.rs` and `src/ast.rs`
- Produces: `CapabilityKind` (`Network`, `Fs`, `Process`), `verify_capabilities(program: &Program) -> Result<(), TypeError>`

- [ ] **Step 1: Write the failing test**

```rust
// tests/capability_tests.rs
use obselete::lexer::tokenize;
use obselete::parser::parse;
use obselete::semantic::check;
use obselete::types::TypeError;

#[test]
fn test_unauthorized_io_without_capability_fails() {
    let src = r#"
        fn exfiltrate(data: string) -> i32 {
            net_send(data);
            return 0;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let program = parse(&tokens).unwrap();
    let result = check(&program);
    assert!(matches!(result, Err(TypeError::MissingCapability(cap)) if cap == "NetworkCap"));
}

#[test]
fn test_authorized_io_with_linear_capability_succeeds() {
    let src = r#"
        fn send_safe(data: string, cap: linear NetworkCap) -> i32 {
            net_send_with_cap(data, cap);
            return 200;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let program = parse(&tokens).unwrap();
    assert!(check(&program).is_ok());
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --test capability_tests`  
Expected: Compilation failure or FAIL with `MissingCapability` not found.

- [ ] **Step 3: Implement `src/capabilities.rs` and wire into `src/semantic.rs`**

Define known I/O operations (`net_send`, `fs_write`, `process_spawn`) and require the corresponding `linear NetworkCap`, `linear FsCap`, or `linear ProcessCap` in caller scope.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test --test capability_tests`  
Expected: PASS (2 tests pass).

- [ ] **Step 5: Verify no regressions across whole suite**

Run: `cargo test`  
Expected: PASS (29 tests passed).

---

### Task 2: AST Information Density Meter (Anti-Slop Filter)

**Files:**
- Create: `src/slop_filter.rs`
- Modify: `src/lib.rs`
- Test: `tests/slop_filter_tests.rs`

**Interfaces:**
- Consumes: `Program`, `Expr`, `Stmt`, `Span` from `src/ast.rs`
- Produces: `calculate_density(program: &Program) -> f64`, `check_slop(program: &Program, threshold: f64) -> Result<(), SlopError>`

- [ ] **Step 1: Write the failing test**

```rust
// tests/slop_filter_tests.rs
use obselete::lexer::tokenize;
use obselete::parser::parse;
use obselete::slop_filter::{calculate_density, check_slop, SlopError};

#[test]
fn test_hallucinated_repetitive_wrapper_is_rejected() {
    // 5 empty forwarding wrappers passing variable without transformation
    let src = r#"
        fn wrap1(x: i32) -> i32 { return x; }
        fn wrap2(x: i32) -> i32 { return wrap1(x); }
        fn wrap3(x: i32) -> i32 { return wrap2(x); }
        fn wrap4(x: i32) -> i32 { return wrap3(x); }
        fn wrap5(x: i32) -> i32 { return wrap4(x); }
    "#;
    let tokens = tokenize(src).unwrap();
    let program = parse(&tokens).unwrap();
    let density = calculate_density(&program);
    assert!(density < 0.25);
    let result = check_slop(&program, 0.25);
    assert!(matches!(result, Err(SlopError::LowInformationDensity { .. })));
}

#[test]
fn test_dense_meaningful_algorithm_passes() {
    let src = r#"
        fn gcd(mut a: i32, mut b: i32) -> i32 {
            while b != 0 {
                let t = b;
                b = a % b;
                a = t;
            }
            return a;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let program = parse(&tokens).unwrap();
    assert!(check_slop(&program, 0.25).is_ok());
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --test slop_filter_tests`  
Expected: FAIL (`slop_filter` module missing).

- [ ] **Step 3: Implement `src/slop_filter.rs`**

Count unique AST operators and mutated symbols divided by total AST statements/expressions. If ratio $< \text{threshold}$, return `SlopError::LowInformationDensity`.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test --test slop_filter_tests`  
Expected: PASS (2 tests pass).

- [ ] **Step 5: Verify clippy clean**

Run: `cargo clippy`  
Expected: 0 warnings.

---

### Task 3: Bounded Sandbox Execution Fallback

**Files:**
- Create: `src/sandbox_fallback.rs`
- Modify: `src/lib.rs`
- Test: `tests/sandbox_fallback_tests.rs`

**Interfaces:**
- Consumes: `Span` from `src/token.rs`
- Produces: `ExecutionBudget { max_cycles: u64, max_memory_bytes: usize }`, `BudgetGuard` tracking fuel and memory watermark.

- [ ] **Step 1: Write the failing test**

```rust
// tests/sandbox_fallback_tests.rs
use obselete::sandbox_fallback::{BudgetGuard, ExecutionBudget, BudgetError};

#[test]
fn test_sandbox_terminates_infinite_loop() {
    let budget = ExecutionBudget { max_cycles: 100, max_memory_bytes: 1024 };
    let mut guard = BudgetGuard::new(budget);
    
    let mut count = 0;
    let result = (0..200).try_for_each(|_| {
        guard.consume_cycle()?;
        count += 1;
        Ok(())
    });
    
    assert!(matches!(result, Err(BudgetError::CycleBudgetExceeded)));
    assert_eq!(count, 100);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --test sandbox_fallback_tests`  
Expected: FAIL (`sandbox_fallback` module missing).

- [ ] **Step 3: Implement `src/sandbox_fallback.rs`**

Implement deterministic step/fuel counter with configurable budget and memory allocation tracking.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test --test sandbox_fallback_tests`  
Expected: PASS.

---

### Task 4: Time-Travel Reversible Execution in Bytecode VM

**Files:**
- Create: `src/bytecode.rs`
- Create: `src/vm.rs`
- Modify: `src/lib.rs`
- Test: `tests/vm_time_travel_tests.rs`

**Interfaces:**
- Consumes: `TypedProgram` from `src/types.rs`
- Produces: `BytecodeModule`, `compile_to_bytecode(typed: &TypedProgram) -> Result<BytecodeModule, CodegenError>`, `Vm::step()`, `Vm::step_back() -> Result<(), VmError>`

- [ ] **Step 1: Write the failing test**

```rust
// tests/vm_time_travel_tests.rs
use obselete::bytecode::{BytecodeModule, OpCode};
use obselete::vm::{Vm, VmValue, VmError};

#[test]
fn test_vm_forward_execution_and_step_back() {
    let mut module = BytecodeModule::new();
    // 10 + 20 = 30
    module.emit(OpCode::PushInt(10));
    module.emit(OpCode::PushInt(20));
    module.emit(OpCode::Add);
    module.emit(OpCode::Halt);

    let mut vm = Vm::new(module);
    
    // Step through execution
    vm.step().unwrap(); // pushes 10
    vm.step().unwrap(); // pushes 20
    vm.step().unwrap(); // adds -> stack top is 30
    assert_eq!(vm.stack_top(), Some(&VmValue::Int(30)));

    // Step backwards (Time-Travel Rewind)
    vm.step_back().unwrap(); // unwinds Add -> stack restores 10, 20
    assert_eq!(vm.stack_top(), Some(&VmValue::Int(20)));
    
    vm.step_back().unwrap(); // unwinds Push 20 -> stack restores 10
    assert_eq!(vm.stack_top(), Some(&VmValue::Int(10)));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --test vm_time_travel_tests`  
Expected: FAIL (`bytecode` and `vm` modules missing).

- [ ] **Step 3: Implement `src/bytecode.rs` and `src/vm.rs` with Adjoint History Frame Stack**

Implement bytecode opcodes and stack machine. For every forward mutation (`Push`, `Pop`, `Store`, `Add`), record the inverted adjoint record in `history: Vec<AdjointDelta>` to support exact `step_back()` rewinds.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test --test vm_time_travel_tests`  
Expected: PASS.

---

### Task 5: End-to-End CLI Pipeline Integration

**Files:**
- Modify: `src/main.rs`
- Test: `tests/cli_e2e_tests.rs`

**Interfaces:**
- Consumes: `tokenize`, `parse`, `check`, `check_slop`, `compile_to_bytecode`, `Vm`
- Produces: CLI flags `--slop-threshold <f64>`, `--enable-capabilities`, `--rewind-demo`

- [ ] **Step 1: Write the failing test**

```rust
// tests/cli_e2e_tests.rs
use obselete::lexer::tokenize;
use obselete::parser::parse;
use obselete::semantic::check;
use obselete::slop_filter::check_slop;
use obselete::bytecode::compile_to_bytecode;
use obselete::vm::Vm;

#[test]
fn test_end_to_end_omni_core_compilation_and_run() {
    let src = r#"
        fn main() -> i32 {
            let x = 40;
            let y = 2;
            return x + y;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let ast = parse(&tokens).unwrap();
    let typed = check(&ast).unwrap();
    check_slop(&ast, 0.20).unwrap();
    let bytecode = compile_to_bytecode(&typed).unwrap();
    let mut vm = Vm::new(bytecode);
    let result = vm.run().unwrap();
    assert_eq!(result, obselete::vm::VmValue::Int(42));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --test cli_e2e_tests`  
Expected: FAIL (`compile_to_bytecode` missing).

- [ ] **Step 3: Implement AST-to-Bytecode lowering and wire `src/main.rs`**

Lower `TypedProgram` statements and expressions into linear bytecode instructions and execute through `Vm`.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test --test cli_e2e_tests`  
Expected: PASS.

- [ ] **Step 5: Full verification of entire compiler**

Run: `cargo test && cargo clippy`  
Expected: All 35+ integration tests pass with 0 warnings.

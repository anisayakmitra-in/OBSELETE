# OBSELETE

```text
   ____  ____  _____ ______ __    ________________
  / __ \/ __ )/ ___// ____// /   / ____/_  __/ ____/
 / / / / __  /\__ \/ __/  / /   / __/   / / / __/   
/ /_/ / /_/ /___/ / /___ / /___/ /___  / / / /___   
\____/_____//____/_____//_____/_____/ /_/ /_____/   
```

An independent, zero-dependency systems programming language and toolchain featuring affine linear types, quantum-inspired safety invariants, handcrafted PE32+ and WebAssembly binary synthesis, and an adjoint time-travel execution runtime.

---

## Technical Overview

- **Source Format:** `.obs` (OBSELETE Source)
- **Native Target (`.nox`):** Handcrafted PE32+ (x86_64) standalone binary emitter generating machine code with zero external linker dependencies.
- **Universal Edge Target (`.non`):** Handcrafted WebAssembly binary synthesizer targeting universal edge and browser sandboxes.
- **Orchestration (`.flow`):** Fast Linear Orchestration Waveform automation runner.
- **Runtime (`L.I.V.E.`):** Adjoint vector environment supporting forward stepping and step-back time-travel state rewind.

---

## Architectural Principles

| Component | Technical Specification |
| :--- | :--- |
| **Affine Linear Safety** | Single-consumption resource tracking enforcing hardware-level safety without garbage collection pauses or runtime reference counting. |
| **Zero-Linker Synthesis** | Direct byte-level generation of PE32+ and WebAssembly binaries without requiring LLVM, GCC, or MSVC. |
| **Zero External Dependencies** | Built with pure standard libraries (0 external crates in `Cargo.toml`). |
| **Adjoint Time-Travel VM** | Reversible stack machine capturing state snapshots for deterministic reverse debugging. |
| **Information Density Meter** | AST density filter evaluating $\frac{\text{Unique State Transitions}}{\text{Total AST Nodes}} \ge 0.20$ to reject dead boilerplate. |
| **Capability Security** | Zero-trust linear I/O capabilities (`NetworkCap`, `FsCap`) verifying privilege boundaries at compile time. |

---

## Quick Start

### Native Orchestration (`cork.flow`)
```powershell
# Execute the native OBSELETE project pipeline (Zero TOML, Zero YAML)
cork --flow cork.flow
```

### Direct Execution & Compilation (`cork` / `obs` / `shade`)
```powershell
# 1. Execute code immediately in S.H.A.D.E.
shade "ani apex() -> quant { emit 42; }"

# 2. Compile standalone native machine executable (.nox PE32+)
cork --emit-nox app.nox app.obs

# 3. Compile universal edge sandbox binary (.non WebAssembly)
cork --emit-non app.non app.obs

# 4. Execute standard library modules in vault/
cork vault/math.obs
cork vault/strand.obs
cork vault/buffer.obs
```
cork --live

# 5. Run declarative orchestration pipeline
cork --flow ci/release.flow
```

---

## Code Example

```obselete
form Packet {
    id: quant,
    payload_hash: rasta,
}

prism ExecutionState {
    Active,
    Idle,
    Terminated,
}

ani process_payload(raw_seed: quant) -> quant {
    let entropy: quant = nyx();
    let sanitized: quant = lethes(raw_seed + entropy);
    lament(sanitized == 0, "Sanitization invariant violated");

    emit sanitized + 100;
}

ani apex() -> quant {
    let result = process_payload(50);
    emit result;
}
```

---

## Test Verification

```text
running 55 tests across 14 test suites:
- ani_keyword_tests: 5 passed
- capability_tests: 3 passed
- codegen_emitter_tests: 2 passed
- flow_tests: 1 passed
- lexer_tests: 8 passed
- live_tests: 2 passed
- parser_tests: 9 passed
- primordial_tests: 5 passed
- quantum_tests: 2 passed
- semantic_tests: 10 passed
- slop_tests: 2 passed
- sovereign_types_tests: 2 passed
- time_travel_tests: 2 passed
- vm_tests: 6 passed

result: ok. 55 passed; 0 failed; 0 ignored; finished in 0.04s
```

---

## License

MIT License.

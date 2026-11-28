# OBSELETE Language Specification & Technical Reference Manual
## Version 0.0.1

```text
   ____  ____  _____ ______ __    ________________
  / __ \/ __ )/ ___// ____// /   / ____/_  __/ ____/
 / / / / __  /\__ \/ __/  / /   / __/   / / / __/   
/ /_/ / /_/ /___/ / /___ / /___/ /___  / / / /___   
\____/_____//____/_____//_____/_____/ /_/ /_____/   
```

This manual defines the formal syntax, execution model, standard primitives, and CLI toolchain for OBSELETE v0.0.1.

---

## 1. Toolchain & Command-Line Interface

The OBSELETE toolchain compiles, verifies, and executes programs with zero external runtime dependencies.

| Command | Identifier | Full Form | Technical Description | Example Usage |
| :--- | :--- | :--- | :--- | :--- |
| **`cork`** | **C.O.R.K.** | **C**ore **O**rchestration & **R**untime **K**ernel | Primary build tool and execution manager. | `cork --shade "ani apex() -> quant { emit 42; }"` |
| **`obs`** | **O.B.S.** | **O**BSELETE **B**inary **S**ynthesizer | Direct compiler driver targeting `.nox` and `.non`. | `obs --emit-nox app.nox main.obs` |
| **`shade`** | **S.H.A.D.E.** | **S**tructured **H**euristic **A**nalysis & **D**ynamic **E**xecution | Five-stage immediate verification and execution engine. | `shade "ani apex() -> quant { emit 100; }"` |
| **`live`** | **L.I.V.E.** | **L**ive **I**nvertible **V**ector **E**nvironment | Interactive adjoint cockpit with time-travel rewind. | `live` |

---

## 2. File & Distribution Formats

| Format | Identifier | Full Form | Technical Specification |
| :--- | :--- | :--- | :--- |
| **`.obs`** | **O.B.S.** | **O**BSELETE **B**inary **S**ource | UTF-8 source code representation parsed by the compiler. |
| **`.non`** | **N.O.N.** | **N**ative **O**mni-**N**ode | Universal sandboxed WebAssembly bytecode container for edge execution. |
| **`.nox`** | **N.O.X.** | **N**ative **O**mnimodal e**X**ecutable | Standalone PE32+ (x86_64) native binary for bare-metal silicon. |
| **`.flow`** | **F.L.O.W.** | **F**ast **L**inear **O**rchestration **W**aveform | Declarative pipeline definition describing build, test, and release steps. |

---

## 3. Syntax Hierarchy & Core Keywords

| Keyword | Acronym | Full Form | Technical Semantics |
| :--- | :---: | :--- | :--- |
| **`ani`** | **A.N.I.** | **A**tomic **N**odal **I**nstruction | Function and callable routine declaration. |
| **`apex`** / **`nexus`** | **A.P.E.X.** | **A**rchitectural **P**rimary **EX**ecution | Program entry point evaluated at startup. |
| **`emit`** | **E.M.I.T.** | **E**xecution **M**emory & **I**nstruction **T**ransfer | Terminates frame execution and returns value to caller stack. |
| **`form`** | **F.O.R.M.** | **F**ixed **O**rdinal **R**ecord **M**atrix | Composite record data layout containing typed named fields. |
| **`prism`** | **P.R.I.S.M.** | **P**olymorphic **R**epresentation of **I**ndexed **S**tate **M**odes | Sum type definition consisting of discrete state variants. |
| **`axiom`** | **A.X.I.O.M.** | **A**bstract **X**-type **I**nvariant **O**perational **M**odel | Type alias and signature declaration. |
| **`canon`** | **C.A.N.O.N.** | **C**ompile-time **A**ligned **N**umeric & **O**rdinal **N**ode | Immutable constant evaluated during compilation. |
| **`spin`** | **S.P.I.N.** | **S**tate **P**redicate **I**terative **N**exus | Conditional loop evaluated continuously while condition remains true. |
| **`scan`** | **S.C.A.N.** | **S**equential **C**omputation & **A**ddress **N**avigation | Monotonic range iterator traversing discrete intervals. |
| **`over`** | **O.V.E.R.** | **O**rdinal **V**ector **E**lement **R**ange | Domain binding keyword for interval traversal. |
| **`let`** | **L.E.T.** | **L**inear **E**ntity **T**ether | Binds a variable identifier to an evaluated expression slot. |
| **`mut`** | **M.U.T.** | **M**utable **U**pdate **T**oken | Permits subsequent state reassignment on the variable binding. |
| **`if`** | **I.F.** | **I**nvariant **F**ork | Conditional execution branch testing a Boolean invariant. |
| **`else`** | **E.L.S.E.** | **E**ntity **L**ogic **S**witch **E**xecution | Fallback execution branch when fork predicate resolves false. |
| **`match`** | **M.A.T.C.H.** | **M**odel **A**lignment & **T**ree **C**ondition **H**andler | Pattern-matching construct over structured types. |
| **`actor`** | **A.C.T.O.R.** | **A**synchronous **C**oncurrent **T**hreaded **O**bject **R**outer | Isolated state container processing incoming asynchronous mailboxes. |
| **`spawn`** | **S.P.A.W.N.** | **S**ubroutine **P**arallel **A**synchronous **W**orker **N**ode | Allocates an actor instance on the background threadpool. |
| **`send`** | **S.E.N.D.** | **S**tream **E**xternal **N**odal **D**elivery | Dispatches an asynchronous message envelope to a target actor. |
| **`msg`** | **M.S.G.** | **M**essage **S**tructure **G**enerator | Message handler signature within an actor body. |
| **`region`** | **R.E.G.I.O.N.** | **R**untime **E**xecution **G**uaranteed **I**solation & **O**rdinal **N**amespace | Scoped lexical arena boundary for deterministic allocation lifetimes. |
| **`linear`** | **L.I.N.E.A.R.** | **L**ogic of **I**nvariant **N**o-cloning **E**xactly-once **A**ffine **R**esource | Enforces affine typing where a value must be consumed exactly once. |
| **`comptime`** | **C.O.M.P.T.I.M.E.** | **C**ompile-time **O**ptimization & **M**acro **P**hase **T**ransformation **I**nvariant **M**achine **E**mitter | Computes expressions entirely at compile time. |
| **`asm`** | **A.S.M.** | **A**rchitectural **S**ilicon **M**achine-code | Direct inline assembly injection for target CPU architectures. |
| **`tik`** | **T.I.K.** | **T**ruth **I**nvariant **K**ernel | Truth value invariant literal representing positive Boolean state. |
| **`bhool`** | **B.H.O.O.L.** | **B**inary **H**alt & **O**pposite **O**utcome **L**ogic | False value invariant literal representing negative Boolean state. |

---

## 4. Fundamental Type System

| Type | Full Form | Memory Model & Characteristics |
| :--- | :--- | :--- |
| **`quant`** | **Q**uantum **U**nified **A**rithmetic **N**umeric **T**ype | 64-bit signed integer scalar representation. |
| **`strand`** | **S**equential **T**ext **R**ange & **A**ddress **N**ode **D**escriptor | Immutable UTF-8 text slice and continuous memory block (aliases `hunk`, `still`). |
| **`tik`** | **T**ruth **I**nvariant **K**ernel | 1-bit discrete Boolean truth state (`tik` vs `bhool`). |
| **`sink`** | **S**ingle-precision **I**EEE **N**umeric **K**ernel | 32-bit IEEE 754 single-precision floating-point real scalar. |
| **`single`** | **S**tandard **I**EEE 64-bit **N**umeric **G**eometric **L**ogic **E**ntity | 64-bit IEEE 754 double-precision floating-point real scalar. |
| **`qubit`** | **Q**uantum **B**it | Hardware-modeled superposition state verified with compile-time No-Cloning. |

---

## 5. Standard Library Operations (28 Built-in Primitives)

These 28 operations are built directly into the compiler, semantic type checker, and bytecode runtime:

| Name | Acronym | Full Form | Technical Specification & Semantics |
| :--- | :---: | :--- | :--- |
| **`achlys`** | **A.C.H.L.Y.S.** | **A**symmetric **C**ryptographic **H**ashing & **L**inear **Y**ield **S**hroud | `ani achlys(seed: strand) -> strand`<br>Computes an irreversible 64-bit cryptographic avalanche hash mask. |
| **`nyx`** | **N.Y.X.** | **N**on-linear **Y**ield **X**orshift | `ani nyx() -> quant`<br>Generates high-entropy pseudo-random numbers via clock-mixed Galois xorshift. |
| **`moros`** | **M.O.R.O.S.** | **M**andatory **O**perational **R**untime **O**verride & **S**hutdown | `ani moros(msg: strand) -> void`<br>Halts virtual machine execution immediately with an unrecoverable panic. |
| **`lethes`** | **L.E.T.H.E.S.** | **L**inear **E**ntropy **T**runcation & **H**ard **E**rasure **S**crubber | `ani lethes(target: quant) -> quant`<br>Performs secure memory zeroization, resetting state buffers to zero. |
| **`oizys`** | **O.I.Z.Y.S.** | **O**ut-of-band **I**nterrupt & **Z**ero-trust **Y**ield **S**ignal | `ani oizys() -> void`<br>Emits a caught distress interrupt for diagnostic tracing and recovery hooks. |
| **`acheron`** | **A.C.H.E.R.O.N.** | **A**synchronous **C**ross-domain **H**ost **E**xecution & **R**emote **O**S **N**exus | `ani acheron(endpoint: strand) -> strand`<br>Foreign Function Interface (FFI) boundary crossing into host operating system syscalls. |
| **`penthos`** | **P.E.N.T.H.O.S.** | **P**urge **E**ntity & **N**ullify **T**ethered **H**eap **O**bject **S**tate | `ani penthos() -> void`<br>Explicit destructor invoking immediate affine deallocation of resource handles. |
| **`hypnos`** | **H.Y.P.N.O.S.** | **H**ardware **Y**ield & **P**reemptive **N**odal **O**scillation **S**uspension | `ani hypnos(ms: quant) -> void`<br>Suspends active thread or fiber execution for specified duration in milliseconds. |
| **`luctus`** | **L.U.C.T.U.S.** | **L**ogged **U**nchecked **C**ondition & **T**race **U**ser **S**ignal | `ani luctus(warn: strand) -> void`<br>Emits a non-fatal diagnostic warning message to the stderr stream. |
| **`erebus`** | **E.R.E.B.U.S.** | **E**ncapsulated **R**untime **E**nclave for **B**lack-box **U**nverified **S**andboxes | `ani erebus() -> strand`<br>Returns a dark isolated execution enclave token isolating memory contexts. |
| **`oneiros`** | **O.N.E.I.R.O.S.** | **O**rchestrated **N**on-committal **E**xecution & **I**n-flight **R**ollback **O**ptimistic **S**imulation | `ani oneiros() -> void`<br>Marks speculative execution checkpoints that can roll back without committing state. |
| **`cocytus`** | **C.O.C.Y.T.U.S.** | **C**all-stack **O**bservation & **C**hain-of-custody **Y**ield **T**race **U**nroller **S**ubsystem | `ani cocytus() -> strand`<br>Inspects and formats the active call stack backtrace into a structured trace string. |
| **`void`** | **V.O.I.D.** | **V**acant **O**rdinal **I**nvariant **D**omain | `void`<br>Represents an empty tuple or unit value denoting no meaningful return. |
| **`mourn`** | **M.O.U.R.N.** | **M**emory **O**verview & **U**nhandled **R**untime **N**ecropsy | `ani mourn() -> void`<br>Dumps active stack frames and register diagnostics during crash analysis. |
| **`elegy`** | **E.L.E.G.Y.** | **E**vent-driven **L**ogging & **E**xecution **G**raph **Y**ield | `ani elegy(event: strand) -> strand`<br>Emits a structured telemetry span event to connected telemetry collectors. |
| **`noir`** | **N.O.I.R.** | **N**ull **O**ffset & **I**nvalid **R**eference | `strand`<br>Constant null reference sentinel (`noir#0`). |
| **`ash`** | **A.S.H.** | **A**llocation **S**cavenging & **H**eap-reclamation | `ani ash() -> quant`<br>Returns the total count of reclaimed local stack allocations. |
| **`lament`** | **L.A.M.E.N.T.** | **L**inear **A**ssertion of **M**andatory **E**xecution & **N**odal **T**ruth | `ani lament(cond: tik, msg: strand) -> void`<br>Invariant assertion trap that halts execution if `cond` is false (`bhool`). |
| **`morbid`** | **M.O.R.B.I.D.** | **M**alfunction & **O**scillation **R**ate **B**reakdown **I**nspection **D**aemon | `ani morbid() -> void`<br>Heartbeat tick verifying deadlock detection and watchdog timer health. |
| **`cry`** | **C.R.Y.** | **C**ritical **R**untime **Y**owl | `ani cry(msg: strand) -> void`<br>Writes directly to the standard error stream without buffering. |
| **`fall`** | **F.A.L.L.** | **F**ault-tolerant **A**lternative & **L**inear **L**ogic | `ani fall() -> void`<br>Triggers a graceful degradation path when primary execution encounters a fault. |
| **`lost`** | **L.O.S.T.** | **L**acking **O**rdinal **S**tate **T**est | `ani lost(entity: quant) -> tik`<br>Evaluates whether an entity handle is vacant, zero, or uninitialized. |
| **`pain`** | **P.A.I.N.** | **P**rocessor **A**ctivity & **I**nstruction-cycle **N**ociception | `ani pain() -> quant`<br>Reports the total execution cycle count consumed by the current process. |
| **`fade`** | **F.A.D.E.** | **F**ractional **A**ttenuation & **D**ecay of **E**xecution | `ani fade() -> void`<br>Calculates backoff delay and signal attenuation for network and retry loops. |
| **`wept`** | **W.E.P.T.** | **W**aveform **E**xecution **P**ast **T**imeline | `ani wept() -> strand`<br>Retrieves historical timeline snapshot coordinates from the adjoint VM. |
| **`tears`** | **T.E.A.R.S.** | **T**racked **E**xpended **A**llocations & **R**esidual **S**tate | `ani tears() -> quant`<br>Reports outstanding memory leak allocations (returns 0 under deterministic reclamation). |
| **`sin`** | **S.I.N.** | **S**tate **I**nvariant **N**egation | `tik`<br>Constant representing an invalid or false invariant state. |
| **`chaos`** | **C.H.A.O.S.** | **C**omputational **H**azard & **A**synchronous **O**scillation **S**ynthesizer | `ani chaos(base: quant) -> quant`<br>Injects controlled bitwise pseudo-random perturbations for fuzzing and chaos tests. |

---

## 6. Execution Examples

### Standalone Program
```obselete
// app.obs
form Point {
    x: quant,
    y: quant,
}

prism State {
    Running,
    Idle,
    Terminated,
}

ani compute_distance_squared(p: Point) -> quant {
    emit p.x * p.x + p.y * p.y;
}

ani apex() -> quant {
    let entropy: quant = nyx();
    let verified: quant = lethes(entropy);
    lament(verified == 0, "Zeroization invariant failed");

    emit verified + 42;
}
```

### Build & Run
```powershell
# Evaluate immediately in S.H.A.D.E.
shade "ani apex() -> quant { emit 42; }"

# Build native PE32+ binary
cork --emit-nox app.nox app.obs

# Build universal WebAssembly binary
cork --emit-non app.non app.obs
```

# OBSELETE Language Specification & Technical Reference Manual
## Version 0.0.4

```text
   ____  ____  _____ ______ __    ________________
  / __ \/ __ )/ ___// ____// /   / ____/_  __/ ____/
 / / / / __  /\__ \/ __/  / /   / __/   / / / __/   
/ /_/ / /_/ /___/ / /___ / /___/ /___  / / / /___   
\____/_____//____/_____//_____/_____/ /_/ /_____/   
```

This manual summarizes the surface forms, binary targets, built-in primitives, and CLI subcommands for OBSELETE 0.0.4. For the formal EBNF grammar and compiler invariants, see [`docs/SPEC.md`](SPEC.md).

---

## 1. Toolchain & Command-Line Interface

The Stage-0 toolchain builds two zero-dependency executables (`cork` and `obs`) from pure Rust (`stage0/`).

| Command | Role | Example Usage |
| :--- | :--- | :--- |
| **`cork`** | VM runner, `.flow` executor, checker, formatter, linter, test runner, and LSP | `cork --flow cork.flow` |
| **`obs build`** | Direct PE32+ (`.nox`) and WebAssembly (`.non`) binary emitter | `obs build examples/hello.obs -o hello.nox` |
| **`cork shade`** | Inline expression and single-file evaluation | `cork shade "apex :: () => quant { out 42; }"` |
| **`cork --live`** | Stateful L.I.V.E. cockpit with delta-history rewind | `cork --live` |
| **`cork check / ast / symbols`** | Diagnostics (`--json`), AST JSON, and symbol tables | `cork check --json examples/hello.obs` |
| **`cork fmt / lint / test`** | Canonical formatting (`--check`), density/unused lints, and `test ::` suite runner | `cork test vault/` |
| **`cork lsp`** | Stdio JSON-RPC 2.0 language server (`Content-Length` framing) | `cork lsp` |

---

## 2. File & Distribution Formats

| Format | Full Name | Specification |
| :--- | :--- | :--- |
| **`.obs`** | **O**BSELETE **B**inary **S**ource | UTF-8 source parsed into Pratt AST and checked for affine linear capability safety. |
| **`.non`** | **N**ative **O**mni-**N**ode | Sandboxed WebAssembly binary (`default` ABI or import-free `--wasm-abi pandora`). |
| **`.nox`** | **N**ative **O**mnimodal e**X**ecutable | Standalone Windows x86_64 PE32+ binary importing `kernel32.dll` directly with zero external linkers. |
| **`.flow`** | **F**ast **L**inear **O**rchestration **W**aveform | Sequential pipeline definition executed natively by `cork --flow`. |

---

## 3. Canonical Syntax & Keywords

Canonical `.obs` uses `::` for declarations, `=>` for return types and `match` arms, `:=` / `:~` for immutable/mutable bindings, `@Cap` for linear capability types, `>>` for pipe consumption, and `out` for return statements. Legacy aliases (`ani`, `fn`, `->`, `let`, `linear`, `emit`) remain available under `--legacy-syntax`.

| Construct | Canonical Form | Semantics |
| :--- | :--- | :--- |
| **Entrypoint / Function** | `apex :: () => quant { ... }` | Defines program entry (`apex` / `nexus` / `main`) or typed helper function. |
| **Bindings** | `x := 42;` / `n :~ 0;` | Immutable (`:=`) and mutable (`:~`) local variables. |
| **Records & Methods** | `form Point { x: quant, y: quant }` / `impl Point { ... }` | Product structs and associated methods / constructors (`Type::fn`). |
| **Sum Types & Matching** | `prism State { Ok(quant), Err(strand) }` / `match` / `?` | Tagged unions, exhaustive pattern matching, and early-return `?` propagation. |
| **Constants & Aliases** | `canon MAX : quant = 100;` / `axiom Score = quant;` | Compile-time constants and named type aliases. |
| **Loops** | `spin cond { ... }` / `scan i over 0..n { ... }` | Predicate loops, exclusive range/collection iteration, `break`, and `continue`. |
| **Modules** | `use vault::math;` / `use "./lib.obs" as lib;` | Relative and `vault/` namespace imports with cycle detection. |
| **Capabilities** | `with @FsCap as fs { ... }` / `fs >> scrub` | Affine `@FsCap`, `@NetworkCap`, `@ProcessCap`, and `@QubitToken` tokens. |
| **Actors** | `actor Worker { ... }` / `spawn` / `send w, Msg(1);` | Deterministic mailbox actors executed by the VM scheduler. |
| **Native Tests** | `test :: "case_name" { guard(...); }` | First-class test blocks discovered by `cork test`. |

---

## 4. Fundamental Types & Standard Containers

| Type | Description |
| :--- | :--- |
| **`quant`** | Signed integer scalar (`i32` / `i64` arithmetic). |
| **`strand`** | Immutable UTF-8 string value. |
| **`bool`** / **`tik`** | Boolean truth value (`true`/`false`, legacy `tik`/`bhool`). |
| **`dhar`** / **`single`** / **`sink`** | IEEE 754 floating-point scalars (`f64` / `f32`). |
| **`qubit`** | Affine superposition handle (`q_alloc()` / `q_measure(q)`). |
| **`Vec<T>`**, **`Map<K, V>`** | Heap-backed dynamic arrays (`[a, b]`) and ordered associative maps. |
| **`Option<T>`**, **`Result<T, E>`** | Built-in optional and error-propagation sum types (`Option::Some`/`None`, `Result::Ok`/`Err`). |

---

## 5. Built-in Primordials, Host Operations & Stdlib

The compiler and VM expose 28 core primordials (`achlys`, `nyx`, `scrub`/`lethes`, `acheron`, `guard`/`lament`, `cycles`/`pain`, `leaks`/`tears`, `reclaim`/`ash`, `wept`, `lost`, `chaos`, `q_alloc`, `q_measure`, etc.), capability-gated host I/O (`fs_read`, `fs_write`, `fs_exists`, `fs_mkdir`, `fs_list_dir`, `fs_remove`, `http_get`, `net_tcp_*`, `os_args`, `os_env`, `os_cwd`, `process_run`), and pure-std utilities (`vec_*`, `map_*`, `str_*`, `json_parse`, `json_stringify`, `crypto_sha256`, `crypto_random_bytes`, `time_now_ms`, `io_println`).

---

## 6. Execution Example

```obselete
use vault::math;
use vault::json;

form Telemetry {
    samples: quant,
    norm: quant,
}

test :: "telemetry_smoke" {
    guard(math::abs_val(-42) == 42, "abs_val mismatch");
    payload := json::encode_kv("norm", 42);
    guard(str_contains(payload, "42"), "JSON payload mismatch");
}

apex :: () => quant {
    t := Telemetry { samples: 3, norm: math::abs_val(-42) };
    with @FsCap as fs {
        ok := fs_exists(fs, "cork.flow");
        guard(ok, "cork.flow missing");
        _ := fs >> scrub;
    }
    guard(t.norm == 42 && leaks() == 0, "Invariant check failed");
    out 0;
}
```

Run and build:

```powershell
cork app.obs
cork test app.obs
obs build app.obs -o app.nox
obs build app.obs -o app.non --wasm-abi default
```

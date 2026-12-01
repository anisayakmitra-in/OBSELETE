# OBSELETE Language & Toolchain Specification

This specification defines the surface grammar for `.obs` and `.flow` files, affine linear capability rules, memory scrubbing guarantees, and the Stage-0 -> Stage-1 -> Stage-2 bootstrap sequence.

---

## 1. EBNF Grammar (`.obs`)

```ebnf
program        = { item } ;
item           = function_decl | struct_decl | enum_decl | actor_decl | pragma ;

function_decl  = ident , "::" , "(" , [ param_list ] , ")" , [ "=>" , type ] , block
               | "ani" , ident , "(" , [ param_list ] , ")" , [ "->" , type ] , block ;

param_list     = param , { "," , param } ;
param          = [ "mut" ] , ident , ":" , type ;

type           = [ "@" | "linear" ] , ident ;

struct_decl    = "form" , ident , "{" , { field_decl } , "}" ;
field_decl     = ident , ":" , type , "," ;

enum_decl      = "prism" , ident , "{" , { ident , "," } , "}" ;

block          = "{" , { stmt } , "}" ;
stmt           = bind_stmt | with_stmt | return_stmt | region_stmt | expr_stmt ;

bind_stmt      = [ "@" ] , ident , ( ":=" | ":~" ) , expr , ";"
               | "let" , [ "mut" ] , ident , [ ":" , type ] , "=" , expr , ";" ;
with_stmt      = "with" , "@" , ident , "as" , ident , block ;

return_stmt    = ( "out" | "emit" ) , [ expr ] , ";" ;
expr_stmt      = expr , ";" ;

expr           = if_expr | match_expr | binary_expr ;
if_expr        = "if" , expr , block , [ "else" , ( if_expr | block ) ] ;
binary_expr    = unary_expr , { bin_op , unary_expr } ;
bin_op         = ">>" | "+" | "-" | "*" | "/" | "%" | "==" | "!=" | "<" | "<=" | ">" | ">=" | "&&" | "||" | "=" ;
```

### Pipe Consumption Desugaring (`>>`)
`expr >> fn_name` desugars at parse time to `fn_name(expr)`. For example, `cap >> scrub;` is equivalent to `scrub(cap);`.

---

## 2. EBNF Grammar (`.flow`)

```ebnf
flow_file      = "flow" , ident , "{" , { step_block } , "}" ;
step_block     = "step" , ident , "{" , { kv_pair } , "}" ;
kv_pair        = ident , ":" , string_lit ;
```

Steps execute sequentially. Any non-zero exit code from a step aborts the waveform immediately.

---

## 3. Affine Linear Type Rules (`@T` & `>>`)

OBSELETE enforces affine (at-most-once / exact-consumption) discipline for capability tokens (`@FsCap`, `@QubitToken`, `linear T`, `qubit`):

1. **Single Consumption:** Every linear binding in scope must be consumed exactly once before scope exit (`exit_scope`). Unconsumed bindings fail compilation with `LinearValueNotConsumed`.
2. **No Use-After-Move:** Reading or passing a linear binding after it has been moved or consumed fails with `LinearValueUsedAfterMove`.
3. **Branch Consistency:** If an `if` / `else` expression consumes an outer-scope linear binding, both branches must leave that binding in the exact same consumption state. Consuming on only one path is rejected at compile time.
4. **No Non-Linear Storage:** A `form` (struct) declaration cannot contain a linear field (`@T` or `qubit`), preventing linear capabilities from escaping scope tracking inside heap/value aggregates.

### `scrub` Zeroization Guarantee
Passing a linear capability or sensitive scalar to `scrub(x)` (or `x >> scrub`) consumes the linear token in the type checker and clears the stack value to `0` in the VM, returning `0`.

---

## 4. Bootstrap Sequence (Stage-0 -> Stage-1 -> Stage-2)

1. **Stage-0 (Rust Bootstrap Seed in `stage0/`):**
   Built from zero-dependency Rust (`cargo build --release --manifest-path stage0/Cargo.toml`), producing `cork.exe` (CLI/VM/flow runner) and `obs.exe` (PE32+ `.nox` and Wasm `.non` binary emitter).
2. **Stage-1 (Self-Hosted Core `compiler.obs`):**
   Compiled and executed by Stage-0 (`obs build compiler.obs -o compiler.nox` and `obs build compiler.obs -o compiler.non`) to validate lexical classification, precedence parsing, and PE32+/Wasm emission in `.obs`.
3. **Stage-2 (Reproducible Verification):**
   CI builds Stage-0 from source, executes `cork --flow cork.flow` across all `vault/` modules and `examples/`, compiles `.nox` and `.non` artifacts, and records SHA-256 digests in `SHA256SUMS.txt`.

# OBSELETE Language & Toolchain Specification

This document defines the canonical `.obs` and `.flow` grammars, affine linear capability rules, module resolution, and the Stage-0 -> Stage-1 -> Stage-2 toolchain contracts for OBSELETE v0.0.4.

---

## 1. EBNF Grammar (`.obs`)

Canonical syntax uses sigils (`::`, `=>`, `:=`, `:~`, `@Cap`, `>>`, `out`). Legacy keyword aliases (`ani`, `fn`, `->`, `let`, `linear`, `emit`) remain available under `--legacy-syntax`.

```ebnf
program        = { doc_comment } , { item } ;
item           = use_decl
               | const_decl
               | type_alias
               | function_decl
               | struct_decl
               | enum_decl
               | impl_block
               | actor_decl
               | test_decl
               | pragma ;

use_decl       = "use" , ( string_lit | "vault" , "::" , ident ) , [ "as" , ident ] , ";" ;
const_decl     = ( "canon" | "const" ) , ident , [ ":" , type ] , "=" , expr , ";" ;
type_alias     = ( "axiom" | "type" ) , ident , "=" , type , ";" ;

function_decl  = ident , "::" , [ type_params ] , "(" , [ param_list ] , ")" , [ "=>" , type ] , block
               | ( "ani" | "fn" ) , ident , "(" , [ param_list ] , ")" , [ "->" , type ] , block ;

struct_decl    = "form" , ident , [ type_params ] , "{" , { field_decl } , "}" ;
field_decl     = ident , ":" , type , [ "," ] ;

enum_decl      = "prism" , ident , [ type_params ] , "{" , { variant_decl } , "}" ;
variant_decl   = ident , [ "(" , type_list , ")" ] , [ "," ] ;

impl_block     = "impl" , type , "{" , { function_decl } , "}" ;
actor_decl     = "actor" , ident , "{" , { field_decl | msg_handler } , "}" ;
msg_handler    = "msg" , ident , "(" , [ param_list ] , ")" , block ;
test_decl      = "test" , "::" , string_lit , block ;
pragma         = "@mode" , ident , ";" ;

param_list     = param , { "," , param } ;
param          = [ "mut" ] , ( "self" | ident , ":" , type ) ;
type           = [ "@" | "linear" ] , ( ident , [ "::" , ident ] , [ "<" , type_list , ">" ]
                                     | "fn" , "(" , [ type_list ] , ")" , "=>" , type ) ;

block          = "{" , { stmt } , "}" ;
stmt           = bind_stmt
               | with_stmt
               | spin_stmt
               | scan_stmt
               | break_stmt
               | continue_stmt
               | return_stmt
               | region_stmt
               | send_stmt
               | expr_stmt ;

bind_stmt      = ident , ( ":=" | ":~" ) , [ ":" , type ] , expr , ";"
               | "let" , [ "mut" ] , ident , [ ":" , type ] , "=" , expr , ";" ;
with_stmt      = "with" , "@" , ident , "as" , ident , block ;
spin_stmt      = ( "spin" | "while" ) , expr , block ;
scan_stmt      = ( "scan" | "for" ) , ident , ( "over" | "in" ) , expr , block ;
break_stmt     = "break" , ";" ;
continue_stmt  = "continue" , ";" ;
return_stmt    = ( "out" | "emit" | "return" ) , [ expr ] , ";" ;
region_stmt    = "region" , ident , block ;
send_stmt      = "send" , expr , "," , ident , "(" , [ arg_list ] , ")" , ";" ;
expr_stmt      = expr , ";" ;

expr           = if_expr | match_expr | closure_expr | binary_expr ;
if_expr        = "if" , expr , block , [ "else" , ( if_expr | block ) ] ;
match_expr     = "match" , expr , "{" , { match_arm } , "}" ;
match_arm      = pattern , "=>" , ( expr | block ) , [ "," ] ;
closure_expr   = "|" , [ param_list ] , "|" , [ "=>" , type ] , block ;
binary_expr    = postfix_expr , { bin_op , postfix_expr } ;
postfix_expr   = primary_expr , { "." , ident | "(" , [ arg_list ] , ")" | "[" , expr , "]" | "?" } ;
bin_op         = ">>" | ".."
               | "+" | "-" | "*" | "/" | "%"
               | "&" | "|" | "^" | "<<"
               | "==" | "!=" | "<" | "<=" | ">" | ">="
               | "&&" | "||"
               | "=" | "+=" | "-=" | "*=" | "/=" | "%=" ;
```

### Sugar, Comments & Literals
- **Pipe consumption (`>>`):** `expr >> fn_name` desugars at parse time to `fn_name(expr)`. For example, `cap >> scrub;` lowers to `scrub(cap);`.
- **Error propagation (`?`):** Postfix `?` unwraps `Result<T, E>` or `Option<T>`, returning `Result::Err(e)` / `Option::None` early from the enclosing function on failure.
- **Comments & strings:** Line comments `//`, doc comments `///` (attached to items and surfaced in `cork lsp` hover), nested block comments `/* outer /* inner */ */`, and triple-quoted raw strings `"""..."""`.
- **Primitives & generics:** `quant` (`i32` alias), `i64`, `strand` (UTF-8 string), `bool` / `tik`, `dhar` / `single` / `sink` (`f64` / `f32`), `unit`, `qubit`, `Vec<T>`, `Map<K, V>`, `Option<T>`, `Result<T, E>`, array literals `[a, b]`, index `arr[i]`.

---

## 2. EBNF Grammar (`.flow`)

```ebnf
flow_file      = "flow" , ident , "{" , { step_block } , "}" ;
step_block     = "step" , ident , "{" , { kv_pair } , "}" ;
kv_pair        = ident , ":" , string_lit ;
```

`cork --flow <file.flow>` parses steps in declaration order (`stage0/src/flow.rs:parse_flow`) and executes `action:` and `src:`/`target:` steps sequentially (`stage0/src/flow.rs:execute_flow`). Any non-zero exit aborts the run immediately. Pass `--dry-run` to validate and preview steps without running commands.

---

## 3. Modules & Standard Library (`use` & `vault/`)

- `use "./rel.obs" [as alias];` resolves relative to the importing file.
- `use vault::<name> [as alias];` resolves against `OBSELETE_VAULT`, `./vault`, or the nearest ancestor `vault/` directory (`stage0/src/modules.rs:load_program_with_imports`).
- Imported `apex`/`nexus`/`main` entry points and `test ::` blocks never auto-execute when a module is imported.
- `vault/` ships 17 modules: `actor`, `buffer`, `crypto`, `elf`, `io`, `json`, `live`, `lsp`, `map`, `math`, `os`, `quantum`, `result`, `strand`, `time`, `vector`, `verify`.

---

## 4. Affine Linear Type Rules & Host Capabilities

OBSELETE enforces affine (exact-once) consumption for linear capability tokens (`@FsCap`, `@NetworkCap`, `@ProcessCap`, `@QubitToken`, `qubit`, `linear T`) in `stage0/src/semantic.rs`:

1. **Single consumption:** Every linear binding must be consumed before scope exit (`OBS-E0204` / `LinearValueNotConsumed`).
2. **No use-after-move:** Reading a consumed linear binding fails statically (`OBS-E0205` / `LinearValueUsedAfterMove`).
3. **Branch consistency:** Both arms of `if`/`else` and every arm of `match` must leave outer linear bindings in the same consumption state.
4. **No non-linear storage:** A non-linear `form` cannot hold linear fields.
5. **Capability gating:** Host operations require explicit linear tokens (`@FsCap` for `fs_*`, `@NetworkCap` for `net_tcp_*`/`http_get`/`net_send`, `@ProcessCap` for `os_*`/`process_run`) acquired via `with @Cap as x { ... }` or function parameters.

Passing a token to `scrub(x)` (or `x >> scrub`) consumes it statically and zeros the VM slot. `q_alloc()` creates a linear `qubit`; `q_measure(q)` collapses it once to `bool`.

---

## 5. Toolchain CLI, LSP, Wasm & PE32+ Contracts

| Command / Flag | Contract | Source Anchor |
|---|---|---|
| `cork check <file.obs> [--json]` | Lex, parse, lint density, and typecheck; `--json` emits `OBS-Exxxx` envelope | `[stage0/src/cli.rs:run_with_tool]` |
| `cork ast` / `cork symbols` | JSON AST dump and symbol table with spans and linear flags | `[stage0/src/ast.rs:program_to_json]` |
| `cork fmt [--check] [--write] [--json] <paths...>` | Comment-preserving canonical formatter; refuses to mutate unparseable files | `[stage0/src/fmt.rs:format_source]` |
| `cork lint [--deny-density] [--json] <paths...>` | AST density (`OBS-W0001`/`OBS-E0301`) + unused binding (`OBS-W0002`) checks | `[stage0/src/slop_filter.rs:run_lint_cli]` |
| `cork test [--json] <paths...>` | Discovers `test :: "..."` blocks and `test_*` functions; isolates VM stdout | `[stage0/src/test_runner.rs:run_test_cli]` |
| `cork lsp` | Stdio JSON-RPC 2.0 (`Content-Length`) diagnostics, hover, definition, symbols, completion, formatting | `[stage0/src/lsp.rs:run_lsp_stdio]` |
| `cork --live` | Stateful time-travel REPL (`L.I.V.E.`) with delta-history VM rewind | `[stage0/src/live.rs:start_live_cockpit]` |
| `obs build <in.obs> -o <out.non> [--wasm-abi default\|pandora]` | Multi-function Wasm `.non`; `pandora` ABI emits 0 imports (`memory`, `pandora_alloc`, `pandora_run`) | `[stage0/src/wasm_emitter.rs:emit_wasm_with_abi]` |
| `obs build <in.obs> -o <out.nox>` | Multi-function Windows x86_64 PE32+ (`.text`, `.rdata`, `.idata` `kernel32.dll`) | `[stage0/src/native_emitter.rs:emit_pe_exe]` |

### Legacy Syntax Compatibility (`--legacy-syntax`)
Passing `--legacy-syntax` enables pre-canonical `ani`/`fn`, `->`, `let`, and `linear` aliases alongside canonical syntax. Without `--legacy-syntax`, deprecated keywords raise `OBS-E0102`.

---

## 6. Stage-0 Verification Contract

- **Interface:** `obselete::cli::run_with_tool`, `obselete::modules::check_project_with_imports`, `obselete::fmt::format_source`, `obselete::lsp::LspServer`, `obselete::wasm_emitter::emit_wasm_with_abi`, `obselete::native_emitter::emit_pe_exe`.
- **Invariants:** `stage0/Cargo.toml` `[dependencies]` stays empty (zero third-party crates). All `vault/*.obs` pass standalone execution, `--deny-density`, `fmt --check`, `lint`, and `cork test vault/`.
- **Side Effects:** `cork --flow cork.flow` generates gitignored `compiler.nox` and `compiler.non` in the working root without modifying tracked files.
- **Verification:** `cargo test --manifest-path stage0/Cargo.toml`

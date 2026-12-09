pub mod token;
pub mod lexer;
pub mod ast;
pub mod parser;
pub mod types;
pub mod semantic;
pub mod bytecode;
pub mod vm;
pub mod capabilities;
pub mod slop_filter;
pub mod wasm_emitter;
pub mod native_emitter;
pub mod flow;
pub mod live;
pub mod primordial;
pub mod json;
pub mod diagnostics;
pub mod modules;
pub mod cli;
pub mod lsp;
pub mod fmt;
pub mod test_runner;

pub use token::{Span, Token, TokenKind};
pub use lexer::{tokenize, tokenize_all, LexError, LexErrorKind};
pub use ast::*;
pub use parser::{parse, parse_expr, parse_block, parse_recovering, ParseError};
pub use types::*;
pub use semantic::{check, check_recovering, collect_symbols, SymbolInfo};
pub use modules::{
    check_project_with_imports, check_source_with_imports, check_source_with_overlay,
    load_program_with_imports, load_source_with_imports, CheckedProgram, LoadedModule,
    ModuleGraph, ModuleId, ResolvedImport,
};
pub use bytecode::{BytecodeModule, CodegenError, CompiledFunction, OpCode, Value};
pub use vm::{
    compile_to_bytecode, compile_to_bytecode_with_entry, run_vm, run_vm_captured,
    run_vm_with_args, Vm, VmError, VmValue,
};
pub use wasm_emitter::{
    emit_wasm, emit_wasm as emit_non_binary, emit_wasm_with_abi, WasmAbi,
};
pub use native_emitter::{emit_pe_exe, emit_pe_exe as emit_nox_binary};

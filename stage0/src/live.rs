use crate::ast::{Block, Function, Item, Program, Type, TypeDecl};
use crate::parser::parse_repl_statements;
use crate::semantic::{
    check_repl_session_with_obligations, check_with_repl_globals, ReplBindingSpec,
    ReplDeferredBorrowCheck, ReplDeferredSymbolCheck,
};
use crate::token::{Span, Token, TokenKind};
use crate::types::SemType;
use crate::vm::{
    compile_to_bytecode_with_entry_and_globals, ActorInstance, Compiler, HeapObject, Vm, VmValue,
};
use crate::{parse, tokenize};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveEvent {
    Result(String),
    Defined(String),
    QuantumState { qubit_id: usize, state: String },
    Timeline(Vec<String>),
    Inspect(String),
    Rewound,
    Reset,
    Exit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveError {
    pub message: String,
}

impl LiveError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct TimelineSnapshot {
    pub code: String,
    pub result: String,
}

#[derive(Debug, Clone)]
pub struct LiveBinding {
    pub name: String,
    pub ty: SemType,
    pub is_mut: bool,
    pub consumed: bool,
    pub deferred_uaf: Option<Span>,
    pub deferred_leak: Option<Span>,
    pub deferred_borrow: Option<Span>,
    pub empty_placeholder: bool,
    pub value: VmValue,
}

#[derive(Debug, Clone, Default)]
pub struct SessionState {
    pub items: Vec<Item>,
    pub bindings: Vec<LiveBinding>,
    pub consumed_linear: Vec<String>,
    pub deferred_symbol_checks: Vec<ReplDeferredSymbolCheck>,
    pub deferred_borrow_checks: Vec<ReplDeferredBorrowCheck>,
    pub next_qubit_id: u64,
    pub collapsed_qubits: Vec<u64>,
    pub last_vm_stack: Vec<VmValue>,
    pub last_cycle_count: u64,
    pub last_ip: usize,
    pub heap: Vec<HeapObject>,
    pub actors: Vec<ActorInstance>,
}

pub struct LiveSession {
    timeline: Vec<TimelineSnapshot>,
    history: Vec<SessionState>,
    state: SessionState,
}

impl Default for LiveSession {
    fn default() -> Self {
        Self::new()
    }
}

fn is_top_level_item_tokens(tokens: &[Token]) -> bool {
    let mut idx = 0;
    while matches!(tokens.get(idx).map(|t| &t.kind), Some(TokenKind::DocComment(_))) {
        idx += 1;
    }
    match tokens.get(idx).map(|t| &t.kind) {
        Some(
            TokenKind::AtMode
            | TokenKind::Use
            | TokenKind::Const
            | TokenKind::Type
            | TokenKind::Struct
            | TokenKind::Enum
            | TokenKind::Impl
            | TokenKind::Ani
            | TokenKind::Fn,
        ) => true,
        Some(TokenKind::Actor) => {
            !matches!(tokens.get(idx + 1).map(|t| &t.kind), Some(TokenKind::ColonColon))
        }
        Some(TokenKind::Ident(_)) => match tokens.get(idx + 1).map(|t| &t.kind) {
            Some(TokenKind::ColonColon) => matches!(
                tokens.get(idx + 2).map(|t| &t.kind),
                Some(TokenKind::LParen | TokenKind::Lt | TokenKind::Str(_))
            ),
            Some(TokenKind::Lt) => {
                let mut pos = idx + 2;
                if !matches!(tokens.get(pos).map(|t| &t.kind), Some(TokenKind::Ident(_))) {
                    return false;
                }
                pos += 1;
                while matches!(tokens.get(pos).map(|t| &t.kind), Some(TokenKind::Comma)) {
                    pos += 1;
                    if matches!(tokens.get(pos).map(|t| &t.kind), Some(TokenKind::Gt)) {
                        break;
                    }
                    if !matches!(tokens.get(pos).map(|t| &t.kind), Some(TokenKind::Ident(_))) {
                        return false;
                    }
                    pos += 1;
                }
                matches!(tokens.get(pos).map(|t| &t.kind), Some(TokenKind::Gt))
                    && matches!(
                        tokens.get(pos + 1).map(|t| &t.kind),
                        Some(TokenKind::ColonColon)
                    )
            }
            _ => false,
        },
        _ => false,
    }
}

fn item_name(item: &Item) -> Option<&str> {
    match item {
        Item::ModePragma { .. } | Item::Use(_) => None,
        Item::Const(c) => Some(&c.name),
        Item::Function(f) => Some(&f.name),
        Item::Actor(a) => Some(&a.name),
        Item::TypeDecl(TypeDecl::Struct { name, .. }) => Some(name),
        Item::TypeDecl(TypeDecl::Enum { name, .. }) => Some(name),
        Item::TypeDecl(TypeDecl::Alias { name, .. }) => Some(name),
        Item::Impl(_) | Item::Test(_) => None,
    }
}

fn describe_item(item: &Item) -> String {
    match item {
        Item::ModePragma { mode, .. } => format!("defined @mode {}", mode),
        Item::Use(u) => match &u.target {
            crate::ast::UseTarget::FilePath(p) => format!("imported \"{}\"", p),
            crate::ast::UseTarget::ModulePath(segs) => format!("imported {}", segs.join("::")),
        },
        Item::Const(c) => format!("defined canon {}", c.name),
        Item::Function(f) => format!("defined fn {}", f.name),
        Item::Actor(a) => format!("defined actor {}", a.name),
        Item::TypeDecl(TypeDecl::Struct { name, .. }) => format!("defined form {}", name),
        Item::TypeDecl(TypeDecl::Enum { name, .. }) => format!("defined prism {}", name),
        Item::TypeDecl(TypeDecl::Alias { name, .. }) => format!("defined axiom {}", name),
        Item::Impl(imp) => format!("defined impl {}", imp.target),
        Item::Test(t) => format!("defined test \"{}\"", t.name),
    }
}

fn upsert_item(items: &mut Vec<Item>, item: Item) {
    match &item {
        Item::ModePragma { .. } => {
            if let Some(pos) = items.iter().position(|i| matches!(i, Item::ModePragma { .. })) {
                items[pos] = item;
            } else {
                items.push(item);
            }
        }
        _ => {
            let target_name = item_name(&item).map(str::to_string);
            if let Some(name) = target_name
                && let Some(pos) = items.iter().position(|i| item_name(i) == Some(name.as_str()))
            {
                items[pos] = item;
            } else {
                items.push(item);
            }
        }
    }
}

fn is_entry_fn_name(name: &str) -> bool {
    matches!(name, "main" | "nexus" | "apex")
}

fn is_all_qubit_fn(f: &Function) -> bool {
    !f.params.is_empty()
        && f.params
            .iter()
            .all(|p| matches!(&p.ty, Type::Named(t) if t == "qubit"))
}

impl LiveSession {
    pub fn new() -> Self {
        Self {
            timeline: Vec::new(),
            history: Vec::new(),
            state: SessionState::default(),
        }
    }

    pub fn timeline_depth(&self) -> usize {
        self.timeline.len()
    }

    pub fn rewind(&mut self) -> Result<(), LiveError> {
        if let Some(prev_state) = self.history.pop() {
            self.state = prev_state;
            self.timeline.pop();
            Ok(())
        } else {
            Err(LiveError::new(
                "Cannot rewind: already at time origin (genesis)",
            ))
        }
    }

    pub fn reset(&mut self) {
        self.timeline.clear();
        self.history.clear();
        self.state = SessionState::default();
    }

    pub fn inspect_state(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "Timeline Depth: {} | Last Cycles: {} | Last IP: {}\n",
            self.timeline.len(),
            self.state.last_cycle_count,
            self.state.last_ip
        ));
        out.push_str(&format!("VM Stack: {:?}\n", self.state.last_vm_stack));
        out.push_str("Defined Items:\n");
        if self.state.items.is_empty() {
            out.push_str("  (none)\n");
        } else {
            for item in &self.state.items {
                out.push_str(&format!("  - {}\n", describe_item(item)));
            }
        }
        out.push_str("Active Bindings:\n");
        if self.state.bindings.is_empty() {
            out.push_str("  (none)\n");
        } else {
            for b in &self.state.bindings {
                let mut_tag = if b.is_mut { "mut" } else { "imm" };
                out.push_str(&format!(
                    "  - {}: {:?} ({}) = {:?}\n",
                    b.name, b.ty, mut_tag, b.value
                ));
            }
        }
        out.push_str(&format!(
            "Quantum State: next_qubit_id={}, collapsed={:?}",
            self.state.next_qubit_id, self.state.collapsed_qubits
        ));
        out
    }

    pub fn eval_input(&mut self, input: &str) -> Result<LiveEvent, LiveError> {
        let trimmed = input.trim().trim_start_matches('\u{feff}').trim();
        if trimmed.is_empty() {
            return Err(LiveError::new("Empty input"));
        }

        if trimmed == ":rewind" || trimmed == ":step_back" {
            self.rewind()?;
            return Ok(LiveEvent::Rewound);
        }

        if trimmed == ":timeline" {
            let entries = self
                .timeline
                .iter()
                .map(|s| format!("{} => {}", s.code, s.result))
                .collect();
            return Ok(LiveEvent::Timeline(entries));
        }

        if trimmed == ":inspect" {
            return Ok(LiveEvent::Inspect(self.inspect_state()));
        }

        if trimmed == ":reset" {
            self.reset();
            return Ok(LiveEvent::Reset);
        }

        if trimmed == ":exit" || trimmed == ":quit" {
            return Ok(LiveEvent::Exit);
        }

        if trimmed.starts_with(':') {
            return Err(LiveError::new(format!("Unknown command '{}'", trimmed)));
        }

        let tokens = tokenize(trimmed)
            .map_err(|e| LiveError::new(format!("Lexer error: {:?}", e.kind)))?;

        if is_top_level_item_tokens(&tokens) {
            return self.eval_top_level_items(trimmed, &tokens);
        }

        self.eval_repl_statements(trimmed, &tokens)
    }

    fn eval_top_level_items(&mut self, trimmed: &str, tokens: &[Token]) -> Result<LiveEvent, LiveError> {
        let parsed =
            parse(tokens).map_err(|e| LiveError::new(format!("Parser error: {}", e.message)))?;

        let mut candidate = self.state.clone();
        let mut entry_items = Vec::new();
        let mut entry_target: Option<String> = None;
        let mut descriptions = Vec::new();

        let single_fn_qubit_entry = parsed.items.len() == 1
            && matches!(&parsed.items[0], Item::Function(f) if !is_entry_fn_name(&f.name) && is_all_qubit_fn(f));

        for item in parsed.items {
            descriptions.push(describe_item(&item));
            match &item {
                Item::Function(f) if is_entry_fn_name(&f.name) => {
                    entry_target = Some(f.name.clone());
                    entry_items.push(item);
                }
                Item::Function(f) if single_fn_qubit_entry => {
                    entry_target = Some(f.name.clone());
                    upsert_item(&mut candidate.items, item);
                }
                _ => {
                    upsert_item(&mut candidate.items, item);
                }
            }
        }

        let mut combined_items = candidate.items.clone();
        combined_items.extend(entry_items);
        let prog = Program {
            items: combined_items,
        };

        let prior_specs: Vec<ReplBindingSpec> = candidate
            .bindings
            .iter()
            .map(|b| ReplBindingSpec {
                name: b.name.clone(),
                ty: b.ty.clone(),
                is_mut: b.is_mut,
                consumed: b.consumed,
                deferred_uaf: b.deferred_uaf,
                deferred_leak: b.deferred_leak,
                deferred_borrow: b.deferred_borrow,
                empty_placeholder: b.empty_placeholder,
            })
            .collect();
        let typed = check_with_repl_globals(&prog, &prior_specs)
            .map_err(|e| LiveError::new(format!("Type error: {:?}", e.kind)))?;

        if let Some(target_name) = entry_target {
            let prior_names: Vec<String> = candidate
                .bindings
                .iter()
                .map(|b| b.name.clone())
                .collect();
            let bytecode = compile_to_bytecode_with_entry_and_globals(
                &typed,
                Some(&target_name),
                &prior_names,
            )
            .map_err(|e| LiveError::new(format!("Codegen error: {}", e.message)))?;
            let module = Arc::new(bytecode);
            let mut vm = Vm::new(&module);
            vm.set_shared_module(Arc::clone(&module));
            vm.set_global_names(&prior_names);
            vm.set_heap(candidate.heap.clone());
            vm.set_actors(candidate.actors.clone());
            vm.set_globals(
                candidate
                    .bindings
                    .iter()
                    .map(|b| b.value.clone())
                    .collect(),
            );
            vm.set_quantum_state(candidate.next_qubit_id, candidate.collapsed_qubits.clone());
            let vm_val = vm
                .run()
                .map_err(|e| LiveError::new(format!("VM runtime error: {}", e.message)))?;

            candidate.heap = vm.take_heap();
            candidate.actors = vm.take_actors();
            let updated_globals = vm.take_globals();
            for (binding, new_val) in candidate
                .bindings
                .iter_mut()
                .zip(updated_globals)
            {
                binding.value = new_val;
            }
            let (next_qid, collapsed) = vm.quantum_state();
            candidate.next_qubit_id = next_qid;
            candidate.collapsed_qubits = collapsed.to_vec();
            candidate.last_vm_stack = vm.get_stack().to_vec();
            candidate.last_cycle_count = vm.cycle_count;
            candidate.last_ip = vm.get_current_ip();

            let res_str = format!("{:?}", vm_val);
            let prev = std::mem::replace(&mut self.state, candidate);
            self.history.push(prev);
            self.timeline.push(TimelineSnapshot {
                code: trimmed.to_string(),
                result: res_str.clone(),
            });
            Ok(LiveEvent::Result(res_str))
        } else {
            let summary = descriptions.join(", ");
            let prev = std::mem::replace(&mut self.state, candidate);
            self.history.push(prev);
            self.timeline.push(TimelineSnapshot {
                code: trimmed.to_string(),
                result: summary.clone(),
            });
            Ok(LiveEvent::Defined(summary))
        }
    }

    fn eval_repl_statements(&mut self, trimmed: &str, tokens: &[Token]) -> Result<LiveEvent, LiveError> {
        let stmts = match parse_repl_statements(tokens) {
            Ok(s) => s,
            Err(err) if err.message.contains("Expected Semicolon, found Eof") => {
                let with_semi = format!("{};", trimmed);
                let retry_tokens = tokenize(&with_semi)
                    .map_err(|e| LiveError::new(format!("Lexer error: {:?}", e.kind)))?;
                parse_repl_statements(&retry_tokens)
                    .map_err(|e| LiveError::new(format!("Parser error: {}", e.message)))?
            }
            Err(err) => return Err(LiveError::new(format!("Parser error: {}", err.message))),
        };

        let span = Span::new(0, trimmed.len(), 1, 1);
        let entry_fn = Item::Function(Function {
            name: "__live_entry".to_string(),
            type_params: Vec::new(),
            params: Vec::new(),
            ret_type: None,
            body: Block { stmts, span },
            doc: None,
            span,
        });

        let mut combined_items = self.state.items.clone();
        combined_items.push(entry_fn);
        let prog = Program {
            items: combined_items,
        };

        let prior_specs: Vec<ReplBindingSpec> = self
            .state
            .bindings
            .iter()
            .map(|b| ReplBindingSpec {
                name: b.name.clone(),
                ty: b.ty.clone(),
                is_mut: b.is_mut,
                consumed: b.consumed,
                deferred_uaf: b.deferred_uaf,
                deferred_leak: b.deferred_leak,
                deferred_borrow: b.deferred_borrow,
                empty_placeholder: b.empty_placeholder,
            })
            .collect();

        let check_res = check_repl_session_with_obligations(
            &prog,
            &prior_specs,
            &self.state.consumed_linear,
            &self.state.deferred_symbol_checks,
            &self.state.deferred_borrow_checks,
            "__live_entry",
        )
        .map_err(|e| LiveError::new(format!("Type error: {:?}", e.kind)))?;

        let prior_names: Vec<String> = self
            .state
            .bindings
            .iter()
            .map(|b| b.name.clone())
            .collect();

        let (bytecode, slot_map) = Compiler::new()
            .compile_repl_program(&check_res.typed, &prior_names, "__live_entry")
            .map_err(|e| LiveError::new(format!("Codegen error: {}", e.message)))?;
        let module = Arc::new(bytecode);

        let initial_locals: Vec<VmValue> = self
            .state
            .bindings
            .iter()
            .map(|b| b.value.clone())
            .collect();

        let mut vm = Vm::new(&module);
        vm.set_shared_module(Arc::clone(&module));
        vm.set_global_names(&prior_names);
        vm.set_heap(self.state.heap.clone());
        vm.set_actors(self.state.actors.clone());
        vm.set_quantum_state(
            self.state.next_qubit_id,
            self.state.collapsed_qubits.clone(),
        );
        let (vm_val, final_locals) = vm
            .run_with_locals(initial_locals)
            .map_err(|e| LiveError::new(format!("VM runtime error: {}", e.message)))?;

        let mut candidate = self.state.clone();
        candidate.heap = vm.take_heap();
        candidate.actors = vm.take_actors();
        let final_globals = vm.take_globals();
        let prior_count = self.state.bindings.len();
        candidate.bindings = check_res
            .final_bindings
            .into_iter()
            .map(|spec| {
                let value = slot_map
                    .get(&spec.name)
                    .and_then(|&slot| {
                        if (slot as usize) < prior_count {
                            final_globals.get(slot as usize)
                        } else {
                            final_locals.get(slot as usize)
                        }
                    })
                    .cloned()
                    .unwrap_or(VmValue::Unit);
                LiveBinding {
                    name: spec.name,
                    ty: spec.ty,
                    is_mut: spec.is_mut,
                    consumed: spec.consumed,
                    deferred_uaf: spec.deferred_uaf,
                    deferred_leak: spec.deferred_leak,
                    deferred_borrow: spec.deferred_borrow,
                    empty_placeholder: spec.empty_placeholder,
                    value,
                }
            })
            .collect();
        candidate.consumed_linear = check_res.consumed_linear;
        candidate.deferred_symbol_checks = check_res.deferred_symbol_checks;
        candidate.deferred_borrow_checks = check_res.deferred_borrow_checks;

        let (next_qid, collapsed) = vm.quantum_state();
        candidate.next_qubit_id = next_qid;
        candidate.collapsed_qubits = collapsed.to_vec();
        candidate.last_vm_stack = vm.get_stack().to_vec();
        candidate.last_cycle_count = vm.cycle_count;
        candidate.last_ip = vm.get_current_ip();

        let res_str = format!("{:?}", vm_val);
        let prev = std::mem::replace(&mut self.state, candidate);
        self.history.push(prev);
        self.timeline.push(TimelineSnapshot {
            code: trimmed.to_string(),
            result: res_str.clone(),
        });

        Ok(LiveEvent::Result(res_str))
    }
}

pub fn start_live_cockpit() {
    println!("\x1b[1;36m");
    println!("  ██╗     ██╗██╗   ██╗███████╗");
    println!("  ██║     ██║██║   ██║██╔════╝");
    println!("  ██║     ██║██║   ██║█████╗  ");
    println!("  ██║     ██║╚██╗ ██╔╝██╔══╝  ");
    println!("  ███████╗██║ ╚████╔╝ ███████╗");
    println!("  ╚══════╝╚═╝  ╚═══╝  ╚══════╝");
    println!("  Live Invertible Vector Environment :: Sovereign Quantum Cockpit\x1b[0m");
    println!(
        "  Commands: \x1b[33m:rewind\x1b[0m, \x1b[33m:timeline\x1b[0m, \x1b[33m:inspect\x1b[0m, \x1b[33m:reset\x1b[0m, \x1b[33m:exit\x1b[0m\n"
    );

    let mut session = LiveSession::new();
    let stdin = std::io::stdin();

    loop {
        use std::io::Write;
        print!(
            "\x1b[1;32m[T:{}]\x1b[0m \x1b[1;35m>>>\x1b[0m ",
            session.timeline_depth()
        );
        let _ = std::io::stdout().flush();

        let mut line = String::new();
        match stdin.read_line(&mut line) {
            Ok(0) | Err(_) => {
                println!(
                    "\n\x1b[36m[L.I.V.E.] Shutting down sovereign vector environment. Memory freed.\x1b[0m"
                );
                break;
            }
            Ok(_) => {}
        }

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        match session.eval_input(trimmed) {
            Ok(LiveEvent::Result(val)) => {
                println!("\x1b[1;32m  => {}\x1b[0m", val);
            }
            Ok(LiveEvent::Defined(desc)) => {
                println!("\x1b[1;36m  [DEFINED] {}\x1b[0m", desc);
            }
            Ok(LiveEvent::Rewound) => {
                println!(
                    "\x1b[1;33m  <<< [TIME-TRAVEL REWOUND] State successfully stepped backwards in memory.\x1b[0m"
                );
            }
            Ok(LiveEvent::Timeline(entries)) => {
                println!(
                    "\x1b[1;34m=== State Vector Timeline (Depth: {}) ===\x1b[0m",
                    entries.len()
                );
                for (i, entry) in entries.iter().enumerate() {
                    println!("    [T:{}] {}", i, entry);
                }
            }
            Ok(LiveEvent::Inspect(report)) => {
                println!("\x1b[1;34m=== L.I.V.E. Session Inspection ===\x1b[0m");
                println!("{}", report);
            }
            Ok(LiveEvent::Reset) => {
                println!("\x1b[1;33m  [RESET] Session state cleared to genesis.\x1b[0m");
            }
            Ok(LiveEvent::Exit) => {
                println!(
                    "\n\x1b[36m[L.I.V.E.] Shutting down sovereign vector environment. Memory freed.\x1b[0m"
                );
                break;
            }
            Ok(LiveEvent::QuantumState { qubit_id, state }) => {
                println!("\x1b[1;35m  |ψ_{}⟩ = {}\x1b[0m", qubit_id, state);
            }
            Err(err) => {
                println!("\x1b[1;31m  [ERROR] {}\x1b[0m", err.message);
            }
        }
    }
}

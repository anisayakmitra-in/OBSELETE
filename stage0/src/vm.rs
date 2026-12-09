use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::ast::*;
use crate::bytecode::*;
use crate::capabilities::CapKind;
use crate::json::JsonValue;
use crate::primordial::{
    format_vm_display, http_get_pure, lookup_builtin_op, lookup_host_op, lookup_primordial,
    parse_json_str, random_bytes_vec, sha256_hex, vm_value_to_json, BuiltinOp, HostOp,
    PrimordialOp,
};
use crate::types::TypedProgram;

pub type HeapId = usize;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum MapKey {
    Int(i64),
    Bool(bool),
    Str(String),
    Unit,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HeapObject {
    Struct {
        type_name: String,
        fields: BTreeMap<String, VmValue>,
    },
    Vec(Vec<VmValue>),
    Map(BTreeMap<MapKey, VmValue>),
}

#[derive(Clone)]
pub enum VmValue {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Unit,
    Qubit { id: u64, state: Option<bool> },
    Cap { id: u64, kind: CapKind },
    ActorId(u64),
    Struct(HeapId),
    Vec(HeapId),
    Map(HeapId),
    Enum {
        type_name: String,
        variant: String,
        payload: Vec<VmValue>,
    },
    Closure {
        func: Arc<CompiledFunction>,
        captures: Vec<VmValue>,
        origin_module: Option<Arc<BytecodeModule>>,
    },
    FnRef(String),
    Range { start: i64, end: i64 },
    Json(JsonValue),
}

impl std::fmt::Debug for VmValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VmValue::Int(v) => f.debug_tuple("Int").field(v).finish(),
            VmValue::Float(v) => f.debug_tuple("Float").field(v).finish(),
            VmValue::Bool(v) => f.debug_tuple("Bool").field(v).finish(),
            VmValue::Str(v) => f.debug_tuple("Str").field(v).finish(),
            VmValue::Unit => f.write_str("Unit"),
            VmValue::Qubit { id, state } => f
                .debug_struct("Qubit")
                .field("id", id)
                .field("state", state)
                .finish(),
            VmValue::Cap { id, kind } => f
                .debug_struct("Cap")
                .field("id", id)
                .field("kind", kind)
                .finish(),
            VmValue::ActorId(v) => f.debug_tuple("ActorId").field(v).finish(),
            VmValue::Struct(v) => f.debug_tuple("Struct").field(v).finish(),
            VmValue::Vec(v) => f.debug_tuple("Vec").field(v).finish(),
            VmValue::Map(v) => f.debug_tuple("Map").field(v).finish(),
            VmValue::Enum {
                type_name,
                variant,
                payload,
            } => f
                .debug_struct("Enum")
                .field("type_name", type_name)
                .field("variant", variant)
                .field("payload", payload)
                .finish(),
            VmValue::Closure { func, captures, .. } => f
                .debug_struct("Closure")
                .field("func", func)
                .field("captures", captures)
                .finish(),
            VmValue::FnRef(v) => f.debug_tuple("FnRef").field(v).finish(),
            VmValue::Range { start, end } => f
                .debug_struct("Range")
                .field("start", start)
                .field("end", end)
                .finish(),
            VmValue::Json(v) => f.debug_tuple("Json").field(v).finish(),
        }
    }
}

impl PartialEq for VmValue {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (VmValue::Int(a), VmValue::Int(b)) => a == b,
            (VmValue::Float(a), VmValue::Float(b)) => a == b,
            (VmValue::Bool(a), VmValue::Bool(b)) => a == b,
            (VmValue::Str(a), VmValue::Str(b)) => a == b,
            (VmValue::Unit, VmValue::Unit) => true,
            (VmValue::Qubit { id: i1, state: s1 }, VmValue::Qubit { id: i2, state: s2 }) => {
                i1 == i2 && s1 == s2
            }
            (VmValue::Cap { id: i1, kind: k1 }, VmValue::Cap { id: i2, kind: k2 }) => {
                i1 == i2 && k1 == k2
            }
            (VmValue::ActorId(a), VmValue::ActorId(b)) => a == b,
            (VmValue::Struct(a), VmValue::Struct(b)) => a == b,
            (VmValue::Vec(a), VmValue::Vec(b)) => a == b,
            (VmValue::Map(a), VmValue::Map(b)) => a == b,
            (
                VmValue::Enum {
                    type_name: t1,
                    variant: v1,
                    payload: p1,
                },
                VmValue::Enum {
                    type_name: t2,
                    variant: v2,
                    payload: p2,
                },
            ) => t1 == t2 && v1 == v2 && p1 == p2,
            (
                VmValue::Closure {
                    func: f1,
                    captures: c1,
                    ..
                },
                VmValue::Closure {
                    func: f2,
                    captures: c2,
                    ..
                },
            ) => f1 == f2 && c1 == c2,
            (VmValue::FnRef(a), VmValue::FnRef(b)) => a == b,
            (VmValue::Range { start: s1, end: e1 }, VmValue::Range { start: s2, end: e2 }) => {
                s1 == s2 && e1 == e2
            }
            (VmValue::Json(a), VmValue::Json(b)) => a == b,
            _ => false,
        }
    }
}

impl From<Value> for VmValue {
    fn from(v: Value) -> Self {
        match v {
            Value::Int(i) => VmValue::Int(i),
            Value::Float(f) => VmValue::Float(f),
            Value::Bool(b) => VmValue::Bool(b),
            Value::Str(s) => VmValue::Str(s),
            Value::Unit => VmValue::Unit,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmError {
    pub message: String,
}

impl VmError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

// ============================================================================
// Compiler
// ============================================================================

struct LoopPatchCtx {
    continue_target: Option<usize>,
    break_jumps: Vec<usize>,
    continue_jumps: Vec<usize>,
    cap_base: usize,
}

struct FnCompileCtx {
    locals: HashMap<String, u32>,
    next_slot: u32,
    loop_stack: Vec<LoopPatchCtx>,
    active_with_caps: Vec<u32>,
    actor_fields: Option<HashMap<String, u32>>,
    repl_globals: HashMap<String, u32>,
    sync_repl_globals: bool,
    repl_prior_count: u32,
}

impl FnCompileCtx {
    fn new(
        actor_fields: Option<HashMap<String, u32>>,
        repl_globals: HashMap<String, u32>,
        sync_repl_globals: bool,
        repl_prior_count: u32,
    ) -> Self {
        Self {
            locals: HashMap::new(),
            next_slot: 0,
            loop_stack: Vec::new(),
            active_with_caps: Vec::new(),
            actor_fields,
            repl_globals,
            sync_repl_globals,
            repl_prior_count,
        }
    }

    fn alloc_local(&mut self, name: String) -> u32 {
        let slot = self.next_slot;
        self.next_slot += 1;
        self.locals.insert(name, slot);
        slot
    }

    fn alloc_temp(&mut self) -> u32 {
        let slot = self.next_slot;
        self.next_slot += 1;
        slot
    }
}

pub struct Compiler {
    constants: Vec<Value>,
    functions: Vec<CompiledFunction>,
    closures: Vec<Arc<CompiledFunction>>,
    fn_indices: HashMap<String, u32>,
    struct_templates: Vec<(String, Vec<String>)>,
    struct_template_indices: HashMap<(String, Vec<String>), u32>,
    actors: Vec<ActorTemplate>,
    actor_indices: HashMap<String, u32>,
}

impl Default for Compiler {
    fn default() -> Self {
        Self::new()
    }
}

impl Compiler {
    pub fn new() -> Self {
        Self {
            constants: Vec::new(),
            functions: Vec::new(),
            closures: Vec::new(),
            fn_indices: HashMap::new(),
            struct_templates: Vec::new(),
            struct_template_indices: HashMap::new(),
            actors: Vec::new(),
            actor_indices: HashMap::new(),
        }
    }

    fn add_constant(&mut self, val: Value) -> u32 {
        self.constants.push(val);
        (self.constants.len() - 1) as u32
    }

    fn add_str_constant(&mut self, s: &str) -> u32 {
        self.add_constant(Value::Str(s.to_string()))
    }

    fn get_or_add_struct_template(&mut self, name: String, field_names: Vec<String>) -> u32 {
        let key = (name.clone(), field_names.clone());
        if let Some(&idx) = self.struct_template_indices.get(&key) {
            return idx;
        }
        let idx = self.struct_templates.len() as u32;
        self.struct_templates.push((name, field_names));
        self.struct_template_indices.insert(key, idx);
        idx
    }

    pub fn compile(self, typed: &TypedProgram) -> Result<BytecodeModule, CodegenError> {
        self.compile_with_entry(typed, None)
    }

    fn prepare_actors(&mut self, typed: &TypedProgram) -> Result<Vec<(String, Vec<crate::types::TypedMsgHandler>)>, CodegenError> {
        let mut handler_bodies = Vec::new();
        let base_fn_count = typed.functions.len();
        let mut next_fn_idx = base_fn_count as u32;

        for (tidx, actor) in typed.actors.iter().enumerate() {
            self.actor_indices.insert(actor.name.clone(), tidx as u32);
            let mut field_names = Vec::with_capacity(actor.state.len());
            let mut default_fields = Vec::with_capacity(actor.state.len());
            for f in &actor.state {
                field_names.push(f.name.clone());
                default_fields.push(Self::default_for_ast_type(&f.ty));
            }
            let mut handlers = Vec::with_capacity(actor.handlers.len());
            for h in &actor.handlers {
                let fn_idx = if h.body.is_some() {
                    let idx = next_fn_idx;
                    next_fn_idx += 1;
                    Some(idx)
                } else {
                    None
                };
                handlers.push(ActorHandlerInfo {
                    name: h.name.clone(),
                    fn_idx,
                    arity: h.params.len(),
                });
            }
            self.actors.push(ActorTemplate {
                name: actor.name.clone(),
                field_names,
                default_fields,
                handlers,
            });
            handler_bodies.push((actor.name.clone(), actor.handlers.clone()));
        }
        Ok(handler_bodies)
    }

    fn compile_actor_handlers(
        &mut self,
        typed: &TypedProgram,
        handler_bodies: Vec<(String, Vec<crate::types::TypedMsgHandler>)>,
        repl_globals: &HashMap<String, u32>,
    ) -> Result<(), CodegenError> {
        for (actor_idx, (actor_name, handlers)) in handler_bodies.into_iter().enumerate() {
            let mut field_map = HashMap::new();
            for (fidx, f) in typed.actors[actor_idx].state.iter().enumerate() {
                field_map.insert(f.name.clone(), fidx as u32);
            }
            for h in handlers {
                if let Some(body) = h.body {
                    let mut ctx = FnCompileCtx::new(
                        Some(field_map.clone()),
                        repl_globals.clone(),
                        false,
                        0,
                    );
                    let mut instructions = Vec::new();
                    let mut qubit_param_slots = Vec::new();
                    for param in &h.params {
                        let slot = ctx.alloc_local(param.name.clone());
                        if matches!(&param.ty, Type::Named(n) if n == "qubit") {
                            qubit_param_slots.push(slot);
                        }
                    }
                    self.compile_block(&mut ctx, &body, &mut instructions, false)?;
                    if !matches!(instructions.last(), Some(OpCode::Return) | Some(OpCode::Ret)) {
                        let c_idx = self.add_constant(Value::Unit);
                        instructions.push(OpCode::LoadConst(c_idx));
                        instructions.push(OpCode::Return);
                    }
                    self.functions.push(CompiledFunction {
                        name: format!("__actor_{}__{}", actor_name, h.name),
                        arity: h.params.len(),
                        instructions,
                        num_locals: ctx.next_slot as usize,
                        qubit_param_slots,
                    });
                }
            }
        }
        Ok(())
    }

    fn default_for_ast_type(ty: &Type) -> FieldDefault {
        match ty {
            Type::Named(n) => match n.as_str() {
                "i32" | "quant" | "i64" | "u64" => FieldDefault::Int(0),
                "f32" | "sink" | "f64" | "single" | "dhar" => FieldDefault::Float(0.0),
                "bool" | "tik" | "thik" => FieldDefault::Bool(false),
                "String" | "string" | "strand" | "hunk" | "still" => {
                    FieldDefault::Str(String::new())
                }
                _ => FieldDefault::Unit,
            },
            Type::Generic { name, .. } => {
                let short = name.rsplit("::").next().unwrap_or(name.as_str());
                match short {
                    "Vec" => FieldDefault::EmptyVec,
                    "Map" => FieldDefault::EmptyMap,
                    "Option" => FieldDefault::OptionNone,
                    _ => FieldDefault::Unit,
                }
            }
            _ => FieldDefault::Unit,
        }
    }

    pub fn compile_with_entry(
        self,
        typed: &TypedProgram,
        entry_override: Option<&str>,
    ) -> Result<BytecodeModule, CodegenError> {
        self.compile_with_entry_and_globals(typed, entry_override, &[])
    }

    pub fn compile_with_entry_and_globals(
        mut self,
        typed: &TypedProgram,
        entry_override: Option<&str>,
        prior_binding_names: &[String],
    ) -> Result<BytecodeModule, CodegenError> {
        for (idx, func) in typed.functions.iter().enumerate() {
            self.fn_indices.insert(func.name.clone(), idx as u32);
        }
        let handler_bodies = self.prepare_actors(typed)?;
        let mut repl_globals = HashMap::new();
        for (i, name) in prior_binding_names.iter().enumerate() {
            repl_globals.insert(name.clone(), i as u32);
        }

        let mut entry_point = None;
        for (idx, func) in typed.functions.iter().enumerate() {
            if let Some(target) = entry_override {
                if func.name == target {
                    entry_point = Some(idx);
                }
            } else if func.name == "main" || func.name == "nexus" || func.name == "apex" {
                entry_point = Some(idx);
            }
            let compiled = self.compile_function(func, &repl_globals)?;
            self.functions.push(compiled);
        }

        self.compile_actor_handlers(typed, handler_bodies, &repl_globals)?;

        if entry_point.is_none()
            && !typed.functions.is_empty()
            && !typed.functions.iter().any(|f| f.name.starts_with("__m"))
        {
            entry_point = Some(0);
        }

        Ok(BytecodeModule {
            constants: self.constants,
            functions: self.functions,
            closures: self.closures,
            struct_templates: self.struct_templates,
            actors: self.actors,
            entry_point,
            repl_global_names: prior_binding_names.to_vec(),
        })
    }

    pub fn compile_repl_program(
        mut self,
        typed: &TypedProgram,
        prior_binding_names: &[String],
        entry_name: &str,
    ) -> Result<(BytecodeModule, HashMap<String, u32>), CodegenError> {
        for (idx, func) in typed.functions.iter().enumerate() {
            self.fn_indices.insert(func.name.clone(), idx as u32);
        }
        let handler_bodies = self.prepare_actors(typed)?;

        let mut repl_globals = HashMap::new();
        for (i, name) in prior_binding_names.iter().enumerate() {
            repl_globals.insert(name.clone(), i as u32);
        }
        let prior_count = prior_binding_names.len() as u32;

        let mut entry_point = None;
        let mut entry_locals_map = HashMap::new();

        for (idx, func) in typed.functions.iter().enumerate() {
            if func.name == entry_name {
                entry_point = Some(idx);
                let mut ctx = FnCompileCtx::new(None, repl_globals.clone(), true, prior_count);
                for name in prior_binding_names {
                    ctx.alloc_local(name.clone());
                }
                let mut instructions = Vec::new();
                let stmts = &func.body.stmts;
                if let Some((last, init)) = stmts.split_last() {
                    for stmt in init {
                        self.compile_statement(&mut ctx, stmt, &mut instructions)?;
                    }
                    match last {
                        Stmt::Expr {
                            expr,
                            has_semicolon: false,
                            ..
                        } => {
                            self.compile_expression(&mut ctx, expr, &mut instructions)?;
                            instructions.push(OpCode::Return);
                        }
                        _ => {
                            self.compile_statement(&mut ctx, last, &mut instructions)?;
                        }
                    }
                }
                if !matches!(instructions.last(), Some(OpCode::Return) | Some(OpCode::Ret)) {
                    let c_idx = self.add_constant(Value::Unit);
                    instructions.push(OpCode::LoadConst(c_idx));
                    instructions.push(OpCode::Return);
                }
                entry_locals_map = ctx.locals.clone();
                self.functions.push(CompiledFunction {
                    name: func.name.clone(),
                    arity: 0,
                    instructions,
                    num_locals: ctx.next_slot as usize,
                    qubit_param_slots: Vec::new(),
                });
            } else {
                let compiled = self.compile_function(func, &repl_globals)?;
                self.functions.push(compiled);
            }
        }

        self.compile_actor_handlers(typed, handler_bodies, &repl_globals)?;

        Ok((
            BytecodeModule {
                constants: self.constants,
                functions: self.functions,
                closures: self.closures,
                struct_templates: self.struct_templates,
                actors: self.actors,
                entry_point,
                repl_global_names: prior_binding_names.to_vec(),
            },
            entry_locals_map,
        ))
    }

    fn compile_function(
        &mut self,
        func: &crate::types::TypedFunction,
        repl_globals: &HashMap<String, u32>,
    ) -> Result<CompiledFunction, CodegenError> {
        let mut ctx = FnCompileCtx::new(None, repl_globals.clone(), false, 0);
        let mut instructions = Vec::new();
        let mut qubit_param_slots = Vec::new();

        for param in &func.params {
            let slot = ctx.alloc_local(param.name.clone());
            if matches!(&param.ty, Type::Named(n) if n == "qubit") {
                qubit_param_slots.push(slot);
            }
        }

        self.compile_block(&mut ctx, &func.body, &mut instructions, false)?;

        if !matches!(instructions.last(), Some(OpCode::Return) | Some(OpCode::Ret)) {
            let c_idx = self.add_constant(Value::Unit);
            instructions.push(OpCode::LoadConst(c_idx));
            instructions.push(OpCode::Return);
        }

        Ok(CompiledFunction {
            name: func.name.clone(),
            arity: func.params.len(),
            instructions,
            num_locals: ctx.next_slot as usize,
            qubit_param_slots,
        })
    }

    fn compile_block(
        &mut self,
        ctx: &mut FnCompileCtx,
        block: &Block,
        instructions: &mut Vec<OpCode>,
        value_needed: bool,
    ) -> Result<(), CodegenError> {
        if block.stmts.is_empty() {
            if value_needed {
                let c_idx = self.add_constant(Value::Unit);
                instructions.push(OpCode::LoadConst(c_idx));
            }
            return Ok(());
        }
        let len = block.stmts.len();
        for (idx, stmt) in block.stmts.iter().enumerate() {
            let is_last = idx + 1 == len;
            if value_needed && is_last {
                match stmt {
                    Stmt::Expr {
                        expr,
                        has_semicolon: false,
                        ..
                    } => {
                        self.compile_expression(ctx, expr, instructions)?;
                    }
                    _ => {
                        self.compile_statement(ctx, stmt, instructions)?;
                        let c_idx = self.add_constant(Value::Unit);
                        instructions.push(OpCode::LoadConst(c_idx));
                    }
                }
            } else {
                self.compile_statement(ctx, stmt, instructions)?;
            }
        }
        Ok(())
    }

    fn compile_statement(
        &mut self,
        ctx: &mut FnCompileCtx,
        stmt: &Stmt,
        instructions: &mut Vec<OpCode>,
    ) -> Result<(), CodegenError> {
        match stmt {
            Stmt::Let { name, value, .. } => {
                if let Some(val_expr) = value {
                    self.compile_expression(ctx, val_expr, instructions)?;
                } else {
                    let c_idx = self.add_constant(Value::Unit);
                    instructions.push(OpCode::LoadConst(c_idx));
                }
                let slot = ctx.alloc_local(name.clone());
                instructions.push(OpCode::StoreLocal(slot));
                Ok(())
            }
            Stmt::Return { value, .. } => {
                if let Some(val_expr) = value {
                    self.compile_expression(ctx, val_expr, instructions)?;
                } else {
                    let c_idx = self.add_constant(Value::Unit);
                    instructions.push(OpCode::LoadConst(c_idx));
                }
                instructions.push(OpCode::Return);
                Ok(())
            }
            Stmt::WithCap {
                cap_type,
                binding,
                body,
                ..
            } => {
                let mut inner_cap = cap_type;
                while let Type::Linear(next) = inner_cap {
                    inner_cap = next;
                }
                let cap_kind = match inner_cap {
                    Type::Named(n) => {
                        let base = n.rsplit("::").next().unwrap_or(n.as_str());
                        match base {
                            "NetworkCap" => crate::capabilities::CapabilityKind::Network,
                            "ProcessCap" => crate::capabilities::CapabilityKind::Process,
                            _ => crate::capabilities::CapabilityKind::Fs,
                        }
                    }
                    _ => crate::capabilities::CapabilityKind::Fs,
                };
                let saved_binding = ctx.locals.get(binding).copied();
                let slot = ctx.alloc_local(binding.clone());
                instructions.push(OpCode::AllocCap(cap_kind));
                instructions.push(OpCode::StoreLocal(slot));
                ctx.active_with_caps.push(slot);
                self.compile_block(ctx, body, instructions, false)?;
                ctx.active_with_caps.pop();
                instructions.push(OpCode::AutoScrubCap(slot));
                if let Some(prev) = saved_binding {
                    ctx.locals.insert(binding.clone(), prev);
                } else {
                    ctx.locals.remove(binding);
                }
                Ok(())
            }
            Stmt::Region { body, .. } => self.compile_block(ctx, body, instructions, false),
            Stmt::While { cond, body, .. } => {
                let cond_ip = instructions.len();
                self.compile_expression(ctx, cond, instructions)?;
                let exit_jump = instructions.len();
                instructions.push(OpCode::JumpIfFalse(0));

                ctx.loop_stack.push(LoopPatchCtx {
                    continue_target: Some(cond_ip),
                    break_jumps: Vec::new(),
                    continue_jumps: Vec::new(),
                    cap_base: ctx.active_with_caps.len(),
                });

                self.compile_block(ctx, body, instructions, false)?;
                instructions.push(OpCode::Jump(cond_ip));

                let after_ip = instructions.len();
                instructions[exit_jump] = OpCode::JumpIfFalse(after_ip);
                let lctx = ctx.loop_stack.pop().expect("loop stack balanced");
                for bj in lctx.break_jumps {
                    instructions[bj] = OpCode::Jump(after_ip);
                }
                Ok(())
            }
            Stmt::For {
                var, iter, body, ..
            } => {
                let seq_slot = ctx.alloc_temp();
                let cur_slot = ctx.alloc_temp();
                let end_slot = ctx.alloc_temp();
                let saved_var = ctx.locals.get(var).copied();
                let var_slot = ctx.alloc_local(var.clone());

                self.compile_expression(ctx, iter, instructions)?;
                instructions.push(OpCode::IterInit);
                instructions.push(OpCode::StoreLocal(end_slot));
                instructions.push(OpCode::StoreLocal(cur_slot));
                instructions.push(OpCode::StoreLocal(seq_slot));

                let cond_ip = instructions.len();
                instructions.push(OpCode::LoadLocal(cur_slot));
                instructions.push(OpCode::LoadLocal(end_slot));
                instructions.push(OpCode::LessThan);
                let exit_jump = instructions.len();
                instructions.push(OpCode::JumpIfFalse(0));

                instructions.push(OpCode::LoadLocal(seq_slot));
                instructions.push(OpCode::LoadLocal(cur_slot));
                instructions.push(OpCode::IterGet);
                instructions.push(OpCode::StoreLocal(var_slot));

                ctx.loop_stack.push(LoopPatchCtx {
                    continue_target: None,
                    break_jumps: Vec::new(),
                    continue_jumps: Vec::new(),
                    cap_base: ctx.active_with_caps.len(),
                });

                self.compile_block(ctx, body, instructions, false)?;

                let step_ip = instructions.len();
                let lctx = ctx.loop_stack.pop().expect("loop stack balanced");
                for cj in lctx.continue_jumps {
                    instructions[cj] = OpCode::Jump(step_ip);
                }
                instructions.push(OpCode::LoadLocal(cur_slot));
                let one_idx = self.add_constant(Value::Int(1));
                instructions.push(OpCode::LoadConst(one_idx));
                instructions.push(OpCode::Add);
                instructions.push(OpCode::StoreLocal(cur_slot));
                instructions.push(OpCode::Jump(cond_ip));

                let after_ip = instructions.len();
                instructions[exit_jump] = OpCode::JumpIfFalse(after_ip);
                for bj in lctx.break_jumps {
                    instructions[bj] = OpCode::Jump(after_ip);
                }
                if let Some(prev) = saved_var {
                    ctx.locals.insert(var.clone(), prev);
                } else {
                    ctx.locals.remove(var);
                }
                Ok(())
            }
            Stmt::Break { .. } => {
                let cap_base = ctx
                    .loop_stack
                    .last()
                    .ok_or_else(|| CodegenError::new("'break' outside loop"))?
                    .cap_base;
                for &cap_slot in ctx.active_with_caps[cap_base..].iter().rev() {
                    instructions.push(OpCode::AutoScrubCap(cap_slot));
                }
                let j_idx = instructions.len();
                instructions.push(OpCode::Jump(0));
                ctx.loop_stack
                    .last_mut()
                    .expect("loop stack balanced")
                    .break_jumps
                    .push(j_idx);
                Ok(())
            }
            Stmt::Continue { .. } => {
                let (cap_base, continue_target) = {
                    let lctx = ctx
                        .loop_stack
                        .last()
                        .ok_or_else(|| CodegenError::new("'continue' outside loop"))?;
                    (lctx.cap_base, lctx.continue_target)
                };
                for &cap_slot in ctx.active_with_caps[cap_base..].iter().rev() {
                    instructions.push(OpCode::AutoScrubCap(cap_slot));
                }
                if let Some(target) = continue_target {
                    instructions.push(OpCode::Jump(target));
                } else {
                    let j_idx = instructions.len();
                    instructions.push(OpCode::Jump(0));
                    ctx.loop_stack
                        .last_mut()
                        .expect("loop stack balanced")
                        .continue_jumps
                        .push(j_idx);
                }
                Ok(())
            }
            Stmt::Expr { expr, .. } => {
                self.compile_expression(ctx, expr, instructions)?;
                instructions.push(OpCode::Pop);
                Ok(())
            }
        }
    }

    fn parse_int_literal(raw: &str) -> Result<i128, CodegenError> {
        let cleaned: String = raw.chars().filter(|&c| c != '_').collect();
        let res = if let Some(hex) = cleaned
            .strip_prefix("0x")
            .or_else(|| cleaned.strip_prefix("0X"))
        {
            i128::from_str_radix(hex, 16)
        } else if let Some(bin) = cleaned
            .strip_prefix("0b")
            .or_else(|| cleaned.strip_prefix("0B"))
        {
            i128::from_str_radix(bin, 2)
        } else if let Some(oct) = cleaned
            .strip_prefix("0o")
            .or_else(|| cleaned.strip_prefix("0O"))
        {
            i128::from_str_radix(oct, 8)
        } else {
            cleaned.parse::<i128>()
        };
        res.map_err(|_| CodegenError::new(format!("Invalid integer literal '{}'", raw)))
    }

    fn emit_store_ident(
        ctx: &FnCompileCtx,
        name: &str,
        instructions: &mut Vec<OpCode>,
    ) -> Result<(), CodegenError> {
        if let Some(&slot) = ctx.locals.get(name) {
            if ctx.sync_repl_globals && slot < ctx.repl_prior_count {
                instructions.push(OpCode::StoreGlobal(slot));
                instructions.push(OpCode::LoadGlobal(slot));
            } else {
                instructions.push(OpCode::StoreLocal(slot));
                instructions.push(OpCode::LoadLocal(slot));
            }
            Ok(())
        } else if let Some(ref fields) = ctx.actor_fields
            && let Some(&fidx) = fields.get(name)
        {
            instructions.push(OpCode::StoreActorField(fidx));
            instructions.push(OpCode::LoadActorField(fidx));
            Ok(())
        } else if let Some(&gidx) = ctx.repl_globals.get(name) {
            instructions.push(OpCode::StoreGlobal(gidx));
            instructions.push(OpCode::LoadGlobal(gidx));
            Ok(())
        } else {
            Err(CodegenError::new(format!(
                "Cannot assign to undefined variable '{}'",
                name
            )))
        }
    }

    fn emit_load_ident(
        &mut self,
        ctx: &FnCompileCtx,
        name: &str,
        instructions: &mut Vec<OpCode>,
    ) -> Result<(), CodegenError> {
        if let Some(&slot) = ctx.locals.get(name) {
            if ctx.sync_repl_globals && slot < ctx.repl_prior_count {
                instructions.push(OpCode::LoadGlobal(slot));
            } else {
                instructions.push(OpCode::LoadLocal(slot));
            }
            Ok(())
        } else if let Some(ref fields) = ctx.actor_fields
            && let Some(&fidx) = fields.get(name)
        {
            instructions.push(OpCode::LoadActorField(fidx));
            Ok(())
        } else if let Some(&gidx) = ctx.repl_globals.get(name) {
            instructions.push(OpCode::LoadGlobal(gidx));
            Ok(())
        } else if self.fn_indices.contains_key(name) {
            let c_idx = self.add_str_constant(name);
            instructions.push(OpCode::LoadFnRef(c_idx));
            Ok(())
        } else if let Some((prim_op, _)) = lookup_primordial(name) {
            instructions.push(OpCode::Primordial(prim_op, 0));
            Ok(())
        } else {
            Err(CodegenError::new(format!("Undefined local variable: {}", name)))
        }
    }

    fn compound_binop_opcode(op: &BinaryOp) -> OpCode {
        match op {
            BinaryOp::AddAssign => OpCode::Add,
            BinaryOp::SubAssign => OpCode::Sub,
            BinaryOp::MulAssign => OpCode::Mul,
            BinaryOp::DivAssign => OpCode::Div,
            BinaryOp::RemAssign => OpCode::Rem,
            _ => unreachable!(),
        }
    }

    fn collect_free_vars(
        expr: &Expr,
        bound: &HashSet<String>,
        out: &mut Vec<String>,
    ) {
        match &expr.kind {
            ExprKind::Ident(name) => {
                if !bound.contains(name) && !out.contains(name) {
                    out.push(name.clone());
                }
            }
            ExprKind::Unary { expr: inner, .. }
            | ExprKind::Try(inner)
            | ExprKind::Spawn(inner) => Self::collect_free_vars(inner, bound, out),
            ExprKind::Binary { left, right, .. }
            | ExprKind::Index {
                target: left,
                index: right,
            }
            | ExprKind::Range {
                start: left,
                end: right,
            }
            | ExprKind::Send {
                target: left,
                msg: right,
                ..
            } => {
                Self::collect_free_vars(left, bound, out);
                Self::collect_free_vars(right, bound, out);
            }
            ExprKind::MemberAccess { target, .. } => Self::collect_free_vars(target, bound, out),
            ExprKind::Call { callee, args } => {
                Self::collect_free_vars(callee, bound, out);
                for a in args {
                    Self::collect_free_vars(a, bound, out);
                }
            }
            ExprKind::StructLit { fields, .. } => {
                for (_, v) in fields {
                    Self::collect_free_vars(v, bound, out);
                }
            }
            ExprKind::ArrayLit(elems) => {
                for e in elems {
                    Self::collect_free_vars(e, bound, out);
                }
            }
            ExprKind::Closure { params, body, .. } => {
                let mut inner = bound.clone();
                for p in params {
                    inner.insert(p.name.clone());
                }
                Self::collect_free_vars(body, &inner, out);
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                Self::collect_free_vars(cond, bound, out);
                Self::collect_block_free_vars(then_branch, bound, out);
                if let Some(eb) = else_branch {
                    Self::collect_block_free_vars(eb, bound, out);
                }
            }
            ExprKind::Match { target, arms } => {
                Self::collect_free_vars(target, bound, out);
                for arm in arms {
                    let mut arm_bound = bound.clone();
                    Self::collect_pattern_names(&arm.pattern, &mut arm_bound);
                    Self::collect_free_vars(&arm.body, &arm_bound, out);
                }
            }
            ExprKind::Block(blk) => Self::collect_block_free_vars(blk, bound, out),
            ExprKind::Int { .. }
            | ExprKind::Float { .. }
            | ExprKind::Str(_)
            | ExprKind::RawStr(_)
            | ExprKind::Bool(_)
            | ExprKind::Path(_) => {}
        }
    }

    fn collect_block_free_vars(block: &Block, bound: &HashSet<String>, out: &mut Vec<String>) {
        let mut inner = bound.clone();
        for stmt in &block.stmts {
            match stmt {
                Stmt::Let { name, value, .. } => {
                    if let Some(v) = value {
                        Self::collect_free_vars(v, &inner, out);
                    }
                    inner.insert(name.clone());
                }
                Stmt::Return { value, .. } => {
                    if let Some(v) = value {
                        Self::collect_free_vars(v, &inner, out);
                    }
                }
                Stmt::WithCap { binding, body, .. } => {
                    let mut b2 = inner.clone();
                    b2.insert(binding.clone());
                    Self::collect_block_free_vars(body, &b2, out);
                }
                Stmt::Region { body, .. } => Self::collect_block_free_vars(body, &inner, out),
                Stmt::While { cond, body, .. } => {
                    Self::collect_free_vars(cond, &inner, out);
                    Self::collect_block_free_vars(body, &inner, out);
                }
                Stmt::For {
                    var, iter, body, ..
                } => {
                    Self::collect_free_vars(iter, &inner, out);
                    let mut b2 = inner.clone();
                    b2.insert(var.clone());
                    Self::collect_block_free_vars(body, &b2, out);
                }
                Stmt::Expr { expr, .. } => Self::collect_free_vars(expr, &inner, out),
                Stmt::Break { .. } | Stmt::Continue { .. } => {}
            }
        }
    }

    fn collect_pattern_names(pattern: &Expr, out: &mut HashSet<String>) {
        match &pattern.kind {
            ExprKind::Ident(n) if n != "_" => {
                out.insert(n.clone());
            }
            ExprKind::Call { args, .. } => {
                for a in args {
                    Self::collect_pattern_names(a, out);
                }
            }
            _ => {}
        }
    }

    fn compile_pattern_match(
        &mut self,
        ctx: &mut FnCompileCtx,
        pattern: &Expr,
        target_slot: u32,
        fail_jumps: &mut Vec<usize>,
        instructions: &mut Vec<OpCode>,
    ) -> Result<(), CodegenError> {
        match &pattern.kind {
            ExprKind::Ident(name) if name == "_" => Ok(()),
            ExprKind::Ident(name) => {
                let slot = ctx.alloc_local(name.clone());
                instructions.push(OpCode::LoadLocal(target_slot));
                instructions.push(OpCode::StoreLocal(slot));
                Ok(())
            }
            ExprKind::Bool(b) => {
                instructions.push(OpCode::LoadLocal(target_slot));
                let c_idx = self.add_constant(Value::Bool(*b));
                instructions.push(OpCode::LoadConst(c_idx));
                instructions.push(OpCode::Equal);
                let j = instructions.len();
                instructions.push(OpCode::JumpIfFalse(0));
                fail_jumps.push(j);
                Ok(())
            }
            ExprKind::Int { .. }
            | ExprKind::Unary {
                op: UnaryOp::Neg, ..
            }
            | ExprKind::Str(_)
            | ExprKind::RawStr(_) => {
                instructions.push(OpCode::LoadLocal(target_slot));
                self.compile_expression(ctx, pattern, instructions)?;
                instructions.push(OpCode::Equal);
                let j = instructions.len();
                instructions.push(OpCode::JumpIfFalse(0));
                fail_jumps.push(j);
                Ok(())
            }
            ExprKind::Path(segs) if segs.len() >= 2 => {
                let type_name = segs[..segs.len() - 1].join("::");
                let variant = &segs[segs.len() - 1];
                let t_idx = self.add_str_constant(&type_name);
                let v_idx = self.add_str_constant(variant);
                instructions.push(OpCode::LoadLocal(target_slot));
                instructions.push(OpCode::CheckEnumVariant(t_idx, v_idx, 0));
                let j = instructions.len();
                instructions.push(OpCode::JumpIfFalse(0));
                fail_jumps.push(j);
                Ok(())
            }
            ExprKind::Call { callee, args } => {
                let segs = match &callee.kind {
                    ExprKind::Path(s) if s.len() >= 2 => s,
                    _ => {
                        return Err(CodegenError::new(
                            "Invalid enum constructor pattern in match",
                        ));
                    }
                };
                let type_name = segs[..segs.len() - 1].join("::");
                let variant = &segs[segs.len() - 1];
                let t_idx = self.add_str_constant(&type_name);
                let v_idx = self.add_str_constant(variant);
                instructions.push(OpCode::LoadLocal(target_slot));
                instructions.push(OpCode::CheckEnumVariant(t_idx, v_idx, args.len() as u32));
                let j = instructions.len();
                instructions.push(OpCode::JumpIfFalse(0));
                fail_jumps.push(j);

                for (idx, arg_pat) in args.iter().enumerate() {
                    let sub_slot = ctx.alloc_temp();
                    instructions.push(OpCode::LoadLocal(target_slot));
                    instructions.push(OpCode::ExtractEnumField(idx as u32));
                    instructions.push(OpCode::StoreLocal(sub_slot));
                    self.compile_pattern_match(ctx, arg_pat, sub_slot, fail_jumps, instructions)?;
                }
                Ok(())
            }
            _ => Err(CodegenError::new(format!(
                "Unsupported match pattern: {:?}",
                pattern.kind
            ))),
        }
    }

    fn compile_expression(
        &mut self,
        ctx: &mut FnCompileCtx,
        expr: &Expr,
        instructions: &mut Vec<OpCode>,
    ) -> Result<(), CodegenError> {
        match &expr.kind {
            ExprKind::Int { raw, suffix } => {
                let v = Self::parse_int_literal(raw)?;
                let val = if suffix.as_deref() == Some("u64") {
                    if v < 0 || v > u64::MAX as i128 {
                        return Err(CodegenError::new(format!(
                            "u64 literal '{}' out of range",
                            raw
                        )));
                    }
                    v as u64 as i64
                } else {
                    i64::try_from(v).map_err(|_| {
                        CodegenError::new(format!("Integer literal '{}' out of i64 range", raw))
                    })?
                };
                let idx = self.add_constant(Value::Int(val));
                instructions.push(OpCode::LoadConst(idx));
                Ok(())
            }
            ExprKind::Float { raw, .. } => {
                let cleaned: String = raw.chars().filter(|&c| c != '_').collect();
                let val: f64 = cleaned.parse().map_err(|_| {
                    CodegenError::new(format!("Invalid float literal '{}'", raw))
                })?;
                let idx = self.add_constant(Value::Float(val));
                instructions.push(OpCode::LoadConst(idx));
                Ok(())
            }
            ExprKind::Bool(b) => {
                let idx = self.add_constant(Value::Bool(*b));
                instructions.push(OpCode::LoadConst(idx));
                Ok(())
            }
            ExprKind::Str(s) | ExprKind::RawStr(s) => {
                let idx = self.add_constant(Value::Str(s.clone()));
                instructions.push(OpCode::LoadConst(idx));
                Ok(())
            }
            ExprKind::Ident(name) => self.emit_load_ident(ctx, name, instructions),
            ExprKind::Path(segs) => {
                let joined = segs.join("::");
                if self.fn_indices.contains_key(&joined) {
                    let c_idx = self.add_str_constant(&joined);
                    instructions.push(OpCode::LoadFnRef(c_idx));
                    return Ok(());
                }
                if segs.len() >= 2 {
                    let type_name = segs[..segs.len() - 1].join("::");
                    let variant = &segs[segs.len() - 1];
                    let t_idx = self.add_str_constant(&type_name);
                    let v_idx = self.add_str_constant(variant);
                    instructions.push(OpCode::MakeEnum(t_idx, v_idx, 0));
                    Ok(())
                } else {
                    Err(CodegenError::new(format!("Invalid path expression: {}", joined)))
                }
            }
            ExprKind::Unary { op, expr: inner } => {
                if *op == UnaryOp::Neg
                    && let ExprKind::Int { raw, suffix } = &inner.kind
                    && matches!(suffix.as_deref(), None | Some("i64"))
                    && Self::parse_int_literal(raw)? == 9_223_372_036_854_775_808
                {
                    let idx = self.add_constant(Value::Int(i64::MIN));
                    instructions.push(OpCode::LoadConst(idx));
                    return Ok(());
                }
                self.compile_expression(ctx, inner, instructions)?;
                match op {
                    UnaryOp::Not => instructions.push(OpCode::Not),
                    UnaryOp::Neg => instructions.push(OpCode::Neg),
                }
                Ok(())
            }
            ExprKind::Binary { op, left, right } => match op {
                BinaryOp::Assign => match &left.kind {
                    ExprKind::Ident(name) => {
                        self.compile_expression(ctx, right, instructions)?;
                        Self::emit_store_ident(ctx, name, instructions)
                    }
                    ExprKind::MemberAccess { target, field } => {
                        self.compile_expression(ctx, target, instructions)?;
                        self.compile_expression(ctx, right, instructions)?;
                        let f_idx = self.add_str_constant(field);
                        instructions.push(OpCode::SetField(f_idx));
                        Ok(())
                    }
                    ExprKind::Index { target, index } => {
                        self.compile_expression(ctx, target, instructions)?;
                        self.compile_expression(ctx, index, instructions)?;
                        self.compile_expression(ctx, right, instructions)?;
                        instructions.push(OpCode::IndexSet);
                        Ok(())
                    }
                    _ => Err(CodegenError::new("Invalid assignment target in bytecode compiler")),
                },
                BinaryOp::AddAssign
                | BinaryOp::SubAssign
                | BinaryOp::MulAssign
                | BinaryOp::DivAssign
                | BinaryOp::RemAssign => {
                    let arith_op = Self::compound_binop_opcode(op);
                    match &left.kind {
                        ExprKind::Ident(name) => {
                            self.emit_load_ident(ctx, name, instructions)?;
                            self.compile_expression(ctx, right, instructions)?;
                            instructions.push(arith_op);
                            Self::emit_store_ident(ctx, name, instructions)
                        }
                        ExprKind::MemberAccess { target, field } => {
                            self.compile_expression(ctx, target, instructions)?;
                            instructions.push(OpCode::Dup);
                            let f_idx = self.add_str_constant(field);
                            instructions.push(OpCode::GetField(f_idx));
                            self.compile_expression(ctx, right, instructions)?;
                            instructions.push(arith_op);
                            instructions.push(OpCode::SetField(f_idx));
                            Ok(())
                        }
                        ExprKind::Index { target, index } => {
                            self.compile_expression(ctx, target, instructions)?;
                            self.compile_expression(ctx, index, instructions)?;
                            instructions.push(OpCode::Dup2);
                            instructions.push(OpCode::IndexGet);
                            self.compile_expression(ctx, right, instructions)?;
                            instructions.push(arith_op);
                            instructions.push(OpCode::IndexSet);
                            Ok(())
                        }
                        _ => Err(CodegenError::new(
                            "Invalid compound assignment target in bytecode compiler",
                        )),
                    }
                }
                BinaryOp::And => {
                    self.compile_expression(ctx, left, instructions)?;
                    instructions.push(OpCode::Dup);
                    let j_false = instructions.len();
                    instructions.push(OpCode::JumpIfFalse(0));
                    instructions.push(OpCode::Pop);
                    self.compile_expression(ctx, right, instructions)?;
                    let end_ip = instructions.len();
                    instructions[j_false] = OpCode::JumpIfFalse(end_ip);
                    Ok(())
                }
                BinaryOp::Or => {
                    self.compile_expression(ctx, left, instructions)?;
                    instructions.push(OpCode::Dup);
                    let j_true = instructions.len();
                    instructions.push(OpCode::JumpIfTrue(0));
                    instructions.push(OpCode::Pop);
                    self.compile_expression(ctx, right, instructions)?;
                    let end_ip = instructions.len();
                    instructions[j_true] = OpCode::JumpIfTrue(end_ip);
                    Ok(())
                }
                _ => {
                    self.compile_expression(ctx, left, instructions)?;
                    self.compile_expression(ctx, right, instructions)?;
                    let opc = match op {
                        BinaryOp::Add => OpCode::Add,
                        BinaryOp::Sub => OpCode::Sub,
                        BinaryOp::Mul => OpCode::Mul,
                        BinaryOp::Div => OpCode::Div,
                        BinaryOp::Rem => OpCode::Rem,
                        BinaryOp::BitAnd => OpCode::BitAnd,
                        BinaryOp::BitOr => OpCode::BitOr,
                        BinaryOp::BitXor => OpCode::BitXor,
                        BinaryOp::Shl => OpCode::Shl,
                        BinaryOp::Eq => OpCode::Equal,
                        BinaryOp::NotEq => OpCode::NotEqual,
                        BinaryOp::Lt => OpCode::LessThan,
                        BinaryOp::LtEq => OpCode::LessEqual,
                        BinaryOp::Gt => OpCode::GreaterThan,
                        BinaryOp::GtEq => OpCode::GreaterEqual,
                        BinaryOp::And
                        | BinaryOp::Or
                        | BinaryOp::Assign
                        | BinaryOp::AddAssign
                        | BinaryOp::SubAssign
                        | BinaryOp::MulAssign
                        | BinaryOp::DivAssign
                        | BinaryOp::RemAssign => unreachable!(),
                    };
                    instructions.push(opc);
                    Ok(())
                }
            },
            ExprKind::StructLit { name, fields } => {
                let mut fnames = Vec::with_capacity(fields.len());
                for (fname, fexpr) in fields {
                    fnames.push(fname.clone());
                    self.compile_expression(ctx, fexpr, instructions)?;
                }
                let tmpl_idx = self.get_or_add_struct_template(name.clone(), fnames);
                instructions.push(OpCode::AllocStruct(tmpl_idx));
                Ok(())
            }
            ExprKind::MemberAccess { target, field } => {
                self.compile_expression(ctx, target, instructions)?;
                let f_idx = self.add_str_constant(field);
                instructions.push(OpCode::GetField(f_idx));
                Ok(())
            }
            ExprKind::ArrayLit(elems) => {
                for elem in elems {
                    self.compile_expression(ctx, elem, instructions)?;
                }
                instructions.push(OpCode::AllocVec(elems.len() as u32));
                Ok(())
            }
            ExprKind::Index { target, index } => {
                self.compile_expression(ctx, target, instructions)?;
                self.compile_expression(ctx, index, instructions)?;
                instructions.push(OpCode::IndexGet);
                Ok(())
            }
            ExprKind::Range { start, end } => {
                self.compile_expression(ctx, start, instructions)?;
                self.compile_expression(ctx, end, instructions)?;
                instructions.push(OpCode::MakeRange);
                Ok(())
            }
            ExprKind::Closure { params, body, .. } => {
                let mut bound = HashSet::new();
                for p in params {
                    bound.insert(p.name.clone());
                }
                let mut free_vars = Vec::new();
                Self::collect_free_vars(body, &bound, &mut free_vars);
                let mut captures: Vec<String> = Vec::new();
                for v in free_vars {
                    if ctx.locals.contains_key(&v)
                        || ctx.actor_fields.as_ref().is_some_and(|m| m.contains_key(&v))
                    {
                        captures.push(v);
                    }
                }
                for cap in &captures {
                    self.emit_load_ident(ctx, cap, instructions)?;
                }

                let mut inner_ctx =
                    FnCompileCtx::new(None, ctx.repl_globals.clone(), false, 0);
                let mut qubit_param_slots = Vec::new();
                for p in params {
                    let slot = inner_ctx.alloc_local(p.name.clone());
                    if matches!(&p.ty, Some(Type::Named(n)) if n == "qubit") {
                        qubit_param_slots.push(slot);
                    }
                }
                for cap in &captures {
                    inner_ctx.alloc_local(cap.clone());
                }
                let mut body_insns = Vec::new();
                self.compile_expression(&mut inner_ctx, body, &mut body_insns)?;
                if !matches!(body_insns.last(), Some(OpCode::Return) | Some(OpCode::Ret)) {
                    body_insns.push(OpCode::Return);
                }
                let closure_idx = self.closures.len() as u32;
                self.closures.push(Arc::new(CompiledFunction {
                    name: format!("__closure_{}", closure_idx),
                    arity: params.len(),
                    instructions: body_insns,
                    num_locals: inner_ctx.next_slot as usize,
                    qubit_param_slots,
                }));
                instructions.push(OpCode::MakeClosure(closure_idx, captures.len() as u32));
                Ok(())
            }
            ExprKind::Try(inner) => {
                self.compile_expression(ctx, inner, instructions)?;
                instructions.push(OpCode::TryUnwrap);
                Ok(())
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                self.compile_expression(ctx, cond, instructions)?;
                let jump_if_false_idx = instructions.len();
                instructions.push(OpCode::JumpIfFalse(0));

                self.compile_block(ctx, then_branch, instructions, true)?;

                let jump_idx = instructions.len();
                instructions.push(OpCode::Jump(0));
                let else_start = instructions.len();
                instructions[jump_if_false_idx] = OpCode::JumpIfFalse(else_start);

                if let Some(eb) = else_branch {
                    self.compile_block(ctx, eb, instructions, true)?;
                } else {
                    let c_idx = self.add_constant(Value::Unit);
                    instructions.push(OpCode::LoadConst(c_idx));
                }
                let after_else = instructions.len();
                instructions[jump_idx] = OpCode::Jump(after_else);
                Ok(())
            }
            ExprKind::Block(blk) => self.compile_block(ctx, blk, instructions, true),
            ExprKind::Match { target, arms } => {
                let target_slot = ctx.alloc_temp();
                self.compile_expression(ctx, target, instructions)?;
                instructions.push(OpCode::StoreLocal(target_slot));

                let mut end_jumps = Vec::new();
                for arm in arms {
                    let saved_locals = ctx.locals.clone();
                    let mut fail_jumps = Vec::new();
                    self.compile_pattern_match(
                        ctx,
                        &arm.pattern,
                        target_slot,
                        &mut fail_jumps,
                        instructions,
                    )?;
                    self.compile_expression(ctx, &arm.body, instructions)?;
                    let end_j = instructions.len();
                    instructions.push(OpCode::Jump(0));
                    end_jumps.push(end_j);
                    let next_arm_ip = instructions.len();
                    for fj in fail_jumps {
                        instructions[fj] = OpCode::JumpIfFalse(next_arm_ip);
                    }
                    ctx.locals = saved_locals;
                }
                let trap_c = self.add_str_constant("Non-exhaustive match at runtime");
                instructions.push(OpCode::Trap(trap_c));
                let unit_c = self.add_constant(Value::Unit);
                instructions.push(OpCode::LoadConst(unit_c));

                let after_ip = instructions.len();
                for ej in end_jumps {
                    instructions[ej] = OpCode::Jump(after_ip);
                }
                Ok(())
            }
            ExprKind::Call { callee, args } => {
                // 1. MemberAccess (`cpu.cycles()`, `mem.reclaim()`, `mem.leaks()`, or `recv.method(args)`)
                if let ExprKind::MemberAccess { target, field } = &callee.kind {
                    if let Some(prim_name) = crate::primordial::resolve_callee_name(callee)
                        && let Some((prim_op, _)) = lookup_primordial(&prim_name)
                    {
                        for arg in args {
                            self.compile_expression(ctx, arg, instructions)?;
                        }
                        instructions.push(OpCode::Primordial(prim_op, args.len() as u32));
                        return Ok(());
                    }
                    self.compile_expression(ctx, target, instructions)?;
                    for arg in args {
                        self.compile_expression(ctx, arg, instructions)?;
                    }
                    let m_idx = self.add_str_constant(field);
                    instructions.push(OpCode::CallMethod(m_idx, args.len() as u32));
                    return Ok(());
                }

                // 2. Path (`Vec::new`, `Map::new`, `Option::Some`, `Result::Ok`, `Enum::Var`)
                if let ExprKind::Path(segs) = &callee.kind {
                    if segs.len() == 2 && segs[0] == "Vec" && segs[1] == "new" && args.is_empty() {
                        instructions.push(OpCode::AllocVec(0));
                        return Ok(());
                    }
                    if segs.len() == 2 && segs[0] == "Map" && segs[1] == "new" && args.is_empty() {
                        instructions.push(OpCode::AllocMap);
                        return Ok(());
                    }
                    let joined = segs.join("::");
                    if let Some(&fn_idx) = self.fn_indices.get(&joined) {
                        for arg in args {
                            self.compile_expression(ctx, arg, instructions)?;
                        }
                        instructions.push(OpCode::Call(fn_idx, args.len() as u32));
                        return Ok(());
                    }
                    if segs.len() >= 2 {
                        for arg in args {
                            self.compile_expression(ctx, arg, instructions)?;
                        }
                        let type_name = segs[..segs.len() - 1].join("::");
                        let variant = &segs[segs.len() - 1];
                        let t_idx = self.add_str_constant(&type_name);
                        let v_idx = self.add_str_constant(variant);
                        instructions.push(OpCode::MakeEnum(t_idx, v_idx, args.len() as u32));
                        return Ok(());
                    }
                }

                // 3. Ident call (local closure/fnref -> fn_indices -> HostOp -> BuiltinOp -> Primordial -> repl_globals)
                if let ExprKind::Ident(fn_name) = &callee.kind {
                    if let Some(&slot) = ctx.locals.get(fn_name) {
                        for arg in args {
                            self.compile_expression(ctx, arg, instructions)?;
                        }
                        if ctx.sync_repl_globals && slot < ctx.repl_prior_count {
                            instructions.push(OpCode::LoadGlobal(slot));
                        } else {
                            instructions.push(OpCode::LoadLocal(slot));
                        }
                        instructions.push(OpCode::CallValue(args.len() as u32));
                        return Ok(());
                    }
                    if let Some(ref fields) = ctx.actor_fields
                        && let Some(&fidx) = fields.get(fn_name)
                    {
                        for arg in args {
                            self.compile_expression(ctx, arg, instructions)?;
                        }
                        instructions.push(OpCode::LoadActorField(fidx));
                        instructions.push(OpCode::CallValue(args.len() as u32));
                        return Ok(());
                    }
                    if let Some(&fn_idx) = self.fn_indices.get(fn_name) {
                        for arg in args {
                            self.compile_expression(ctx, arg, instructions)?;
                        }
                        instructions.push(OpCode::Call(fn_idx, args.len() as u32));
                        return Ok(());
                    }
                    if let Some((host_op, _)) = lookup_host_op(fn_name) {
                        for arg in args {
                            self.compile_expression(ctx, arg, instructions)?;
                        }
                        instructions.push(OpCode::HostCall(host_op, args.len() as u32));
                        return Ok(());
                    }
                    if let Some(builtin_op) = lookup_builtin_op(fn_name) {
                        for arg in args {
                            self.compile_expression(ctx, arg, instructions)?;
                        }
                        instructions.push(OpCode::BuiltinCall(builtin_op, args.len() as u32));
                        return Ok(());
                    }
                    if let Some((prim_op, _)) = lookup_primordial(fn_name) {
                        for arg in args {
                            self.compile_expression(ctx, arg, instructions)?;
                        }
                        instructions.push(OpCode::Primordial(prim_op, args.len() as u32));
                        if prim_op == PrimordialOp::Lethes
                            && args.len() == 1
                            && let ExprKind::Ident(var_name) = &args[0].kind
                        {
                            if let Some(&slot) = ctx.locals.get(var_name) {
                                if ctx.sync_repl_globals && slot < ctx.repl_prior_count {
                                    let zero_c = self.add_constant(Value::Int(0));
                                    instructions.push(OpCode::LoadConst(zero_c));
                                    instructions.push(OpCode::StoreGlobal(slot));
                                }
                                instructions.push(OpCode::ZeroLocal(slot));
                            } else if let Some(ref fields) = ctx.actor_fields
                                && let Some(&fidx) = fields.get(var_name)
                            {
                                instructions.push(OpCode::ZeroActorField(fidx));
                            }
                        }
                        return Ok(());
                    }
                    if let Some(&gidx) = ctx.repl_globals.get(fn_name) {
                        for arg in args {
                            self.compile_expression(ctx, arg, instructions)?;
                        }
                        instructions.push(OpCode::LoadGlobal(gidx));
                        instructions.push(OpCode::CallValue(args.len() as u32));
                        return Ok(());
                    }
                    return Err(CodegenError::new(format!(
                        "Function call target not found: {:?}",
                        callee.kind
                    )));
                }

                // 4. General callable expression (e.g. `(|x| => x + 1)(41)` or `get_fn()(x)`)
                for arg in args {
                    self.compile_expression(ctx, arg, instructions)?;
                }
                self.compile_expression(ctx, callee, instructions)?;
                instructions.push(OpCode::CallValue(args.len() as u32));
                Ok(())
            }
            ExprKind::Spawn(target) => {
                let actor_name = match &target.kind {
                    ExprKind::Ident(n) => n.clone(),
                    ExprKind::Path(segs) => segs.last().cloned().unwrap_or_default(),
                    _ => {
                        return Err(CodegenError::new(format!(
                            "Invalid spawn target: {:?}",
                            target.kind
                        )));
                    }
                };
                let tidx = *self.actor_indices.get(&actor_name).ok_or_else(|| {
                    CodegenError::new(format!("Unknown actor '{}' in spawn", actor_name))
                })?;
                instructions.push(OpCode::SpawnActor(tidx));
                Ok(())
            }
            ExprKind::Send {
                target,
                msg,
                target_actor,
            } => {
                self.compile_expression(ctx, target, instructions)?;
                let target_tmpl = target_actor
                    .as_ref()
                    .and_then(|aname| self.actor_indices.get(aname))
                    .and_then(|&idx| self.actors.get(idx as usize));
                match &msg.kind {
                    ExprKind::Call { callee, args }
                        if matches!(&callee.kind, ExprKind::Ident(_)) =>
                    {
                        if let ExprKind::Ident(hname) = &callee.kind {
                            let is_handler = match target_tmpl {
                                Some(tmpl) => tmpl.handlers.iter().any(|h| h.name == *hname),
                                None => {
                                    !ctx.locals.contains_key(hname)
                                        && !ctx
                                            .actor_fields
                                            .as_ref()
                                            .is_some_and(|m| m.contains_key(hname))
                                        && !self.fn_indices.contains_key(hname)
                                        && lookup_host_op(hname).is_none()
                                        && lookup_builtin_op(hname).is_none()
                                        && lookup_primordial(hname).is_none()
                                        && !ctx.repl_globals.contains_key(hname)
                                        && self
                                            .actors
                                            .iter()
                                            .any(|a| a.handlers.iter().any(|h| h.name == *hname))
                                }
                            };
                            if is_handler {
                                for arg in args {
                                    self.compile_expression(ctx, arg, instructions)?;
                                }
                                let h_idx = self.add_str_constant(hname);
                                instructions.push(OpCode::SendMsg(h_idx, args.len() as u32));
                                return Ok(());
                            }
                        }
                        self.compile_expression(ctx, msg, instructions)?;
                        instructions.push(OpCode::SendMsg(u32::MAX, 1));
                        Ok(())
                    }
                    ExprKind::Ident(hname)
                        if !ctx.locals.contains_key(hname)
                            && !ctx
                                .actor_fields
                                .as_ref()
                                .is_some_and(|m| m.contains_key(hname))
                            && !ctx.repl_globals.contains_key(hname)
                            && match target_tmpl {
                                Some(tmpl) => tmpl
                                    .handlers
                                    .iter()
                                    .any(|h| h.name == *hname && h.arity == 0),
                                None => {
                                    !self.fn_indices.contains_key(hname)
                                        && lookup_primordial(hname).is_none()
                                }
                            } =>
                    {
                        let h_idx = self.add_str_constant(hname);
                        instructions.push(OpCode::SendMsg(h_idx, 0));
                        Ok(())
                    }
                    _ => {
                        self.compile_expression(ctx, msg, instructions)?;
                        instructions.push(OpCode::SendMsg(u32::MAX, 1));
                        Ok(())
                    }
                }
            }
        }
    }
}

pub fn compile_to_bytecode(typed: &TypedProgram) -> Result<BytecodeModule, CodegenError> {
    let compiler = Compiler::new();
    compiler.compile(typed)
}

pub fn compile_to_bytecode_with_entry(
    typed: &TypedProgram,
    entry_override: Option<&str>,
) -> Result<BytecodeModule, CodegenError> {
    let compiler = Compiler::new();
    compiler.compile_with_entry(typed, entry_override)
}

pub fn compile_to_bytecode_with_entry_and_globals(
    typed: &TypedProgram,
    entry_override: Option<&str>,
    prior_binding_names: &[String],
) -> Result<BytecodeModule, CodegenError> {
    let compiler = Compiler::new();
    compiler.compile_with_entry_and_globals(typed, entry_override, prior_binding_names)
}

// ============================================================================
// VM Runtime Structures, Actors, Qubits, Capabilities, & Delta History
// ============================================================================

#[derive(Debug, Clone)]
enum FrameCode {
    ModuleFn {
        idx: usize,
        module: Option<Arc<BytecodeModule>>,
    },
    Closure {
        func: Arc<CompiledFunction>,
        module: Option<Arc<BytecodeModule>>,
    },
}

#[derive(Debug, Clone)]
pub struct CallFrame {
    code: FrameCode,
    ip: usize,
    base_pointer: usize,
    actor_id: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QubitPhase {
    Superposition { seed: u64 },
    Initialized(bool),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QubitEntry {
    pub phase: QubitPhase,
    pub collapsed: Option<bool>,
    pub scrubbed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapEntry {
    pub kind: CapKind,
    pub scrubbed: bool,
}

#[derive(Debug, Clone)]
pub struct ActorMessage {
    pub fn_idx: Option<u32>,
    pub args: Vec<VmValue>,
}

#[derive(Debug, Clone)]
pub struct ActorInstance {
    pub template_idx: usize,
    pub fields: Vec<VmValue>,
    pub mailbox: VecDeque<ActorMessage>,
    pub queued: bool,
    pub dead: bool,
}

#[derive(Debug, Clone)]
enum StackDelta {
    None,
    Push1,
    Pop1(VmValue),
    Pop1Push1(VmValue),
    Pop2Push1(VmValue, VmValue),
    Pop3Push1(VmValue, VmValue, VmValue),
    PopManyPush1(Vec<VmValue>),
    Pop1PushMany(VmValue, usize),
    RestoreLen(usize),
}

#[derive(Debug, Clone)]
enum SideDelta {
    None,
    LocalWrite {
        abs_idx: usize,
        prev: VmValue,
        prev_stack_len: usize,
    },
    GlobalWrite {
        idx: usize,
        prev: VmValue,
        prev_len: usize,
    },
    FramePush {
        prev_stack_len: usize,
        restored_slot: Option<(usize, VmValue)>,
    },
    FramePop {
        frame: CallFrame,
        saved_tail: Vec<VmValue>,
        prev_last_locals: Option<Vec<VmValue>>,
        prev_entry_ret: Option<VmValue>,
    },
    HeapTruncate(usize),
    StructFieldSet {
        id: HeapId,
        field: String,
        prev: Option<VmValue>,
    },
    VecPush {
        id: HeapId,
    },
    VecPop {
        id: HeapId,
        popped: VmValue,
    },
    VecSet {
        id: HeapId,
        idx: usize,
        prev: VmValue,
    },
    MapInsert {
        id: HeapId,
        key: MapKey,
        prev: Option<VmValue>,
    },
    QubitAlloc {
        prev_live: usize,
    },
    QubitCollapse {
        id: u64,
        prev_live: usize,
    },
    QubitScrub {
        id: u64,
        prev_scrubbed: bool,
        prev_live: usize,
    },
    CapAlloc {
        prev_live: usize,
        pushed_frame_cap: bool,
    },
    CapScrub {
        id: u64,
        prev_scrubbed: bool,
        prev_live: usize,
        removed_frame_cap: Option<(usize, usize, u64)>,
    },
    ActorSpawn {
        prev_actors_len: usize,
    },
    ActorSend {
        aid: usize,
        prev_queued: bool,
        pushed_ready: bool,
    },
    ActorFieldSet {
        aid: usize,
        idx: usize,
        prev: VmValue,
    },
    ActorDispatch {
        prev_active: Option<usize>,
        dispatched_aid: usize,
        msg: ActorMessage,
        prev_queued: bool,
        prev_stack_len: usize,
    },
    ActorFinish {
        prev_active: Option<usize>,
        requeued_aid: Option<(usize, bool)>,
    },
    ActorBodylessPop {
        aid: usize,
        msg: Option<ActorMessage>,
        prev_queued: bool,
        requeued: bool,
    },
    Multi(Vec<SideDelta>),
}

#[derive(Debug, Clone)]
struct StepDelta {
    prev_ip: usize,
    stack: StackDelta,
    side: SideDelta,
}

pub struct Vm<'a> {
    module: &'a BytecodeModule,
    shared_module: Option<Arc<BytecodeModule>>,
    fn_indices: HashMap<String, usize>,
    global_name_indices: HashMap<String, usize>,
    stack: Vec<VmValue>,
    frames: Vec<CallFrame>,
    history: Vec<StepDelta>,
    heap: Vec<HeapObject>,
    globals: Vec<VmValue>,
    pub cycle_count: u64,
    next_qubit_id: u64,
    collapsed_qubits: Vec<u64>,
    qubits: Vec<QubitEntry>,
    quantum_seed: u64,
    caps: Vec<CapEntry>,
    frame_cap_slots: Vec<(usize, u64)>,
    live_linear_count: usize,
    actors: Vec<ActorInstance>,
    ready_actors: VecDeque<usize>,
    active_actor: Option<usize>,
    entry_return_value: Option<VmValue>,
    initial_locals: Vec<VmValue>,
    last_locals: Vec<VmValue>,
    script_args: Vec<String>,
    tcp_streams: HashMap<i64, TcpStream>,
    tcp_listeners: HashMap<i64, TcpListener>,
    next_net_handle: i64,
    captured_stdout: Option<String>,
}

impl<'a> Vm<'a> {
    pub fn new(module: &'a BytecodeModule) -> Self {
        let mut fn_indices = HashMap::with_capacity(module.functions.len());
        for (idx, f) in module.functions.iter().enumerate() {
            fn_indices.insert(f.name.clone(), idx);
        }
        let mut global_name_indices = HashMap::with_capacity(module.repl_global_names.len());
        for (idx, name) in module.repl_global_names.iter().enumerate() {
            global_name_indices.insert(name.clone(), idx);
        }
        Self {
            module,
            shared_module: None,
            fn_indices,
            global_name_indices,
            stack: Vec::with_capacity(1024),
            frames: Vec::with_capacity(64),
            history: Vec::new(),
            heap: Vec::new(),
            globals: Vec::new(),
            cycle_count: 0,
            next_qubit_id: 0,
            collapsed_qubits: Vec::new(),
            qubits: Vec::new(),
            quantum_seed: 0,
            caps: Vec::new(),
            frame_cap_slots: Vec::new(),
            live_linear_count: 0,
            actors: Vec::new(),
            ready_actors: VecDeque::new(),
            active_actor: None,
            entry_return_value: None,
            initial_locals: Vec::new(),
            last_locals: Vec::new(),
            script_args: Vec::new(),
            tcp_streams: HashMap::new(),
            tcp_listeners: HashMap::new(),
            next_net_handle: 1,
            captured_stdout: None,
        }
    }

    pub fn set_shared_module(&mut self, module: Arc<BytecodeModule>) {
        self.shared_module = Some(module);
    }

    pub fn set_capture_stdout(&mut self, capture: bool) {
        self.captured_stdout = if capture { Some(String::new()) } else { None };
    }

    pub fn take_captured_stdout(&mut self) -> String {
        self.captured_stdout.take().unwrap_or_default()
    }

    fn current_frame_module(&self) -> &BytecodeModule {
        self.frames
            .last()
            .and_then(|f| match &f.code {
                FrameCode::ModuleFn { module, .. } | FrameCode::Closure { module, .. } => {
                    module.as_deref()
                }
            })
            .unwrap_or(self.module)
    }

    fn current_origin_module(&self) -> Option<Arc<BytecodeModule>> {
        if let Some(frame) = self.frames.last() {
            match &frame.code {
                FrameCode::ModuleFn {
                    module: Some(m), ..
                }
                | FrameCode::Closure {
                    module: Some(m), ..
                } => return Some(Arc::clone(m)),
                _ => {}
            }
        }
        self.shared_module.as_ref().map(Arc::clone)
    }

    pub fn set_script_args(&mut self, args: Vec<String>) {
        self.script_args = args;
    }

    pub fn set_quantum_seed(&mut self, seed: u64) {
        self.quantum_seed = seed;
    }

    pub fn set_heap(&mut self, heap: Vec<HeapObject>) {
        self.heap = heap;
    }

    pub fn take_heap(&mut self) -> Vec<HeapObject> {
        std::mem::take(&mut self.heap)
    }

    pub fn set_globals(&mut self, globals: Vec<VmValue>) {
        self.globals = globals;
    }

    pub fn take_globals(&mut self) -> Vec<VmValue> {
        std::mem::take(&mut self.globals)
    }

    pub fn set_actors(&mut self, actors: Vec<ActorInstance>) {
        self.actors = actors;
    }

    pub fn take_actors(&mut self) -> Vec<ActorInstance> {
        std::mem::take(&mut self.actors)
    }

    pub fn set_global_names(&mut self, names: &[String]) {
        self.global_name_indices.clear();
        for (idx, name) in names.iter().enumerate() {
            self.global_name_indices.insert(name.clone(), idx);
        }
    }

    fn resolve_global_slot(&self, idx: u32) -> Result<usize, VmError> {
        let frame_mod = self.current_frame_module();
        if !std::ptr::eq(frame_mod, self.module)
            && let Some(name) = frame_mod.repl_global_names.get(idx as usize)
        {
            return self.global_name_indices.get(name).copied().ok_or_else(|| {
                VmError::new(format!(
                    "Global '{}' (from prior turn slot #{}) is no longer bound",
                    name, idx
                ))
            });
        }
        Ok(idx as usize)
    }

    pub fn set_quantum_state(&mut self, next_qubit_id: u64, collapsed_qubits: Vec<u64>) {
        self.next_qubit_id = next_qubit_id;
        self.collapsed_qubits = collapsed_qubits;
        self.qubits.clear();
        for qid in 0..next_qubit_id {
            let is_collapsed = self.collapsed_qubits.contains(&qid);
            self.qubits.push(QubitEntry {
                phase: QubitPhase::Superposition {
                    seed: self.quantum_seed,
                },
                collapsed: if is_collapsed { Some(true) } else { None },
                scrubbed: false,
            });
        }
    }

    pub fn quantum_state(&self) -> (u64, &[u64]) {
        (self.next_qubit_id, &self.collapsed_qubits)
    }

    fn ensure_qubit_entry(&mut self, id: u64, state: Option<bool>) {
        while (self.qubits.len() as u64) <= id {
            let cur_id = self.qubits.len() as u64;
            let is_collapsed = self.collapsed_qubits.contains(&cur_id);
            self.qubits.push(QubitEntry {
                phase: QubitPhase::Superposition {
                    seed: self.quantum_seed,
                },
                collapsed: if is_collapsed { Some(true) } else { None },
                scrubbed: false,
            });
        }
        let entry = &mut self.qubits[id as usize];
        entry.phase = match state {
            Some(b) => QubitPhase::Initialized(b),
            None => QubitPhase::Superposition {
                seed: self.quantum_seed,
            },
        };
    }

    pub fn init_entry(&mut self) -> Result<(), VmError> {
        let entry = self
            .module
            .entry_point
            .ok_or_else(|| VmError::new("No entry point in bytecode module"))?;

        let entry_fn = &self.module.functions[entry];
        self.stack.clear();
        self.frames.clear();
        self.history.clear();
        self.ready_actors.clear();
        self.active_actor = None;
        self.entry_return_value = None;
        self.frame_cap_slots.clear();
        self.last_locals.clear();
        self.live_linear_count = 0;

        for i in 0..entry_fn.num_locals {
            if i < self.initial_locals.len() {
                let val = self.initial_locals[i].clone();
                if let VmValue::Qubit { id, state } = val {
                    self.ensure_qubit_entry(id, state);
                    if id >= self.next_qubit_id {
                        self.next_qubit_id = id + 1;
                    }
                    let e = &self.qubits[id as usize];
                    if e.collapsed.is_none() && !e.scrubbed {
                        self.live_linear_count += 1;
                    }
                }
                self.stack.push(val);
            } else if entry_fn.qubit_param_slots.contains(&(i as u32)) {
                let id = self.next_qubit_id;
                self.next_qubit_id += 1;
                self.ensure_qubit_entry(id, Some(true));
                self.live_linear_count += 1;
                self.stack.push(VmValue::Qubit {
                    id,
                    state: Some(true),
                });
            } else {
                self.stack.push(VmValue::Unit);
            }
        }

        self.frames.push(CallFrame {
            code: FrameCode::ModuleFn {
                idx: entry,
                module: None,
            },
            ip: 0,
            base_pointer: 0,
            actor_id: None,
        });

        Ok(())
    }

    pub fn get_stack(&self) -> &[VmValue] {
        &self.stack
    }

    pub fn get_current_ip(&self) -> usize {
        self.frames.last().map(|f| f.ip).unwrap_or(0)
    }

    fn frame_fn<'b>(&'b self, frame: &'b CallFrame) -> &'b CompiledFunction {
        match &frame.code {
            FrameCode::ModuleFn { idx, module } => {
                &module.as_deref().unwrap_or(self.module).functions[*idx]
            }
            FrameCode::Closure { func, .. } => func.as_ref(),
        }
    }

    fn undo_side_delta(&mut self, side: SideDelta) {
        match side {
            SideDelta::None => {}
            SideDelta::LocalWrite {
                abs_idx,
                prev,
                prev_stack_len,
            } => {
                if abs_idx < self.stack.len() {
                    self.stack[abs_idx] = prev;
                }
                self.stack.truncate(prev_stack_len);
            }
            SideDelta::GlobalWrite { idx, prev, prev_len } => {
                if idx < self.globals.len() {
                    self.globals[idx] = prev;
                }
                self.globals.truncate(prev_len);
            }
            SideDelta::FramePush {
                prev_stack_len,
                restored_slot,
            } => {
                self.frames.pop();
                if let Some((idx, val)) = restored_slot {
                    self.stack.truncate(prev_stack_len.saturating_sub(1));
                    let insert_at = idx.min(self.stack.len());
                    self.stack.insert(insert_at, val);
                } else {
                    self.stack.truncate(prev_stack_len);
                }
            }
            SideDelta::FramePop {
                frame,
                saved_tail,
                prev_last_locals,
                prev_entry_ret,
            } => {
                self.stack.truncate(frame.base_pointer);
                self.stack.extend(saved_tail);
                self.frames.push(frame);
                if let Some(prev_ll) = prev_last_locals {
                    self.last_locals = prev_ll;
                }
                self.entry_return_value = prev_entry_ret;
            }
            SideDelta::HeapTruncate(prev_len) => {
                self.heap.truncate(prev_len);
            }
            SideDelta::StructFieldSet { id, field, prev } => {
                if let Some(HeapObject::Struct { fields, .. }) = self.heap.get_mut(id) {
                    match prev {
                        Some(v) => {
                            fields.insert(field, v);
                        }
                        None => {
                            fields.remove(&field);
                        }
                    }
                }
            }
            SideDelta::VecPush { id } => {
                if let Some(HeapObject::Vec(items)) = self.heap.get_mut(id) {
                    items.pop();
                }
            }
            SideDelta::VecPop { id, popped } => {
                if let Some(HeapObject::Vec(items)) = self.heap.get_mut(id) {
                    items.push(popped);
                }
            }
            SideDelta::VecSet { id, idx, prev } => {
                if let Some(HeapObject::Vec(items)) = self.heap.get_mut(id)
                    && idx < items.len()
                {
                    items[idx] = prev;
                }
            }
            SideDelta::MapInsert { id, key, prev } => {
                if let Some(HeapObject::Map(map)) = self.heap.get_mut(id) {
                    match prev {
                        Some(v) => {
                            map.insert(key, v);
                        }
                        None => {
                            map.remove(&key);
                        }
                    }
                }
            }
            SideDelta::QubitAlloc { prev_live } => {
                self.qubits.pop();
                self.next_qubit_id = self.qubits.len() as u64;
                self.live_linear_count = prev_live;
            }
            SideDelta::QubitCollapse { id, prev_live } => {
                self.collapsed_qubits.pop();
                if let Some(entry) = self.qubits.get_mut(id as usize) {
                    entry.collapsed = None;
                }
                self.live_linear_count = prev_live;
            }
            SideDelta::QubitScrub {
                id,
                prev_scrubbed,
                prev_live,
            } => {
                if let Some(entry) = self.qubits.get_mut(id as usize) {
                    entry.scrubbed = prev_scrubbed;
                }
                self.live_linear_count = prev_live;
            }
            SideDelta::CapAlloc {
                prev_live,
                pushed_frame_cap,
            } => {
                if pushed_frame_cap {
                    self.frame_cap_slots.pop();
                }
                self.caps.pop();
                self.live_linear_count = prev_live;
            }
            SideDelta::CapScrub {
                id,
                prev_scrubbed,
                prev_live,
                removed_frame_cap,
            } => {
                if let Some(entry) = self.caps.get_mut(id as usize) {
                    entry.scrubbed = prev_scrubbed;
                }
                if let Some((pos, depth, cid)) = removed_frame_cap {
                    let insert_pos = pos.min(self.frame_cap_slots.len());
                    self.frame_cap_slots.insert(insert_pos, (depth, cid));
                }
                self.live_linear_count = prev_live;
            }
            SideDelta::ActorSpawn { prev_actors_len } => {
                self.actors.truncate(prev_actors_len);
            }
            SideDelta::ActorSend {
                aid,
                prev_queued,
                pushed_ready,
            } => {
                if let Some(actor) = self.actors.get_mut(aid) {
                    actor.mailbox.pop_back();
                    actor.queued = prev_queued;
                }
                if pushed_ready {
                    self.ready_actors.pop_back();
                }
            }
            SideDelta::ActorFieldSet { aid, idx, prev } => {
                if let Some(actor) = self.actors.get_mut(aid)
                    && idx < actor.fields.len()
                {
                    actor.fields[idx] = prev;
                }
            }
            SideDelta::ActorDispatch {
                prev_active,
                dispatched_aid,
                msg,
                prev_queued,
                prev_stack_len,
            } => {
                self.frames.pop();
                self.stack.truncate(prev_stack_len);
                self.active_actor = prev_active;
                if let Some(actor) = self.actors.get_mut(dispatched_aid) {
                    actor.mailbox.push_front(msg);
                    actor.queued = prev_queued;
                }
                if prev_queued {
                    self.ready_actors.push_front(dispatched_aid);
                }
            }
            SideDelta::ActorFinish {
                prev_active,
                requeued_aid,
            } => {
                self.active_actor = prev_active;
                if let Some((aid, prev_queued)) = requeued_aid {
                    if let Some(actor) = self.actors.get_mut(aid) {
                        actor.queued = prev_queued;
                    }
                    self.ready_actors.pop_back();
                }
            }
            SideDelta::ActorBodylessPop {
                aid,
                msg,
                prev_queued,
                requeued,
            } => {
                if requeued {
                    self.ready_actors.pop_back();
                }
                if let Some(actor) = self.actors.get_mut(aid) {
                    if let Some(m) = msg {
                        actor.mailbox.push_front(m);
                    }
                    actor.queued = prev_queued;
                }
                if prev_queued {
                    self.ready_actors.push_front(aid);
                }
            }
            SideDelta::Multi(items) => {
                for item in items.into_iter().rev() {
                    self.undo_side_delta(item);
                }
            }
        }
    }

    pub fn step_back(&mut self) -> Result<(), VmError> {
        let delta = self.history.pop().ok_or_else(|| {
            VmError::new("Cannot step back: history is empty (at genesis state)")
        })?;
        self.cycle_count = self.cycle_count.wrapping_sub(1);

        let side_restored_stack = matches!(
            &delta.side,
            SideDelta::FramePush { .. }
                | SideDelta::FramePop { .. }
                | SideDelta::ActorDispatch { .. }
        );
        self.undo_side_delta(delta.side);

        if !side_restored_stack {
            match delta.stack {
                StackDelta::None => {}
                StackDelta::Push1 => {
                    self.stack.pop();
                }
                StackDelta::Pop1(v) => {
                    self.stack.push(v);
                }
                StackDelta::Pop1Push1(v) => {
                    self.stack.pop();
                    self.stack.push(v);
                }
                StackDelta::Pop2Push1(a, b) => {
                    self.stack.pop();
                    self.stack.push(a);
                    self.stack.push(b);
                }
                StackDelta::Pop3Push1(a, b, c) => {
                    self.stack.pop();
                    self.stack.push(a);
                    self.stack.push(b);
                    self.stack.push(c);
                }
                StackDelta::PopManyPush1(popped) => {
                    self.stack.pop();
                    self.stack.extend(popped);
                }
                StackDelta::Pop1PushMany(v, pushed) => {
                    let new_len = self.stack.len().saturating_sub(pushed);
                    self.stack.truncate(new_len);
                    self.stack.push(v);
                }
                StackDelta::RestoreLen(len) => {
                    self.stack.truncate(len);
                }
            }
        }

        if let Some(f) = self.frames.last_mut() {
            f.ip = delta.prev_ip;
        }
        Ok(())
    }

    fn values_equal(heap: &[HeapObject], a: &VmValue, b: &VmValue) -> bool {
        let mut visited: HashSet<(usize, usize)> = HashSet::new();
        let mut worklist: Vec<(&VmValue, &VmValue)> = vec![(a, b)];
        while let Some((lhs, rhs)) = worklist.pop() {
            match (lhs, rhs) {
                (VmValue::Int(x), VmValue::Int(y)) => {
                    if x != y {
                        return false;
                    }
                }
                (VmValue::Float(x), VmValue::Float(y)) => {
                    if x != y {
                        return false;
                    }
                }
                (VmValue::Bool(x), VmValue::Bool(y)) => {
                    if x != y {
                        return false;
                    }
                }
                (VmValue::Str(x), VmValue::Str(y)) => {
                    if x != y {
                        return false;
                    }
                }
                (VmValue::Unit, VmValue::Unit) => {}
                (VmValue::Qubit { id: i1, state: s1 }, VmValue::Qubit { id: i2, state: s2 }) => {
                    if i1 != i2 || s1 != s2 {
                        return false;
                    }
                }
                (VmValue::Cap { id: i1, kind: k1 }, VmValue::Cap { id: i2, kind: k2 }) => {
                    if i1 != i2 || k1 != k2 {
                        return false;
                    }
                }
                (VmValue::ActorId(x), VmValue::ActorId(y)) => {
                    if x != y {
                        return false;
                    }
                }
                (
                    VmValue::Range { start: s1, end: e1 },
                    VmValue::Range { start: s2, end: e2 },
                ) => {
                    if s1 != s2 || e1 != e2 {
                        return false;
                    }
                }
                (VmValue::FnRef(x), VmValue::FnRef(y)) => {
                    if x != y {
                        return false;
                    }
                }
                (VmValue::Json(x), VmValue::Json(y)) => {
                    if x != y {
                        return false;
                    }
                }
                (
                    VmValue::Enum {
                        type_name: t1,
                        variant: v1,
                        payload: p1,
                    },
                    VmValue::Enum {
                        type_name: t2,
                        variant: v2,
                        payload: p2,
                    },
                ) => {
                    if t1 != t2 || v1 != v2 || p1.len() != p2.len() {
                        return false;
                    }
                    for (x, y) in p1.iter().zip(p2.iter()) {
                        worklist.push((x, y));
                    }
                }
                (VmValue::Struct(id1), VmValue::Struct(id2)) => {
                    if id1 == id2 || !visited.insert((*id1, *id2)) {
                        continue;
                    }
                    match (heap.get(*id1), heap.get(*id2)) {
                        (
                            Some(HeapObject::Struct {
                                type_name: t1,
                                fields: f1,
                            }),
                            Some(HeapObject::Struct {
                                type_name: t2,
                                fields: f2,
                            }),
                        ) => {
                            if t1 != t2 || f1.len() != f2.len() {
                                return false;
                            }
                            for (k, v1) in f1 {
                                let Some(v2) = f2.get(k) else {
                                    return false;
                                };
                                worklist.push((v1, v2));
                            }
                        }
                        _ => return false,
                    }
                }
                (VmValue::Vec(id1), VmValue::Vec(id2)) => {
                    if id1 == id2 || !visited.insert((*id1, *id2)) {
                        continue;
                    }
                    match (heap.get(*id1), heap.get(*id2)) {
                        (Some(HeapObject::Vec(v1)), Some(HeapObject::Vec(v2))) => {
                            if v1.len() != v2.len() {
                                return false;
                            }
                            for (x, y) in v1.iter().zip(v2.iter()) {
                                worklist.push((x, y));
                            }
                        }
                        _ => return false,
                    }
                }
                (VmValue::Map(id1), VmValue::Map(id2)) => {
                    if id1 == id2 || !visited.insert((*id1, *id2)) {
                        continue;
                    }
                    match (heap.get(*id1), heap.get(*id2)) {
                        (Some(HeapObject::Map(m1)), Some(HeapObject::Map(m2))) => {
                            if m1.len() != m2.len() {
                                return false;
                            }
                            for (k, v1) in m1 {
                                let Some(v2) = m2.get(k) else {
                                    return false;
                                };
                                worklist.push((v1, v2));
                            }
                        }
                        _ => return false,
                    }
                }
                (
                    VmValue::Closure {
                        func: f1,
                        captures: c1,
                        ..
                    },
                    VmValue::Closure {
                        func: f2,
                        captures: c2,
                        ..
                    },
                ) => {
                    if !Arc::ptr_eq(f1, f2) || c1.len() != c2.len() {
                        return false;
                    }
                    for (x, y) in c1.iter().zip(c2.iter()) {
                        worklist.push((x, y));
                    }
                }
                _ => return false,
            }
        }
        true
    }

    fn to_map_key(val: &VmValue) -> Result<MapKey, VmError> {
        match val {
            VmValue::Int(i) => Ok(MapKey::Int(*i)),
            VmValue::Bool(b) => Ok(MapKey::Bool(*b)),
            VmValue::Str(s) => Ok(MapKey::Str(s.clone())),
            VmValue::Unit => Ok(MapKey::Unit),
            other => Err(VmError::new(format!(
                "Unsupported Map key type: {:?}",
                other
            ))),
        }
    }

    fn scrub_value_in_place(
        &mut self,
        val: &VmValue,
        side_deltas: &mut Vec<SideDelta>,
        visited: &mut HashSet<HeapId>,
    ) {
        match val {
            VmValue::Qubit { id, .. } => {
                if let Some(entry) = self.qubits.get_mut(*id as usize) {
                    let prev_scrubbed = entry.scrubbed;
                    let prev_live = self.live_linear_count;
                    if !entry.scrubbed {
                        entry.scrubbed = true;
                        if entry.collapsed.is_none() && self.live_linear_count > 0 {
                            self.live_linear_count -= 1;
                        }
                        side_deltas.push(SideDelta::QubitScrub {
                            id: *id,
                            prev_scrubbed,
                            prev_live,
                        });
                    }
                }
            }
            VmValue::Cap { id, .. } => {
                if let Some(entry) = self.caps.get_mut(*id as usize) {
                    let prev_scrubbed = entry.scrubbed;
                    let prev_live = self.live_linear_count;
                    if !entry.scrubbed {
                        entry.scrubbed = true;
                        if self.live_linear_count > 0 {
                            self.live_linear_count -= 1;
                        }
                        let removed_frame_cap = self
                            .frame_cap_slots
                            .iter()
                            .position(|(_, cid)| cid == id)
                            .map(|pos| {
                                let (d, c) = self.frame_cap_slots.remove(pos);
                                (pos, d, c)
                            });
                        side_deltas.push(SideDelta::CapScrub {
                            id: *id,
                            prev_scrubbed,
                            prev_live,
                            removed_frame_cap,
                        });
                    }
                }
            }
            VmValue::Enum { payload, .. } => {
                for elem in payload {
                    self.scrub_value_in_place(elem, side_deltas, visited);
                }
            }
            VmValue::Closure { captures, .. } => {
                for cap in captures {
                    self.scrub_value_in_place(cap, side_deltas, visited);
                }
            }
            VmValue::Vec(hid) => {
                if !visited.insert(*hid) {
                    return;
                }
                if let Some(HeapObject::Vec(items)) = self.heap.get(*hid).cloned() {
                    for (idx, item) in items.iter().enumerate() {
                        self.scrub_value_in_place(item, side_deltas, visited);
                        if let Some(HeapObject::Vec(vec_mut)) = self.heap.get_mut(*hid) {
                            let prev = std::mem::replace(&mut vec_mut[idx], VmValue::Int(0));
                            side_deltas.push(SideDelta::VecSet {
                                id: *hid,
                                idx,
                                prev,
                            });
                        }
                    }
                }
            }
            VmValue::Struct(hid) => {
                if !visited.insert(*hid) {
                    return;
                }
                if let Some(HeapObject::Struct { fields, .. }) = self.heap.get(*hid).cloned() {
                    for (k, v) in fields {
                        self.scrub_value_in_place(&v, side_deltas, visited);
                        if let Some(HeapObject::Struct { fields: fmap, .. }) =
                            self.heap.get_mut(*hid)
                        {
                            let prev = fmap.insert(k.clone(), VmValue::Int(0));
                            side_deltas.push(SideDelta::StructFieldSet {
                                id: *hid,
                                field: k,
                                prev,
                            });
                        }
                    }
                }
            }
            VmValue::Map(hid) => {
                if !visited.insert(*hid) {
                    return;
                }
                if let Some(HeapObject::Map(map)) = self.heap.get(*hid).cloned() {
                    for (k, v) in map {
                        self.scrub_value_in_place(&v, side_deltas, visited);
                        if let Some(HeapObject::Map(mmap)) = self.heap.get_mut(*hid) {
                            let prev = mmap.insert(k.clone(), VmValue::Int(0));
                            side_deltas.push(SideDelta::MapInsert {
                                id: *hid,
                                key: k,
                                prev,
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn auto_scrub_frame_caps(&mut self, frame_depth: usize, side_deltas: &mut Vec<SideDelta>) {
        while let Some(&(d, cid)) = self.frame_cap_slots.last() {
            if d != frame_depth {
                break;
            }
            let pos = self.frame_cap_slots.len() - 1;
            self.frame_cap_slots.pop();
            if let Some(entry) = self.caps.get_mut(cid as usize) {
                let prev_scrubbed = entry.scrubbed;
                let prev_live = self.live_linear_count;
                if !entry.scrubbed {
                    entry.scrubbed = true;
                    if self.live_linear_count > 0 {
                        self.live_linear_count -= 1;
                    }
                }
                side_deltas.push(SideDelta::CapScrub {
                    id: cid,
                    prev_scrubbed,
                    prev_live,
                    removed_frame_cap: Some((pos, d, cid)),
                });
            }
        }
    }

    fn finish_frame_and_dispatch_actor(
        &mut self,
        prev_ip: usize,
        ret_val: VmValue,
        push_ret_to_saved_tail: bool,
    ) -> Result<Option<VmValue>, VmError> {
        let cur_depth = self.frames.len();
        let mut all_sides = Vec::new();
        self.auto_scrub_frame_caps(cur_depth, &mut all_sides);

        let finished_frame = self.frames.pop().unwrap();
        let saved_tail = {
            let mut v = self.stack[finished_frame.base_pointer..].to_vec();
            if push_ret_to_saved_tail {
                v.push(ret_val.clone());
            }
            v
        };

        let prev_last_locals = if self.frames.is_empty() && finished_frame.actor_id.is_none() {
            let num_locals = self.frame_fn(&finished_frame).num_locals;
            let start = finished_frame.base_pointer;
            let end = (start + num_locals).min(self.stack.len());
            let old = self.last_locals.clone();
            if start <= end {
                self.last_locals = self.stack[start..end].to_vec();
            }
            Some(old)
        } else {
            None
        };

        let prev_entry_ret = self.entry_return_value.clone();

        self.stack.truncate(finished_frame.base_pointer);
        self.stack.push(ret_val.clone());

        let finished_actor_id = finished_frame.actor_id;
        all_sides.push(SideDelta::FramePop {
            frame: finished_frame,
            saved_tail,
            prev_last_locals,
            prev_entry_ret,
        });

        if self.frames.is_empty() {
            if let Some(aid) = finished_actor_id {
                let _ = self.stack.pop(); // discard handler Unit return
                let prev_active = self.active_actor;
                self.active_actor = None;
                let mut requeued_aid = None;
                if let Some(actor) = self.actors.get_mut(aid)
                    && !actor.mailbox.is_empty()
                    && !actor.queued
                    && !actor.dead
                {
                    let pq = actor.queued;
                    actor.queued = true;
                    self.ready_actors.push_back(aid);
                    requeued_aid = Some((aid, pq));
                }
                all_sides.push(SideDelta::ActorFinish {
                    prev_active,
                    requeued_aid,
                });
            } else {
                self.entry_return_value = Some(self.stack.pop().unwrap_or(VmValue::Unit));
            }

            // Dispatch next ready actor if any
            while let Some(next_aid) = self.ready_actors.pop_front() {
                let prev_queued = self.actors[next_aid].queued;
                self.actors[next_aid].queued = false;
                if let Some(msg) = self.actors[next_aid].mailbox.pop_front() {
                    if let Some(fn_idx) = msg.fn_idx {
                        let prev_active = self.active_actor;
                        let prev_stack_len = self.stack.len();
                        self.active_actor = Some(next_aid);
                        let base_pointer = self.stack.len();
                        let handler_fn = &self.module.functions[fn_idx as usize];
                        for arg in &msg.args {
                            self.stack.push(arg.clone());
                        }
                        while self.stack.len() - base_pointer < handler_fn.num_locals {
                            self.stack.push(VmValue::Unit);
                        }
                        self.frames.push(CallFrame {
                            code: FrameCode::ModuleFn {
                                idx: fn_idx as usize,
                                module: None,
                            },
                            ip: 0,
                            base_pointer,
                            actor_id: Some(next_aid),
                        });
                        all_sides.push(SideDelta::ActorDispatch {
                            prev_active,
                            dispatched_aid: next_aid,
                            msg,
                            prev_queued,
                            prev_stack_len,
                        });
                        break;
                    } else {
                        let mut scrub_visited = HashSet::new();
                        for arg in &msg.args {
                            self.scrub_value_in_place(arg, &mut all_sides, &mut scrub_visited);
                        }
                        let requeued = !self.actors[next_aid].mailbox.is_empty();
                        if requeued {
                            self.actors[next_aid].queued = true;
                            self.ready_actors.push_back(next_aid);
                        }
                        all_sides.push(SideDelta::ActorBodylessPop {
                            aid: next_aid,
                            msg: Some(msg),
                            prev_queued,
                            requeued,
                        });
                    }
                } else {
                    all_sides.push(SideDelta::ActorBodylessPop {
                        aid: next_aid,
                        msg: None,
                        prev_queued,
                        requeued: false,
                    });
                }
            }
        }

        self.history.push(StepDelta {
            prev_ip,
            stack: StackDelta::None,
            side: SideDelta::Multi(all_sides),
        });

        if self.frames.is_empty() {
            return Ok(Some(self.entry_return_value.take().unwrap_or(ret_val)));
        }
        Ok(None)
    }

    fn splitmix64(mut x: u64) -> u64 {
        x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^ (x >> 31)
    }

    fn verify_and_strip_cap<'b>(
        &self,
        op_name: &str,
        expected: CapKind,
        args: &'b [VmValue],
    ) -> Result<Vec<&'b VmValue>, VmError> {
        let mut found_valid = false;
        let mut rest = Vec::with_capacity(args.len());
        for arg in args {
            if let VmValue::Cap { id, kind } = arg {
                if *kind != expected {
                    return Err(VmError::new(format!(
                        "Runtime capability violation in '{}': expected @{}, found @{}",
                        op_name,
                        expected.display_name(),
                        kind.display_name()
                    )));
                }
                let entry = self.caps.get(*id as usize).ok_or_else(|| {
                    VmError::new(format!(
                        "Runtime capability violation in '{}': unknown capability #{}",
                        op_name, id
                    ))
                })?;
                if entry.scrubbed || entry.kind != expected {
                    return Err(VmError::new(format!(
                        "Runtime capability violation in '{}': @{} #{} already scrubbed",
                        op_name,
                        expected.display_name(),
                        id
                    )));
                }
                found_valid = true;
            } else {
                rest.push(arg);
            }
        }
        if !found_valid {
            return Err(VmError::new(format!(
                "Runtime capability violation in '{}': missing live @{} token",
                op_name,
                expected.display_name()
            )));
        }
        Ok(rest)
    }

    fn expect_str_arg(op: &str, val: Option<&&VmValue>) -> Result<String, VmError> {
        match val {
            Some(VmValue::Str(s)) => Ok(s.clone()),
            other => Err(VmError::new(format!(
                "{}: expected string argument, found {:?}",
                op, other
            ))),
        }
    }

    fn expect_int_arg(op: &str, val: Option<&&VmValue>) -> Result<i64, VmError> {
        match val {
            Some(VmValue::Int(i)) => Ok(*i),
            other => Err(VmError::new(format!(
                "{}: expected int argument, found {:?}",
                op, other
            ))),
        }
    }

    fn execute_host_op(
        &mut self,
        op: HostOp,
        args: &[VmValue],
        side_deltas: &mut Vec<SideDelta>,
    ) -> Result<VmValue, VmError> {
        match op {
            HostOp::FsRead => {
                let non_cap = self.verify_and_strip_cap("fs_read", CapKind::Fs, args)?;
                let path = Self::expect_str_arg("fs_read", non_cap.first())?;
                let content = fs::read_to_string(&path)
                    .map_err(|e| VmError::new(format!("fs_read('{}') failed: {}", path, e)))?;
                Ok(VmValue::Str(content))
            }
            HostOp::FsWrite => {
                let non_cap = self.verify_and_strip_cap("fs_write", CapKind::Fs, args)?;
                let path = Self::expect_str_arg("fs_write", non_cap.first())?;
                let data = Self::expect_str_arg("fs_write", non_cap.get(1))?;
                fs::write(&path, data.as_bytes())
                    .map_err(|e| VmError::new(format!("fs_write('{}') failed: {}", path, e)))?;
                Ok(VmValue::Int(1))
            }
            HostOp::FsExists => {
                let non_cap = self.verify_and_strip_cap("fs_exists", CapKind::Fs, args)?;
                let path = Self::expect_str_arg("fs_exists", non_cap.first())?;
                Ok(VmValue::Bool(Path::new(&path).exists()))
            }
            HostOp::FsMkdir => {
                let non_cap = self.verify_and_strip_cap("fs_mkdir", CapKind::Fs, args)?;
                let path = Self::expect_str_arg("fs_mkdir", non_cap.first())?;
                fs::create_dir_all(&path)
                    .map_err(|e| VmError::new(format!("fs_mkdir('{}') failed: {}", path, e)))?;
                Ok(VmValue::Int(1))
            }
            HostOp::FsListDir => {
                let non_cap = self.verify_and_strip_cap("fs_list_dir", CapKind::Fs, args)?;
                let path = Self::expect_str_arg("fs_list_dir", non_cap.first())?;
                let entries = fs::read_dir(&path)
                    .map_err(|e| VmError::new(format!("fs_list_dir('{}') failed: {}", path, e)))?;
                let mut names = Vec::new();
                for entry in entries {
                    let ent = entry.map_err(|e| {
                        VmError::new(format!("fs_list_dir('{}') entry error: {}", path, e))
                    })?;
                    names.push(ent.file_name().to_string_lossy().into_owned());
                }
                names.sort();
                Ok(VmValue::Str(names.join("\n")))
            }
            HostOp::FsRemove => {
                let non_cap = self.verify_and_strip_cap("fs_remove", CapKind::Fs, args)?;
                let path = Self::expect_str_arg("fs_remove", non_cap.first())?;
                let p = Path::new(&path);
                if p.is_dir() {
                    fs::remove_dir_all(p)
                } else {
                    fs::remove_file(p)
                }
                .map_err(|e| VmError::new(format!("fs_remove('{}') failed: {}", path, e)))?;
                Ok(VmValue::Int(1))
            }
            HostOp::HttpGet => {
                let non_cap = self.verify_and_strip_cap("http_get", CapKind::Network, args)?;
                let url = Self::expect_str_arg("http_get", non_cap.first())?;
                let body = http_get_pure(&url)?;
                Ok(VmValue::Str(body))
            }
            HostOp::NetTcpConnect => {
                let non_cap =
                    self.verify_and_strip_cap("net_tcp_connect", CapKind::Network, args)?;
                let addr = Self::expect_str_arg("net_tcp_connect", non_cap.first())?;
                let stream = TcpStream::connect(&addr).map_err(|e| {
                    VmError::new(format!("net_tcp_connect('{}') failed: {}", addr, e))
                })?;
                let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
                let id = self.next_net_handle;
                self.next_net_handle += 1;
                self.tcp_streams.insert(id, stream);
                Ok(VmValue::Int(id))
            }
            HostOp::NetTcpListen => {
                let non_cap =
                    self.verify_and_strip_cap("net_tcp_listen", CapKind::Network, args)?;
                let addr = Self::expect_str_arg("net_tcp_listen", non_cap.first())?;
                let listener = TcpListener::bind(&addr).map_err(|e| {
                    VmError::new(format!("net_tcp_listen('{}') failed: {}", addr, e))
                })?;
                let id = self.next_net_handle;
                self.next_net_handle += 1;
                self.tcp_listeners.insert(id, listener);
                Ok(VmValue::Int(id))
            }
            HostOp::NetTcpAccept => {
                let non_cap =
                    self.verify_and_strip_cap("net_tcp_accept", CapKind::Network, args)?;
                let lid = Self::expect_int_arg("net_tcp_accept", non_cap.first())?;
                let listener = self.tcp_listeners.get(&lid).ok_or_else(|| {
                    VmError::new(format!("net_tcp_accept: unknown listener #{}", lid))
                })?;
                let (stream, _) = listener
                    .accept()
                    .map_err(|e| VmError::new(format!("net_tcp_accept failed: {}", e)))?;
                let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
                let sid = self.next_net_handle;
                self.next_net_handle += 1;
                self.tcp_streams.insert(sid, stream);
                Ok(VmValue::Int(sid))
            }
            HostOp::NetTcpRead => {
                let non_cap = self.verify_and_strip_cap("net_tcp_read", CapKind::Network, args)?;
                let sid = Self::expect_int_arg("net_tcp_read", non_cap.first())?;
                let max_bytes = match non_cap.get(1) {
                    Some(VmValue::Int(n)) => (*n).clamp(1, 1_048_576) as usize,
                    _ => 65_536,
                };
                let stream = self.tcp_streams.get_mut(&sid).ok_or_else(|| {
                    VmError::new(format!("net_tcp_read: unknown stream #{}", sid))
                })?;
                let mut buf = vec![0u8; max_bytes];
                let n = stream
                    .read(&mut buf)
                    .map_err(|e| VmError::new(format!("net_tcp_read failed: {}", e)))?;
                Ok(VmValue::Str(
                    String::from_utf8_lossy(&buf[..n]).into_owned(),
                ))
            }
            HostOp::NetTcpWrite => {
                let non_cap =
                    self.verify_and_strip_cap("net_tcp_write", CapKind::Network, args)?;
                let sid = Self::expect_int_arg("net_tcp_write", non_cap.first())?;
                let data = Self::expect_str_arg("net_tcp_write", non_cap.get(1))?;
                let stream = self.tcp_streams.get_mut(&sid).ok_or_else(|| {
                    VmError::new(format!("net_tcp_write: unknown stream #{}", sid))
                })?;
                stream
                    .write_all(data.as_bytes())
                    .and_then(|_| stream.flush())
                    .map_err(|e| VmError::new(format!("net_tcp_write failed: {}", e)))?;
                Ok(VmValue::Int(data.len() as i64))
            }
            HostOp::NetTcpClose => {
                let non_cap =
                    self.verify_and_strip_cap("net_tcp_close", CapKind::Network, args)?;
                let hid = Self::expect_int_arg("net_tcp_close", non_cap.first())?;
                if self.tcp_streams.remove(&hid).is_some()
                    || self.tcp_listeners.remove(&hid).is_some()
                {
                    Ok(VmValue::Int(1))
                } else {
                    Err(VmError::new(format!(
                        "net_tcp_close: unknown handle #{}",
                        hid
                    )))
                }
            }
            HostOp::NetSend => {
                let non_cap = self.verify_and_strip_cap("net_send", CapKind::Network, args)?;
                let data = Self::expect_str_arg("net_send", non_cap.first())?;
                Ok(VmValue::Int(data.len() as i64))
            }
            HostOp::OsArgs => {
                let _ = self.verify_and_strip_cap("os_args", CapKind::Process, args)?;
                let prev_len = self.heap.len();
                let items: Vec<VmValue> = self
                    .script_args
                    .iter()
                    .map(|s| VmValue::Str(s.clone()))
                    .collect();
                let hid = self.heap.len();
                self.heap.push(HeapObject::Vec(items));
                side_deltas.push(SideDelta::HeapTruncate(prev_len));
                Ok(VmValue::Vec(hid))
            }
            HostOp::OsEnv => {
                let non_cap = self.verify_and_strip_cap("os_env", CapKind::Process, args)?;
                let key = Self::expect_str_arg("os_env", non_cap.first())?;
                Ok(VmValue::Str(std::env::var(&key).unwrap_or_default()))
            }
            HostOp::OsCwd => {
                let _ = self.verify_and_strip_cap("os_cwd", CapKind::Process, args)?;
                let cwd = std::env::current_dir()
                    .map_err(|e| VmError::new(format!("os_cwd failed: {}", e)))?;
                Ok(VmValue::Str(cwd.to_string_lossy().into_owned()))
            }
            HostOp::ProcessRun => {
                let non_cap =
                    self.verify_and_strip_cap("process_run", CapKind::Process, args)?;
                let output = if non_cap.len() == 1 {
                    let cmd = Self::expect_str_arg("process_run", non_cap.first())?;
                    if cfg!(windows) {
                        Command::new("cmd").args(["/C", &cmd]).output()
                    } else {
                        Command::new("sh").args(["-c", &cmd]).output()
                    }
                } else if non_cap.len() >= 2 {
                    let prog = Self::expect_str_arg("process_run", non_cap.first())?;
                    let mut cmd_args = Vec::new();
                    match non_cap[1] {
                        VmValue::Vec(hid) => {
                            if let Some(HeapObject::Vec(elems)) = self.heap.get(*hid) {
                                for elem in elems {
                                    cmd_args.push(format_vm_display(&self.heap, elem));
                                }
                            }
                        }
                        VmValue::Str(s) => cmd_args.push(s.clone()),
                        other => {
                            return Err(VmError::new(format!(
                                "process_run: expected Vec<Str> or Str args, found {:?}",
                                other
                            )));
                        }
                    }
                    Command::new(&prog).args(&cmd_args).output()
                } else {
                    return Err(VmError::new("process_run: missing command argument"));
                }
                .map_err(|e| VmError::new(format!("process_run spawn failed: {}", e)))?;

                if !output.status.success() {
                    let err_txt = String::from_utf8_lossy(&output.stderr);
                    return Err(VmError::new(format!(
                        "process_run failed (exit {:?}): {}",
                        output.status.code(),
                        err_txt.trim()
                    )));
                }
                Ok(VmValue::Str(
                    String::from_utf8_lossy(&output.stdout).into_owned(),
                ))
            }
        }
    }

    fn execute_builtin_op(
        &mut self,
        op: BuiltinOp,
        args: &[VmValue],
        side_deltas: &mut Vec<SideDelta>,
    ) -> Result<VmValue, VmError> {
        match op {
            BuiltinOp::VecNew => {
                let prev_len = self.heap.len();
                let hid = self.heap.len();
                self.heap.push(HeapObject::Vec(Vec::new()));
                side_deltas.push(SideDelta::HeapTruncate(prev_len));
                Ok(VmValue::Vec(hid))
            }
            BuiltinOp::VecPush => {
                let hid = match args.first() {
                    Some(VmValue::Vec(id)) => *id,
                    other => {
                        return Err(VmError::new(format!(
                            "vec_push: expected Vec, found {:?}",
                            other
                        )));
                    }
                };
                let item = args.get(1).cloned().unwrap_or(VmValue::Unit);
                match self.heap.get_mut(hid) {
                    Some(HeapObject::Vec(items)) => {
                        items.push(item);
                        side_deltas.push(SideDelta::VecPush { id: hid });
                        Ok(VmValue::Unit)
                    }
                    _ => Err(VmError::new(format!("vec_push: invalid heap handle {}", hid))),
                }
            }
            BuiltinOp::VecPop => {
                let hid = match args.first() {
                    Some(VmValue::Vec(id)) => *id,
                    other => {
                        return Err(VmError::new(format!(
                            "vec_pop: expected Vec, found {:?}",
                            other
                        )));
                    }
                };
                match self.heap.get_mut(hid) {
                    Some(HeapObject::Vec(items)) => {
                        let popped = items
                            .pop()
                            .ok_or_else(|| VmError::new("vec_pop on empty Vec"))?;
                        side_deltas.push(SideDelta::VecPop {
                            id: hid,
                            popped: popped.clone(),
                        });
                        Ok(popped)
                    }
                    _ => Err(VmError::new(format!("vec_pop: invalid heap handle {}", hid))),
                }
            }
            BuiltinOp::VecLen => {
                let hid = match args.first() {
                    Some(VmValue::Vec(id)) => *id,
                    other => {
                        return Err(VmError::new(format!(
                            "vec_len: expected Vec, found {:?}",
                            other
                        )));
                    }
                };
                match self.heap.get(hid) {
                    Some(HeapObject::Vec(items)) => Ok(VmValue::Int(items.len() as i64)),
                    _ => Err(VmError::new(format!("vec_len: invalid heap handle {}", hid))),
                }
            }
            BuiltinOp::VecGet => {
                let hid = match args.first() {
                    Some(VmValue::Vec(id)) => *id,
                    other => {
                        return Err(VmError::new(format!(
                            "vec_get: expected Vec, found {:?}",
                            other
                        )));
                    }
                };
                let idx = match args.get(1) {
                    Some(VmValue::Int(i)) => *i,
                    other => {
                        return Err(VmError::new(format!(
                            "vec_get: expected int index, found {:?}",
                            other
                        )));
                    }
                };
                match self.heap.get(hid) {
                    Some(HeapObject::Vec(items)) => {
                        if idx < 0 || (idx as usize) >= items.len() {
                            return Err(VmError::new(format!(
                                "Vec index out of bounds: index {} for length {}",
                                idx,
                                items.len()
                            )));
                        }
                        Ok(items[idx as usize].clone())
                    }
                    _ => Err(VmError::new(format!("vec_get: invalid heap handle {}", hid))),
                }
            }
            BuiltinOp::VecSet => {
                let hid = match args.first() {
                    Some(VmValue::Vec(id)) => *id,
                    other => {
                        return Err(VmError::new(format!(
                            "vec_set: expected Vec, found {:?}",
                            other
                        )));
                    }
                };
                let idx = match args.get(1) {
                    Some(VmValue::Int(i)) => *i,
                    other => {
                        return Err(VmError::new(format!(
                            "vec_set: expected int index, found {:?}",
                            other
                        )));
                    }
                };
                let val = args.get(2).cloned().unwrap_or(VmValue::Unit);
                match self.heap.get_mut(hid) {
                    Some(HeapObject::Vec(items)) => {
                        if idx < 0 || (idx as usize) >= items.len() {
                            return Err(VmError::new(format!(
                                "Vec index out of bounds: index {} for length {}",
                                idx,
                                items.len()
                            )));
                        }
                        let uidx = idx as usize;
                        let prev = std::mem::replace(&mut items[uidx], val);
                        side_deltas.push(SideDelta::VecSet {
                            id: hid,
                            idx: uidx,
                            prev,
                        });
                        Ok(VmValue::Unit)
                    }
                    _ => Err(VmError::new(format!("vec_set: invalid heap handle {}", hid))),
                }
            }
            BuiltinOp::MapNew => {
                let prev_len = self.heap.len();
                let hid = self.heap.len();
                self.heap.push(HeapObject::Map(BTreeMap::new()));
                side_deltas.push(SideDelta::HeapTruncate(prev_len));
                Ok(VmValue::Map(hid))
            }
            BuiltinOp::MapInsert => {
                let hid = match args.first() {
                    Some(VmValue::Map(id)) => *id,
                    other => {
                        return Err(VmError::new(format!(
                            "map_insert: expected Map, found {:?}",
                            other
                        )));
                    }
                };
                let key = Self::to_map_key(
                    args.get(1)
                        .ok_or_else(|| VmError::new("map_insert: missing key"))?,
                )?;
                let val = args.get(2).cloned().unwrap_or(VmValue::Unit);
                match self.heap.get_mut(hid) {
                    Some(HeapObject::Map(map)) => {
                        let prev = map.insert(key.clone(), val);
                        side_deltas.push(SideDelta::MapInsert { id: hid, key, prev });
                        Ok(VmValue::Unit)
                    }
                    _ => Err(VmError::new(format!(
                        "map_insert: invalid heap handle {}",
                        hid
                    ))),
                }
            }
            BuiltinOp::MapGet => {
                let hid = match args.first() {
                    Some(VmValue::Map(id)) => *id,
                    other => {
                        return Err(VmError::new(format!(
                            "map_get: expected Map, found {:?}",
                            other
                        )));
                    }
                };
                let key = Self::to_map_key(
                    args.get(1)
                        .ok_or_else(|| VmError::new("map_get: missing key"))?,
                )?;
                match self.heap.get(hid) {
                    Some(HeapObject::Map(map)) => match map.get(&key) {
                        Some(v) => Ok(VmValue::Enum {
                            type_name: "Option".to_string(),
                            variant: "Some".to_string(),
                            payload: vec![v.clone()],
                        }),
                        None => Ok(VmValue::Enum {
                            type_name: "Option".to_string(),
                            variant: "None".to_string(),
                            payload: Vec::new(),
                        }),
                    },
                    _ => Err(VmError::new(format!("map_get: invalid heap handle {}", hid))),
                }
            }
            BuiltinOp::MapContains => {
                let hid = match args.first() {
                    Some(VmValue::Map(id)) => *id,
                    other => {
                        return Err(VmError::new(format!(
                            "map_contains: expected Map, found {:?}",
                            other
                        )));
                    }
                };
                let key = Self::to_map_key(
                    args.get(1)
                        .ok_or_else(|| VmError::new("map_contains: missing key"))?,
                )?;
                match self.heap.get(hid) {
                    Some(HeapObject::Map(map)) => Ok(VmValue::Bool(map.contains_key(&key))),
                    _ => Err(VmError::new(format!(
                        "map_contains: invalid heap handle {}",
                        hid
                    ))),
                }
            }
            BuiltinOp::StrLen => {
                let s = match args.first() {
                    Some(VmValue::Str(s)) => s,
                    other => {
                        return Err(VmError::new(format!(
                            "str_len: expected Str, found {:?}",
                            other
                        )));
                    }
                };
                Ok(VmValue::Int(s.chars().count() as i64))
            }
            BuiltinOp::StrContains => {
                let s = match args.first() {
                    Some(VmValue::Str(s)) => s,
                    other => {
                        return Err(VmError::new(format!(
                            "str_contains: expected Str, found {:?}",
                            other
                        )));
                    }
                };
                let pat = match args.get(1) {
                    Some(VmValue::Str(p)) => p,
                    other => {
                        return Err(VmError::new(format!(
                            "str_contains: expected Str pattern, found {:?}",
                            other
                        )));
                    }
                };
                Ok(VmValue::Bool(s.contains(pat.as_str())))
            }
            BuiltinOp::StrStartsWith => {
                let s = match args.first() {
                    Some(VmValue::Str(s)) => s,
                    other => {
                        return Err(VmError::new(format!(
                            "str_starts_with: expected Str, found {:?}",
                            other
                        )));
                    }
                };
                let pat = match args.get(1) {
                    Some(VmValue::Str(p)) => p,
                    other => {
                        return Err(VmError::new(format!(
                            "str_starts_with: expected Str prefix, found {:?}",
                            other
                        )));
                    }
                };
                Ok(VmValue::Bool(s.starts_with(pat.as_str())))
            }
            BuiltinOp::StrEndsWith => {
                let s = match args.first() {
                    Some(VmValue::Str(s)) => s,
                    other => {
                        return Err(VmError::new(format!(
                            "str_ends_with: expected Str, found {:?}",
                            other
                        )));
                    }
                };
                let pat = match args.get(1) {
                    Some(VmValue::Str(p)) => p,
                    other => {
                        return Err(VmError::new(format!(
                            "str_ends_with: expected Str suffix, found {:?}",
                            other
                        )));
                    }
                };
                Ok(VmValue::Bool(s.ends_with(pat.as_str())))
            }
            BuiltinOp::StrTrim => {
                let s = match args.first() {
                    Some(VmValue::Str(s)) => s,
                    other => {
                        return Err(VmError::new(format!(
                            "str_trim: expected Str, found {:?}",
                            other
                        )));
                    }
                };
                Ok(VmValue::Str(s.trim().to_string()))
            }
            BuiltinOp::StrFromInt => match args.first() {
                Some(VmValue::Int(i)) => Ok(VmValue::Str(i.to_string())),
                other => Err(VmError::new(format!(
                    "str_from_int: expected Int, found {:?}",
                    other
                ))),
            },
            BuiltinOp::StrSlice => {
                let s = match args.first() {
                    Some(VmValue::Str(s)) => s,
                    other => {
                        return Err(VmError::new(format!(
                            "str_slice: expected Str, found {:?}",
                            other
                        )));
                    }
                };
                let start = match args.get(1) {
                    Some(VmValue::Int(i)) => *i,
                    other => {
                        return Err(VmError::new(format!(
                            "str_slice: expected start Int, found {:?}",
                            other
                        )));
                    }
                };
                let end = match args.get(2) {
                    Some(VmValue::Int(i)) => *i,
                    other => {
                        return Err(VmError::new(format!(
                            "str_slice: expected end Int, found {:?}",
                            other
                        )));
                    }
                };
                if start < 0 || end < start {
                    return Err(VmError::new(format!(
                        "str_slice: invalid bounds ({}, {})",
                        start, end
                    )));
                }
                let sliced: String = s
                    .chars()
                    .skip(start as usize)
                    .take((end - start) as usize)
                    .collect();
                Ok(VmValue::Str(sliced))
            }
            BuiltinOp::StrSplit => {
                let s = match args.first() {
                    Some(VmValue::Str(s)) => s,
                    other => {
                        return Err(VmError::new(format!(
                            "str_split: expected Str, found {:?}",
                            other
                        )));
                    }
                };
                let sep = match args.get(1) {
                    Some(VmValue::Str(p)) => p,
                    other => {
                        return Err(VmError::new(format!(
                            "str_split: expected Str separator, found {:?}",
                            other
                        )));
                    }
                };
                let parts: Vec<VmValue> = s
                    .split(sep.as_str())
                    .map(|part| VmValue::Str(part.to_string()))
                    .collect();
                let prev_len = self.heap.len();
                let hid = self.heap.len();
                self.heap.push(HeapObject::Vec(parts));
                side_deltas.push(SideDelta::HeapTruncate(prev_len));
                Ok(VmValue::Vec(hid))
            }
            BuiltinOp::StrReplace => {
                let s = match args.first() {
                    Some(VmValue::Str(s)) => s,
                    other => {
                        return Err(VmError::new(format!(
                            "str_replace: expected Str, found {:?}",
                            other
                        )));
                    }
                };
                let from = match args.get(1) {
                    Some(VmValue::Str(p)) => p,
                    other => {
                        return Err(VmError::new(format!(
                            "str_replace: expected Str target, found {:?}",
                            other
                        )));
                    }
                };
                let to = match args.get(2) {
                    Some(VmValue::Str(p)) => p,
                    other => {
                        return Err(VmError::new(format!(
                            "str_replace: expected Str replacement, found {:?}",
                            other
                        )));
                    }
                };
                Ok(VmValue::Str(s.replace(from.as_str(), to.as_str())))
            }
            BuiltinOp::IoPrintln => {
                let val = args.first().unwrap_or(&VmValue::Unit);
                let line = format_vm_display(&self.heap, val);
                if let Some(buf) = &mut self.captured_stdout {
                    buf.push_str(&line);
                    buf.push('\n');
                } else {
                    println!("{}", line);
                }
                Ok(VmValue::Unit)
            }
            BuiltinOp::IoPrint => {
                let val = args.first().unwrap_or(&VmValue::Unit);
                let text = format_vm_display(&self.heap, val);
                if let Some(buf) = &mut self.captured_stdout {
                    buf.push_str(&text);
                } else {
                    print!("{}", text);
                    let _ = std::io::stdout().flush();
                }
                Ok(VmValue::Unit)
            }
            BuiltinOp::IoEprintln => {
                let val = args.first().unwrap_or(&VmValue::Unit);
                eprintln!("{}", format_vm_display(&self.heap, val));
                Ok(VmValue::Unit)
            }
            BuiltinOp::IoReadLine => {
                let mut line = String::new();
                std::io::stdin()
                    .read_line(&mut line)
                    .map_err(|e| VmError::new(format!("io_read_line failed: {}", e)))?;
                while line.ends_with('\n') || line.ends_with('\r') {
                    line.pop();
                }
                Ok(VmValue::Str(line))
            }
            BuiltinOp::JsonParse => {
                let s = match args.first() {
                    Some(VmValue::Str(s)) => s,
                    other => {
                        return Err(VmError::new(format!(
                            "json_parse: expected Str, found {:?}",
                            other
                        )));
                    }
                };
                let jv = parse_json_str(s)?;
                Ok(VmValue::Json(jv))
            }
            BuiltinOp::JsonStringify => {
                let val = args.first().unwrap_or(&VmValue::Unit);
                let jv = vm_value_to_json(&self.heap, val);
                Ok(VmValue::Str(jv.to_compact_string()))
            }
            BuiltinOp::CryptoSha256 => {
                let s = match args.first() {
                    Some(VmValue::Str(s)) => s,
                    other => {
                        return Err(VmError::new(format!(
                            "crypto_sha256: expected Str, found {:?}",
                            other
                        )));
                    }
                };
                Ok(VmValue::Str(sha256_hex(s.as_bytes())))
            }
            BuiltinOp::CryptoRandomBytes => {
                let n = match args.first() {
                    Some(VmValue::Int(i)) => *i,
                    other => {
                        return Err(VmError::new(format!(
                            "crypto_random_bytes: expected Int, found {:?}",
                            other
                        )));
                    }
                };
                let bytes = random_bytes_vec(n)?;
                let prev_len = self.heap.len();
                let hid = self.heap.len();
                self.heap.push(HeapObject::Vec(
                    bytes.into_iter().map(|b| VmValue::Int(b as i64)).collect(),
                ));
                side_deltas.push(SideDelta::HeapTruncate(prev_len));
                Ok(VmValue::Vec(hid))
            }
            BuiltinOp::TimeNowMs => {
                let ms = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                Ok(VmValue::Int(ms))
            }
            BuiltinOp::ToStr => {
                let val = args.first().unwrap_or(&VmValue::Unit);
                Ok(VmValue::Str(format_vm_display(&self.heap, val)))
            }
        }
    }

    pub fn step_forward(&mut self) -> Result<Option<VmValue>, VmError> {
        if self.frames.is_empty() {
            return Ok(None);
        }

        self.cycle_count = self.cycle_count.wrapping_add(1);

        let (prev_ip, instr) = {
            let frame = self.frames.last_mut().unwrap();
            let func = match &frame.code {
                FrameCode::ModuleFn { idx, module } => {
                    &module.as_deref().unwrap_or(self.module).functions[*idx]
                }
                FrameCode::Closure { func, .. } => func.as_ref(),
            };
            if frame.ip >= func.instructions.len() {
                let prev_ip = frame.ip;
                let bp = frame.base_pointer;
                let (ret_val, popped_ret) = if self.stack.len() > bp {
                    (self.stack.pop().unwrap_or(VmValue::Unit), true)
                } else {
                    (VmValue::Unit, false)
                };
                return self.finish_frame_and_dispatch_actor(prev_ip, ret_val, popped_ret);
            }
            let prev_ip = frame.ip;
            let instr = func.instructions[frame.ip].clone();
            frame.ip += 1;
            (prev_ip, instr)
        };

        let mut stack_delta = StackDelta::None;
        let mut side_delta = SideDelta::None;

        match instr {
            OpCode::LoadConst(idx) => {
                let val = self
                    .current_frame_module()
                    .constants
                    .get(idx as usize)
                    .cloned()
                    .ok_or_else(|| VmError::new(format!("Constant index {} out of bounds", idx)))?;
                self.stack.push(VmValue::from(val));
                stack_delta = StackDelta::Push1;
            }
            OpCode::LoadLocal(slot) => {
                let bp = self.frames.last().unwrap().base_pointer;
                let val = self
                    .stack
                    .get(bp + slot as usize)
                    .cloned()
                    .ok_or_else(|| VmError::new("Local slot out of bounds"))?;
                self.stack.push(val);
                stack_delta = StackDelta::Push1;
            }
            OpCode::StoreLocal(slot) => {
                let val = self
                    .stack
                    .pop()
                    .ok_or_else(|| VmError::new("Stack underflow on StoreLocal"))?;
                let after_pop_len = self.stack.len();
                let bp = self.frames.last().unwrap().base_pointer;
                let abs_idx = bp + slot as usize;
                if abs_idx >= self.stack.len() {
                    self.stack.resize(abs_idx + 1, VmValue::Unit);
                }
                let prev = std::mem::replace(&mut self.stack[abs_idx], val.clone());
                stack_delta = StackDelta::Pop1(val);
                side_delta = SideDelta::LocalWrite {
                    abs_idx,
                    prev,
                    prev_stack_len: after_pop_len,
                };
            }
            OpCode::LoadGlobal(idx) => {
                let uidx = self.resolve_global_slot(idx)?;
                let val = self
                    .globals
                    .get(uidx)
                    .cloned()
                    .ok_or_else(|| VmError::new(format!("Undefined global #{}", uidx)))?;
                self.stack.push(val);
                stack_delta = StackDelta::Push1;
            }
            OpCode::StoreGlobal(idx) => {
                let val = self
                    .stack
                    .pop()
                    .ok_or_else(|| VmError::new("Stack underflow on StoreGlobal"))?;
                let uidx = self.resolve_global_slot(idx)?;
                let prev_len = self.globals.len();
                if uidx >= self.globals.len() {
                    self.globals.resize(uidx + 1, VmValue::Unit);
                }
                let prev = std::mem::replace(&mut self.globals[uidx], val);
                stack_delta = StackDelta::Pop1(self.globals[uidx].clone());
                side_delta = SideDelta::GlobalWrite {
                    idx: uidx,
                    prev,
                    prev_len,
                };
            }
            OpCode::Dup => {
                let top = self
                    .stack
                    .last()
                    .cloned()
                    .ok_or_else(|| VmError::new("Stack underflow on Dup"))?;
                self.stack.push(top);
                stack_delta = StackDelta::Push1;
            }
            OpCode::Dup2 => {
                if self.stack.len() < 2 {
                    return Err(VmError::new("Stack underflow on Dup2"));
                }
                let a = self.stack[self.stack.len() - 2].clone();
                let b = self.stack[self.stack.len() - 1].clone();
                let prev_len = self.stack.len();
                self.stack.push(a);
                self.stack.push(b);
                stack_delta = StackDelta::RestoreLen(prev_len);
            }
            OpCode::Pop => {
                let v = self
                    .stack
                    .pop()
                    .ok_or_else(|| VmError::new("Stack underflow on Pop"))?;
                stack_delta = StackDelta::Pop1(v);
            }
            OpCode::Add => {
                let right = self.pop_val("Add")?;
                let left = self.pop_val("Add")?;
                let res = match (&left, &right) {
                    (VmValue::Int(a), VmValue::Int(b)) => VmValue::Int(
                        a.checked_add(*b)
                            .ok_or_else(|| VmError::new("Integer overflow in addition"))?,
                    ),
                    (VmValue::Float(a), VmValue::Float(b)) => VmValue::Float(a + b),
                    (VmValue::Int(a), VmValue::Float(b)) => VmValue::Float((*a as f64) + b),
                    (VmValue::Float(a), VmValue::Int(b)) => VmValue::Float(a + (*b as f64)),
                    (VmValue::Str(a), VmValue::Str(b)) => VmValue::Str(format!("{}{}", a, b)),
                    _ => {
                        return Err(VmError::new(format!(
                            "Invalid operand types for '+': {:?} and {:?}",
                            left, right
                        )));
                    }
                };
                self.stack.push(res);
                stack_delta = StackDelta::Pop2Push1(left, right);
            }
            OpCode::Sub => {
                let right = self.pop_val("Sub")?;
                let left = self.pop_val("Sub")?;
                let res = match (&left, &right) {
                    (VmValue::Int(a), VmValue::Int(b)) => VmValue::Int(
                        a.checked_sub(*b)
                            .ok_or_else(|| VmError::new("Integer overflow in subtraction"))?,
                    ),
                    (VmValue::Float(a), VmValue::Float(b)) => VmValue::Float(a - b),
                    (VmValue::Int(a), VmValue::Float(b)) => VmValue::Float((*a as f64) - b),
                    (VmValue::Float(a), VmValue::Int(b)) => VmValue::Float(a - (*b as f64)),
                    _ => {
                        return Err(VmError::new(format!(
                            "Invalid operand types for '-': {:?} and {:?}",
                            left, right
                        )));
                    }
                };
                self.stack.push(res);
                stack_delta = StackDelta::Pop2Push1(left, right);
            }
            OpCode::Mul => {
                let right = self.pop_val("Mul")?;
                let left = self.pop_val("Mul")?;
                let res = match (&left, &right) {
                    (VmValue::Int(a), VmValue::Int(b)) => VmValue::Int(
                        a.checked_mul(*b)
                            .ok_or_else(|| VmError::new("Integer overflow in multiplication"))?,
                    ),
                    (VmValue::Float(a), VmValue::Float(b)) => VmValue::Float(a * b),
                    (VmValue::Int(a), VmValue::Float(b)) => VmValue::Float((*a as f64) * b),
                    (VmValue::Float(a), VmValue::Int(b)) => VmValue::Float(a * (*b as f64)),
                    _ => {
                        return Err(VmError::new(format!(
                            "Invalid operand types for '*': {:?} and {:?}",
                            left, right
                        )));
                    }
                };
                self.stack.push(res);
                stack_delta = StackDelta::Pop2Push1(left, right);
            }
            OpCode::Div => {
                let right = self.pop_val("Div")?;
                let left = self.pop_val("Div")?;
                let res = match (&left, &right) {
                    (VmValue::Int(a), VmValue::Int(b)) => {
                        if *b == 0 {
                            return Err(VmError::new("Division by zero"));
                        }
                        VmValue::Int(a.checked_div(*b).ok_or_else(|| {
                            VmError::new("Integer overflow in division (i64::MIN / -1)")
                        })?)
                    }
                    (VmValue::Float(a), VmValue::Float(b)) => VmValue::Float(a / b),
                    (VmValue::Int(a), VmValue::Float(b)) => VmValue::Float((*a as f64) / b),
                    (VmValue::Float(a), VmValue::Int(b)) => VmValue::Float(a / (*b as f64)),
                    _ => {
                        return Err(VmError::new(format!(
                            "Invalid operand types for '/': {:?} and {:?}",
                            left, right
                        )));
                    }
                };
                self.stack.push(res);
                stack_delta = StackDelta::Pop2Push1(left, right);
            }
            OpCode::Rem => {
                let right = self.pop_val("Rem")?;
                let left = self.pop_val("Rem")?;
                let res = match (&left, &right) {
                    (VmValue::Int(a), VmValue::Int(b)) => {
                        if *b == 0 {
                            return Err(VmError::new("Remainder by zero"));
                        }
                        VmValue::Int(a.checked_rem(*b).ok_or_else(|| {
                            VmError::new("Integer overflow in remainder (i64::MIN % -1)")
                        })?)
                    }
                    (VmValue::Float(a), VmValue::Float(b)) => VmValue::Float(a % b),
                    _ => {
                        return Err(VmError::new(format!(
                            "Invalid operand types for '%': {:?} and {:?}",
                            left, right
                        )));
                    }
                };
                self.stack.push(res);
                stack_delta = StackDelta::Pop2Push1(left, right);
            }
            OpCode::BitAnd => {
                let right = self.pop_int()?;
                let left = self.pop_int()?;
                self.stack.push(VmValue::Int(left & right));
                stack_delta = StackDelta::Pop2Push1(VmValue::Int(left), VmValue::Int(right));
            }
            OpCode::BitOr => {
                let right = self.pop_int()?;
                let left = self.pop_int()?;
                self.stack.push(VmValue::Int(left | right));
                stack_delta = StackDelta::Pop2Push1(VmValue::Int(left), VmValue::Int(right));
            }
            OpCode::BitXor => {
                let right = self.pop_int()?;
                let left = self.pop_int()?;
                self.stack.push(VmValue::Int(left ^ right));
                stack_delta = StackDelta::Pop2Push1(VmValue::Int(left), VmValue::Int(right));
            }
            OpCode::Shl => {
                let right = self.pop_int()?;
                let left = self.pop_int()?;
                let shift = u32::try_from(right)
                    .ok()
                    .filter(|&s| s < 64)
                    .ok_or_else(|| VmError::new(format!("Invalid shift amount {}", right)))?;
                self.stack.push(VmValue::Int(left.wrapping_shl(shift)));
                stack_delta = StackDelta::Pop2Push1(VmValue::Int(left), VmValue::Int(right));
            }
            OpCode::Equal => {
                let right = self.pop_val("Equal")?;
                let left = self.pop_val("Equal")?;
                let eq = Self::values_equal(&self.heap, &left, &right);
                self.stack.push(VmValue::Bool(eq));
                stack_delta = StackDelta::Pop2Push1(left, right);
            }
            OpCode::NotEqual => {
                let right = self.pop_val("NotEqual")?;
                let left = self.pop_val("NotEqual")?;
                let neq = !Self::values_equal(&self.heap, &left, &right);
                self.stack.push(VmValue::Bool(neq));
                stack_delta = StackDelta::Pop2Push1(left, right);
            }
            OpCode::LessThan => {
                let right = self.pop_val("LessThan")?;
                let left = self.pop_val("LessThan")?;
                let res = match (&left, &right) {
                    (VmValue::Int(a), VmValue::Int(b)) => a < b,
                    (VmValue::Float(a), VmValue::Float(b)) => a < b,
                    (VmValue::Int(a), VmValue::Float(b)) => (*a as f64) < *b,
                    (VmValue::Float(a), VmValue::Int(b)) => *a < (*b as f64),
                    (VmValue::Str(a), VmValue::Str(b)) => a < b,
                    _ => {
                        return Err(VmError::new(format!(
                            "Invalid operand types for '<': {:?} and {:?}",
                            left, right
                        )));
                    }
                };
                self.stack.push(VmValue::Bool(res));
                stack_delta = StackDelta::Pop2Push1(left, right);
            }
            OpCode::LessEqual => {
                let right = self.pop_val("LessEqual")?;
                let left = self.pop_val("LessEqual")?;
                let res = match (&left, &right) {
                    (VmValue::Int(a), VmValue::Int(b)) => a <= b,
                    (VmValue::Float(a), VmValue::Float(b)) => a <= b,
                    (VmValue::Int(a), VmValue::Float(b)) => (*a as f64) <= *b,
                    (VmValue::Float(a), VmValue::Int(b)) => *a <= (*b as f64),
                    (VmValue::Str(a), VmValue::Str(b)) => a <= b,
                    _ => {
                        return Err(VmError::new(format!(
                            "Invalid operand types for '<=': {:?} and {:?}",
                            left, right
                        )));
                    }
                };
                self.stack.push(VmValue::Bool(res));
                stack_delta = StackDelta::Pop2Push1(left, right);
            }
            OpCode::GreaterThan => {
                let right = self.pop_val("GreaterThan")?;
                let left = self.pop_val("GreaterThan")?;
                let res = match (&left, &right) {
                    (VmValue::Int(a), VmValue::Int(b)) => a > b,
                    (VmValue::Float(a), VmValue::Float(b)) => a > b,
                    (VmValue::Int(a), VmValue::Float(b)) => (*a as f64) > *b,
                    (VmValue::Float(a), VmValue::Int(b)) => *a > (*b as f64),
                    (VmValue::Str(a), VmValue::Str(b)) => a > b,
                    _ => {
                        return Err(VmError::new(format!(
                            "Invalid operand types for '>': {:?} and {:?}",
                            left, right
                        )));
                    }
                };
                self.stack.push(VmValue::Bool(res));
                stack_delta = StackDelta::Pop2Push1(left, right);
            }
            OpCode::GreaterEqual => {
                let right = self.pop_val("GreaterEqual")?;
                let left = self.pop_val("GreaterEqual")?;
                let res = match (&left, &right) {
                    (VmValue::Int(a), VmValue::Int(b)) => a >= b,
                    (VmValue::Float(a), VmValue::Float(b)) => a >= b,
                    (VmValue::Int(a), VmValue::Float(b)) => (*a as f64) >= *b,
                    (VmValue::Float(a), VmValue::Int(b)) => *a >= (*b as f64),
                    (VmValue::Str(a), VmValue::Str(b)) => a >= b,
                    _ => {
                        return Err(VmError::new(format!(
                            "Invalid operand types for '>=': {:?} and {:?}",
                            left, right
                        )));
                    }
                };
                self.stack.push(VmValue::Bool(res));
                stack_delta = StackDelta::Pop2Push1(left, right);
            }
            OpCode::Not => {
                let val = self.pop_bool()?;
                self.stack.push(VmValue::Bool(!val));
                stack_delta = StackDelta::Pop1Push1(VmValue::Bool(val));
            }
            OpCode::And => {
                let right = self.pop_bool()?;
                let left = self.pop_bool()?;
                self.stack.push(VmValue::Bool(left && right));
                stack_delta = StackDelta::Pop2Push1(VmValue::Bool(left), VmValue::Bool(right));
            }
            OpCode::Or => {
                let right = self.pop_bool()?;
                let left = self.pop_bool()?;
                self.stack.push(VmValue::Bool(left || right));
                stack_delta = StackDelta::Pop2Push1(VmValue::Bool(left), VmValue::Bool(right));
            }
            OpCode::Neg => {
                let val = self.pop_val("Neg")?;
                let res = match &val {
                    VmValue::Int(i) => VmValue::Int(
                        i.checked_neg()
                            .ok_or_else(|| VmError::new("Integer overflow on unary negation"))?,
                    ),
                    VmValue::Float(f) => VmValue::Float(-f),
                    _ => {
                        return Err(VmError::new(format!(
                            "Invalid operand type for unary '-': {:?}",
                            val
                        )));
                    }
                };
                self.stack.push(res);
                stack_delta = StackDelta::Pop1Push1(val);
            }
            OpCode::Jump(target) => {
                let frame = self.frames.last_mut().unwrap();
                frame.ip = target;
            }
            OpCode::JumpIfFalse(target) => {
                let cond = self.pop_bool()?;
                if !cond {
                    let frame = self.frames.last_mut().unwrap();
                    frame.ip = target;
                }
                stack_delta = StackDelta::Pop1(VmValue::Bool(cond));
            }
            OpCode::JumpIfTrue(target) => {
                let cond = self.pop_bool()?;
                if cond {
                    let frame = self.frames.last_mut().unwrap();
                    frame.ip = target;
                }
                stack_delta = StackDelta::Pop1(VmValue::Bool(cond));
            }
            OpCode::Trap(const_idx) => {
                let msg = match self.current_frame_module().constants.get(const_idx as usize) {
                    Some(Value::Str(s)) => s.clone(),
                    _ => "Runtime trap".to_string(),
                };
                return Err(VmError::new(msg));
            }
            OpCode::Call(fn_idx, arity) => {
                if self.frames.len() >= 1024 {
                    return Err(VmError::new("Call stack overflow (depth >= 1024)"));
                }
                let arity_u = arity as usize;
                if self.stack.len() < arity_u {
                    return Err(VmError::new("Stack underflow on Call"));
                }
                let prev_stack_len = self.stack.len();
                let frame_mod_arc = self.frames.last().and_then(|f| match &f.code {
                    FrameCode::ModuleFn { module, .. } | FrameCode::Closure { module, .. } => {
                        module.as_ref().map(Arc::clone)
                    }
                });
                let (target_idx, target_mod, target_num_locals) =
                    if let Some(ref orig_mod) = frame_mod_arc {
                        let orig_fn = orig_mod.functions.get(fn_idx as usize).ok_or_else(|| {
                            VmError::new(format!("Function index {} out of bounds", fn_idx))
                        })?;
                        if let Some(&cur_idx) = self.fn_indices.get(&orig_fn.name)
                            && self.module.functions[cur_idx].arity == arity_u
                        {
                            (cur_idx, None, self.module.functions[cur_idx].num_locals)
                        } else {
                            (
                                fn_idx as usize,
                                Some(Arc::clone(orig_mod)),
                                orig_fn.num_locals,
                            )
                        }
                    } else {
                        let target_fn =
                            self.module.functions.get(fn_idx as usize).ok_or_else(|| {
                                VmError::new(format!("Function index {} out of bounds", fn_idx))
                            })?;
                        (fn_idx as usize, None, target_fn.num_locals)
                    };
                let base_pointer = self.stack.len() - arity_u;
                for _ in arity_u..target_num_locals {
                    self.stack.push(VmValue::Unit);
                }
                self.frames.push(CallFrame {
                    code: FrameCode::ModuleFn {
                        idx: target_idx,
                        module: target_mod,
                    },
                    ip: 0,
                    base_pointer,
                    actor_id: None,
                });
                side_delta = SideDelta::FramePush {
                    prev_stack_len,
                    restored_slot: None,
                };
            }
            OpCode::MakeClosure(closure_idx, cap_count) => {
                let origin_module = self.current_origin_module();
                let func = self
                    .current_frame_module()
                    .closures
                    .get(closure_idx as usize)
                    .cloned()
                    .ok_or_else(|| VmError::new("Closure index out of bounds"))?;
                let mut captures = Vec::with_capacity(cap_count as usize);
                for _ in 0..cap_count {
                    captures.push(self.pop_val("MakeClosure")?);
                }
                captures.reverse();
                self.stack.push(VmValue::Closure {
                    func,
                    captures: captures.clone(),
                    origin_module,
                });
                stack_delta = StackDelta::PopManyPush1(captures);
            }
            OpCode::LoadFnRef(const_idx) => {
                let name = match self.current_frame_module().constants.get(const_idx as usize) {
                    Some(Value::Str(s)) => s.clone(),
                    _ => return Err(VmError::new("LoadFnRef expected string constant")),
                };
                self.stack.push(VmValue::FnRef(name));
                stack_delta = StackDelta::Push1;
            }
            OpCode::CallValue(arity) => {
                if self.frames.len() >= 1024 {
                    return Err(VmError::new("Call stack overflow (depth >= 1024)"));
                }
                let prev_stack_len = self.stack.len();
                let callee = self.pop_val("CallValue")?;
                let arity_u = arity as usize;
                if self.stack.len() < arity_u {
                    return Err(VmError::new("Stack underflow on CallValue"));
                }
                match callee {
                    VmValue::Closure {
                        func,
                        captures,
                        origin_module,
                    } => {
                        if arity_u != func.arity {
                            return Err(VmError::new(format!(
                                "Closure expects {} argument(s), got {}",
                                func.arity, arity_u
                            )));
                        }
                        let saved_callee = VmValue::Closure {
                            func: Arc::clone(&func),
                            captures: captures.clone(),
                            origin_module: origin_module.clone(),
                        };
                        let base_pointer = self.stack.len() - arity_u;
                        for cap in captures {
                            self.stack.push(cap);
                        }
                        while self.stack.len() - base_pointer < func.num_locals {
                            self.stack.push(VmValue::Unit);
                        }
                        self.frames.push(CallFrame {
                            code: FrameCode::Closure {
                                func,
                                module: origin_module,
                            },
                            ip: 0,
                            base_pointer,
                            actor_id: None,
                        });
                        side_delta = SideDelta::FramePush {
                            prev_stack_len,
                            restored_slot: Some((prev_stack_len - 1, saved_callee)),
                        };
                    }
                    VmValue::FnRef(name) => {
                        let fn_idx = *self.fn_indices.get(&name).ok_or_else(|| {
                            VmError::new(format!("Undefined function reference '{}'", name))
                        })?;
                        let target_fn = &self.module.functions[fn_idx];
                        if arity_u != target_fn.arity {
                            return Err(VmError::new(format!(
                                "Function '{}' expects {} argument(s), got {}",
                                name, target_fn.arity, arity_u
                            )));
                        }
                        let saved_callee = VmValue::FnRef(name);
                        let base_pointer = self.stack.len() - arity_u;
                        for _ in arity_u..target_fn.num_locals {
                            self.stack.push(VmValue::Unit);
                        }
                        self.frames.push(CallFrame {
                            code: FrameCode::ModuleFn {
                                idx: fn_idx,
                                module: None,
                            },
                            ip: 0,
                            base_pointer,
                            actor_id: None,
                        });
                        side_delta = SideDelta::FramePush {
                            prev_stack_len,
                            restored_slot: Some((prev_stack_len - 1, saved_callee)),
                        };
                    }
                    other => {
                        return Err(VmError::new(format!(
                            "Value {:?} is not callable",
                            other
                        )));
                    }
                }
            }
            OpCode::CallMethod(method_const_idx, arity) => {
                let method = match self.current_frame_module().constants.get(method_const_idx as usize) {
                    Some(Value::Str(s)) => s.clone(),
                    _ => return Err(VmError::new("CallMethod expected method name constant")),
                };
                let arity_u = arity as usize;
                if self.stack.len() < arity_u + 1 {
                    return Err(VmError::new("Stack underflow on CallMethod"));
                }
                let recv_idx = self.stack.len() - 1 - arity_u;
                let receiver = self.stack[recv_idx].clone();

                let mut handled = false;
                match &receiver {
                    VmValue::Struct(hid) => {
                        if let Some(HeapObject::Struct { type_name, fields }) =
                            self.heap.get(*hid).cloned()
                        {
                            let mangled = format!("{}__{}", type_name, method);
                            if let Some(&fn_idx) = self.fn_indices.get(&mangled) {
                                if self.frames.len() >= 1024 {
                                    return Err(VmError::new("Call stack overflow (depth >= 1024)"));
                                }
                                let prev_stack_len = self.stack.len();
                                let target_fn = &self.module.functions[fn_idx];
                                let base_pointer = recv_idx;
                                for _ in (arity_u + 1)..target_fn.num_locals {
                                    self.stack.push(VmValue::Unit);
                                }
                                self.frames.push(CallFrame {
                                    code: FrameCode::ModuleFn {
                                        idx: fn_idx,
                                        module: None,
                                    },
                                    ip: 0,
                                    base_pointer,
                                    actor_id: None,
                                });
                                side_delta = SideDelta::FramePush {
                                    prev_stack_len,
                                    restored_slot: None,
                                };
                                handled = true;
                            } else if let Some(callable) = fields.get(&method).cloned() {
                                // Callable struct field: validate arity/target, then remove receiver at recv_idx
                                if self.frames.len() >= 1024 {
                                    return Err(VmError::new("Call stack overflow (depth >= 1024)"));
                                }
                                let prev_stack_len = self.stack.len();
                                match callable {
                                    VmValue::Closure {
                                        func,
                                        captures,
                                        origin_module,
                                    } => {
                                        if arity_u != func.arity {
                                            return Err(VmError::new(format!(
                                                "Closure expects {} argument(s), got {}",
                                                func.arity, arity_u
                                            )));
                                        }
                                        self.stack.remove(recv_idx);
                                        let base_pointer = self.stack.len() - arity_u;
                                        for cap in captures {
                                            self.stack.push(cap);
                                        }
                                        while self.stack.len() - base_pointer < func.num_locals {
                                            self.stack.push(VmValue::Unit);
                                        }
                                        self.frames.push(CallFrame {
                                            code: FrameCode::Closure {
                                                func,
                                                module: origin_module,
                                            },
                                            ip: 0,
                                            base_pointer,
                                            actor_id: None,
                                        });
                                        side_delta = SideDelta::FramePush {
                                            prev_stack_len,
                                            restored_slot: Some((recv_idx, receiver.clone())),
                                        };
                                        handled = true;
                                    }
                                    VmValue::FnRef(name) => {
                                        let fn_idx = *self.fn_indices.get(&name).ok_or_else(|| {
                                            VmError::new(format!("Undefined function '{}'", name))
                                        })?;
                                        let target_fn = &self.module.functions[fn_idx];
                                        if arity_u != target_fn.arity {
                                            return Err(VmError::new(format!(
                                                "Function '{}' expects {} argument(s), got {}",
                                                name, target_fn.arity, arity_u
                                            )));
                                        }
                                        self.stack.remove(recv_idx);
                                        let base_pointer = self.stack.len() - arity_u;
                                        for _ in arity_u..target_fn.num_locals {
                                            self.stack.push(VmValue::Unit);
                                        }
                                        self.frames.push(CallFrame {
                                            code: FrameCode::ModuleFn {
                                                idx: fn_idx,
                                                module: None,
                                            },
                                            ip: 0,
                                            base_pointer,
                                            actor_id: None,
                                        });
                                        side_delta = SideDelta::FramePush {
                                            prev_stack_len,
                                            restored_slot: Some((recv_idx, receiver.clone())),
                                        };
                                        handled = true;
                                    }
                                    other => {
                                        return Err(VmError::new(format!(
                                            "Field '{}.{}' ({:?}) is not callable",
                                            type_name, method, other
                                        )));
                                    }
                                }
                            }
                        }
                    }
                    VmValue::Enum { type_name, .. } => {
                        let mangled = format!("{}__{}", type_name, method);
                        if let Some(&fn_idx) = self.fn_indices.get(&mangled) {
                            if self.frames.len() >= 1024 {
                                return Err(VmError::new("Call stack overflow (depth >= 1024)"));
                            }
                            let prev_stack_len = self.stack.len();
                            let target_fn = &self.module.functions[fn_idx];
                            let base_pointer = recv_idx;
                            for _ in (arity_u + 1)..target_fn.num_locals {
                                self.stack.push(VmValue::Unit);
                            }
                            self.frames.push(CallFrame {
                                code: FrameCode::ModuleFn {
                                    idx: fn_idx,
                                    module: None,
                                },
                                ip: 0,
                                base_pointer,
                                actor_id: None,
                            });
                            side_delta = SideDelta::FramePush {
                                prev_stack_len,
                                restored_slot: None,
                            };
                            handled = true;
                        }
                    }
                    VmValue::Vec(_) => {
                        let mut popped = Vec::with_capacity(arity_u + 1);
                        for _ in 0..=arity_u {
                            popped.push(self.pop_val("CallMethod(Vec)")?);
                        }
                        popped.reverse();
                        let mut sides = Vec::new();
                        let res = match method.as_str() {
                            "push" => self.execute_builtin_op(BuiltinOp::VecPush, &popped, &mut sides)?,
                            "pop" => self.execute_builtin_op(BuiltinOp::VecPop, &popped, &mut sides)?,
                            "len" => self.execute_builtin_op(BuiltinOp::VecLen, &popped, &mut sides)?,
                            "get" => self.execute_builtin_op(BuiltinOp::VecGet, &popped, &mut sides)?,
                            "set" => self.execute_builtin_op(BuiltinOp::VecSet, &popped, &mut sides)?,
                            _ => return Err(VmError::new(format!("Vec has no method '{}'", method))),
                        };
                        self.stack.push(res);
                        stack_delta = StackDelta::PopManyPush1(popped);
                        if !sides.is_empty() {
                            side_delta = SideDelta::Multi(sides);
                        }
                        handled = true;
                    }
                    VmValue::Map(_) => {
                        let mut popped = Vec::with_capacity(arity_u + 1);
                        for _ in 0..=arity_u {
                            popped.push(self.pop_val("CallMethod(Map)")?);
                        }
                        popped.reverse();
                        let mut sides = Vec::new();
                        let res = match method.as_str() {
                            "insert" | "set" => {
                                self.execute_builtin_op(BuiltinOp::MapInsert, &popped, &mut sides)?
                            }
                            "get" => self.execute_builtin_op(BuiltinOp::MapGet, &popped, &mut sides)?,
                            "contains" | "has" => {
                                self.execute_builtin_op(BuiltinOp::MapContains, &popped, &mut sides)?
                            }
                            "len" => {
                                if let Some(VmValue::Map(hid)) = popped.first()
                                    && let Some(HeapObject::Map(m)) = self.heap.get(*hid)
                                {
                                    VmValue::Int(m.len() as i64)
                                } else {
                                    return Err(VmError::new("Invalid Map handle in len()"));
                                }
                            }
                            _ => return Err(VmError::new(format!("Map has no method '{}'", method))),
                        };
                        self.stack.push(res);
                        stack_delta = StackDelta::PopManyPush1(popped);
                        if !sides.is_empty() {
                            side_delta = SideDelta::Multi(sides);
                        }
                        handled = true;
                    }
                    VmValue::Str(_) => {
                        let mut popped = Vec::with_capacity(arity_u + 1);
                        for _ in 0..=arity_u {
                            popped.push(self.pop_val("CallMethod(Str)")?);
                        }
                        popped.reverse();
                        let mut sides = Vec::new();
                        let res = match method.as_str() {
                            "len" => self.execute_builtin_op(BuiltinOp::StrLen, &popped, &mut sides)?,
                            "contains" => {
                                self.execute_builtin_op(BuiltinOp::StrContains, &popped, &mut sides)?
                            }
                            "trim" => self.execute_builtin_op(BuiltinOp::StrTrim, &popped, &mut sides)?,
                            "split" => self.execute_builtin_op(BuiltinOp::StrSplit, &popped, &mut sides)?,
                            _ => return Err(VmError::new(format!("Str has no method '{}'", method))),
                        };
                        self.stack.push(res);
                        stack_delta = StackDelta::PopManyPush1(popped);
                        if !sides.is_empty() {
                            side_delta = SideDelta::Multi(sides);
                        }
                        handled = true;
                    }
                    _ => {}
                }
                if !handled {
                    return Err(VmError::new(format!(
                        "Method '{}' not found on receiver {:?}",
                        method, receiver
                    )));
                }
            }
            OpCode::AllocStruct(tmpl_idx) => {
                let (type_name, field_names) = self
                    .current_frame_module()
                    .struct_templates
                    .get(tmpl_idx as usize)
                    .cloned()
                    .ok_or_else(|| VmError::new("Invalid struct template index"))?;
                let mut vals = Vec::with_capacity(field_names.len());
                for _ in 0..field_names.len() {
                    vals.push(self.pop_val("AllocStruct")?);
                }
                vals.reverse();
                let mut fields = BTreeMap::new();
                for (fname, val) in field_names.iter().zip(vals.iter()) {
                    fields.insert(fname.clone(), val.clone());
                }
                let prev_len = self.heap.len();
                let hid = self.heap.len();
                self.heap.push(HeapObject::Struct { type_name, fields });
                self.stack.push(VmValue::Struct(hid));
                stack_delta = StackDelta::PopManyPush1(vals);
                side_delta = SideDelta::HeapTruncate(prev_len);
            }
            OpCode::GetField(const_idx) => {
                let field = match self.current_frame_module().constants.get(const_idx as usize) {
                    Some(Value::Str(s)) => s.clone(),
                    _ => return Err(VmError::new("GetField expected field name constant")),
                };
                let target = self.pop_val("GetField")?;
                let hid = match &target {
                    VmValue::Struct(id) => *id,
                    other => {
                        return Err(VmError::new(format!(
                            "Cannot access field '{}' on {:?}",
                            field, other
                        )));
                    }
                };
                let val = match self.heap.get(hid) {
                    Some(HeapObject::Struct { fields, type_name }) => fields
                        .get(&field)
                        .cloned()
                        .ok_or_else(|| {
                            VmError::new(format!("Form '{}' has no field '{}'", type_name, field))
                        })?,
                    _ => return Err(VmError::new(format!("Invalid struct handle {}", hid))),
                };
                self.stack.push(val);
                stack_delta = StackDelta::Pop1Push1(target);
            }
            OpCode::SetField(const_idx) => {
                let field = match self.current_frame_module().constants.get(const_idx as usize) {
                    Some(Value::Str(s)) => s.clone(),
                    _ => return Err(VmError::new("SetField expected field name constant")),
                };
                let val = self.pop_val("SetField")?;
                let target = self.pop_val("SetField")?;
                let hid = match &target {
                    VmValue::Struct(id) => *id,
                    other => {
                        return Err(VmError::new(format!(
                            "Cannot set field '{}' on {:?}",
                            field, other
                        )));
                    }
                };
                let prev = match self.heap.get_mut(hid) {
                    Some(HeapObject::Struct { fields, .. }) => fields.insert(field.clone(), val.clone()),
                    _ => return Err(VmError::new(format!("Invalid struct handle {}", hid))),
                };
                self.stack.push(val);
                stack_delta = StackDelta::Pop2Push1(target, self.stack.last().unwrap().clone());
                // Note: Pop2Push1 pushed back val? Wait: we popped target, val. Let's be exact:
                // stack before: [..., target, val]. Pop2Push1(a, b) pushes a, then b.
                // Here `self.stack.last()` is `val`! So Pop2Push1(target, val) restores [..., target, val]!
                side_delta = SideDelta::StructFieldSet {
                    id: hid,
                    field,
                    prev,
                };
            }
            OpCode::AllocVec(count) => {
                let mut elems = Vec::with_capacity(count as usize);
                for _ in 0..count {
                    elems.push(self.pop_val("AllocVec")?);
                }
                elems.reverse();
                let prev_len = self.heap.len();
                let hid = self.heap.len();
                self.heap.push(HeapObject::Vec(elems.clone()));
                self.stack.push(VmValue::Vec(hid));
                stack_delta = StackDelta::PopManyPush1(elems);
                side_delta = SideDelta::HeapTruncate(prev_len);
            }
            OpCode::AllocMap => {
                let prev_len = self.heap.len();
                let hid = self.heap.len();
                self.heap.push(HeapObject::Map(BTreeMap::new()));
                self.stack.push(VmValue::Map(hid));
                stack_delta = StackDelta::Push1;
                side_delta = SideDelta::HeapTruncate(prev_len);
            }
            OpCode::IndexGet => {
                let idx_val = self.pop_val("IndexGet")?;
                let target = self.pop_val("IndexGet")?;
                let res = match (&target, &idx_val) {
                    (VmValue::Vec(hid), VmValue::Int(idx)) => match self.heap.get(*hid) {
                        Some(HeapObject::Vec(items)) => {
                            if *idx < 0 || (*idx as usize) >= items.len() {
                                return Err(VmError::new(format!(
                                    "Index out of bounds: index {} for length {}",
                                    idx,
                                    items.len()
                                )));
                            }
                            items[*idx as usize].clone()
                        }
                        _ => return Err(VmError::new("Invalid Vec handle in IndexGet")),
                    },
                    (VmValue::Map(hid), _) => {
                        let key = Self::to_map_key(&idx_val)?;
                        match self.heap.get(*hid) {
                            Some(HeapObject::Map(map)) => map.get(&key).cloned().ok_or_else(|| {
                                VmError::new(format!("Key {:?} not found in Map", key))
                            })?,
                            _ => return Err(VmError::new("Invalid Map handle in IndexGet")),
                        }
                    }
                    _ => {
                        return Err(VmError::new(format!(
                            "Invalid index operation: {:?}[{:?}]",
                            target, idx_val
                        )));
                    }
                };
                self.stack.push(res);
                stack_delta = StackDelta::Pop2Push1(target, idx_val);
            }
            OpCode::IndexSet => {
                let val = self.pop_val("IndexSet")?;
                let idx_val = self.pop_val("IndexSet")?;
                let target = self.pop_val("IndexSet")?;
                match (&target, &idx_val) {
                    (VmValue::Vec(hid), VmValue::Int(idx)) => match self.heap.get_mut(*hid) {
                        Some(HeapObject::Vec(items)) => {
                            if *idx < 0 || (*idx as usize) >= items.len() {
                                return Err(VmError::new(format!(
                                    "Index out of bounds: index {} for length {}",
                                    idx,
                                    items.len()
                                )));
                            }
                            let uidx = *idx as usize;
                            let prev = std::mem::replace(&mut items[uidx], val.clone());
                            side_delta = SideDelta::VecSet {
                                id: *hid,
                                idx: uidx,
                                prev,
                            };
                        }
                        _ => return Err(VmError::new("Invalid Vec handle in IndexSet")),
                    },
                    (VmValue::Map(hid), _) => {
                        let key = Self::to_map_key(&idx_val)?;
                        match self.heap.get_mut(*hid) {
                            Some(HeapObject::Map(map)) => {
                                let prev = map.insert(key.clone(), val.clone());
                                side_delta = SideDelta::MapInsert {
                                    id: *hid,
                                    key,
                                    prev,
                                };
                            }
                            _ => return Err(VmError::new("Invalid Map handle in IndexSet")),
                        }
                    }
                    _ => {
                        return Err(VmError::new(format!(
                            "Invalid index assignment: {:?}[{:?}]",
                            target, idx_val
                        )));
                    }
                }
                self.stack.push(val.clone());
                stack_delta = StackDelta::Pop3Push1(target, idx_val, val);
            }
            OpCode::MakeRange => {
                let end = self.pop_int()?;
                let start = self.pop_int()?;
                self.stack.push(VmValue::Range { start, end });
                stack_delta = StackDelta::Pop2Push1(VmValue::Int(start), VmValue::Int(end));
            }
            OpCode::MakeEnum(t_const, v_const, arity) => {
                let frame_mod = self.current_frame_module();
                let type_name = match frame_mod.constants.get(t_const as usize) {
                    Some(Value::Str(s)) => s.clone(),
                    _ => return Err(VmError::new("MakeEnum expected type name constant")),
                };
                let variant = match frame_mod.constants.get(v_const as usize) {
                    Some(Value::Str(s)) => s.clone(),
                    _ => return Err(VmError::new("MakeEnum expected variant constant")),
                };
                let mut payload = Vec::with_capacity(arity as usize);
                for _ in 0..arity {
                    payload.push(self.pop_val("MakeEnum")?);
                }
                payload.reverse();
                self.stack.push(VmValue::Enum {
                    type_name,
                    variant,
                    payload: payload.clone(),
                });
                stack_delta = StackDelta::PopManyPush1(payload);
            }
            OpCode::CheckEnumVariant(t_const, v_const, expected_arity) => {
                let frame_mod = self.current_frame_module();
                let expected_type = match frame_mod.constants.get(t_const as usize) {
                    Some(Value::Str(s)) => s.clone(),
                    _ => return Err(VmError::new("CheckEnumVariant expected type name")),
                };
                let expected_var = match frame_mod.constants.get(v_const as usize) {
                    Some(Value::Str(s)) => s.clone(),
                    _ => return Err(VmError::new("CheckEnumVariant expected variant")),
                };
                let val = self.pop_val("CheckEnumVariant")?;
                let matched = match &val {
                    VmValue::Enum {
                        type_name,
                        variant,
                        payload,
                    } => {
                        type_name == &expected_type
                            && variant == &expected_var
                            && payload.len() == expected_arity as usize
                    }
                    _ => false,
                };
                self.stack.push(VmValue::Bool(matched));
                stack_delta = StackDelta::Pop1Push1(val);
            }
            OpCode::ExtractEnumField(field_idx) => {
                let val = self.pop_val("ExtractEnumField")?;
                let elem = match &val {
                    VmValue::Enum { payload, .. } => payload
                        .get(field_idx as usize)
                        .cloned()
                        .ok_or_else(|| VmError::new("Enum payload index out of bounds"))?,
                    other => {
                        return Err(VmError::new(format!(
                            "ExtractEnumField on non-enum {:?}",
                            other
                        )));
                    }
                };
                self.stack.push(elem);
                stack_delta = StackDelta::Pop1Push1(val);
            }
            OpCode::TryUnwrap => {
                let val = self.pop_val("TryUnwrap")?;
                match &val {
                    VmValue::Enum {
                        type_name,
                        variant,
                        payload,
                    } if (type_name == "Result" && variant == "Ok")
                        || (type_name == "Option" && variant == "Some") =>
                    {
                        let inner = payload.first().cloned().unwrap_or(VmValue::Unit);
                        self.stack.push(inner);
                        stack_delta = StackDelta::Pop1Push1(val);
                    }
                    VmValue::Enum {
                        type_name,
                        variant,
                        ..
                    } if (type_name == "Result" && variant == "Err")
                        || (type_name == "Option" && variant == "None") =>
                    {
                        return self.finish_frame_and_dispatch_actor(prev_ip, val, true);
                    }
                    other => {
                        return Err(VmError::new(format!(
                            "'?' applied to non-Result/Option value: {:?}",
                            other
                        )));
                    }
                }
            }
            OpCode::IterInit => {
                let iterable = self.pop_val("IterInit")?;
                match &iterable {
                    VmValue::Range { start, end } => {
                        let s = *start;
                        let e = *end;
                        self.stack.push(iterable.clone());
                        self.stack.push(VmValue::Int(s));
                        self.stack.push(VmValue::Int(e));
                        stack_delta = StackDelta::Pop1PushMany(iterable, 3);
                    }
                    VmValue::Vec(hid) => match self.heap.get(*hid) {
                        Some(HeapObject::Vec(items)) => {
                            let len = items.len() as i64;
                            self.stack.push(iterable.clone());
                            self.stack.push(VmValue::Int(0));
                            self.stack.push(VmValue::Int(len));
                            stack_delta = StackDelta::Pop1PushMany(iterable, 3);
                        }
                        _ => return Err(VmError::new("Invalid Vec handle in IterInit")),
                    },
                    other => {
                        return Err(VmError::new(format!(
                            "Cannot iterate over {:?}",
                            other
                        )));
                    }
                };
            }
            OpCode::IterGet => {
                let cur = self.pop_int()?;
                let seq = self.pop_val("IterGet")?;
                let elem = match &seq {
                    VmValue::Range { .. } => VmValue::Int(cur),
                    VmValue::Vec(hid) => match self.heap.get(*hid) {
                        Some(HeapObject::Vec(items)) => items
                            .get(cur as usize)
                            .cloned()
                            .ok_or_else(|| VmError::new("Iterator index out of bounds"))?,
                        _ => return Err(VmError::new("Invalid Vec handle in IterGet")),
                    },
                    _ => return Err(VmError::new("Invalid sequence in IterGet")),
                };
                self.stack.push(elem);
                stack_delta = StackDelta::Pop2Push1(seq, VmValue::Int(cur));
            }
            OpCode::Primordial(op, arity) => {
                let mut args = Vec::with_capacity(arity as usize);
                for _ in 0..arity {
                    args.push(self.stack.pop().unwrap_or(VmValue::Unit));
                }
                args.reverse();

                let frame_depth = self.frames.len();
                let ip = self.frames.last().map(|f| f.ip).unwrap_or(0);
                let stack_len = self.stack.len();
                let history_len = self.history.len();

                let res = match op {
                    PrimordialOp::QAlloc => {
                        let prev_live = self.live_linear_count;
                        let (phase, init_state) = match args.first() {
                            Some(VmValue::Bool(b)) => (QubitPhase::Initialized(*b), Some(*b)),
                            Some(VmValue::Int(i)) => {
                                let b = *i != 0;
                                (QubitPhase::Initialized(b), Some(b))
                            }
                            _ => (
                                QubitPhase::Superposition {
                                    seed: self.quantum_seed,
                                },
                                None,
                            ),
                        };
                        let id = self.next_qubit_id;
                        self.next_qubit_id += 1;
                        while (self.qubits.len() as u64) < id {
                            self.qubits.push(QubitEntry {
                                phase: QubitPhase::Superposition {
                                    seed: self.quantum_seed,
                                },
                                collapsed: None,
                                scrubbed: false,
                            });
                        }
                        self.qubits.push(QubitEntry {
                            phase,
                            collapsed: None,
                            scrubbed: false,
                        });
                        self.live_linear_count += 1;
                        side_delta = SideDelta::QubitAlloc { prev_live };
                        VmValue::Qubit {
                            id,
                            state: init_state,
                        }
                    }
                    PrimordialOp::QMeasure => match args.first() {
                        Some(VmValue::Qubit { id, state }) => {
                            self.ensure_qubit_entry(*id, *state);
                            let idx = *id as usize;
                            if self.qubits[idx].scrubbed {
                                return Err(VmError::new(format!(
                                    "Quantum use-after-scrub: qubit #{} already zeroized",
                                    id
                                )));
                            }
                            if self.qubits[idx].collapsed.is_some()
                                || self.collapsed_qubits.contains(id)
                            {
                                return Err(VmError::new(format!(
                                    "Quantum no-cloning violation: qubit #{} already collapsed",
                                    id
                                )));
                            }
                            let outcome = match self.qubits[idx].phase {
                                QubitPhase::Initialized(b) => b,
                                QubitPhase::Superposition { seed } => {
                                    if *id == 0 && seed == 0 {
                                        true
                                    } else {
                                        let mixed = Self::splitmix64(
                                            id.wrapping_add(seed)
                                                .wrapping_add(0x9e37_79b9_7f4a_7c15),
                                        );
                                        (mixed & 1) == 1
                                    }
                                }
                            };
                            let prev_live = self.live_linear_count;
                            self.qubits[idx].collapsed = Some(outcome);
                            self.collapsed_qubits.push(*id);
                            if self.live_linear_count > 0 {
                                self.live_linear_count -= 1;
                            }
                            side_delta = SideDelta::QubitCollapse {
                                id: *id,
                                prev_live,
                            };
                            VmValue::Bool(outcome)
                        }
                        _ => return Err(VmError::new("q_measure requires a qubit value")),
                    },
                    PrimordialOp::Lethes => {
                        let mut scrub_sides = Vec::new();
                        if let Some(arg) = args.first() {
                            let mut visited = HashSet::new();
                            self.scrub_value_in_place(arg, &mut scrub_sides, &mut visited);
                        }
                        if !scrub_sides.is_empty() {
                            side_delta = SideDelta::Multi(scrub_sides);
                        }
                        VmValue::Int(0)
                    }
                    PrimordialOp::Tears => {
                        let total = self.live_linear_count
                            + self.tcp_streams.len()
                            + self.tcp_listeners.len();
                        VmValue::Int(total as i64)
                    }
                    _ => crate::primordial::execute_primordial(
                        op,
                        &args,
                        self.cycle_count,
                        frame_depth,
                        ip,
                        stack_len,
                        history_len,
                    )?,
                };
                self.stack.push(res);
                stack_delta = StackDelta::PopManyPush1(args);
            }
            OpCode::HostCall(op, arity) => {
                let mut args = Vec::with_capacity(arity as usize);
                for _ in 0..arity {
                    args.push(self.stack.pop().unwrap_or(VmValue::Unit));
                }
                args.reverse();
                let mut sides = Vec::new();
                let res = self.execute_host_op(op, &args, &mut sides)?;
                self.stack.push(res);
                stack_delta = StackDelta::PopManyPush1(args);
                if !sides.is_empty() {
                    side_delta = SideDelta::Multi(sides);
                }
            }
            OpCode::BuiltinCall(op, arity) => {
                let mut args = Vec::with_capacity(arity as usize);
                for _ in 0..arity {
                    args.push(self.stack.pop().unwrap_or(VmValue::Unit));
                }
                args.reverse();
                let mut sides = Vec::new();
                let res = self.execute_builtin_op(op, &args, &mut sides)?;
                self.stack.push(res);
                stack_delta = StackDelta::PopManyPush1(args);
                if !sides.is_empty() {
                    side_delta = SideDelta::Multi(sides);
                }
            }
            OpCode::AllocCap(cap_kind) => {
                let kind = CapKind::from(cap_kind);
                let id = self.caps.len() as u64;
                let prev_live = self.live_linear_count;
                self.caps.push(CapEntry {
                    kind,
                    scrubbed: false,
                });
                self.live_linear_count += 1;
                let depth = self.frames.len();
                self.frame_cap_slots.push((depth, id));
                self.stack.push(VmValue::Cap { id, kind });
                stack_delta = StackDelta::Push1;
                side_delta = SideDelta::CapAlloc {
                    prev_live,
                    pushed_frame_cap: true,
                };
            }
            OpCode::AutoScrubCap(slot) => {
                let bp = self.frames.last().unwrap().base_pointer;
                let abs_idx = bp + slot as usize;
                let prev_stack_len = self.stack.len();
                if abs_idx < self.stack.len()
                    && let VmValue::Cap { id, .. } = self.stack[abs_idx]
                {
                    let mut sides = Vec::new();
                    if let Some(entry) = self.caps.get_mut(id as usize) {
                        let prev_scrubbed = entry.scrubbed;
                        let prev_live = self.live_linear_count;
                        if !entry.scrubbed {
                            entry.scrubbed = true;
                            if self.live_linear_count > 0 {
                                self.live_linear_count -= 1;
                            }
                        }
                        let removed_frame_cap = self
                            .frame_cap_slots
                            .iter()
                            .position(|(_, cid)| *cid == id)
                            .map(|pos| {
                                let (d, c) = self.frame_cap_slots.remove(pos);
                                (pos, d, c)
                            });
                        sides.push(SideDelta::CapScrub {
                            id,
                            prev_scrubbed,
                            prev_live,
                            removed_frame_cap,
                        });
                    }
                    let prev_val = std::mem::replace(&mut self.stack[abs_idx], VmValue::Int(0));
                    sides.push(SideDelta::LocalWrite {
                        abs_idx,
                        prev: prev_val,
                        prev_stack_len,
                    });
                    side_delta = SideDelta::Multi(sides);
                }
            }
            OpCode::ZeroLocal(slot) => {
                let bp = self.frames.last().unwrap().base_pointer;
                let abs_idx = bp + slot as usize;
                let prev_stack_len = self.stack.len();
                if abs_idx < self.stack.len() {
                    let prev = std::mem::replace(&mut self.stack[abs_idx], VmValue::Int(0));
                    side_delta = SideDelta::LocalWrite {
                        abs_idx,
                        prev,
                        prev_stack_len,
                    };
                }
            }
            OpCode::ZeroActorField(fidx) => {
                let aid = self
                    .frames
                    .last()
                    .and_then(|f| f.actor_id)
                    .ok_or_else(|| VmError::new("Actor field zeroed outside actor handler"))?;
                let uidx = fidx as usize;
                if uidx < self.actors[aid].fields.len() {
                    let prev = std::mem::replace(&mut self.actors[aid].fields[uidx], VmValue::Int(0));
                    side_delta = SideDelta::ActorFieldSet {
                        aid,
                        idx: uidx,
                        prev,
                    };
                }
            }
            OpCode::SpawnActor(tidx) => {
                let frame_mod = self.current_frame_module();
                let orig_tmpl = frame_mod
                    .actors
                    .get(tidx as usize)
                    .ok_or_else(|| VmError::new(format!("Invalid actor template #{}", tidx)))?;
                let resolved_tidx = if std::ptr::eq(frame_mod, self.module) {
                    tidx as usize
                } else {
                    self.module
                        .actors
                        .iter()
                        .position(|a| a.name == orig_tmpl.name)
                        .ok_or_else(|| {
                            VmError::new(format!(
                                "Actor '{}' not present in current module",
                                orig_tmpl.name
                            ))
                        })?
                };
                let tmpl = &self.module.actors[resolved_tidx];
                let prev_actors_len = self.actors.len();
                let prev_heap_len = self.heap.len();
                let mut fields = Vec::with_capacity(tmpl.default_fields.len());
                for df in &tmpl.default_fields {
                    let v = match df {
                        FieldDefault::Int(i) => VmValue::Int(*i),
                        FieldDefault::Float(f) => VmValue::Float(*f),
                        FieldDefault::Bool(b) => VmValue::Bool(*b),
                        FieldDefault::Str(s) => VmValue::Str(s.clone()),
                        FieldDefault::EmptyVec => {
                            let hid = self.heap.len();
                            self.heap.push(HeapObject::Vec(Vec::new()));
                            VmValue::Vec(hid)
                        }
                        FieldDefault::EmptyMap => {
                            let hid = self.heap.len();
                            self.heap.push(HeapObject::Map(BTreeMap::new()));
                            VmValue::Map(hid)
                        }
                        FieldDefault::OptionNone => VmValue::Enum {
                            type_name: "Option".to_string(),
                            variant: "None".to_string(),
                            payload: Vec::new(),
                        },
                        FieldDefault::Unit => VmValue::Unit,
                    };
                    fields.push(v);
                }
                let aid = self.actors.len() as u64;
                self.actors.push(ActorInstance {
                    template_idx: resolved_tidx,
                    fields,
                    mailbox: VecDeque::new(),
                    queued: false,
                    dead: false,
                });
                self.stack.push(VmValue::ActorId(aid));
                stack_delta = StackDelta::Push1;
                side_delta = SideDelta::Multi(vec![
                    SideDelta::HeapTruncate(prev_heap_len),
                    SideDelta::ActorSpawn { prev_actors_len },
                ]);
            }
            OpCode::SendMsg(hconst, arity) => {
                let mut args = Vec::with_capacity(arity as usize);
                for _ in 0..arity {
                    args.push(self.pop_val("SendMsg")?);
                }
                args.reverse();
                let target = self.pop_val("SendMsg")?;
                let aid = match &target {
                    VmValue::ActorId(id) => *id as usize,
                    other => {
                        return Err(VmError::new(format!(
                            "send target is not an actor: {:?}",
                            other
                        )));
                    }
                };
                if aid >= self.actors.len() || self.actors[aid].dead {
                    return Err(VmError::new(format!(
                        "Cannot send message to invalid or dead actor #{}",
                        aid
                    )));
                }
                let tmpl_idx = self.actors[aid].template_idx;
                let tmpl = &self.module.actors[tmpl_idx];
                let fn_idx = if hconst == u32::MAX {
                    tmpl.handlers.first().and_then(|h| h.fn_idx)
                } else {
                    let hname = match self.current_frame_module().constants.get(hconst as usize) {
                        Some(Value::Str(s)) => s.as_str(),
                        _ => return Err(VmError::new("SendMsg expected handler name constant")),
                    };
                    let handler = tmpl
                        .handlers
                        .iter()
                        .find(|h| h.name == hname)
                        .ok_or_else(|| {
                            VmError::new(format!(
                                "Actor '{}' has no handler '{}'",
                                tmpl.name, hname
                            ))
                        })?;
                    handler.fn_idx
                };
                let actor = &mut self.actors[aid];
                let prev_queued = actor.queued;
                actor.mailbox.push_back(ActorMessage {
                    fn_idx,
                    args: args.clone(),
                });
                let mut pushed_ready = false;
                if !actor.queued && self.active_actor != Some(aid) {
                    actor.queued = true;
                    self.ready_actors.push_back(aid);
                    pushed_ready = true;
                }
                self.stack.push(VmValue::Unit);
                let mut popped_all = Vec::with_capacity(args.len() + 1);
                popped_all.push(target);
                popped_all.extend(args);
                stack_delta = StackDelta::PopManyPush1(popped_all);
                side_delta = SideDelta::ActorSend {
                    aid,
                    prev_queued,
                    pushed_ready,
                };
            }
            OpCode::LoadActorField(idx) => {
                let aid = self
                    .frames
                    .last()
                    .and_then(|f| f.actor_id)
                    .ok_or_else(|| VmError::new("Actor field accessed outside handler"))?;
                let val = self
                    .actors
                    .get(aid)
                    .and_then(|a| a.fields.get(idx as usize))
                    .cloned()
                    .ok_or_else(|| VmError::new("Actor field index out of bounds"))?;
                self.stack.push(val);
                stack_delta = StackDelta::Push1;
            }
            OpCode::StoreActorField(idx) => {
                let aid = self
                    .frames
                    .last()
                    .and_then(|f| f.actor_id)
                    .ok_or_else(|| VmError::new("Actor field stored outside handler"))?;
                let val = self.pop_val("StoreActorField")?;
                let uidx = idx as usize;
                let actor = self
                    .actors
                    .get_mut(aid)
                    .ok_or_else(|| VmError::new("Invalid actor instance"))?;
                if uidx >= actor.fields.len() {
                    return Err(VmError::new("Actor field index out of bounds"));
                }
                let prev = std::mem::replace(&mut actor.fields[uidx], val.clone());
                stack_delta = StackDelta::Pop1(val);
                side_delta = SideDelta::ActorFieldSet {
                    aid,
                    idx: uidx,
                    prev,
                };
            }
            OpCode::Ret | OpCode::Return => {
                let bp = self.frames.last().map(|f| f.base_pointer).unwrap_or(0);
                let (ret_val, popped_ret) = if self.stack.len() > bp {
                    (self.stack.pop().unwrap_or(VmValue::Unit), true)
                } else {
                    (VmValue::Unit, false)
                };
                return self.finish_frame_and_dispatch_actor(prev_ip, ret_val, popped_ret);
            }
            OpCode::Halt => {
                return Ok(Some(self.stack.pop().unwrap_or(VmValue::Unit)));
            }
        }

        self.history.push(StepDelta {
            prev_ip,
            stack: stack_delta,
            side: side_delta,
        });

        Ok(None)
    }

    pub fn run(&mut self) -> Result<VmValue, VmError> {
        self.init_entry()?;

        while !self.frames.is_empty() {
            if let Some(res) = self.step_forward()?
                && self.frames.is_empty()
            {
                return Ok(res);
            }
        }

        Ok(self.stack.pop().unwrap_or(VmValue::Unit))
    }

    pub fn run_with_locals(
        &mut self,
        initial_locals: Vec<VmValue>,
    ) -> Result<(VmValue, Vec<VmValue>), VmError> {
        self.initial_locals = initial_locals.clone();
        self.globals = initial_locals;
        let val = self.run()?;
        Ok((val, self.last_locals.clone()))
    }

    fn pop_val(&mut self, ctx_op: &str) -> Result<VmValue, VmError> {
        self.stack
            .pop()
            .ok_or_else(|| VmError::new(format!("Stack underflow in {}", ctx_op)))
    }

    fn pop_int(&mut self) -> Result<i64, VmError> {
        match self.stack.pop() {
            Some(VmValue::Int(i)) => Ok(i),
            other => Err(VmError::new(format!(
                "Expected int on stack, found {:?}",
                other
            ))),
        }
    }

    fn pop_bool(&mut self) -> Result<bool, VmError> {
        match self.stack.pop() {
            Some(VmValue::Bool(b)) => Ok(b),
            other => Err(VmError::new(format!(
                "Expected bool on stack, found {:?}",
                other
            ))),
        }
    }
}

pub fn run_vm(module: &BytecodeModule) -> Result<VmValue, VmError> {
    let mut vm = Vm::new(module);
    vm.run()
}

pub fn run_vm_captured(module: &BytecodeModule) -> Result<(VmValue, String), VmError> {
    let mut vm = Vm::new(module);
    vm.set_capture_stdout(true);
    let val = vm.run()?;
    Ok((val, vm.take_captured_stdout()))
}

pub fn run_vm_with_args(module: &BytecodeModule, args: &[String]) -> Result<VmValue, VmError> {
    let mut vm = Vm::new(module);
    vm.set_script_args(args.to_vec());
    vm.run()
}

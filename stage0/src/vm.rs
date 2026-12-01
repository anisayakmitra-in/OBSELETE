use std::collections::HashMap;
use crate::ast::*;
use crate::bytecode::*;
use crate::types::TypedProgram;

#[derive(Debug, Clone, PartialEq)]
pub enum VmValue {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Unit,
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

pub struct Compiler {
    constants: Vec<Value>,
    functions: Vec<CompiledFunction>,
    fn_indices: HashMap<String, u32>,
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
            fn_indices: HashMap::new(),
        }
    }

    fn add_constant(&mut self, val: Value) -> u32 {
        self.constants.push(val);
        (self.constants.len() - 1) as u32
    }

    pub fn compile(mut self, typed: &TypedProgram) -> Result<BytecodeModule, CodegenError> {
        for (idx, func) in typed.functions.iter().enumerate() {
            self.fn_indices.insert(func.name.clone(), idx as u32);
        }

        let mut entry_point = None;

        for (idx, func) in typed.functions.iter().enumerate() {
            if func.name == "main" || func.name == "nexus" || func.name == "apex" {
                entry_point = Some(idx);
            }
            let compiled = self.compile_function(func)?;
            self.functions.push(compiled);
        }

        if entry_point.is_none() && !self.functions.is_empty() {
            entry_point = Some(0);
        }

        Ok(BytecodeModule {
            constants: self.constants,
            functions: self.functions,
            entry_point,
        })
    }

    fn compile_function(&mut self, func: &crate::types::TypedFunction) -> Result<CompiledFunction, CodegenError> {
        let mut locals: HashMap<String, u32> = HashMap::new();
        let mut instructions = Vec::new();

        for param in &func.params {
            let slot = locals.len() as u32;
            locals.insert(param.name.clone(), slot);
        }

        for stmt in &func.body.stmts {
            self.compile_statement(stmt, &mut locals, &mut instructions)?;
        }

        if !matches!(instructions.last(), Some(OpCode::Return) | Some(OpCode::Ret)) {
            let c_idx = self.add_constant(Value::Unit);
            instructions.push(OpCode::LoadConst(c_idx));
            instructions.push(OpCode::Return);
        }

        Ok(CompiledFunction {
            name: func.name.clone(),
            arity: func.params.len(),
            instructions,
            num_locals: locals.len(),
        })
    }

    fn compile_statement(
        &mut self,
        stmt: &Stmt,
        locals: &mut HashMap<String, u32>,
        instructions: &mut Vec<OpCode>,
    ) -> Result<(), CodegenError> {
        match stmt {
            Stmt::Let { name, value, .. } => {
                if let Some(val_expr) = value {
                    self.compile_expression(val_expr, locals, instructions)?;
                } else {
                    let c_idx = self.add_constant(Value::Unit);
                    instructions.push(OpCode::LoadConst(c_idx));
                }
                let slot = locals.len() as u32;
                locals.insert(name.clone(), slot);
                instructions.push(OpCode::StoreLocal(slot));
                Ok(())
            }
            Stmt::Return { value, .. } => {
                if let Some(val_expr) = value {
                    self.compile_expression(val_expr, locals, instructions)?;
                } else {
                    let c_idx = self.add_constant(Value::Unit);
                    instructions.push(OpCode::LoadConst(c_idx));
                }
                instructions.push(OpCode::Return);
                Ok(())
            }
Stmt::WithCap { binding, body, .. } => {
                let slot = locals.len() as u32;
                locals.insert(binding.clone(), slot);
                let c_idx = self.add_constant(Value::Int(1));
                instructions.push(OpCode::LoadConst(c_idx));
                instructions.push(OpCode::StoreLocal(slot));
                for inner in &body.stmts {
                    self.compile_statement(inner, locals, instructions)?;
                }
                Ok(())
            }
            Stmt::Region { body, .. } => {
                for inner in &body.stmts {
                    self.compile_statement(inner, locals, instructions)?;
                }
                Ok(())
            }
            Stmt::Expr { expr, .. } => {
                self.compile_expression(expr, locals, instructions)?;
                Ok(())
            }
        }
    }

    fn compile_expression(
        &mut self,
        expr: &Expr,
        locals: &mut HashMap<String, u32>,
        instructions: &mut Vec<OpCode>,
    ) -> Result<(), CodegenError> {
        match &expr.kind {
            ExprKind::Int { raw, .. } => {
                let val: i64 = raw.parse().unwrap_or(0);
                let idx = self.add_constant(Value::Int(val));
                instructions.push(OpCode::LoadConst(idx));
                Ok(())
            }
            ExprKind::Float { raw, .. } => {
                let val: f64 = raw.parse().unwrap_or(0.0);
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
            ExprKind::Ident(name) => {
                if let Some(&slot) = locals.get(name) {
                    instructions.push(OpCode::LoadLocal(slot));
                    Ok(())
                } else if let Some((prim_op, _)) = crate::primordial::lookup_primordial(name) {
                    instructions.push(OpCode::Primordial(prim_op, 0));
                    Ok(())
                } else {
                    Err(CodegenError::new(format!("Undefined local variable: {}", name)))
                }
            }
            ExprKind::Unary { op, expr: inner } => {
                self.compile_expression(inner, locals, instructions)?;
                match op {
                    UnaryOp::Not => instructions.push(OpCode::Not),
                    UnaryOp::Neg => instructions.push(OpCode::Neg),
                }
                Ok(())
            }
            ExprKind::Binary { op, left, right } => {
                if *op == BinaryOp::Assign
                    && let ExprKind::Ident(ref name) = left.kind
                {
                    self.compile_expression(right, locals, instructions)?;
                    if let Some(&slot) = locals.get(name) {
                        instructions.push(OpCode::StoreLocal(slot));
                        instructions.push(OpCode::LoadLocal(slot));
                        return Ok(());
                    }
                }

                self.compile_expression(left, locals, instructions)?;
                self.compile_expression(right, locals, instructions)?;

                match op {
                    BinaryOp::Add => instructions.push(OpCode::Add),
                    BinaryOp::Sub => instructions.push(OpCode::Sub),
                    BinaryOp::Mul => instructions.push(OpCode::Mul),
                    BinaryOp::Div => instructions.push(OpCode::Div),
                    BinaryOp::Rem => instructions.push(OpCode::Rem),
                    BinaryOp::Eq => instructions.push(OpCode::Equal),
                    BinaryOp::NotEq => instructions.push(OpCode::NotEqual),
                    BinaryOp::Lt => instructions.push(OpCode::LessThan),
                    BinaryOp::LtEq => instructions.push(OpCode::LessEqual),
                    BinaryOp::Gt => instructions.push(OpCode::GreaterThan),
                    BinaryOp::GtEq => instructions.push(OpCode::GreaterEqual),
                    BinaryOp::And => instructions.push(OpCode::And),
                    BinaryOp::Or => instructions.push(OpCode::Or),
                    _ => {}
                }
                Ok(())
            }
            ExprKind::Call { callee, args } => {
                for arg in args {
                    self.compile_expression(arg, locals, instructions)?;
                }
                if let Some(ref fn_name) = crate::primordial::resolve_callee_name(callee) {
                    if let Some(&fn_idx) = self.fn_indices.get(fn_name) {
                        instructions.push(OpCode::Call(fn_idx, args.len() as u32));
                        return Ok(());
                    }
                    if let Some((prim_op, _)) = crate::primordial::lookup_primordial(fn_name) {
                        instructions.push(OpCode::Primordial(prim_op, args.len() as u32));
                        return Ok(());
                    }
                }
                Err(CodegenError::new(format!("Function call target not found: {:?}", callee.kind)))
            }
            ExprKind::If { cond, then_branch, else_branch } => {
                self.compile_expression(cond, locals, instructions)?;
                let jump_if_false_idx = instructions.len();
                instructions.push(OpCode::JumpIfFalse(0)); // placeholder

                for stmt in &then_branch.stmts {
                    self.compile_statement(stmt, locals, instructions)?;
                }

                if let Some(eb) = else_branch {
                    let jump_idx = instructions.len();
                    instructions.push(OpCode::Jump(0)); // placeholder
                    let else_start = instructions.len();
                    instructions[jump_if_false_idx] = OpCode::JumpIfFalse(else_start);

                    for stmt in &eb.stmts {
                        self.compile_statement(stmt, locals, instructions)?;
                    }
                    let after_else = instructions.len();
                    instructions[jump_idx] = OpCode::Jump(after_else);
                } else {
                    let after_then = instructions.len();
                    instructions[jump_if_false_idx] = OpCode::JumpIfFalse(after_then);
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

pub fn compile_to_bytecode(typed: &TypedProgram) -> Result<BytecodeModule, CodegenError> {
    let compiler = Compiler::new();
    compiler.compile(typed)
}

#[derive(Debug, Clone)]
struct CallFrame {
    fn_idx: usize,
    ip: usize,
    base_pointer: usize,
}

#[derive(Debug, Clone)]
pub struct VmSnapshot {
    stack: Vec<VmValue>,
    frames: Vec<CallFrame>,
}

pub struct Vm<'a> {
    module: &'a BytecodeModule,
    stack: Vec<VmValue>,
    frames: Vec<CallFrame>,
    history: Vec<VmSnapshot>,
    pub cycle_count: u64,
}

impl<'a> Vm<'a> {
    pub fn new(module: &'a BytecodeModule) -> Self {
        Self {
            module,
            stack: Vec::with_capacity(1024),
            frames: Vec::with_capacity(64),
            history: Vec::new(),
            cycle_count: 0,
        }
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

        for _ in 0..entry_fn.num_locals {
            self.stack.push(VmValue::Unit);
        }

        self.frames.push(CallFrame {
            fn_idx: entry,
            ip: 0,
            base_pointer: 0,
        });

        Ok(())
    }

    pub fn get_stack(&self) -> &[VmValue] {
        &self.stack
    }

    pub fn get_current_ip(&self) -> usize {
        self.frames.last().map(|f| f.ip).unwrap_or(0)
    }

    pub fn step_back(&mut self) -> Result<(), VmError> {
        if let Some(snapshot) = self.history.pop() {
            self.stack = snapshot.stack;
            self.frames = snapshot.frames;
            Ok(())
        } else {
            Err(VmError::new("Cannot step back: history is empty (at genesis state)"))
        }
    }

    pub fn step_forward(&mut self) -> Result<Option<VmValue>, VmError> {
        if self.frames.is_empty() {
            return Ok(None);
        }

        self.cycle_count = self.cycle_count.wrapping_add(1);

        // Record adjoint history snapshot
        self.history.push(VmSnapshot {
            stack: self.stack.clone(),
            frames: self.frames.clone(),
        });

        let frame = self.frames.last_mut().unwrap();
        let func = &self.module.functions[frame.fn_idx];
        if frame.ip >= func.instructions.len() {
            self.frames.pop();
            return Ok(Some(self.stack.pop().unwrap_or(VmValue::Unit)));
        }

        let instr = func.instructions[frame.ip].clone();
        frame.ip += 1;

        match instr {
            OpCode::LoadConst(idx) => {
                let val = self.module.constants[idx as usize].clone();
                self.stack.push(VmValue::from(val));
            }
            OpCode::LoadLocal(slot) => {
                let bp = self.frames.last().unwrap().base_pointer;
                let val = self.stack[bp + slot as usize].clone();
                self.stack.push(val);
            }
            OpCode::StoreLocal(slot) => {
                let val = self
                    .stack
                    .pop()
                    .ok_or_else(|| VmError::new("Stack underflow on store"))?;
                let bp = self.frames.last().unwrap().base_pointer;
                let target_idx = bp + slot as usize;
                if target_idx >= self.stack.len() {
                    self.stack.resize(target_idx + 1, VmValue::Unit);
                }
                self.stack[target_idx] = val;
            }
            OpCode::Add => {
                let right = self.pop_int()?;
                let left = self.pop_int()?;
                self.stack.push(VmValue::Int(left + right));
            }
            OpCode::Sub => {
                let right = self.pop_int()?;
                let left = self.pop_int()?;
                self.stack.push(VmValue::Int(left - right));
            }
            OpCode::Mul => {
                let right = self.pop_int()?;
                let left = self.pop_int()?;
                self.stack.push(VmValue::Int(left * right));
            }
            OpCode::Div => {
                let right = self.pop_int()?;
                let left = self.pop_int()?;
                if right == 0 {
                    return Err(VmError::new("Division by zero"));
                }
                self.stack.push(VmValue::Int(left / right));
            }
            OpCode::Rem => {
                let right = self.pop_int()?;
                let left = self.pop_int()?;
                if right == 0 {
                    return Err(VmError::new("Remainder by zero"));
                }
                self.stack.push(VmValue::Int(left % right));
            }
            OpCode::Equal => {
                let right = self.stack.pop().unwrap();
                let left = self.stack.pop().unwrap();
                self.stack.push(VmValue::Bool(left == right));
            }
            OpCode::NotEqual => {
                let right = self.stack.pop().unwrap();
                let left = self.stack.pop().unwrap();
                self.stack.push(VmValue::Bool(left != right));
            }
            OpCode::LessThan => {
                let right = self.pop_int()?;
                let left = self.pop_int()?;
                self.stack.push(VmValue::Bool(left < right));
            }
            OpCode::LessEqual => {
                let right = self.pop_int()?;
                let left = self.pop_int()?;
                self.stack.push(VmValue::Bool(left <= right));
            }
            OpCode::GreaterThan => {
                let right = self.pop_int()?;
                let left = self.pop_int()?;
                self.stack.push(VmValue::Bool(left > right));
            }
            OpCode::GreaterEqual => {
                let right = self.pop_int()?;
                let left = self.pop_int()?;
                self.stack.push(VmValue::Bool(left >= right));
            }
            OpCode::Not => {
                let val = self.pop_bool()?;
                self.stack.push(VmValue::Bool(!val));
            }
            OpCode::And => {
                let right = self.pop_bool()?;
                let left = self.pop_bool()?;
                self.stack.push(VmValue::Bool(left && right));
            }
            OpCode::Or => {
                let right = self.pop_bool()?;
                let left = self.pop_bool()?;
                self.stack.push(VmValue::Bool(left || right));
            }
            OpCode::Neg => {
                let val = self.pop_int()?;
                self.stack.push(VmValue::Int(-val));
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
            }
            OpCode::Call(fn_idx, arity) => {
                let target_fn = &self.module.functions[fn_idx as usize];
                let base_pointer = self.stack.len() - arity as usize;
                for _ in arity as usize..target_fn.num_locals {
                    self.stack.push(VmValue::Unit);
                }
                self.frames.push(CallFrame {
                    fn_idx: fn_idx as usize,
                    ip: 0,
                    base_pointer,
                });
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

                let res = crate::primordial::execute_primordial(
                    op,
                    &args,
                    self.cycle_count,
                    frame_depth,
                    ip,
                    stack_len,
                    history_len,
                )?;
                self.stack.push(res);
            }
            OpCode::Ret | OpCode::Return => {
                let ret_val = self.stack.pop().unwrap_or(VmValue::Unit);
                let finished_frame = self.frames.pop().unwrap();
                self.stack.truncate(finished_frame.base_pointer);
                self.stack.push(ret_val);

                if self.frames.is_empty() {
                    return Ok(Some(self.stack.pop().unwrap_or(VmValue::Unit)));
                }
            }
            OpCode::Halt => {
                return Ok(Some(self.stack.pop().unwrap_or(VmValue::Unit)));
            }
            _ => {}
        }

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

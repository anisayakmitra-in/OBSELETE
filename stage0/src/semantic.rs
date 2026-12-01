use std::collections::HashMap;
use crate::ast::*;
use crate::token::Span;
use crate::types::*;

#[derive(Debug, Clone)]
pub struct Symbol {
    pub name: String,
    pub ty: SemType,
    pub is_mut: bool,
    pub is_linear: bool,
    pub consumed: bool,
    pub span: Span,
}

pub struct Scope {
    pub symbols: HashMap<String, Symbol>,
}

impl Scope {
    pub fn new() -> Self {
        Self {
            symbols: HashMap::new(),
        }
    }
}

impl Default for Scope {
    fn default() -> Self {
        Self::new()
    }
}

pub struct TypeChecker {
    scopes: Vec<Scope>,
    current_fn_ret: Option<SemType>,
}

impl Default for TypeChecker {
    fn default() -> Self {
        Self::new()
    }
}

impl TypeChecker {
    pub fn new() -> Self {
        Self {
            scopes: vec![Scope::new()],
            current_fn_ret: None,
        }
    }

fn snapshot_linear_state(&self) -> Vec<HashMap<String, bool>> {
        self.scopes
            .iter()
            .map(|s| {
                s.symbols
                    .iter()
                    .filter(|(_, sym)| sym.is_linear)
                    .map(|(k, sym)| (k.clone(), sym.consumed))
                    .collect()
            })
            .collect()
    }

    fn restore_linear_state(&mut self, snap: &[HashMap<String, bool>]) {
        for (scope, saved) in self.scopes.iter_mut().zip(snap.iter()) {
            for (k, was_consumed) in saved {
                if let Some(sym) = scope.symbols.get_mut(k) {
                    sym.consumed = *was_consumed;
                }
            }
        }
    }

    fn enter_scope(&mut self) {
        self.scopes.push(Scope::new());
    }

    fn exit_scope(&mut self) -> Result<(), TypeError> {
        let scope = self.scopes.pop().expect("cannot pop global scope");
        for (_, sym) in scope.symbols {
            if sym.is_linear && !sym.consumed {
                return Err(TypeError::new(
                    TypeErrorKind::LinearValueNotConsumed(sym.name),
                    sym.span,
                ));
            }
        }
        Ok(())
    }

    fn define(&mut self, symbol: Symbol) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.symbols.insert(symbol.name.clone(), symbol);
        }
    }

    fn lookup(&self, name: &str) -> Option<&Symbol> {
        for scope in self.scopes.iter().rev() {
            if let Some(sym) = scope.symbols.get(name) {
                return Some(sym);
            }
        }
        None
    }

    fn lookup_mut(&mut self, name: &str) -> Option<&mut Symbol> {
        for scope in self.scopes.iter_mut().rev() {
            if let Some(sym) = scope.symbols.get_mut(name) {
                return Some(sym);
            }
        }
        None
    }

    fn resolve_type(&self, ty: &Type) -> SemType {
        match ty {
            Type::Named(name) => match name.as_str() {
                "i32" | "quant" => SemType::I32,
                "i64" => SemType::I64,
                "u64" => SemType::U64,
                "f32" | "sink" => SemType::F32,
                "f64" | "single" => SemType::F64,
                "bool" | "tik" | "thik" => SemType::Bool,
                "qubit" => SemType::Qubit,
                "String" | "string" | "strand" | "hunk" | "still" => SemType::Str,
                _ => SemType::Custom(name.clone()),
            },
            Type::Linear(inner) => SemType::Linear(Box::new(self.resolve_type(inner))),
        }
    }

    pub fn check_program(&mut self, program: &Program) -> Result<TypedProgram, TypeError> {
        let mut functions = Vec::new();

        // Pass 1: Register top-level items
        for item in &program.items {
            match item {
                Item::Function(func) => {
                    let ret_ty = func
                        .ret_type
                        .as_ref()
                        .map(|t| self.resolve_type(t))
                        .unwrap_or(SemType::Unit);
                    self.define(Symbol {
                        name: func.name.clone(),
                        ty: ret_ty,
                        is_mut: false,
                        is_linear: false,
                        consumed: false,
                        span: func.span,
                    });
                }
                Item::Actor(actor) => {
                    self.define(Symbol {
                        name: actor.name.clone(),
                        ty: SemType::Custom(actor.name.clone()),
                        is_mut: false,
                        is_linear: false,
                        consumed: false,
                        span: actor.span,
                    });
                }
                _ => {}
            }
        }

        // Pass 2: Typecheck bodies
        for item in &program.items {
            match item {
                Item::Function(func) => {
                    let typed_fn = self.check_function(func)?;
                    functions.push(typed_fn);
                }
                Item::Actor(actor) => {
                    self.check_actor(actor)?;
                }
                Item::TypeDecl(TypeDecl::Struct { name, fields, .. }) => {
                    for field in fields {
                        let fty = self.resolve_type(&field.ty);
                        if fty.is_linear() {
                            return Err(TypeError::new(
                                TypeErrorKind::InvalidCapabilityType(format!(
                                    "cannot store linear field '{}' inside non-linear form '{}'",
                                    field.name, name
                                )),
                                field.span,
                            ));
                        }
                    }
                }
                Item::TypeDecl(TypeDecl::Enum { .. }) | Item::ModePragma { .. } => {}
            }
        }

        Ok(TypedProgram { functions })
    }

    fn check_function(&mut self, func: &Function) -> Result<TypedFunction, TypeError> {
        let ret_type = func
            .ret_type
            .as_ref()
            .map(|t| self.resolve_type(t))
            .unwrap_or(SemType::Unit);

        self.current_fn_ret = Some(ret_type.clone());
        self.enter_scope();

        for param in &func.params {
            let ty = self.resolve_type(&param.ty);
            let is_linear = param.is_linear || ty.is_linear();
            self.define(Symbol {
                name: param.name.clone(),
                ty,
                is_mut: param.is_mut,
                is_linear,
                consumed: false,
                span: param.span,
            });
        }

        for stmt in &func.body.stmts {
            self.check_statement(stmt)?;
        }
        self.exit_scope()?;
        self.current_fn_ret = None;

        Ok(TypedFunction {
            name: func.name.clone(),
            params: func.params.clone(),
            ret_type,
            body: func.body.clone(),
        })
    }

    fn check_actor(&mut self, actor: &Actor) -> Result<(), TypeError> {
        self.enter_scope();
        for field in &actor.state {
            let ty = self.resolve_type(&field.ty);
            self.define(Symbol {
                name: field.name.clone(),
                ty,
                is_mut: true,
                is_linear: false,
                consumed: false,
                span: field.span,
            });
        }

        for handler in &actor.handlers {
            if let Some(body) = &handler.body {
                self.enter_scope();
                for param in &handler.params {
                    let ty = self.resolve_type(&param.ty);
                    let is_linear = param.is_linear || ty.is_linear();
                    self.define(Symbol {
                        name: param.name.clone(),
                        ty,
                        is_mut: param.is_mut,
                        is_linear,
                        consumed: false,
                        span: param.span,
                    });
                }
                self.check_block(body)?;
                self.exit_scope()?;
            }
        }

        self.exit_scope()?;
        Ok(())
    }

    fn check_block(&mut self, block: &Block) -> Result<(), TypeError> {
        self.enter_scope();
        for stmt in &block.stmts {
            self.check_statement(stmt)?;
        }
        self.exit_scope()?;
        Ok(())
    }

    fn check_statement(&mut self, stmt: &Stmt) -> Result<(), TypeError> {
        match stmt {
            Stmt::Let {
                name,
                is_mut,
                ty,
                value,
                span,
            } => {
                let val_ty = if let Some(val_expr) = value {
                    Some(self.check_expression(val_expr)?)
                } else {
                    None
                };

                let declared_ty = ty.as_ref().map(|t| self.resolve_type(t));

                let final_ty = match (declared_ty, val_ty) {
                    (Some(d), Some(v)) => {
                        if d != v {
                            return Err(TypeError::new(
                                TypeErrorKind::TypeMismatch {
                                    expected: d,
                                    found: v,
                                },
                                *span,
                            ));
                        }
                        d
                    }
                    (Some(d), None) => d,
                    (None, Some(v)) => v,
                    (None, None) => SemType::Unit,
                };

                let is_linear = final_ty.is_linear();
                self.define(Symbol {
                    name: name.clone(),
                    ty: final_ty,
                    is_mut: *is_mut,
                    is_linear,
                    consumed: false,
                    span: *span,
                });
                Ok(())
            }
            Stmt::Return { value, span } => {
                let ret_ty = if let Some(expr) = value {
                    self.check_expression(expr)?
                } else {
                    SemType::Unit
                };

                if let Some(expected) = &self.current_fn_ret
                    && expected != &ret_ty
                {
                    return Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: expected.clone(),
                            found: ret_ty,
                        },
                        *span,
                    ));
                }
                Ok(())
            }
Stmt::WithCap {
                cap_type,
                binding,
                body,
                span,
            } => {
                let resolved = self.resolve_type(cap_type);
                if !resolved.is_linear() {
                    return Err(TypeError::new(
                        TypeErrorKind::InvalidCapabilityType(format!(
                            "with-block capability '{}' must be linear (@Type)",
                            binding
                        )),
                        *span,
                    ));
                }
                self.enter_scope();
                self.define(Symbol {
                    name: binding.clone(),
                    ty: resolved,
                    is_mut: false,
                    is_linear: true,
                    consumed: false,
                    span: *span,
                });
                for inner in &body.stmts {
                    self.check_statement(inner)?;
                }
                // Scoped capability blocks auto-scrub their bound capability on exit.
                if let Some(sym) = self.lookup_mut(binding) {
                    sym.consumed = true;
                }
                self.exit_scope()?;
                Ok(())
            }
            Stmt::Region { body, .. } => {
                self.check_block(body)
            }
            Stmt::Expr { expr, .. } => {
                self.check_expression(expr)?;
                Ok(())
            }
        }
    }

    fn check_expression(&mut self, expr: &Expr) -> Result<SemType, TypeError> {
        match &expr.kind {
            ExprKind::Int { suffix, .. } => {
                if let Some(s) = suffix {
                    match s.as_str() {
                        "u64" => Ok(SemType::U64),
                        "i64" => Ok(SemType::I64),
                        _ => Ok(SemType::I32),
                    }
                } else {
                    Ok(SemType::I32)
                }
            }
            ExprKind::Float { suffix, .. } => {
                if let Some(s) = suffix {
                    match s.as_str() {
                        "f32" => Ok(SemType::F32),
                        _ => Ok(SemType::F64),
                    }
                } else {
                    Ok(SemType::F64)
                }
            }
            ExprKind::Str(_) | ExprKind::RawStr(_) => Ok(SemType::Str),
            ExprKind::Bool(_) => Ok(SemType::Bool),
            ExprKind::Ident(name) => {
                if let Some(sym) = self.lookup_mut(name) {
                    if sym.is_linear {
                        if sym.consumed {
                            return Err(TypeError::new(
                                TypeErrorKind::LinearValueUsedAfterMove(name.clone()),
                                expr.span,
                            ));
                        }
                        sym.consumed = true;
                    }
                    Ok(sym.ty.clone())
                } else if let Some((_, ret_ty)) = crate::primordial::lookup_primordial(name) {
                    Ok(ret_ty)
                } else {
                    Err(TypeError::new(
                        TypeErrorKind::UndefinedSymbol(name.clone()),
                        expr.span,
                    ))
                }
            }
            ExprKind::Unary { op: _, expr: inner } => {
                self.check_expression(inner)
            }
            ExprKind::Binary { op, left, right } => {
                if *op == BinaryOp::Assign
                    && let ExprKind::Ident(ref name) = left.kind
                {
                    let sym = if let Some(s) = self.lookup(name) {
                        s.clone()
                    } else {
                        return Err(TypeError::new(
                            TypeErrorKind::UndefinedSymbol(name.clone()),
                            left.span,
                        ));
                    };

                    if !sym.is_mut {
                        return Err(TypeError::new(
                            TypeErrorKind::CannotAssignImmutable(name.clone()),
                            expr.span,
                        ));
                    }

                    let right_ty = self.check_expression(right)?;
                    if sym.ty != right_ty {
                        return Err(TypeError::new(
                            TypeErrorKind::TypeMismatch {
                                expected: sym.ty,
                                found: right_ty,
                            },
                            expr.span,
                        ));
                    }
                    return Ok(sym.ty);
                }

                let left_ty = self.check_expression(left)?;
                let right_ty = self.check_expression(right)?;
                if left_ty != right_ty {
                    return Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: left_ty,
                            found: right_ty,
                        },
                        expr.span,
                    ));
                }

                match op {
                    BinaryOp::Eq
                    | BinaryOp::NotEq
                    | BinaryOp::Lt
                    | BinaryOp::LtEq
                    | BinaryOp::Gt
                    | BinaryOp::GtEq => Ok(SemType::Bool),
                    BinaryOp::And | BinaryOp::Or => {
                        if left_ty != SemType::Bool {
                            return Err(TypeError::new(
                                TypeErrorKind::TypeMismatch {
                                    expected: SemType::Bool,
                                    found: left_ty,
                                },
                                left.span,
                            ));
                        }
                        Ok(SemType::Bool)
                    }
                    _ => Ok(left_ty),
                }
            }
            ExprKind::Call { callee, args } => {
                if let Some(ref fn_name) = crate::primordial::resolve_callee_name(callee) {
                    if fn_name == "q_measure" {
                        if args.len() != 1 {
                            return Err(TypeError::new(
                                TypeErrorKind::Custom("q_measure expects exactly 1 qubit argument".into()),
                                expr.span,
                            ));
                        }
                        let arg_ty = self.check_expression(&args[0])?;
                        if arg_ty != SemType::Qubit {
                            return Err(TypeError::new(
                                TypeErrorKind::TypeMismatch {
                                    expected: SemType::Qubit,
                                    found: arg_ty,
                                },
                                args[0].span,
                            ));
                        }
                        return Ok(SemType::Bool);
                    }

                    if let Some((_, ret_ty)) = crate::primordial::lookup_primordial(fn_name) {
                        for arg in args {
                            self.check_expression(arg)?;
                        }
                        return Ok(ret_ty);
                    }

                    if let Some(cap_kind) = crate::capabilities::is_io_operation(fn_name) {
                    let expected_cap = cap_kind.required_type_name();
                    let mut found_cap_arg = None;

                    for arg in args {
                        let ty = self.check_expression(arg)?;
                        match &ty {
                            SemType::Custom(name) if name == expected_cap => {
                                found_cap_arg = Some(false); // non-linear
                            }
                            SemType::Linear(inner) => {
                                if let SemType::Custom(name) = &**inner
                                    && name == expected_cap
                                {
                                    found_cap_arg = Some(true); // valid linear
                                }
                            }
                            _ => {}
                        }
                    }

                    match found_cap_arg {
                        Some(true) => return Ok(SemType::I32),
                        Some(false) => {
                            return Err(TypeError::new(
                                TypeErrorKind::InvalidCapabilityType(expected_cap.to_string()),
                                expr.span,
                            ));
                        }
                        None => {
                            return Err(TypeError::new(
                                TypeErrorKind::MissingCapability(expected_cap.to_string()),
                                expr.span,
                            ));
                        }
                    }
                }
            }

                let callee_ty = self.check_expression(callee)?;
                for arg in args {
                    self.check_expression(arg)?;
                }
                Ok(callee_ty)
            }
            ExprKind::MemberAccess { target, .. } => {
                self.check_expression(target)
            }
            ExprKind::If { cond, then_branch, else_branch } => {
                let cond_ty = self.check_expression(cond)?;
                if cond_ty != SemType::Bool {
                    return Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: SemType::Bool,
                            found: cond_ty,
                        },
                        cond.span,
                    ));
                }
                let pre_snap = self.snapshot_linear_state();
                self.check_block(then_branch)?;
                let then_snap = self.snapshot_linear_state();

                self.restore_linear_state(&pre_snap);
                if let Some(eb) = else_branch {
                    self.check_block(eb)?;
                }
                let else_snap = self.snapshot_linear_state();

                for (scope, (then_map, else_map)) in self
                    .scopes
                    .iter()
                    .zip(then_snap.iter().zip(else_snap.iter()))
                {
                    for (name, then_c) in then_map {
                        let else_c = else_map.get(name).copied().unwrap_or(*then_c);
                        if *then_c != else_c {
                            let span = scope.symbols.get(name).map(|s| s.span).unwrap_or(cond.span);
                            return Err(TypeError::new(
                                TypeErrorKind::LinearValueNotConsumed(name.clone()),
                                span,
                            ));
                        }
                    }
                }
                Ok(SemType::Unit)
            }
            ExprKind::Match { target, arms } => {
                self.check_expression(target)?;
                for arm in arms {
                    self.check_expression(&arm.pattern)?;
                    self.check_expression(&arm.body)?;
                }
                Ok(SemType::Unit)
            }
            ExprKind::Spawn(target) => {
                self.check_expression(target)?;
                Ok(SemType::Custom("ActorRef".into()))
            }
            ExprKind::Send { target, msg } => {
                self.check_expression(target)?;
                self.check_expression(msg)?;
                Ok(SemType::Unit)
            }
            ExprKind::Block(blk) => {
                self.check_block(blk)?;
                Ok(SemType::Unit)
            }
        }
    }
}

pub fn check(program: &Program) -> Result<TypedProgram, TypeError> {
    let mut checker = TypeChecker::new();
    checker.check_program(program)
}

use std::collections::{HashMap, HashSet};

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
    pub used_by_io: bool,
    pub auto_scrub: bool,
    pub deferred_uaf: Option<Span>,
    pub deferred_leak: Option<Span>,
    pub deferred_borrow: Option<Span>,
    pub empty_placeholder: bool,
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

#[derive(Debug, Clone)]
pub struct ExportedFn {
    pub params: Vec<SemType>,
    pub ret_type: SemType,
    pub generic_params: Vec<String>,
    pub is_method: bool,
    pub self_is_mut: bool,
    pub mangled_name: String,
}

#[derive(Debug, Clone)]
pub enum ExportedTypeKind {
    Struct {
        fields: Vec<(String, SemType, Span)>,
    },
    Enum {
        variants: Vec<(String, Vec<SemType>)>,
    },
    Alias {
        target: Type,
        resolved: SemType,
    },
    Actor {
        handlers: Vec<(String, Vec<SemType>)>,
    },
}

#[derive(Debug, Clone)]
pub struct ExportedType {
    pub defining_mod_id: usize,
    pub name: String,
    pub kind: ExportedTypeKind,
    pub methods: HashMap<String, ExportedFn>,
}

#[derive(Debug, Clone, Default)]
pub struct ModuleInterface {
    pub id: usize,
    pub functions: HashMap<String, ExportedFn>,
    pub canons: HashMap<String, (SemType, Expr)>,
    pub types: HashMap<String, ExportedType>,
    pub transitive_types: HashMap<(usize, String), ExportedType>,
}

#[derive(Debug, Clone)]
struct FunctionSig {
    params: Vec<SemType>,
    ret: SemType,
    generic_params: Vec<String>,
    is_method: bool,
    self_is_mut: bool,
    mangled_name: String,
}

#[derive(Debug, Clone)]
struct StructSchema {
    fields: Vec<(String, SemType, Span)>,
}

#[derive(Debug, Clone)]
struct EnumSchema {
    variants: Vec<(String, Vec<SemType>)>,
}

type LinearSnap = Vec<HashMap<String, (bool, bool, bool)>>;
type TypeKey = (usize, String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockDiv {
    Normal,
    DivergesLoop,
    DivergesReturn,
}

#[derive(Debug, Clone)]
struct DeferredSymbolCheck {
    name: String,
    ty: SemType,
    is_linear: bool,
    span: Span,
    deferred_uaf: Option<Span>,
    deferred_leak: Option<Span>,
    unconsumed: bool,
}

#[derive(Debug, Clone)]
struct LoopContext {
    outer_scope_len: usize,
    pre_snap: LinearSnap,
    reported_outer_moves: HashSet<String>,
    reported_outer_leaks: HashSet<String>,
    cleared_outer_empty_placeholders: HashSet<(usize, String)>,
}

#[derive(Debug, Clone)]
struct ClosureBorrowContext {
    outer_len: usize,
    borrows: Vec<(usize, String, Span)>,
}

pub struct TypeChecker {
    scopes: Vec<Scope>,
    type_aliases: HashMap<TypeKey, Type>,
    imported_aliases: HashMap<TypeKey, SemType>,
    struct_schemas: HashMap<TypeKey, StructSchema>,
    enum_schemas: HashMap<TypeKey, EnumSchema>,
    fn_sigs: HashMap<String, FunctionSig>,
    impl_methods: HashMap<(TypeKey, String), FunctionSig>,
    actor_handlers: HashMap<(String, String), Vec<SemType>>,
    actor_schemas: HashMap<TypeKey, Vec<(String, Vec<SemType>)>>,
    resolved_sends: HashMap<(usize, usize, usize, usize), (usize, String)>,
    const_exprs: HashMap<String, Expr>,
    type_vars: Vec<Option<SemType>>,
    active_generic_params: HashSet<String>,
    current_fn_ret: Option<SemType>,
    loop_stack: Vec<LoopContext>,
    fn_scope_start: usize,
    mod_id: usize,
    is_root: bool,
    imports: HashMap<String, ModuleInterface>,
    local_fn_names: HashSet<String>,
    local_actor_names: HashSet<String>,
    repl_global_names: HashSet<String>,
    unqualified_type_mods: HashMap<String, usize>,
    ambiguous_imported_types: HashSet<String>,
    recovering: bool,
    errors: Vec<TypeError>,
    deferred_borrow_copies: Vec<(SemType, Span, &'static str)>,
    deferred_symbol_checks: Vec<DeferredSymbolCheck>,
    closure_borrows: Vec<ClosureBorrowContext>,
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
            type_aliases: HashMap::new(),
            imported_aliases: HashMap::new(),
            struct_schemas: HashMap::new(),
            enum_schemas: HashMap::new(),
            fn_sigs: HashMap::new(),
            impl_methods: HashMap::new(),
            actor_handlers: HashMap::new(),
            actor_schemas: HashMap::new(),
            resolved_sends: HashMap::new(),
            const_exprs: HashMap::new(),
            type_vars: Vec::new(),
            active_generic_params: HashSet::new(),
            current_fn_ret: None,
            loop_stack: Vec::new(),
            fn_scope_start: 1,
            mod_id: 0,
            is_root: true,
            imports: HashMap::new(),
            local_fn_names: HashSet::new(),
            local_actor_names: HashSet::new(),
            repl_global_names: HashSet::new(),
            unqualified_type_mods: HashMap::new(),
            ambiguous_imported_types: HashSet::new(),
            recovering: false,
            errors: Vec::new(),
            deferred_borrow_copies: Vec::new(),
            deferred_symbol_checks: Vec::new(),
            closure_borrows: Vec::new(),
        }
    }

    fn with_module_env(
        mod_id: usize,
        is_root: bool,
        imports: HashMap<String, ModuleInterface>,
    ) -> Self {
        let mut tc = Self::new();
        tc.mod_id = mod_id;
        tc.is_root = is_root;
        tc.imports = imports;
        tc
    }

    fn mangle_fn_name(&self, name: &str) -> String {
        if self.is_root {
            name.to_string()
        } else {
            format!("__m{}__{}", self.mod_id, name)
        }
    }

    fn mangle_actor_name(&self, name: &str) -> String {
        if self.is_root {
            name.to_string()
        } else {
            format!("__m{}__{}", self.mod_id, name)
        }
    }

    fn canonical_type_name(&self, def_mod: usize, raw_name: &str) -> String {
        if self.is_root && def_mod == self.mod_id {
            raw_name.to_string()
        } else {
            format!("__m{}__{}", def_mod, raw_name)
        }
    }

    fn resolve_canonical_struct_or_enum_name(&self, raw: &str) -> Option<String> {
        if let Some((ns, tname)) = raw.split_once("::") {
            let iface = self.imports.get(ns)?;
            let et = iface.types.get(tname)?;
            match &et.kind {
                ExportedTypeKind::Alias { resolved, .. } => {
                    match self.apply(resolved) {
                        SemType::Struct { mod_id, name }
                        | SemType::Enum { mod_id, name }
                        | SemType::Actor { mod_id, name } => {
                            Some(self.canonical_type_name(mod_id, &name))
                        }
                        _ => Some(self.canonical_type_name(et.defining_mod_id, &et.name)),
                    }
                }
                _ => Some(self.canonical_type_name(et.defining_mod_id, &et.name)),
            }
        } else {
            let def_mod = *self.unqualified_type_mods.get(raw)?;
            let key = (def_mod, raw.to_string());
            if self.type_aliases.contains_key(&key) || self.imported_aliases.contains_key(&key) {
                match self.resolve_type(&Type::Named(raw.to_string())) {
                    SemType::Struct { mod_id, name }
                    | SemType::Enum { mod_id, name }
                    | SemType::Actor { mod_id, name } => {
                        return Some(self.canonical_type_name(mod_id, &name));
                    }
                    _ => {}
                }
            }
            Some(self.canonical_type_name(def_mod, raw))
        }
    }

    fn mangle_method_name(&self, target: &str, method: &str) -> String {
        if let Some(canon) = self.resolve_canonical_struct_or_enum_name(target) {
            format!("{}__{}", canon, method)
        } else if self.is_root {
            format!("{}__{}", target, method)
        } else {
            format!("__m{}__{}__{}", self.mod_id, target, method)
        }
    }

    fn fresh_var(&mut self) -> SemType {
        let id = self.type_vars.len() as u32;
        self.type_vars.push(None);
        SemType::TypeVar(id)
    }

    fn remap_type_vars(&mut self, ty: &SemType, map: &mut HashMap<u32, SemType>) -> SemType {
        match ty {
            SemType::TypeVar(id) => {
                if let Some(mapped) = map.get(id) {
                    mapped.clone()
                } else {
                    let fresh = self.fresh_var();
                    map.insert(*id, fresh.clone());
                    fresh
                }
            }
            SemType::Linear(inner) => {
                SemType::Linear(Box::new(self.remap_type_vars(inner, map)))
            }
            SemType::Vec(elem) => SemType::Vec(Box::new(self.remap_type_vars(elem, map))),
            SemType::Map(k, v) => SemType::Map(
                Box::new(self.remap_type_vars(k, map)),
                Box::new(self.remap_type_vars(v, map)),
            ),
            SemType::Option(inner) => {
                SemType::Option(Box::new(self.remap_type_vars(inner, map)))
            }
            SemType::Result(ok, err) => SemType::Result(
                Box::new(self.remap_type_vars(ok, map)),
                Box::new(self.remap_type_vars(err, map)),
            ),
            SemType::Fn { params, ret } => SemType::Fn {
                params: params
                    .iter()
                    .map(|p| self.remap_type_vars(p, map))
                    .collect(),
                ret: Box::new(self.remap_type_vars(ret, map)),
            },
            other => other.clone(),
        }
    }

    fn apply_with_vars(type_vars: &[Option<SemType>], ty: &SemType) -> SemType {
        match ty {
            SemType::TypeVar(id) => {
                if let Some(Some(bound)) = type_vars.get(*id as usize) {
                    Self::apply_with_vars(type_vars, bound)
                } else {
                    SemType::TypeVar(*id)
                }
            }
            SemType::Linear(inner) => {
                SemType::Linear(Box::new(Self::apply_with_vars(type_vars, inner)))
            }
            SemType::Vec(elem) => SemType::Vec(Box::new(Self::apply_with_vars(type_vars, elem))),
            SemType::Map(k, v) => SemType::Map(
                Box::new(Self::apply_with_vars(type_vars, k)),
                Box::new(Self::apply_with_vars(type_vars, v)),
            ),
            SemType::Option(inner) => {
                SemType::Option(Box::new(Self::apply_with_vars(type_vars, inner)))
            }
            SemType::Result(ok, err) => SemType::Result(
                Box::new(Self::apply_with_vars(type_vars, ok)),
                Box::new(Self::apply_with_vars(type_vars, err)),
            ),
            SemType::Fn { params, ret } => SemType::Fn {
                params: params
                    .iter()
                    .map(|p| Self::apply_with_vars(type_vars, p))
                    .collect(),
                ret: Box::new(Self::apply_with_vars(type_vars, ret)),
            },
            other => other.clone(),
        }
    }

    fn apply(&self, ty: &SemType) -> SemType {
        Self::apply_with_vars(&self.type_vars, ty)
    }

    fn type_has_var(ty: &SemType) -> bool {
        match ty {
            SemType::TypeVar(_) => true,
            SemType::Linear(inner) | SemType::Vec(inner) | SemType::Option(inner) => {
                Self::type_has_var(inner)
            }
            SemType::Map(a, b) | SemType::Result(a, b) => {
                Self::type_has_var(a) || Self::type_has_var(b)
            }
            SemType::Fn { params, ret } => {
                params.iter().any(Self::type_has_var) || Self::type_has_var(ret)
            }
            _ => false,
        }
    }

    fn symbol_is_linear(type_vars: &[Option<SemType>], sym: &Symbol) -> bool {
        sym.is_linear || Self::apply_with_vars(type_vars, &sym.ty).is_linear()
    }

    fn is_symbol_linear(&self, sym: &Symbol) -> bool {
        Self::symbol_is_linear(&self.type_vars, sym)
    }

    fn occurs(&self, var_id: u32, ty: &SemType) -> bool {
        match self.apply(ty) {
            SemType::TypeVar(id) => id == var_id,
            SemType::Linear(inner) | SemType::Vec(inner) | SemType::Option(inner) => {
                self.occurs(var_id, &inner)
            }
            SemType::Map(a, b) | SemType::Result(a, b) => {
                self.occurs(var_id, &a) || self.occurs(var_id, &b)
            }
            SemType::Fn { params, ret } => {
                params.iter().any(|p| self.occurs(var_id, p)) || self.occurs(var_id, &ret)
            }
            _ => false,
        }
    }

    fn instantiate_type(
        &mut self,
        ty: &SemType,
        subst: &mut HashMap<String, SemType>,
    ) -> SemType {
        match ty {
            SemType::GenericParam(name) => subst
                .entry(name.clone())
                .or_insert_with(|| {
                    let id = self.type_vars.len() as u32;
                    self.type_vars.push(None);
                    SemType::TypeVar(id)
                })
                .clone(),
            SemType::Linear(inner) => SemType::Linear(Box::new(self.instantiate_type(inner, subst))),
            SemType::Vec(elem) => SemType::Vec(Box::new(self.instantiate_type(elem, subst))),
            SemType::Map(k, v) => SemType::Map(
                Box::new(self.instantiate_type(k, subst)),
                Box::new(self.instantiate_type(v, subst)),
            ),
            SemType::Option(inner) => SemType::Option(Box::new(self.instantiate_type(inner, subst))),
            SemType::Result(ok, err) => SemType::Result(
                Box::new(self.instantiate_type(ok, subst)),
                Box::new(self.instantiate_type(err, subst)),
            ),
            SemType::Fn { params, ret } => SemType::Fn {
                params: params.iter().map(|p| self.instantiate_type(p, subst)).collect(),
                ret: Box::new(self.instantiate_type(ret, subst)),
            },
            other => other.clone(),
        }
    }

    fn unify(&mut self, expected: &SemType, found: &SemType, span: Span) -> Result<SemType, TypeError> {
        let e = self.apply(expected);
        let f = self.apply(found);
        if e == f {
            return Ok(e);
        }
        match (&e, &f) {
            (SemType::Never, t) | (t, SemType::Never) => Ok(t.clone()),
            (SemType::Any, t) | (t, SemType::Any) => Ok(t.clone()),
            (SemType::TypeVar(id), other) => {
                if self.occurs(*id, other) {
                    return Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: e,
                            found: f,
                        },
                        span,
                    ));
                }
                self.type_vars[*id as usize] = Some(other.clone());
                Ok(other.clone())
            }
            (other, SemType::TypeVar(id)) => {
                if self.occurs(*id, other) {
                    return Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: e,
                            found: f,
                        },
                        span,
                    ));
                }
                self.type_vars[*id as usize] = Some(other.clone());
                Ok(other.clone())
            }
            (SemType::F64, SemType::F32) => Ok(SemType::F64),
            (SemType::I64, SemType::I32) | (SemType::I32, SemType::I64) => Ok(SemType::I64),
            (SemType::U64, SemType::I32) => Ok(SemType::U64),
            (SemType::Vec(a), SemType::Vec(b)) => {
                Ok(SemType::Vec(Box::new(self.unify(a, b, span)?)))
            }
            (SemType::Map(k1, v1), SemType::Map(k2, v2)) => Ok(SemType::Map(
                Box::new(self.unify(k1, k2, span)?),
                Box::new(self.unify(v1, v2, span)?),
            )),
            (SemType::Option(a), SemType::Option(b)) => {
                Ok(SemType::Option(Box::new(self.unify(a, b, span)?)))
            }
            (SemType::Result(ok1, err1), SemType::Result(ok2, err2)) => Ok(SemType::Result(
                Box::new(self.unify(ok1, ok2, span)?),
                Box::new(self.unify(err1, err2, span)?),
            )),
            (SemType::Linear(a), SemType::Linear(b)) => {
                Ok(SemType::Linear(Box::new(self.unify(a, b, span)?)))
            }
            (
                SemType::Fn { params: p1, ret: r1 },
                SemType::Fn { params: p2, ret: r2 },
            ) if p1.len() == p2.len() => {
                let mut unified_params = Vec::with_capacity(p1.len());
                for (pa, pb) in p1.iter().zip(p2.iter()) {
                    unified_params.push(self.unify(pa, pb, span)?);
                }
                let unified_ret = self.unify(r1, r2, span)?;
                Ok(SemType::Fn {
                    params: unified_params,
                    ret: Box::new(unified_ret),
                })
            }
            _ => Err(TypeError::new(
                TypeErrorKind::TypeMismatch {
                    expected: e,
                    found: f,
                },
                span,
            )),
        }
    }

    fn snapshot_linear_state(&self) -> LinearSnap {
        self.scopes
            .iter()
            .map(|s| {
                s.symbols
                    .iter()
                    .map(|(k, sym)| {
                        (
                            k.clone(),
                            (sym.consumed, sym.used_by_io, sym.empty_placeholder),
                        )
                    })
                    .collect()
            })
            .collect()
    }

    fn restore_linear_state(&mut self, snap: &[HashMap<String, (bool, bool, bool)>]) {
        for (scope, saved) in self.scopes.iter_mut().zip(snap.iter()) {
            for (k, &(was_consumed, was_io, was_empty)) in saved {
                if let Some(sym) = scope.symbols.get_mut(k) {
                    sym.consumed = was_consumed;
                    sym.used_by_io = was_io;
                    sym.empty_placeholder = was_empty;
                }
            }
        }
    }

    fn restore_linear_state_for_loop_exit(
        &mut self,
        pre_snap: &[HashMap<String, (bool, bool, bool)>],
        loop_snap: &[HashMap<String, (bool, bool, bool)>],
        outer_len: usize,
    ) {
        for (idx, scope) in self.scopes.iter_mut().enumerate() {
            let saved = if idx < outer_len {
                pre_snap.get(idx)
            } else {
                loop_snap.get(idx)
            };
            if let Some(saved_map) = saved {
                for (k, &(was_consumed, was_io, was_empty)) in saved_map {
                    if let Some(sym) = scope.symbols.get_mut(k) {
                        sym.consumed = was_consumed;
                        sym.used_by_io = was_io;
                        sym.empty_placeholder = was_empty;
                    }
                }
            }
        }
    }

    fn preserve_outer_empty_clears_from_snap(
        &mut self,
        snap: &[HashMap<String, (bool, bool, bool)>],
        outer_len: usize,
    ) {
        for (scope, snap_map) in self.scopes.iter_mut().take(outer_len).zip(snap.iter()) {
            for (name, sym) in &mut scope.symbols {
                if snap_map
                    .get(name)
                    .is_some_and(|&(_, _, was_empty)| !was_empty)
                {
                    sym.empty_placeholder = false;
                }
            }
        }
    }

    fn is_empty_typevar_expr(&self, expr: &Expr, expr_ty: &SemType) -> bool {
        let resolved = self.apply(expr_ty);
        if resolved.is_linear() || !Self::type_has_var(&resolved) {
            return false;
        }
        match &expr.kind {
            ExprKind::Path(segs) => {
                segs.len() == 2 && segs[0] == "Option" && segs[1] == "None"
            }
            ExprKind::ArrayLit(elems) => elems.is_empty(),
            ExprKind::Call { callee, args } if args.is_empty() => match &callee.kind {
                ExprKind::Path(segs) => {
                    segs.len() == 2
                        && ((segs[0] == "Vec" && segs[1] == "new")
                            || (segs[0] == "Map" && segs[1] == "new"))
                }
                ExprKind::Ident(name) => {
                    (name == "vec_new" || name == "map_new")
                        && !self.fn_sigs.contains_key(name)
                        && self.lookup(name).is_none()
                }
                _ => false,
            },
            ExprKind::Call { callee, args } if args.len() == 1 => {
                if let ExprKind::Path(segs) = &callee.kind
                    && segs.len() == 2
                    && segs[0] == "Result"
                    && (segs[1] == "Ok" || segs[1] == "Err")
                    && let SemType::Result(ok_ty, err_ty) = &resolved
                {
                    let payload = if segs[1] == "Ok" { ok_ty } else { err_ty };
                    !payload.is_linear() && !Self::type_has_var(payload)
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn clear_empty_placeholder_target(&mut self, expr: &Expr) {
        if let Some((root_name, _)) = Self::root_ident_of(expr)
            && let Some(sym) = self.lookup_mut(root_name)
        {
            sym.empty_placeholder = false;
        }
    }

    fn enter_scope(&mut self) {
        self.scopes.push(Scope::new());
    }

    fn emit_or_fail(&mut self, err: TypeError) -> Result<(), TypeError> {
        if self.recovering {
            if matches!(
                err.kind,
                TypeErrorKind::LinearValueNotConsumed(_)
                    | TypeErrorKind::LinearValueUsedAfterMove(_)
            ) && self.errors.contains(&err)
            {
                return Ok(());
            }
            self.errors.push(err);
            Ok(())
        } else {
            Err(err)
        }
    }

    fn exit_scope(&mut self) -> Result<(), TypeError> {
        let scope = self.scopes.pop().expect("cannot pop global scope");
        let mut syms: Vec<Symbol> = scope.symbols.into_values().collect();
        syms.sort_by_key(|s| s.span.start);
        for sym in syms {
            if self.is_symbol_linear(&sym) {
                if let Some(uaf_span) = sym.deferred_uaf {
                    self.emit_or_fail(TypeError::new(
                        TypeErrorKind::LinearValueUsedAfterMove(sym.name.clone()),
                        uaf_span,
                    ))?;
                }
                let leak_span = sym.deferred_leak.or(
                    if !sym.consumed && !sym.used_by_io && !sym.auto_scrub {
                        Some(sym.span)
                    } else {
                        None
                    },
                );
                if let Some(lspan) = leak_span {
                    self.emit_or_fail(TypeError::new(
                        TypeErrorKind::LinearValueNotConsumed(sym.name),
                        lspan,
                    ))?;
                }
            } else if Self::type_has_var(&self.apply(&sym.ty)) {
                let unconsumed = !sym.consumed && !sym.used_by_io && !sym.auto_scrub;
                if sym.deferred_uaf.is_some() || sym.deferred_leak.is_some() || unconsumed {
                    self.deferred_symbol_checks.push(DeferredSymbolCheck {
                        name: sym.name,
                        ty: sym.ty,
                        is_linear: sym.is_linear,
                        span: sym.span,
                        deferred_uaf: sym.deferred_uaf,
                        deferred_leak: sym.deferred_leak,
                        unconsumed,
                    });
                }
            }
        }
        Ok(())
    }

    fn check_early_return_leaks(&mut self, from_scope_idx: usize) -> Result<(), TypeError> {
        let mut uafs: Vec<(usize, String, Span)> = Vec::new();
        let mut leaked: Vec<(usize, String, Span)> = Vec::new();
        for scope in self.scopes.iter_mut().skip(from_scope_idx) {
            for sym in scope.symbols.values_mut() {
                if Self::symbol_is_linear(&self.type_vars, sym) {
                    if let Some(uaf_span) = sym.deferred_uaf.take() {
                        uafs.push((uaf_span.start, sym.name.clone(), uaf_span));
                    }
                    let leak_span = sym.deferred_leak.take().or(
                        if !sym.consumed && !sym.used_by_io && !sym.auto_scrub {
                            Some(sym.span)
                        } else {
                            None
                        },
                    );
                    if let Some(lspan) = leak_span {
                        leaked.push((lspan.start, sym.name.clone(), lspan));
                    }
                } else if !sym.consumed
                    && !sym.used_by_io
                    && !sym.auto_scrub
                    && Self::type_has_var(&Self::apply_with_vars(&self.type_vars, &sym.ty))
                {
                    sym.deferred_leak.get_or_insert(sym.span);
                }
            }
        }
        uafs.sort_by_key(|(start, _, _)| *start);
        for (_, name, uaf_span) in uafs {
            self.emit_or_fail(TypeError::new(
                TypeErrorKind::LinearValueUsedAfterMove(name),
                uaf_span,
            ))?;
        }
        leaked.sort_by_key(|(start, _, _)| *start);
        for (_, name, lspan) in leaked {
            self.emit_or_fail(TypeError::new(
                TypeErrorKind::LinearValueNotConsumed(name),
                lspan,
            ))?;
        }
        Ok(())
    }

    fn define(&mut self, symbol: Symbol) -> Result<(), TypeError> {
        let shadow_info = self.scopes.last().and_then(|scope| {
            scope.symbols.get(&symbol.name).map(|old| {
                let is_lin = self.is_symbol_linear(old);
                let has_var = Self::type_has_var(&self.apply(&old.ty));
                let unconsumed = !old.consumed && !old.used_by_io && !old.auto_scrub;
                (
                    old.name.clone(),
                    old.ty.clone(),
                    old.is_linear,
                    old.span,
                    old.deferred_uaf,
                    old.deferred_leak,
                    is_lin,
                    has_var,
                    unconsumed,
                )
            })
        });
        if let Some((
            old_name,
            old_ty,
            old_is_linear,
            old_span,
            uaf,
            leak,
            is_lin,
            has_var,
            unconsumed,
        )) = shadow_info
        {
            if is_lin {
                if let Some(uaf_span) = uaf {
                    self.emit_or_fail(TypeError::new(
                        TypeErrorKind::LinearValueUsedAfterMove(old_name.clone()),
                        uaf_span,
                    ))?;
                }
                let leak_span = leak.or(if unconsumed { Some(old_span) } else { None });
                if let Some(lspan) = leak_span {
                    self.emit_or_fail(TypeError::new(
                        TypeErrorKind::LinearValueNotConsumed(old_name),
                        lspan,
                    ))?;
                }
            } else if has_var && (uaf.is_some() || leak.is_some() || unconsumed) {
                self.deferred_symbol_checks.push(DeferredSymbolCheck {
                    name: old_name,
                    ty: old_ty,
                    is_linear: old_is_linear,
                    span: old_span,
                    deferred_uaf: uaf,
                    deferred_leak: leak,
                    unconsumed,
                });
            }
        }
        if let Some(scope) = self.scopes.last_mut() {
            scope.symbols.insert(symbol.name.clone(), symbol);
        }
        Ok(())
    }

    fn lookup(&self, name: &str) -> Option<&Symbol> {
        for scope in self.scopes.iter().rev() {
            if let Some(sym) = scope.symbols.get(name) {
                return Some(sym);
            }
        }
        None
    }

    fn lookup_local(&self, name: &str) -> Option<&Symbol> {
        for scope in self.scopes.iter().skip(1).rev() {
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

    fn lookup_mut_in_scopes<'a>(scopes: &'a mut [Scope], name: &str) -> Option<&'a mut Symbol> {
        for scope in scopes.iter_mut().rev() {
            if let Some(sym) = scope.symbols.get_mut(name) {
                return Some(sym);
            }
        }
        None
    }

    fn lookup_mut_in_scopes_with_idx<'a>(
        scopes: &'a mut [Scope],
        name: &str,
    ) -> Option<(usize, &'a mut Symbol)> {
        for (idx, scope) in scopes.iter_mut().enumerate().rev() {
            if let Some(sym) = scope.symbols.get_mut(name) {
                return Some((idx, sym));
            }
        }
        None
    }

    fn lookup_scope_idx(&self, name: &str) -> Option<usize> {
        for (idx, scope) in self.scopes.iter().enumerate().rev() {
            if scope.symbols.contains_key(name) {
                return Some(idx);
            }
        }
        None
    }

    fn record_closure_borrow(&mut self, scope_idx: usize, name: &str, span: Span) {
        if scope_idx >= 1
            && let Some(ctx) = self.closure_borrows.last_mut()
            && scope_idx < ctx.outer_len
        {
            ctx.borrows.push((scope_idx, name.to_string(), span));
        }
    }

    fn check_borrowed_container_elem(
        &mut self,
        elem_ty: &SemType,
        span: Span,
        msg: &'static str,
    ) -> Result<SemType, TypeError> {
        let resolved = self.apply(elem_ty);
        if resolved.is_linear() {
            return Err(TypeError::new(
                TypeErrorKind::InvalidCapabilityType(msg.into()),
                span,
            ));
        }
        if Self::type_has_var(&resolved) {
            self.deferred_borrow_copies
                .push((resolved.clone(), span, msg));
        }
        Ok(resolved)
    }

    fn check_deferred_borrow_copies(&mut self) -> Result<(), TypeError> {
        let pending = std::mem::take(&mut self.deferred_borrow_copies);
        for (ty, span, msg) in pending {
            if self.apply(&ty).is_linear() {
                self.emit_or_fail(TypeError::new(
                    TypeErrorKind::InvalidCapabilityType(msg.into()),
                    span,
                ))?;
            }
        }
        Ok(())
    }

    fn flush_deferred_linear_checks(&mut self) -> Result<(), TypeError> {
        let mut pending_syms = std::mem::take(&mut self.deferred_symbol_checks);
        pending_syms.sort_by_key(|s| s.span.start);
        for entry in pending_syms {
            let is_lin = entry.is_linear || self.apply(&entry.ty).is_linear();
            if !is_lin {
                continue;
            }
            if let Some(uaf_span) = entry.deferred_uaf {
                self.emit_or_fail(TypeError::new(
                    TypeErrorKind::LinearValueUsedAfterMove(entry.name.clone()),
                    uaf_span,
                ))?;
            }
            let leak_span = entry
                .deferred_leak
                .or(if entry.unconsumed { Some(entry.span) } else { None });
            if let Some(lspan) = leak_span {
                self.emit_or_fail(TypeError::new(
                    TypeErrorKind::LinearValueNotConsumed(entry.name),
                    lspan,
                ))?;
            }
        }
        self.check_deferred_borrow_copies()
    }

    fn check_generic_subst(
        &mut self,
        subst: &HashMap<String, SemType>,
        span: Span,
    ) -> Result<(), TypeError> {
        if subst.is_empty() {
            return Ok(());
        }
        let mut keys: Vec<&String> = subst.keys().collect();
        keys.sort();
        for k in keys {
            self.check_borrowed_container_elem(
                &subst[k],
                span,
                "cannot instantiate unconstrained generic type parameter with linear type",
            )?;
        }
        Ok(())
    }

    fn resolve_type(&self, ty: &Type) -> SemType {
        self.resolve_type_depth_with_generics(ty, 0, &[])
    }

    fn resolve_type_with_generics(&self, ty: &Type, generics: &[String]) -> SemType {
        self.resolve_type_depth_with_generics(ty, 0, generics)
    }

    fn resolve_type_depth_with_generics(
        &self,
        ty: &Type,
        depth: usize,
        extra_generics: &[String],
    ) -> SemType {
        match ty {
            Type::Named(name) => {
                if let Some((ns, sym)) = name.split_once("::")
                    && let Some(iface) = self.imports.get(ns)
                    && let Some(et) = iface.types.get(sym)
                {
                    return match &et.kind {
                        ExportedTypeKind::Struct { .. } => SemType::Struct {
                            mod_id: et.defining_mod_id,
                            name: et.name.clone(),
                        },
                        ExportedTypeKind::Enum { .. } => SemType::Enum {
                            mod_id: et.defining_mod_id,
                            name: et.name.clone(),
                        },
                        ExportedTypeKind::Alias { resolved, .. } => resolved.clone(),
                        ExportedTypeKind::Actor { .. } => SemType::Actor {
                            mod_id: et.defining_mod_id,
                            name: et.name.clone(),
                        },
                    };
                }
                if depth < 16
                    && let Some(&def_mod) = self.unqualified_type_mods.get(name)
                {
                    let key = (def_mod, name.clone());
                    if let Some(alias_ty) = self.type_aliases.get(&key) {
                        return self.resolve_type_depth_with_generics(
                            alias_ty,
                            depth + 1,
                            extra_generics,
                        );
                    }
                    if let Some(resolved) = self.imported_aliases.get(&key) {
                        return resolved.clone();
                    }
                }
                match name.as_str() {
                    "i32" | "quant" => SemType::I32,
                    "i64" => SemType::I64,
                    "u64" => SemType::U64,
                    "f32" | "sink" => SemType::F32,
                    "f64" | "single" | "dhar" => SemType::F64,
                    "bool" | "tik" | "thik" => SemType::Bool,
                    "qubit" => SemType::Qubit,
                    "String" | "string" | "strand" | "hunk" | "still" => SemType::Str,
                    "unit" | "void" => SemType::Unit,
                    _ => {
                        if self.active_generic_params.contains(name)
                            || extra_generics.iter().any(|g| g == name)
                        {
                            SemType::GenericParam(name.clone())
                        } else if let Some(&def_mod) = self.unqualified_type_mods.get(name) {
                            let key = (def_mod, name.clone());
                            if self.struct_schemas.contains_key(&key) {
                                SemType::Struct {
                                    mod_id: def_mod,
                                    name: name.clone(),
                                }
                            } else if self.enum_schemas.contains_key(&key) {
                                SemType::Enum {
                                    mod_id: def_mod,
                                    name: name.clone(),
                                }
                            } else if self.actor_schemas.contains_key(&key) {
                                SemType::Actor {
                                    mod_id: def_mod,
                                    name: name.clone(),
                                }
                            } else {
                                SemType::Custom(name.clone())
                            }
                        } else {
                            SemType::Custom(name.clone())
                        }
                    }
                }
            }
            Type::Linear(inner) => SemType::Linear(Box::new(
                self.resolve_type_depth_with_generics(inner, depth, extra_generics),
            )),
            Type::Generic { name, args } => {
                let short = name.rsplit("::").next().unwrap_or(name.as_str());
                match short {
                    "Vec" if args.len() == 1 => SemType::Vec(Box::new(
                        self.resolve_type_depth_with_generics(&args[0], depth, extra_generics),
                    )),
                    "Map" if args.len() == 2 => SemType::Map(
                        Box::new(self.resolve_type_depth_with_generics(
                            &args[0],
                            depth,
                            extra_generics,
                        )),
                        Box::new(self.resolve_type_depth_with_generics(
                            &args[1],
                            depth,
                            extra_generics,
                        )),
                    ),
                    "Option" if args.len() == 1 => SemType::Option(Box::new(
                        self.resolve_type_depth_with_generics(&args[0], depth, extra_generics),
                    )),
                    "Result" if args.len() == 2 => SemType::Result(
                        Box::new(self.resolve_type_depth_with_generics(
                            &args[0],
                            depth,
                            extra_generics,
                        )),
                        Box::new(self.resolve_type_depth_with_generics(
                            &args[1],
                            depth,
                            extra_generics,
                        )),
                    ),
                    _ => SemType::Custom(name.clone()),
                }
            }
            Type::Function { params, ret } => SemType::Fn {
                params: params
                    .iter()
                    .map(|p| self.resolve_type_depth_with_generics(p, depth, extra_generics))
                    .collect(),
                ret: Box::new(self.resolve_type_depth_with_generics(ret, depth, extra_generics)),
            },
        }
    }

    fn seed_imported_types(&mut self) -> Result<(), TypeError> {
        let mut local_types = HashSet::new();
        for (mid, name) in self.struct_schemas.keys() {
            if *mid == self.mod_id {
                local_types.insert(name.clone());
            }
        }
        for (mid, name) in self.enum_schemas.keys() {
            if *mid == self.mod_id {
                local_types.insert(name.clone());
            }
        }
        for (mid, name) in self.type_aliases.keys() {
            if *mid == self.mod_id {
                local_types.insert(name.clone());
            }
        }
        for name in &self.local_actor_names {
            local_types.insert(name.clone());
        }

        // Seed transitive schemas keyed by (defining_mod_id, name) without exposing unqualified names
        let mut transitive_list = Vec::new();
        for iface in self.imports.values() {
            for et in iface.transitive_types.values() {
                transitive_list.push(et.clone());
            }
        }
        for et in transitive_list {
            self.register_exported_type(&et);
        }

        // Seed direct imports into keyed schemas and detect unqualified ambiguities
        let mut by_name: HashMap<String, Vec<ExportedType>> = HashMap::new();
        for iface in self.imports.values() {
            for (name, et) in &iface.types {
                by_name.entry(name.clone()).or_default().push(et.clone());
            }
        }
        for (name, candidates) in by_name {
            for c in &candidates {
                self.register_exported_type(c);
            }
            if local_types.contains(&name) {
                continue;
            }
            let mut distinct_mods = HashSet::new();
            for c in &candidates {
                distinct_mods.insert(c.defining_mod_id);
            }
            if distinct_mods.len() > 1 {
                self.ambiguous_imported_types.insert(name);
            } else if let Some(first) = candidates.into_iter().next() {
                self.unqualified_type_mods
                    .insert(name, first.defining_mod_id);
            }
        }
        Ok(())
    }

    fn register_exported_type(&mut self, et: &ExportedType) {
        let key = (et.defining_mod_id, et.name.clone());
        match &et.kind {
            ExportedTypeKind::Struct { fields } => {
                self.struct_schemas
                    .entry(key.clone())
                    .or_insert_with(|| StructSchema {
                        fields: fields.clone(),
                    });
            }
            ExportedTypeKind::Enum { variants } => {
                self.enum_schemas
                    .entry(key.clone())
                    .or_insert_with(|| EnumSchema {
                        variants: variants.clone(),
                    });
            }
            ExportedTypeKind::Alias { resolved, .. } => {
                self.imported_aliases
                    .entry(key.clone())
                    .or_insert_with(|| resolved.clone());
            }
            ExportedTypeKind::Actor { handlers } => {
                self.actor_schemas
                    .entry(key.clone())
                    .or_insert_with(|| handlers.clone());
                for (hname, ptys) in handlers {
                    self.actor_handlers
                        .entry((et.name.clone(), hname.clone()))
                        .or_insert_with(|| ptys.clone());
                }
            }
        }
        for (mname, mfn) in &et.methods {
            self.impl_methods
                .entry((key.clone(), mname.clone()))
                .or_insert_with(|| FunctionSig {
                    params: mfn.params.clone(),
                    ret: mfn.ret_type.clone(),
                    generic_params: mfn.generic_params.clone(),
                    is_method: mfn.is_method,
                    self_is_mut: mfn.self_is_mut,
                    mangled_name: mfn.mangled_name.clone(),
                });
        }
    }

    fn pass1_register(&mut self, program: &Program) -> Result<(), TypeError> {
        // Pass 1a: Register local type names, aliases, and actors
        for item in &program.items {
            match item {
                Item::TypeDecl(TypeDecl::Alias { name, ty, .. }) => {
                    self.type_aliases
                        .insert((self.mod_id, name.clone()), ty.clone());
                    self.unqualified_type_mods.insert(name.clone(), self.mod_id);
                }
                Item::TypeDecl(TypeDecl::Struct { name, .. }) => {
                    self.struct_schemas
                        .insert((self.mod_id, name.clone()), StructSchema { fields: Vec::new() });
                    self.unqualified_type_mods.insert(name.clone(), self.mod_id);
                }
                Item::TypeDecl(TypeDecl::Enum { name, .. }) => {
                    self.enum_schemas
                        .insert((self.mod_id, name.clone()), EnumSchema { variants: Vec::new() });
                    self.unqualified_type_mods.insert(name.clone(), self.mod_id);
                }
                Item::Actor(actor) => {
                    self.local_actor_names.insert(actor.name.clone());
                    self.actor_schemas
                        .insert((self.mod_id, actor.name.clone()), Vec::new());
                    self.unqualified_type_mods
                        .insert(actor.name.clone(), self.mod_id);
                    self.define(Symbol {
                        name: actor.name.clone(),
                        ty: SemType::Actor {
                            mod_id: self.mod_id,
                            name: actor.name.clone(),
                        },
                        is_mut: false,
                        is_linear: false,
                        consumed: false,
                        used_by_io: false,
                        auto_scrub: false,
                        deferred_uaf: None,
                        deferred_leak: None,
                        deferred_borrow: None,
                        empty_placeholder: false,
                        span: actor.span,
                    })?;
                }
                _ => {}
            }
        }

        // Seed imported types after local type names (so local shadows imported)
        self.seed_imported_types()?;

        // Pass 1b: Resolve schemas, signatures, impl methods, actor handlers, and constants
        for item in &program.items {
            match item {
                Item::TypeDecl(TypeDecl::Struct {
                    name,
                    type_params,
                    fields,
                    ..
                }) => {
                    let prev_gen = std::mem::take(&mut self.active_generic_params);
                    self.active_generic_params = type_params.iter().cloned().collect();
                    let resolved_fields = fields
                        .iter()
                        .map(|f| (f.name.clone(), self.resolve_type(&f.ty), f.span))
                        .collect();
                    self.active_generic_params = prev_gen;
                    self.struct_schemas.insert(
                        (self.mod_id, name.clone()),
                        StructSchema {
                            fields: resolved_fields,
                        },
                    );
                }
                Item::TypeDecl(TypeDecl::Enum {
                    name,
                    type_params,
                    variants,
                    ..
                }) => {
                    let prev_gen = std::mem::take(&mut self.active_generic_params);
                    self.active_generic_params = type_params.iter().cloned().collect();
                    let resolved_vars = variants
                        .iter()
                        .map(|v| {
                            let ptys = v.fields.iter().map(|t| self.resolve_type(t)).collect();
                            (v.name.clone(), ptys)
                        })
                        .collect();
                    self.active_generic_params = prev_gen;
                    self.enum_schemas.insert(
                        (self.mod_id, name.clone()),
                        EnumSchema {
                            variants: resolved_vars,
                        },
                    );
                }
                Item::Function(func) => {
                    self.local_fn_names.insert(func.name.clone());
                    let prev_gen = std::mem::take(&mut self.active_generic_params);
                    self.active_generic_params = func.type_params.iter().cloned().collect();
                    let params: Vec<SemType> =
                        func.params.iter().map(|p| self.resolve_type(&p.ty)).collect();
                    let ret = func
                        .ret_type
                        .as_ref()
                        .map(|t| self.resolve_type(t))
                        .unwrap_or(SemType::Unit);
                    self.active_generic_params = prev_gen;

                    let sig = FunctionSig {
                        params: params.clone(),
                        ret: ret.clone(),
                        generic_params: func.type_params.clone(),
                        is_method: false,
                        self_is_mut: false,
                        mangled_name: self.mangle_fn_name(&func.name),
                    };
                    self.fn_sigs.insert(func.name.clone(), sig);
                    self.define(Symbol {
                        name: func.name.clone(),
                        ty: SemType::Fn {
                            params,
                            ret: Box::new(ret),
                        },
                        is_mut: false,
                        is_linear: false,
                        consumed: false,
                        used_by_io: false,
                        auto_scrub: false,
                        deferred_uaf: None,
                        deferred_leak: None,
                        deferred_borrow: None,
                        empty_placeholder: false,
                        span: func.span,
                    })?;
                }
                Item::Impl(imp) => {
                    let prev_gen = std::mem::take(&mut self.active_generic_params);
                    let target_mod = self
                        .unqualified_type_mods
                        .get(&imp.target)
                        .copied()
                        .unwrap_or(self.mod_id);
                    for m in &imp.methods {
                        self.active_generic_params = imp
                            .type_params
                            .iter()
                            .chain(m.type_params.iter())
                            .cloned()
                            .collect();
                        let is_method = m.params.first().is_some_and(|p| p.name == "self");
                        let self_is_mut = is_method && m.params[0].is_mut;
                        let mut params = Vec::with_capacity(m.params.len());
                        for (idx, p) in m.params.iter().enumerate() {
                            if idx == 0 && p.name == "self" {
                                params.push(self.resolve_type(&Type::Named(imp.target.clone())));
                            } else {
                                params.push(self.resolve_type(&p.ty));
                            }
                        }
                        let ret = m
                            .ret_type
                            .as_ref()
                            .map(|t| self.resolve_type(t))
                            .unwrap_or(SemType::Unit);
                        let gen_params: Vec<String> = imp
                            .type_params
                            .iter()
                            .chain(m.type_params.iter())
                            .cloned()
                            .collect();
                        self.impl_methods.insert(
                            ((target_mod, imp.target.clone()), m.name.clone()),
                            FunctionSig {
                                params,
                                ret,
                                generic_params: gen_params,
                                is_method,
                                self_is_mut,
                                mangled_name: self.mangle_method_name(&imp.target, &m.name),
                            },
                        );
                    }
                    self.active_generic_params = prev_gen;
                }
                Item::Actor(actor) => {
                    let mut handler_list = Vec::with_capacity(actor.handlers.len());
                    for h in &actor.handlers {
                        let ptys: Vec<SemType> =
                            h.params.iter().map(|p| self.resolve_type(&p.ty)).collect();
                        self.actor_handlers
                            .insert((actor.name.clone(), h.name.clone()), ptys.clone());
                        handler_list.push((h.name.clone(), ptys));
                    }
                    self.actor_schemas
                        .insert((self.mod_id, actor.name.clone()), handler_list);
                }
                Item::Const(c) => {
                    let prev_borrows = std::mem::take(&mut self.deferred_borrow_copies);
                    let prev_syms = std::mem::take(&mut self.deferred_symbol_checks);
                    let declared_ty = c.ty.as_ref().map(|t| self.resolve_type(t));
                    let val_ty = match self.check_expr_with_expected(&c.value, declared_ty.as_ref()) {
                        Ok(t) => t,
                        Err(e) => {
                            self.emit_or_fail(e)?;
                            declared_ty.clone().unwrap_or(SemType::Unit)
                        }
                    };
                    let final_ty = if let Some(d) = declared_ty {
                        match self.unify(&d, &val_ty, c.span) {
                            Ok(u) => u,
                            Err(e) => {
                                self.emit_or_fail(e)?;
                                d
                            }
                        }
                    } else {
                        val_ty
                    };
                    if self.apply(&final_ty).is_linear() {
                        self.emit_or_fail(TypeError::new(
                            TypeErrorKind::InvalidCapabilityType(format!(
                                "canon constant '{}' cannot have linear type",
                                c.name
                            )),
                            c.span,
                        ))?;
                    }
                    let flush_res = self.flush_deferred_linear_checks();
                    self.deferred_borrow_copies = prev_borrows;
                    self.deferred_symbol_checks = prev_syms;
                    flush_res?;
                    self.const_exprs.insert(c.name.clone(), c.value.clone());
                    self.define(Symbol {
                        name: c.name.clone(),
                        ty: final_ty,
                        is_mut: false,
                        is_linear: false,
                        consumed: false,
                        used_by_io: false,
                        auto_scrub: false,
                        deferred_uaf: None,
                        deferred_leak: None,
                        deferred_borrow: None,
                        empty_placeholder: false,
                        span: c.span,
                    })?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub fn check_program(&mut self, program: &Program) -> Result<TypedProgram, TypeError> {
        self.resolved_sends.clear();
        self.pass1_register(program)?;
        let mut functions = Vec::new();
        let mut actors = Vec::new();
        let mut tests = Vec::new();
        let mut structs = Vec::new();
        let mut enums = Vec::new();

        for item in &program.items {
            match item {
                Item::Function(func) => {
                    let typed_fn = self.check_function(func)?;
                    functions.push(typed_fn);
                }
                Item::Impl(imp) => {
                    for m in &imp.methods {
                        let typed_m = self.check_impl_method(&imp.target, &imp.type_params, m)?;
                        functions.push(typed_m);
                    }
                }
                Item::Actor(actor) => {
                    let typed_actor = self.check_actor(actor)?;
                    actors.push(typed_actor);
                }
                Item::Test(t) => {
                    let typed_test = self.check_test_decl(t)?;
                    tests.push(typed_test);
                }
                Item::TypeDecl(TypeDecl::Struct {
                    name,
                    type_params,
                    fields,
                    ..
                }) => {
                    let prev_gen = std::mem::take(&mut self.active_generic_params);
                    self.active_generic_params = type_params.iter().cloned().collect();
                    let mut typed_fields = Vec::with_capacity(fields.len());
                    for field in fields {
                        let fty = self.resolve_type(&field.ty);
                        if fty.is_linear() {
                            self.emit_or_fail(TypeError::new(
                                TypeErrorKind::InvalidCapabilityType(format!(
                                    "cannot store linear field '{}' inside non-linear form '{}'",
                                    field.name, name
                                )),
                                field.span,
                            ))?;
                        }
                        typed_fields.push((field.name.clone(), fty));
                    }
                    structs.push(TypedStruct {
                        name: self.canonical_type_name(self.mod_id, name),
                        fields: typed_fields,
                    });
                    self.active_generic_params = prev_gen;
                }
                Item::TypeDecl(TypeDecl::Enum {
                    name,
                    type_params,
                    variants,
                    ..
                }) => {
                    let prev_gen = std::mem::take(&mut self.active_generic_params);
                    self.active_generic_params = type_params.iter().cloned().collect();
                    let mut typed_variants = Vec::with_capacity(variants.len());
                    for v in variants {
                        let mut v_fields = Vec::with_capacity(v.fields.len());
                        for fty_ast in &v.fields {
                            let fty = self.resolve_type(fty_ast);
                            if fty.is_linear() {
                                self.emit_or_fail(TypeError::new(
                                    TypeErrorKind::InvalidCapabilityType(format!(
                                        "cannot store linear payload inside non-linear prism '{}::{}'",
                                        name, v.name
                                    )),
                                    v.span,
                                ))?;
                            }
                            v_fields.push(fty);
                        }
                        typed_variants.push(TypedEnumVariant {
                            name: v.name.clone(),
                            fields: v_fields,
                        });
                    }
                    enums.push(TypedEnum {
                        name: self.canonical_type_name(self.mod_id, name),
                        variants: typed_variants,
                    });
                    self.active_generic_params = prev_gen;
                }
                Item::TypeDecl(TypeDecl::Alias { .. })
                | Item::ModePragma { .. }
                | Item::Use(_)
                | Item::Const(_) => {}
            }
        }

        Ok(TypedProgram {
            functions,
            actors,
            tests,
            structs,
            enums,
        })
    }

    fn build_module_interface(&self, program: &Program) -> ModuleInterface {
        let mut iface = ModuleInterface {
            id: self.mod_id,
            functions: HashMap::new(),
            canons: HashMap::new(),
            types: HashMap::new(),
            transitive_types: HashMap::new(),
        };
        for imp_iface in self.imports.values() {
            for et in imp_iface.types.values() {
                iface
                    .transitive_types
                    .insert((et.defining_mod_id, et.name.clone()), et.clone());
            }
            for (k, v) in &imp_iface.transitive_types {
                iface.transitive_types.insert(k.clone(), v.clone());
            }
        }

        let mut methods_by_type: HashMap<String, HashMap<String, ExportedFn>> = HashMap::new();
        for (((tmod, tname), mname), sig) in &self.impl_methods {
            if *tmod != self.mod_id {
                continue;
            }
            methods_by_type
                .entry(tname.clone())
                .or_default()
                .insert(
                    mname.clone(),
                    ExportedFn {
                        params: sig.params.iter().map(|p| self.apply(p)).collect(),
                        ret_type: self.apply(&sig.ret),
                        generic_params: sig.generic_params.clone(),
                        is_method: sig.is_method,
                        self_is_mut: sig.self_is_mut,
                        mangled_name: sig.mangled_name.clone(),
                    },
                );
        }

        for item in &program.items {
            match item {
                Item::Function(f) => {
                    if matches!(f.name.as_str(), "main" | "nexus" | "apex") {
                        continue;
                    }
                    if let Some(sig) = self.fn_sigs.get(&f.name) {
                        iface.functions.insert(
                            f.name.clone(),
                            ExportedFn {
                                params: sig.params.iter().map(|p| self.apply(p)).collect(),
                                ret_type: self.apply(&sig.ret),
                                generic_params: sig.generic_params.clone(),
                                is_method: false,
                                self_is_mut: false,
                                mangled_name: sig.mangled_name.clone(),
                            },
                        );
                    }
                }
                Item::Const(c) => {
                    if let Some(sym) = self.lookup(&c.name) {
                        iface.canons.insert(
                            c.name.clone(),
                            (self.apply(&sym.ty), self.lower_expr(&c.value, &HashSet::new())),
                        );
                    }
                }
                Item::TypeDecl(TypeDecl::Struct { name, .. }) => {
                    if let Some(schema) = self.struct_schemas.get(&(self.mod_id, name.clone())) {
                        let fields = schema
                            .fields
                            .iter()
                            .map(|(fnm, fty, fsp)| (fnm.clone(), self.apply(fty), *fsp))
                            .collect();
                        let et = ExportedType {
                            defining_mod_id: self.mod_id,
                            name: name.clone(),
                            kind: ExportedTypeKind::Struct { fields },
                            methods: methods_by_type.remove(name).unwrap_or_default(),
                        };
                        iface.types.insert(name.clone(), et.clone());
                        iface
                            .transitive_types
                            .insert((self.mod_id, name.clone()), et);
                    }
                }
                Item::TypeDecl(TypeDecl::Enum { name, .. }) => {
                    if let Some(schema) = self.enum_schemas.get(&(self.mod_id, name.clone())) {
                        let variants = schema
                            .variants
                            .iter()
                            .map(|(vn, ptys)| {
                                (vn.clone(), ptys.iter().map(|t| self.apply(t)).collect())
                            })
                            .collect();
                        let et = ExportedType {
                            defining_mod_id: self.mod_id,
                            name: name.clone(),
                            kind: ExportedTypeKind::Enum { variants },
                            methods: methods_by_type.remove(name).unwrap_or_default(),
                        };
                        iface.types.insert(name.clone(), et.clone());
                        iface
                            .transitive_types
                            .insert((self.mod_id, name.clone()), et);
                    }
                }
                Item::TypeDecl(TypeDecl::Alias {
                    name,
                    type_params,
                    ty,
                    ..
                }) => {
                    let resolved = self.resolve_type_with_generics(ty, type_params);
                    let et = ExportedType {
                        defining_mod_id: self.mod_id,
                        name: name.clone(),
                        kind: ExportedTypeKind::Alias {
                            target: ty.clone(),
                            resolved,
                        },
                        methods: methods_by_type.remove(name).unwrap_or_default(),
                    };
                    iface.types.insert(name.clone(), et.clone());
                    iface
                        .transitive_types
                        .insert((self.mod_id, name.clone()), et);
                }
                Item::Actor(a) => {
                    let handlers = a
                        .handlers
                        .iter()
                        .map(|h| {
                            let ptys = self
                                .actor_handlers
                                .get(&(a.name.clone(), h.name.clone()))
                                .cloned()
                                .unwrap_or_default();
                            (h.name.clone(), ptys)
                        })
                        .collect();
                    let et = ExportedType {
                        defining_mod_id: self.mod_id,
                        name: a.name.clone(),
                        kind: ExportedTypeKind::Actor { handlers },
                        methods: HashMap::new(),
                    };
                    iface.types.insert(a.name.clone(), et.clone());
                    iface
                        .transitive_types
                        .insert((self.mod_id, a.name.clone()), et);
                }
                _ => {}
            }
        }
        iface
    }

    fn check_function(&mut self, func: &Function) -> Result<TypedFunction, TypeError> {
        let prev_gen = std::mem::take(&mut self.active_generic_params);
        let prev_borrows = std::mem::take(&mut self.deferred_borrow_copies);
        let prev_syms = std::mem::take(&mut self.deferred_symbol_checks);
        self.active_generic_params = func.type_params.iter().cloned().collect();

        let ret_type = func
            .ret_type
            .as_ref()
            .map(|t| self.resolve_type(t))
            .unwrap_or(SemType::Unit);

        let prev_ret = self.current_fn_ret.replace(ret_type.clone());
        let prev_loops = std::mem::take(&mut self.loop_stack);
        let prev_fn_scope_start = std::mem::replace(&mut self.fn_scope_start, self.scopes.len());
        self.enter_scope();

        let mut bound_locals = HashSet::new();
        for param in &func.params {
            let ty = self.resolve_type(&param.ty);
            let is_linear = param.is_linear || ty.is_linear();
            bound_locals.insert(param.name.clone());
            self.define(Symbol {
                name: param.name.clone(),
                ty,
                is_mut: param.is_mut,
                is_linear,
                consumed: false,
                used_by_io: false,
                auto_scrub: false,
                deferred_uaf: None,
                deferred_leak: None,
                deferred_borrow: None,
                empty_placeholder: false,
                span: param.span,
            })?;
        }

        for stmt in &func.body.stmts {
            if let Err(e) = self.check_statement(stmt) {
                self.emit_or_fail(e)?;
            }
        }
        self.exit_scope()?;
        let flush_res = self.flush_deferred_linear_checks();
        self.deferred_borrow_copies = prev_borrows;
        self.deferred_symbol_checks = prev_syms;
        self.fn_scope_start = prev_fn_scope_start;
        self.current_fn_ret = prev_ret;
        self.loop_stack = prev_loops;
        self.active_generic_params = prev_gen;
        flush_res?;

        let lowered_body = self.lower_block(&func.body, &bound_locals);
        Ok(TypedFunction {
            name: self.mangle_fn_name(&func.name),
            params: func.params.clone(),
            ret_type: self.apply(&ret_type),
            body: lowered_body,
        })
    }

    fn check_test_decl(&mut self, test: &TestDecl) -> Result<TypedTest, TypeError> {
        let prev_borrows = std::mem::take(&mut self.deferred_borrow_copies);
        let prev_syms = std::mem::take(&mut self.deferred_symbol_checks);
        let prev_ret = self.current_fn_ret.replace(SemType::Unit);
        let prev_loops = std::mem::take(&mut self.loop_stack);
        let prev_fn_scope_start = std::mem::replace(&mut self.fn_scope_start, self.scopes.len());
        self.enter_scope();

        for stmt in &test.body.stmts {
            if let Err(e) = self.check_statement(stmt) {
                self.emit_or_fail(e)?;
            }
        }
        self.exit_scope()?;
        let flush_res = self.flush_deferred_linear_checks();
        self.deferred_borrow_copies = prev_borrows;
        self.deferred_symbol_checks = prev_syms;
        self.fn_scope_start = prev_fn_scope_start;
        self.current_fn_ret = prev_ret;
        self.loop_stack = prev_loops;
        flush_res?;

        let lowered_body = self.lower_block(&test.body, &HashSet::new());
        Ok(TypedTest {
            name: test.name.clone(),
            body: lowered_body,
        })
    }

    fn check_impl_method(
        &mut self,
        target: &str,
        impl_type_params: &[String],
        func: &Function,
    ) -> Result<TypedFunction, TypeError> {
        let prev_gen = std::mem::take(&mut self.active_generic_params);
        let prev_borrows = std::mem::take(&mut self.deferred_borrow_copies);
        let prev_syms = std::mem::take(&mut self.deferred_symbol_checks);
        self.active_generic_params = impl_type_params
            .iter()
            .chain(func.type_params.iter())
            .cloned()
            .collect();

        let ret_type = func
            .ret_type
            .as_ref()
            .map(|t| self.resolve_type(t))
            .unwrap_or(SemType::Unit);

        let prev_ret = self.current_fn_ret.replace(ret_type.clone());
        let prev_loops = std::mem::take(&mut self.loop_stack);
        let prev_fn_scope_start = std::mem::replace(&mut self.fn_scope_start, self.scopes.len());
        self.enter_scope();

        let mut bound_locals = HashSet::new();
        let mut typed_params = Vec::with_capacity(func.params.len());
        for (idx, param) in func.params.iter().enumerate() {
            let (ty, ast_ty) = if idx == 0 && param.name == "self" {
                (
                    self.resolve_type(&Type::Named(target.to_string())),
                    Type::Named(target.to_string()),
                )
            } else {
                (self.resolve_type(&param.ty), param.ty.clone())
            };
            let is_linear = param.is_linear || ty.is_linear();
            bound_locals.insert(param.name.clone());
            self.define(Symbol {
                name: param.name.clone(),
                ty,
                is_mut: param.is_mut,
                is_linear,
                consumed: false,
                used_by_io: false,
                auto_scrub: false,
                deferred_uaf: None,
                deferred_leak: None,
                deferred_borrow: None,
                empty_placeholder: false,
                span: param.span,
            })?;
            typed_params.push(Param {
                name: param.name.clone(),
                is_mut: param.is_mut,
                is_linear,
                ty: ast_ty,
                span: param.span,
            });
        }

        for stmt in &func.body.stmts {
            if let Err(e) = self.check_statement(stmt) {
                self.emit_or_fail(e)?;
            }
        }
        self.exit_scope()?;
        let flush_res = self.flush_deferred_linear_checks();
        self.deferred_borrow_copies = prev_borrows;
        self.deferred_symbol_checks = prev_syms;
        self.fn_scope_start = prev_fn_scope_start;
        self.current_fn_ret = prev_ret;
        self.loop_stack = prev_loops;
        self.active_generic_params = prev_gen;
        flush_res?;

        let lowered_body = self.lower_block(&func.body, &bound_locals);
        Ok(TypedFunction {
            name: self.mangle_method_name(target, &func.name),
            params: typed_params,
            ret_type: self.apply(&ret_type),
            body: lowered_body,
        })
    }

    fn check_actor(&mut self, actor: &Actor) -> Result<TypedActor, TypeError> {
        let prev_ret = self.current_fn_ret.replace(SemType::Unit);
        let prev_loops = std::mem::take(&mut self.loop_stack);
        self.enter_scope();
        let mut actor_locals = HashSet::new();
        for field in &actor.state {
            let ty = self.resolve_type(&field.ty);
            if ty.is_linear() {
                self.emit_or_fail(TypeError::new(
                    TypeErrorKind::InvalidCapabilityType(format!(
                        "cannot store linear field '{}' inside actor '{}'",
                        field.name, actor.name
                    )),
                    field.span,
                ))?;
            }
            actor_locals.insert(field.name.clone());
            self.define(Symbol {
                name: field.name.clone(),
                ty,
                is_mut: true,
                is_linear: false,
                consumed: false,
                used_by_io: false,
                auto_scrub: false,
                deferred_uaf: None,
                deferred_leak: None,
                deferred_borrow: None,
                empty_placeholder: false,
                span: field.span,
            })?;
        }

        let mut typed_handlers = Vec::with_capacity(actor.handlers.len());
        for handler in &actor.handlers {
            let lowered_body = if let Some(body) = &handler.body {
                let prev_borrows = std::mem::take(&mut self.deferred_borrow_copies);
                let prev_syms = std::mem::take(&mut self.deferred_symbol_checks);
                let prev_fn_scope_start =
                    std::mem::replace(&mut self.fn_scope_start, self.scopes.len());
                self.enter_scope();
                let mut handler_locals = actor_locals.clone();
                for param in &handler.params {
                    let ty = self.resolve_type(&param.ty);
                    let is_linear = param.is_linear || ty.is_linear();
                    handler_locals.insert(param.name.clone());
                    self.define(Symbol {
                        name: param.name.clone(),
                        ty,
                        is_mut: param.is_mut,
                        is_linear,
                        consumed: false,
                        used_by_io: false,
                        auto_scrub: false,
                        deferred_uaf: None,
                        deferred_leak: None,
                        deferred_borrow: None,
                        empty_placeholder: false,
                        span: param.span,
                    })?;
                }
                for stmt in &body.stmts {
                    if let Err(e) = self.check_statement(stmt) {
                        self.emit_or_fail(e)?;
                    }
                }
                self.exit_scope()?;
                let flush_res = self.flush_deferred_linear_checks();
                self.deferred_borrow_copies = prev_borrows;
                self.deferred_symbol_checks = prev_syms;
                self.fn_scope_start = prev_fn_scope_start;
                flush_res?;
                Some(self.lower_block(body, &handler_locals))
            } else {
                None
            };
            typed_handlers.push(TypedMsgHandler {
                name: handler.name.clone(),
                params: handler.params.clone(),
                body: lowered_body,
            });
        }

        self.exit_scope()?;
        self.current_fn_ret = prev_ret;
        self.loop_stack = prev_loops;
        Ok(TypedActor {
            name: self.mangle_actor_name(&actor.name),
            state: actor.state.clone(),
            handlers: typed_handlers,
        })
    }

    fn check_block(&mut self, block: &Block) -> Result<(), TypeError> {
        let _ = self.check_block_value(block, false)?;
        Ok(())
    }

    fn check_block_value(&mut self, block: &Block, value_needed: bool) -> Result<SemType, TypeError> {
        Ok(self.check_block_value_div(block, value_needed)?.0)
    }

    fn check_block_value_div(
        &mut self,
        block: &Block,
        value_needed: bool,
    ) -> Result<(SemType, BlockDiv), TypeError> {
        self.enter_scope();
        let mut block_ty = SemType::Unit;
        let mut block_div = BlockDiv::Normal;
        let len = block.stmts.len();
        for (idx, stmt) in block.stmts.iter().enumerate() {
            let is_last = idx + 1 == len;
            match stmt {
                Stmt::Return { .. } => {
                    if let Err(e) = self.check_statement(stmt) {
                        self.emit_or_fail(e)?;
                    }
                    if is_last {
                        block_ty = SemType::Never;
                        block_div = BlockDiv::DivergesReturn;
                    }
                }
                Stmt::Break { .. } | Stmt::Continue { .. } => {
                    if let Err(e) = self.check_statement(stmt) {
                        self.emit_or_fail(e)?;
                    }
                    if is_last {
                        block_ty = SemType::Never;
                        block_div = BlockDiv::DivergesLoop;
                    }
                }
                Stmt::Expr {
                    expr,
                    has_semicolon,
                    ..
                } if is_last && !*has_semicolon => {
                    match self.check_expr_with_mode_div(expr, value_needed) {
                        Ok((t, d)) => {
                            block_ty = t;
                            block_div = d;
                        }
                        Err(e) => {
                            self.emit_or_fail(e)?;
                            block_ty = SemType::Unit;
                        }
                    }
                }
                Stmt::Expr { expr, .. } if is_last => {
                    match self.check_expr_with_mode_div(expr, false) {
                        Ok((t, d)) => {
                            if self.apply(&t) == SemType::Never || d != BlockDiv::Normal {
                                block_ty = SemType::Never;
                                block_div = if d == BlockDiv::Normal {
                                    BlockDiv::DivergesReturn
                                } else {
                                    d
                                };
                            }
                        }
                        Err(e) => {
                            self.emit_or_fail(e)?;
                        }
                    }
                }
                _ => {
                    if let Err(e) = self.check_statement(stmt) {
                        self.emit_or_fail(e)?;
                    }
                }
            }
        }
        self.exit_scope()?;
        Ok((self.apply(&block_ty), block_div))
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
                let declared_ty = ty.as_ref().map(|t| self.resolve_type(t));
                let val_ty = if let Some(val_expr) = value {
                    match self.check_expr_with_expected(val_expr, declared_ty.as_ref()) {
                        Ok(t) => Some(t),
                        Err(e) => {
                            self.emit_or_fail(e)?;
                            None
                        }
                    }
                } else {
                    None
                };

                let final_ty = match (declared_ty, val_ty) {
                    (Some(d), Some(v)) => match self.unify(&d, &v, *span) {
                        Ok(u) => u,
                        Err(e) => {
                            self.emit_or_fail(e)?;
                            d
                        }
                    },
                    (Some(d), None) => d,
                    (None, Some(v)) => v,
                    (None, None) => SemType::Unit,
                };

                let resolved_final = self.apply(&final_ty);
                let is_linear = resolved_final.is_linear();
                let empty_placeholder = !is_linear
                    && Self::type_has_var(&resolved_final)
                    && value
                        .as_ref()
                        .is_some_and(|val_expr| self.is_empty_typevar_expr(val_expr, &final_ty));
                self.define(Symbol {
                    name: name.clone(),
                    ty: final_ty,
                    is_mut: *is_mut,
                    is_linear,
                    consumed: false,
                    used_by_io: false,
                    auto_scrub: false,
                    deferred_uaf: None,
                    deferred_leak: None,
                    deferred_borrow: None,
                    empty_placeholder,
                    span: *span,
                })?;
                Ok(())
            }
            Stmt::Return { value, span } => {
                let expected_ret = self.current_fn_ret.clone();
                let ret_ty = if let Some(expr) = value {
                    match self.check_expr_with_expected(expr, expected_ret.as_ref()) {
                        Ok(t) => Some(t),
                        Err(e) => {
                            self.emit_or_fail(e)?;
                            None
                        }
                    }
                } else {
                    Some(SemType::Unit)
                };

                if let (Some(expected), Some(ret_ty)) = (expected_ret, ret_ty)
                    && let Err(e) = self.unify(&expected, &ret_ty, *span)
                {
                    self.emit_or_fail(e)?;
                }
                self.check_early_return_leaks(self.fn_scope_start)?;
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
                    self.emit_or_fail(TypeError::new(
                        TypeErrorKind::InvalidCapabilityType(format!(
                            "with-block capability '{}' must be linear (@Type)",
                            binding
                        )),
                        *span,
                    ))?;
                }
                self.enter_scope();
                self.define(Symbol {
                    name: binding.clone(),
                    ty: resolved,
                    is_mut: false,
                    is_linear: true,
                    consumed: false,
                    used_by_io: false,
                    auto_scrub: true,
                    deferred_uaf: None,
                    deferred_leak: None,
                    deferred_borrow: None,
                    empty_placeholder: false,
                    span: *span,
                })?;
                for inner in &body.stmts {
                    if let Err(e) = self.check_statement(inner) {
                        self.emit_or_fail(e)?;
                    }
                }
                if let Some(sym) = self.lookup_mut(binding) {
                    sym.consumed = true;
                }
                self.exit_scope()?;
                Ok(())
            }
            Stmt::Region { body, .. } => self.check_block(body),
            Stmt::While { cond, body, span } => {
                let cond_ty = match self.check_expression(cond) {
                    Ok(t) => t,
                    Err(e) => {
                        self.emit_or_fail(e)?;
                        SemType::Bool
                    }
                };
                if let Err(e) = self.unify(&SemType::Bool, &cond_ty, cond.span) {
                    self.emit_or_fail(e)?;
                }
                self.check_loop_body(None, body, *span)
            }
            Stmt::For {
                var,
                iter,
                body,
                span,
            } => {
                let iter_ty = match self.check_expression(iter) {
                    Ok(t) => self.apply(&t),
                    Err(e) => {
                        self.emit_or_fail(e)?;
                        SemType::Range
                    }
                };
                let elem_ty = match iter_ty {
                    SemType::Range => SemType::I32,
                    SemType::Vec(inner) => *inner,
                    other => {
                        self.emit_or_fail(TypeError::new(
                            TypeErrorKind::Custom(format!(
                                "cannot iterate over {:?} (expected range or Vec<T>)",
                                other
                            )),
                            iter.span,
                        ))?;
                        SemType::I32
                    }
                };
                self.check_loop_body(Some((var.clone(), elem_ty, *span)), body, *span)
            }
            Stmt::Break { span } => self.check_loop_control_exit("break", *span),
            Stmt::Continue { span } => self.check_loop_control_exit("continue", *span),
            Stmt::Expr { expr, .. } => {
                self.check_expr_with_mode(expr, false)?;
                Ok(())
            }
        }
    }

    fn check_loop_control_exit(&mut self, kw: &str, span: Span) -> Result<(), TypeError> {
        let Some((outer_scope_len, pre_snap, reported_moves, reported_leaks)) =
            self.loop_stack.last().map(|ctx| {
                (
                    ctx.outer_scope_len,
                    ctx.pre_snap.clone(),
                    ctx.reported_outer_moves.clone(),
                    ctx.reported_outer_leaks.clone(),
                )
            })
        else {
            return self.emit_or_fail(TypeError::new(
                TypeErrorKind::Custom(format!("'{}' used outside of a loop", kw)),
                span,
            ));
        };

        self.check_early_return_leaks(outer_scope_len)?;

        let cur_snap = self.snapshot_linear_state();
        let mut outer_moves: Vec<(usize, String, Span)> = Vec::new();
        let mut outer_leaks: Vec<(usize, String, Span)> = Vec::new();
        let mut deferred_outer: Vec<(usize, String)> = Vec::new();
        let mut deferred_outer_leaks: Vec<(usize, String)> = Vec::new();
        let mut cleared_outer_empty: Vec<(usize, String)> = Vec::new();
        for (scope_idx, (scope, (before_map, after_map))) in self
            .scopes
            .iter()
            .take(outer_scope_len)
            .zip(pre_snap.iter().zip(cur_snap.iter()))
            .enumerate()
        {
            for (name, sym) in &scope.symbols {
                let was_consumed = before_map.get(name).map(|&(c, _, _)| c).unwrap_or(false);
                let now_consumed = after_map
                    .get(name)
                    .map(|&(c, _, _)| c)
                    .unwrap_or(was_consumed);
                let now_empty = after_map
                    .get(name)
                    .map(|&(_, _, e)| e)
                    .unwrap_or(sym.empty_placeholder);
                if !now_empty {
                    cleared_outer_empty.push((scope_idx, name.clone()));
                }
                if !was_consumed && now_consumed && !reported_moves.contains(name) {
                    if self.is_symbol_linear(sym) {
                        outer_moves.push((sym.span.start, name.clone(), sym.span));
                    } else if Self::type_has_var(&self.apply(&sym.ty)) {
                        deferred_outer.push((scope_idx, name.clone()));
                    }
                } else if was_consumed && !now_consumed && !reported_leaks.contains(name) {
                    if self.is_symbol_linear(sym) {
                        outer_leaks.push((sym.span.start, name.clone(), sym.span));
                    } else if Self::type_has_var(&self.apply(&sym.ty)) {
                        deferred_outer_leaks.push((scope_idx, name.clone()));
                    }
                }
            }
        }
        for (scope_idx, name) in deferred_outer {
            if let Some(sym) = self.scopes[scope_idx].symbols.get_mut(&name) {
                let s = sym.span;
                sym.deferred_uaf.get_or_insert(s);
            }
        }
        for (scope_idx, name) in deferred_outer_leaks {
            if let Some(sym) = self.scopes[scope_idx].symbols.get_mut(&name) {
                let s = sym.span;
                sym.deferred_leak.get_or_insert(s);
            }
        }
        if !cleared_outer_empty.is_empty()
            && let Some(ctx) = self.loop_stack.last_mut()
        {
            ctx.cleared_outer_empty_placeholders
                .extend(cleared_outer_empty);
        }
        outer_moves.sort_by_key(|(start, _, _)| *start);
        for (_, name, sym_span) in outer_moves {
            if let Some(ctx) = self.loop_stack.last_mut() {
                ctx.reported_outer_moves.insert(name.clone());
            }
            self.emit_or_fail(TypeError::new(
                TypeErrorKind::LinearValueUsedAfterMove(name),
                sym_span,
            ))?;
        }
        outer_leaks.sort_by_key(|(start, _, _)| *start);
        for (_, name, sym_span) in outer_leaks {
            if let Some(ctx) = self.loop_stack.last_mut() {
                ctx.reported_outer_leaks.insert(name.clone());
            }
            self.emit_or_fail(TypeError::new(
                TypeErrorKind::LinearValueNotConsumed(name),
                sym_span,
            ))?;
        }
        Ok(())
    }

    fn check_loop_body(
        &mut self,
        loop_var: Option<(String, SemType, Span)>,
        body: &Block,
        _loop_span: Span,
    ) -> Result<(), TypeError> {
        let outer_len = self.scopes.len();
        let pre_snap = self.snapshot_linear_state();
        self.loop_stack.push(LoopContext {
            outer_scope_len: outer_len,
            pre_snap: pre_snap.clone(),
            reported_outer_moves: HashSet::new(),
            reported_outer_leaks: HashSet::new(),
            cleared_outer_empty_placeholders: HashSet::new(),
        });
        self.enter_scope();
        if let Some((var, ty, vspan)) = loop_var {
            let is_linear = self.apply(&ty).is_linear();
            self.define(Symbol {
                name: var,
                ty,
                is_mut: false,
                is_linear,
                consumed: false,
                used_by_io: false,
                auto_scrub: false,
                deferred_uaf: None,
                deferred_leak: None,
                deferred_borrow: None,
                empty_placeholder: false,
                span: vspan,
            })?;
        }
        for inner in &body.stmts {
            if let Err(e) = self.check_statement(inner) {
                self.emit_or_fail(e)?;
            }
        }
        self.exit_scope()?;
        let loop_ctx = self.loop_stack.pop().expect("loop_stack balanced");
        for (scope_idx, name) in &loop_ctx.cleared_outer_empty_placeholders {
            if let Some(sym) = self
                .scopes
                .get_mut(*scope_idx)
                .and_then(|s| s.symbols.get_mut(name))
            {
                sym.empty_placeholder = false;
            }
        }

        // Invariant: linear values captured from outside a loop cannot be moved inside the loop
        let post_snap = self.snapshot_linear_state();
        let mut loop_moves = Vec::new();
        let mut loop_leaks = Vec::new();
        let mut deferred_outer: Vec<(usize, String)> = Vec::new();
        let mut deferred_outer_leaks: Vec<(usize, String)> = Vec::new();
        for (scope_idx, (scope, (before_map, after_map))) in self
            .scopes
            .iter()
            .take(outer_len)
            .zip(pre_snap.iter().zip(post_snap.iter()))
            .enumerate()
        {
            for (name, sym) in &scope.symbols {
                let was_consumed = before_map.get(name).map(|&(c, _, _)| c).unwrap_or(false);
                let now_consumed = after_map
                    .get(name)
                    .map(|&(c, _, _)| c)
                    .unwrap_or(was_consumed);
                if !was_consumed && now_consumed && !loop_ctx.reported_outer_moves.contains(name) {
                    if self.is_symbol_linear(sym) {
                        loop_moves.push((sym.span.start, name.clone(), sym.span));
                    } else if Self::type_has_var(&self.apply(&sym.ty)) {
                        deferred_outer.push((scope_idx, name.clone()));
                    }
                } else if was_consumed
                    && !now_consumed
                    && !loop_ctx.reported_outer_leaks.contains(name)
                {
                    if self.is_symbol_linear(sym) {
                        loop_leaks.push((sym.span.start, name.clone(), sym.span));
                    } else if Self::type_has_var(&self.apply(&sym.ty)) {
                        deferred_outer_leaks.push((scope_idx, name.clone()));
                    }
                }
            }
        }
        for (scope_idx, name) in deferred_outer {
            if let Some(sym) = self.scopes[scope_idx].symbols.get_mut(&name) {
                let s = sym.span;
                sym.deferred_uaf.get_or_insert(s);
            }
        }
        for (scope_idx, name) in deferred_outer_leaks {
            if let Some(sym) = self.scopes[scope_idx].symbols.get_mut(&name) {
                let s = sym.span;
                sym.deferred_leak.get_or_insert(s);
            }
        }
        loop_moves.sort_by_key(|(start, _, _)| *start);
        for (_, name, sym_span) in loop_moves {
            self.emit_or_fail(TypeError::new(
                TypeErrorKind::LinearValueUsedAfterMove(name),
                sym_span,
            ))?;
        }
        loop_leaks.sort_by_key(|(start, _, _)| *start);
        for (_, name, sym_span) in loop_leaks {
            self.emit_or_fail(TypeError::new(
                TypeErrorKind::LinearValueNotConsumed(name),
                sym_span,
            ))?;
        }
        Ok(())
    }

    fn parse_int_literal(raw: &str) -> Option<i128> {
        let cleaned: String = raw.chars().filter(|&c| c != '_').collect();
        if let Some(hex) = cleaned
            .strip_prefix("0x")
            .or_else(|| cleaned.strip_prefix("0X"))
        {
            i128::from_str_radix(hex, 16).ok()
        } else if let Some(bin) = cleaned
            .strip_prefix("0b")
            .or_else(|| cleaned.strip_prefix("0B"))
        {
            i128::from_str_radix(bin, 2).ok()
        } else if let Some(oct) = cleaned
            .strip_prefix("0o")
            .or_else(|| cleaned.strip_prefix("0O"))
        {
            i128::from_str_radix(oct, 8).ok()
        } else {
            cleaned.parse::<i128>().ok()
        }
    }

    fn check_expr_with_expected(
        &mut self,
        expr: &Expr,
        expected: Option<&SemType>,
    ) -> Result<SemType, TypeError> {
        let resolved_expected = expected.map(|e| self.apply(e));
        match (&expr.kind, resolved_expected.as_ref()) {
            (ExprKind::Float { suffix: None, .. }, Some(SemType::F32)) => {
                return Ok(SemType::F32);
            }
            (
                ExprKind::Unary {
                    op: UnaryOp::Neg,
                    expr: inner,
                },
                Some(SemType::F32),
            ) if matches!(inner.kind, ExprKind::Float { suffix: None, .. }) => {
                return Ok(SemType::F32);
            }
            (ExprKind::Int { raw, suffix: None }, Some(SemType::I64)) => {
                if let Some(v) = Self::parse_int_literal(raw)
                    && v >= i64::MIN as i128
                    && v <= i64::MAX as i128
                {
                    return Ok(SemType::I64);
                }
            }
            (ExprKind::Int { raw, suffix: None }, Some(SemType::U64)) => {
                if let Some(v) = Self::parse_int_literal(raw)
                    && v >= 0
                    && v <= u64::MAX as i128
                {
                    return Ok(SemType::U64);
                }
            }
            (
                ExprKind::Unary {
                    op: UnaryOp::Neg,
                    expr: inner,
                },
                Some(SemType::I64),
            ) if matches!(inner.kind, ExprKind::Int { suffix: None, .. }) => {
                if let ExprKind::Int { raw, .. } = &inner.kind
                    && let Some(v) = Self::parse_int_literal(raw)
                    && (-v) >= i64::MIN as i128
                    && (-v) <= i64::MAX as i128
                {
                    return Ok(SemType::I64);
                }
            }
            _ => {}
        }
        self.check_expression(expr)
    }

    fn check_expression(&mut self, expr: &Expr) -> Result<SemType, TypeError> {
        self.check_expr_with_mode(expr, true)
    }

    fn check_expression_borrow(&mut self, expr: &Expr) -> Result<SemType, TypeError> {
        match &expr.kind {
            ExprKind::Ident(name) => {
                if let Some((scope_idx, sym)) =
                    Self::lookup_mut_in_scopes_with_idx(&mut self.scopes, name)
                {
                    let resolved_ty = Self::apply_with_vars(&self.type_vars, &sym.ty);
                    let is_lin = sym.is_linear || resolved_ty.is_linear();
                    if is_lin && sym.consumed {
                        return Err(TypeError::new(
                            TypeErrorKind::LinearValueUsedAfterMove(name.clone()),
                            expr.span,
                        ));
                    }
                    if !is_lin && sym.consumed && Self::type_has_var(&resolved_ty) {
                        sym.deferred_uaf.get_or_insert(expr.span);
                    }
                    self.record_closure_borrow(scope_idx, name, expr.span);
                    Ok(resolved_ty)
                } else {
                    self.check_expression(expr)
                }
            }
            ExprKind::MemberAccess { target, field } => {
                self.check_member_access(target, field, expr.span)
            }
            ExprKind::Index { target, index } => self.check_index(target, index, expr.span),
            _ => self.check_expression(expr),
        }
    }

    fn root_ident_of(expr: &Expr) -> Option<(&str, Span)> {
        let mut cur = expr;
        loop {
            match &cur.kind {
                ExprKind::Ident(name) => return Some((name.as_str(), cur.span)),
                ExprKind::MemberAccess { target, .. } | ExprKind::Index { target, .. } => {
                    cur = target;
                }
                _ => return None,
            }
        }
    }

    fn check_lvalue_mut(&self, target: &Expr, err_span: Span) -> Result<(), TypeError> {
        if let Some((root_name, root_span)) = Self::root_ident_of(target) {
            if let Some(sym) = self.lookup(root_name) {
                if !sym.is_mut {
                    return Err(TypeError::new(
                        TypeErrorKind::CannotAssignImmutable(root_name.to_string()),
                        err_span,
                    ));
                }
                Ok(())
            } else {
                Err(TypeError::new(
                    TypeErrorKind::UndefinedSymbol(root_name.to_string()),
                    root_span,
                ))
            }
        } else {
            Err(TypeError::new(
                TypeErrorKind::Custom("invalid assignment target".into()),
                err_span,
            ))
        }
    }

    fn is_integer_type(ty: &SemType) -> bool {
        matches!(ty, SemType::I32 | SemType::I64 | SemType::U64)
    }

    fn is_float_type(ty: &SemType) -> bool {
        matches!(ty, SemType::F32 | SemType::F64)
    }

    fn numeric_promote(
        &mut self,
        left: &SemType,
        right: &SemType,
        span: Span,
    ) -> Result<SemType, TypeError> {
        let l = self.apply(left);
        let r = self.apply(right);
        match (&l, &r) {
            (SemType::TypeVar(_), _) | (_, SemType::TypeVar(_)) => self.unify(&l, &r, span),
            (SemType::F64, SemType::F64)
            | (SemType::F64, SemType::F32)
            | (SemType::F32, SemType::F64) => Ok(SemType::F64),
            (SemType::F32, SemType::F32) => Ok(SemType::F32),
            (SemType::I64, SemType::I64)
            | (SemType::I64, SemType::I32)
            | (SemType::I32, SemType::I64) => Ok(SemType::I64),
            (SemType::U64, SemType::U64)
            | (SemType::U64, SemType::I32)
            | (SemType::I32, SemType::U64) => Ok(SemType::U64),
            (SemType::I32, SemType::I32) => Ok(SemType::I32),
            _ => Err(TypeError::new(
                TypeErrorKind::TypeMismatch {
                    expected: l,
                    found: r,
                },
                span,
            )),
        }
    }

    fn check_member_access(
        &mut self,
        target: &Expr,
        field: &str,
        span: Span,
    ) -> Result<SemType, TypeError> {
        let target_ty = self.check_expression_borrow(target)?;
        let resolved = self.apply(&target_ty);
        match resolved {
            SemType::Struct { mod_id, ref name } => {
                if let Some(schema) = self.struct_schemas.get(&(mod_id, name.clone())) {
                    if let Some((_, fty, _)) = schema.fields.iter().find(|(n, _, _)| n == field) {
                        let fty = fty.clone();
                        let mut subst = HashMap::new();
                        Ok(self.instantiate_type(&fty, &mut subst))
                    } else {
                        Err(TypeError::new(
                            TypeErrorKind::Custom(format!(
                                "form '{}' has no field '{}'",
                                name, field
                            )),
                            span,
                        ))
                    }
                } else {
                    Err(TypeError::new(
                        TypeErrorKind::UndefinedSymbol(name.clone()),
                        span,
                    ))
                }
            }
            SemType::Actor { ref name, .. } => Err(TypeError::new(
                TypeErrorKind::Custom(format!(
                    "cannot access field '{}' on actor '{}' externally; send a message instead",
                    field, name
                )),
                span,
            )),
            SemType::Custom(ref cname) => {
                if self.ambiguous_imported_types.contains(cname) {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom(format!(
                            "ambiguous imported type '{}'; qualify with '<alias>::{}'",
                            cname, cname
                        )),
                        span,
                    ));
                }
                // Allow legacy custom types without breaking pre-M2 code
                Ok(SemType::Custom(cname.clone()))
            }
            other => Err(TypeError::new(
                TypeErrorKind::Custom(format!(
                    "cannot access field '{}' on non-struct type {:?}",
                    field, other
                )),
                span,
            )),
        }
    }

    fn check_index(
        &mut self,
        target: &Expr,
        index: &Expr,
        span: Span,
    ) -> Result<SemType, TypeError> {
        let target_ty = self.check_expression_borrow(target)?;
        let resolved = self.apply(&target_ty);
        let idx_ty = self.check_expression(index)?;
        let idx_resolved = self.apply(&idx_ty);
        if !Self::is_integer_type(&idx_resolved) && !matches!(idx_resolved, SemType::TypeVar(_)) {
            return Err(TypeError::new(
                TypeErrorKind::TypeMismatch {
                    expected: SemType::I32,
                    found: idx_resolved,
                },
                index.span,
            ));
        }
        let elem = self.fresh_var();
        let vec_ty = SemType::Vec(Box::new(elem.clone()));
        self.unify(&vec_ty, &resolved, span)?;
        self.check_borrowed_container_elem(
            &elem,
            span,
            "cannot copy linear element out of borrowed Vec",
        )
    }

    fn check_expr_with_mode_div(
        &mut self,
        expr: &Expr,
        value_needed: bool,
    ) -> Result<(SemType, BlockDiv), TypeError> {
        match &expr.kind {
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => self.check_if_div(cond, then_branch, else_branch.as_ref(), value_needed, expr.span),
            ExprKind::Match { target, arms } => {
                self.check_match_div(target, arms, value_needed, expr.span)
            }
            ExprKind::Block(blk) => self.check_block_value_div(blk, value_needed),
            _ => Ok((self.check_expr_with_mode(expr, value_needed)?, BlockDiv::Normal)),
        }
    }

    fn check_expr_with_mode(&mut self, expr: &Expr, value_needed: bool) -> Result<SemType, TypeError> {
        match &expr.kind {
            ExprKind::Int { raw, suffix } => {
                if let Some(s) = suffix {
                    match s.as_str() {
                        "u64" => Ok(SemType::U64),
                        "i64" => Ok(SemType::I64),
                        _ => Ok(SemType::I32),
                    }
                } else if let Some(v) = Self::parse_int_literal(raw) {
                    if v >= i32::MIN as i128 && v <= i32::MAX as i128 {
                        Ok(SemType::I32)
                    } else if v >= i64::MIN as i128 && v <= i64::MAX as i128 {
                        Ok(SemType::I64)
                    } else {
                        Err(TypeError::new(
                            TypeErrorKind::Custom(format!("integer literal '{}' out of range", raw)),
                            expr.span,
                        ))
                    }
                } else {
                    Err(TypeError::new(
                        TypeErrorKind::Custom(format!("invalid integer literal '{}'", raw)),
                        expr.span,
                    ))
                }
            }
            ExprKind::Float { raw, suffix } => {
                let clean = raw.replace('_', "");
                if clean.parse::<f64>().is_err() {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom(format!("invalid float literal '{}'", raw)),
                        expr.span,
                    ));
                }
                if let Some(s) = suffix {
                    match s.as_str() {
                        "f32" | "sink" => Ok(SemType::F32),
                        _ => Ok(SemType::F64),
                    }
                } else {
                    Ok(SemType::F64)
                }
            }
            ExprKind::Str(_) | ExprKind::RawStr(_) => Ok(SemType::Str),
            ExprKind::Bool(_) => Ok(SemType::Bool),
            ExprKind::Ident(name) => {
                if let Some(sym) = Self::lookup_mut_in_scopes(&mut self.scopes, name) {
                    let resolved_ty = Self::apply_with_vars(&self.type_vars, &sym.ty);
                    let is_lin = sym.is_linear || resolved_ty.is_linear();
                    if is_lin {
                        if sym.consumed {
                            return Err(TypeError::new(
                                TypeErrorKind::LinearValueUsedAfterMove(name.clone()),
                                expr.span,
                            ));
                        }
                        sym.consumed = true;
                        sym.empty_placeholder = false;
                    } else if Self::type_has_var(&resolved_ty) {
                        if sym.consumed {
                            sym.deferred_uaf.get_or_insert(expr.span);
                        } else {
                            sym.consumed = true;
                        }
                        sym.empty_placeholder = false;
                    }
                    Ok(resolved_ty)
                } else if let Some((_, ret_ty)) = crate::primordial::lookup_primordial(name) {
                    Ok(ret_ty)
                } else {
                    Err(TypeError::new(
                        TypeErrorKind::UndefinedSymbol(name.clone()),
                        expr.span,
                    ))
                }
            }
            ExprKind::Path(segs) => self.check_path_value(segs, expr.span),
            ExprKind::Unary { op, expr: inner } => {
                if *op == UnaryOp::Neg
                    && let ExprKind::Int { raw, suffix: None } = &inner.kind
                    && Self::parse_int_literal(raw) == Some(9_223_372_036_854_775_808)
                {
                    return Ok(SemType::I64);
                }
                let inner_ty = self.check_expression(inner)?;
                let resolved = self.apply(&inner_ty);
                match op {
                    UnaryOp::Not => {
                        self.unify(&SemType::Bool, &resolved, expr.span)?;
                        Ok(SemType::Bool)
                    }
                    UnaryOp::Neg => {
                        if Self::is_integer_type(&resolved)
                            || Self::is_float_type(&resolved)
                            || matches!(resolved, SemType::TypeVar(_))
                        {
                            Ok(resolved)
                        } else {
                            Err(TypeError::new(
                                TypeErrorKind::TypeMismatch {
                                    expected: SemType::I32,
                                    found: resolved,
                                },
                                expr.span,
                            ))
                        }
                    }
                }
            }
            ExprKind::Binary { op, left, right } => self.check_binary(op, left, right, expr.span),
            ExprKind::Call { callee, args } => self.check_call(callee, args, expr.span),
            ExprKind::MemberAccess { target, field } => {
                self.check_member_access(target, field, expr.span)
            }
            ExprKind::StructLit { name, fields } => self.check_struct_lit(name, fields, expr.span),
            ExprKind::ArrayLit(elems) => {
                if elems.is_empty() {
                    Ok(SemType::Vec(Box::new(self.fresh_var())))
                } else {
                    let mut elem_ty = self.check_expression(&elems[0])?;
                    for elem in &elems[1..] {
                        let next_ty = self.check_expression(elem)?;
                        elem_ty = self.unify(&elem_ty, &next_ty, elem.span)?;
                    }
                    Ok(SemType::Vec(Box::new(self.apply(&elem_ty))))
                }
            }
            ExprKind::Index { target, index } => self.check_index(target, index, expr.span),
            ExprKind::Range { start, end } => {
                let s_ty = self.check_expression(start)?;
                let e_ty = self.check_expression(end)?;
                let sr = self.apply(&s_ty);
                let er = self.apply(&e_ty);
                if !Self::is_integer_type(&sr) && !matches!(sr, SemType::TypeVar(_)) {
                    return Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: SemType::I32,
                            found: sr,
                        },
                        start.span,
                    ));
                }
                if !Self::is_integer_type(&er) && !matches!(er, SemType::TypeVar(_)) {
                    return Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: SemType::I32,
                            found: er,
                        },
                        end.span,
                    ));
                }
                Ok(SemType::Range)
            }
            ExprKind::Closure {
                params,
                ret_type,
                body,
            } => self.check_closure(params, ret_type.as_ref(), body, expr.span),
            ExprKind::Try(inner) => self.check_try(inner, expr.span),
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => Ok(self
                .check_if_div(cond, then_branch, else_branch.as_ref(), value_needed, expr.span)?
                .0),
            ExprKind::Match { target, arms } => {
                Ok(self.check_match_div(target, arms, value_needed, expr.span)?.0)
            }
            ExprKind::Spawn(target) => {
                if let ExprKind::Ident(name) = &target.kind {
                    if self.ambiguous_imported_types.contains(name) {
                        return Err(TypeError::new(
                            TypeErrorKind::Custom(format!(
                                "ambiguous imported actor '{}'; qualify with '<alias>::{}'",
                                name, name
                            )),
                            target.span,
                        ));
                    }
                    if let Some(&def_mod) = self.unqualified_type_mods.get(name)
                        && self.actor_schemas.contains_key(&(def_mod, name.clone()))
                    {
                        return Ok(SemType::Actor {
                            mod_id: def_mod,
                            name: name.clone(),
                        });
                    }
                } else if let ExprKind::Path(segs) = &target.kind
                    && segs.len() == 2
                    && let Some(iface) = self.imports.get(&segs[0])
                    && let Some(et) = iface.types.get(&segs[1])
                    && matches!(et.kind, ExportedTypeKind::Actor { .. })
                {
                    return Ok(SemType::Actor {
                        mod_id: et.defining_mod_id,
                        name: et.name.clone(),
                    });
                }
                let ty = self.check_expression(target)?;
                let resolved = self.apply(&ty);
                if matches!(resolved, SemType::Actor { .. }) {
                    Ok(resolved)
                } else {
                    Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: SemType::Custom("Actor".into()),
                            found: resolved,
                        },
                        target.span,
                    ))
                }
            }
            ExprKind::Send { target, msg, .. } => {
                let target_ty = self.check_expression(target)?;
                let resolved_target = self.apply(&target_ty);
                let (actor_mod, actor_name) = match resolved_target {
                    SemType::Actor { mod_id, name } => (mod_id, name),
                    other => {
                        return Err(TypeError::new(
                            TypeErrorKind::TypeMismatch {
                                expected: SemType::Custom("Actor".into()),
                                found: other,
                            },
                            target.span,
                        ));
                    }
                };
                self.resolved_sends.insert(
                    (expr.span.start, expr.span.end, expr.span.line, expr.span.col),
                    (actor_mod, actor_name.clone()),
                );
                let handlers = self
                    .actor_schemas
                    .get(&(actor_mod, actor_name.clone()))
                    .cloned()
                    .unwrap_or_default();
                match &msg.kind {
                    ExprKind::Call { callee, args }
                        if matches!(&callee.kind, ExprKind::Ident(_)) =>
                    {
                        if let ExprKind::Ident(hname) = &callee.kind {
                            if let Some((_, expected_params)) =
                                handlers.iter().find(|(hn, _)| hn == hname)
                            {
                                if args.len() != expected_params.len() {
                                    return Err(TypeError::new(
                                        TypeErrorKind::Custom(format!(
                                            "message '{}' on actor '{}' expects {} argument(s), found {}",
                                            hname,
                                            actor_name,
                                            expected_params.len(),
                                            args.len()
                                        )),
                                        msg.span,
                                    ));
                                }
                                for (arg, exp) in args.iter().zip(expected_params.iter()) {
                                    let aty = self.check_expr_with_expected(arg, Some(exp))?;
                                    self.unify(exp, &aty, arg.span)?;
                                }
                            } else {
                                let is_callable_in_scope = self.fn_sigs.contains_key(hname)
                                    || self.lookup_local(hname).is_some()
                                    || self.repl_global_names.contains(hname)
                                    || self.lookup(hname).is_some_and(|sym| {
                                        matches!(
                                            self.apply(&sym.ty),
                                            SemType::Fn { .. } | SemType::TypeVar(_)
                                        )
                                    })
                                    || crate::primordial::lookup_primordial(hname).is_some()
                                    || crate::primordial::lookup_builtin_op(hname).is_some()
                                    || crate::capabilities::is_io_operation(hname).is_some();
                                if !is_callable_in_scope {
                                    return Err(TypeError::new(
                                        TypeErrorKind::Custom(format!(
                                            "actor '{}' has no message handler '{}'",
                                            actor_name, hname
                                        )),
                                        msg.span,
                                    ));
                                }
                                self.check_send_raw_payload(&handlers, &actor_name, msg)?;
                            }
                        }
                    }
                    ExprKind::Ident(name) => {
                        let is_local_or_repl = self.lookup_local(name).is_some()
                            || self.repl_global_names.contains(name);
                        if !is_local_or_repl
                            && handlers.iter().any(|(hn, ps)| hn == name && ps.is_empty())
                        {
                            // Valid 0-arg handler invocation (prioritized over top-level fn/canon/primordial)
                        } else {
                            self.check_send_raw_payload(&handlers, &actor_name, msg)?;
                        }
                    }
                    _ => {
                        self.check_send_raw_payload(&handlers, &actor_name, msg)?;
                    }
                }
                Ok(SemType::Unit)
            }
            ExprKind::Block(blk) => Ok(self.check_block_value_div(blk, value_needed)?.0),
        }
    }

    fn check_send_raw_payload(
        &mut self,
        handlers: &[(String, Vec<SemType>)],
        actor_name: &str,
        msg: &Expr,
    ) -> Result<(), TypeError> {
        let Some((first_name, first_params)) = handlers.first() else {
            return Err(TypeError::new(
                TypeErrorKind::Custom(format!(
                    "actor '{}' has no message handler to receive payload",
                    actor_name
                )),
                msg.span,
            ));
        };
        if first_params.len() != 1 {
            return Err(TypeError::new(
                TypeErrorKind::Custom(format!(
                    "message '{}' on actor '{}' expects {} argument(s), found 1",
                    first_name,
                    actor_name,
                    first_params.len()
                )),
                msg.span,
            ));
        }
        let expected = &first_params[0];
        let payload_ty = self.check_expr_with_expected(msg, Some(expected))?;
        self.unify(expected, &payload_ty, msg.span)?;
        Ok(())
    }

    fn check_path_value(&mut self, segs: &[String], span: Span) -> Result<SemType, TypeError> {
        if segs.len() == 2 {
            let (ns, sym) = (&segs[0], &segs[1]);
            if ns == "Option" && sym == "None" {
                return Ok(SemType::Option(Box::new(self.fresh_var())));
            }
            if let Some(iface) = self.imports.get(ns) {
                if let Some((ty, _)) = iface.canons.get(sym) {
                    return Ok(ty.clone());
                }
                return Err(TypeError::new(
                    TypeErrorKind::UndefinedSymbol(format!("{}::{}", ns, sym)),
                    span,
                ));
            }
            if self.ambiguous_imported_types.contains(ns) {
                return Err(TypeError::new(
                    TypeErrorKind::Custom(format!(
                        "ambiguous imported type '{}'; qualify with '<alias>::{}'",
                        ns, ns
                    )),
                    span,
                ));
            }
            if let Some(&def_mod) = self.unqualified_type_mods.get(ns)
                && let Some(schema) = self.enum_schemas.get(&(def_mod, ns.clone()))
                && let Some((_, ptys)) = schema.variants.iter().find(|(v, _)| v == sym)
            {
                if ptys.is_empty() {
                    return Ok(SemType::Enum {
                        mod_id: def_mod,
                        name: ns.clone(),
                    });
                } else {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom(format!(
                            "variant '{}::{}' expects {} payload argument(s)",
                            ns,
                            sym,
                            ptys.len()
                        )),
                        span,
                    ));
                }
            }
            return Err(TypeError::new(
                TypeErrorKind::UndefinedSymbol(format!("{}::{}", ns, sym)),
                span,
            ));
        }
        if segs.len() == 3 {
            let (mod_alias, tname, member) = (&segs[0], &segs[1], &segs[2]);
            if let Some(iface) = self.imports.get(mod_alias).cloned()
                && let Some(et) = iface.types.get(tname).cloned()
            {
                let resolved_enum = match &et.kind {
                    ExportedTypeKind::Enum { variants } => variants
                        .iter()
                        .find(|(v, _)| v == member)
                        .map(|(_, ptys)| (et.defining_mod_id, et.name.clone(), ptys.clone())),
                    ExportedTypeKind::Alias { resolved, .. } => {
                        if let SemType::Enum { mod_id, name } = self.apply(resolved) {
                            self.enum_schemas
                                .get(&(mod_id, name.clone()))
                                .and_then(|schema| {
                                    schema
                                        .variants
                                        .iter()
                                        .find(|(v, _)| v == member)
                                        .map(|(_, ptys)| (mod_id, name.clone(), ptys.clone()))
                                })
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                if let Some((enum_mod, enum_name, ptys)) = resolved_enum {
                    if ptys.is_empty() {
                        return Ok(SemType::Enum {
                            mod_id: enum_mod,
                            name: enum_name,
                        });
                    } else {
                        return Err(TypeError::new(
                            TypeErrorKind::Custom(format!(
                                "variant '{}::{}::{}' expects {} payload argument(s)",
                                mod_alias,
                                tname,
                                member,
                                ptys.len()
                            )),
                            span,
                        ));
                    }
                }
            }
        }
        Err(TypeError::new(
            TypeErrorKind::UndefinedSymbol(segs.join("::")),
            span,
        ))
    }

    fn check_binary(
        &mut self,
        op: &BinaryOp,
        left: &Expr,
        right: &Expr,
        span: Span,
    ) -> Result<SemType, TypeError> {
        match op {
            BinaryOp::Assign => {
                self.check_lvalue_mut(left, span)?;
                let mut was_linear_ident = false;
                let mut is_outer_in_loop = false;
                let lhs_ty = match &left.kind {
                    ExprKind::Ident(name) => {
                        let scope_idx = self.lookup_scope_idx(name);
                        if let Some(idx) = scope_idx {
                            self.record_closure_borrow(idx, name, left.span);
                        }
                        is_outer_in_loop = self.loop_stack.last().is_some_and(|ctx| {
                            scope_idx.is_some_and(|idx| idx < ctx.outer_scope_len)
                        });
                        let sym = self.lookup(name).unwrap().clone();
                        was_linear_ident = self.is_symbol_linear(&sym);
                        if was_linear_ident {
                            if let Some(uaf_span) = sym.deferred_uaf {
                                self.emit_or_fail(TypeError::new(
                                    TypeErrorKind::LinearValueUsedAfterMove(sym.name.clone()),
                                    uaf_span,
                                ))?;
                            }
                            let leak_span = sym.deferred_leak.or(
                                if !sym.consumed && !sym.used_by_io && !sym.auto_scrub {
                                    Some(sym.span)
                                } else {
                                    None
                                },
                            );
                            if let Some(lspan) = leak_span {
                                self.emit_or_fail(TypeError::new(
                                    TypeErrorKind::LinearValueNotConsumed(sym.name),
                                    lspan,
                                ))?;
                            }
                        }
                        sym.ty
                    }
                    ExprKind::MemberAccess { target, field } => {
                        let fty = self.check_member_access(target, field, left.span)?;
                        self.clear_empty_placeholder_target(target);
                        fty
                    }
                    ExprKind::Index { target, index } => {
                        let ity = self.check_index(target, index, left.span)?;
                        self.clear_empty_placeholder_target(target);
                        ity
                    }
                    _ => unreachable!(),
                };
                let rhs_ty = self.check_expr_with_expected(right, Some(&lhs_ty))?;
                let mut became_linear_in_rhs = false;
                if let ExprKind::Ident(name) = &left.kind
                    && !was_linear_ident
                    && let Some(sym) = self.lookup(name).cloned()
                    && self.is_symbol_linear(&sym)
                {
                    became_linear_in_rhs = true;
                    if let Some(uaf_span) = sym.deferred_uaf {
                        self.emit_or_fail(TypeError::new(
                            TypeErrorKind::LinearValueUsedAfterMove(sym.name.clone()),
                            uaf_span,
                        ))?;
                    }
                    let leak_span = sym.deferred_leak.or(
                        if !sym.consumed && !sym.used_by_io && !sym.auto_scrub {
                            Some(sym.span)
                        } else {
                            None
                        },
                    );
                    if let Some(lspan) = leak_span {
                        self.emit_or_fail(TypeError::new(
                            TypeErrorKind::LinearValueNotConsumed(sym.name),
                            lspan,
                        ))?;
                    }
                }
                let unified = self.unify(&lhs_ty, &rhs_ty, span)?;
                let rhs_is_empty_placeholder = self.is_empty_typevar_expr(right, &rhs_ty);
                if let ExprKind::Ident(name) = &left.kind
                    && let Some(sym) = Self::lookup_mut_in_scopes(&mut self.scopes, name)
                {
                    let resolved_after = Self::apply_with_vars(&self.type_vars, &sym.ty);
                    let is_lin_after = sym.is_linear || resolved_after.is_linear();
                    let has_var_after = Self::type_has_var(&resolved_after);
                    let mut emit_uaf: Option<(String, Span)> = None;
                    let mut emit_leak: Option<(String, Span)> = None;
                    let mut defer_check: Option<DeferredSymbolCheck> = None;

                    if !was_linear_ident && !became_linear_in_rhs {
                        let old_uaf = sym.deferred_uaf.take();
                        let old_leak = sym.deferred_leak.take();
                        let pre_unconsumed = !sym.consumed && !sym.used_by_io && !sym.auto_scrub;
                        let overwrite_may_leak =
                            pre_unconsumed && (is_outer_in_loop || !sym.empty_placeholder);
                        if is_lin_after {
                            emit_uaf = old_uaf.map(|s| (sym.name.clone(), s));
                            let leak_span = old_leak.or(if overwrite_may_leak {
                                Some(sym.span)
                            } else {
                                None
                            });
                            emit_leak = leak_span.map(|s| (sym.name.clone(), s));
                        } else if has_var_after
                            && (old_uaf.is_some() || old_leak.is_some() || overwrite_may_leak)
                        {
                            defer_check = Some(DeferredSymbolCheck {
                                name: sym.name.clone(),
                                ty: sym.ty.clone(),
                                is_linear: sym.is_linear,
                                span: sym.span,
                                deferred_uaf: old_uaf,
                                deferred_leak: old_leak,
                                unconsumed: overwrite_may_leak,
                            });
                        }
                    }

                    sym.consumed = false;
                    sym.used_by_io = false;
                    sym.deferred_uaf = None;
                    sym.deferred_leak = None;
                    sym.empty_placeholder =
                        !is_lin_after && has_var_after && rhs_is_empty_placeholder;

                    if let Some((uname, uaf_span)) = emit_uaf {
                        self.emit_or_fail(TypeError::new(
                            TypeErrorKind::LinearValueUsedAfterMove(uname),
                            uaf_span,
                        ))?;
                    }
                    if let Some((lname, leak_span)) = emit_leak {
                        self.emit_or_fail(TypeError::new(
                            TypeErrorKind::LinearValueNotConsumed(lname),
                            leak_span,
                        ))?;
                    }
                    if let Some(entry) = defer_check {
                        self.deferred_symbol_checks.push(entry);
                    }
                }
                Ok(unified)
            }
            BinaryOp::AddAssign
            | BinaryOp::SubAssign
            | BinaryOp::MulAssign
            | BinaryOp::DivAssign
            | BinaryOp::RemAssign => {
                self.check_lvalue_mut(left, span)?;
                let lhs_ty = match &left.kind {
                    ExprKind::Ident(name) => {
                        if let Some(scope_idx) = self.lookup_scope_idx(name) {
                            self.record_closure_borrow(scope_idx, name, left.span);
                        }
                        self.lookup(name).unwrap().ty.clone()
                    }
                    ExprKind::MemberAccess { target, field } => {
                        self.check_member_access(target, field, left.span)?
                    }
                    ExprKind::Index { target, index } => {
                        self.check_index(target, index, left.span)?
                    }
                    _ => unreachable!(),
                };
                let rhs_ty = self.check_expr_with_expected(right, Some(&lhs_ty))?;
                let l = self.apply(&lhs_ty);
                let r = self.apply(&rhs_ty);
                if *op == BinaryOp::AddAssign && l == SemType::Str && r == SemType::Str {
                    return Ok(SemType::Str);
                }
                self.numeric_promote(&l, &r, span)
            }
            BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::BitXor | BinaryOp::Shl => {
                let l = self.check_expression(left)?;
                let r = self.check_expression(right)?;
                let lr = self.apply(&l);
                let rr = self.apply(&r);
                if (!Self::is_integer_type(&lr) && !matches!(lr, SemType::TypeVar(_)))
                    || (!Self::is_integer_type(&rr) && !matches!(rr, SemType::TypeVar(_)))
                {
                    return Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: SemType::I32,
                            found: if Self::is_integer_type(&lr) { rr } else { lr },
                        },
                        span,
                    ));
                }
                self.numeric_promote(&lr, &rr, span)
            }
            BinaryOp::Eq | BinaryOp::NotEq => {
                let l = self.check_expression(left)?;
                let r = self.check_expr_with_expected(right, Some(&l))?;
                let lr = self.apply(&l);
                let rr = self.apply(&r);
                if (Self::is_integer_type(&lr) && Self::is_integer_type(&rr))
                    || (Self::is_float_type(&lr) && Self::is_float_type(&rr))
                {
                    let _ = self.numeric_promote(&lr, &rr, span)?;
                } else {
                    let _ = self.unify(&lr, &rr, span)?;
                }
                Ok(SemType::Bool)
            }
            BinaryOp::Lt | BinaryOp::LtEq | BinaryOp::Gt | BinaryOp::GtEq => {
                let l = self.check_expression(left)?;
                let r = self.check_expr_with_expected(right, Some(&l))?;
                let lr = self.apply(&l);
                let rr = self.apply(&r);
                if lr == SemType::Str && rr == SemType::Str {
                    return Ok(SemType::Bool);
                }
                let _ = self.numeric_promote(&lr, &rr, span)?;
                Ok(SemType::Bool)
            }
            BinaryOp::And | BinaryOp::Or => {
                let l = self.check_expression(left)?;
                let pre_rhs = self.snapshot_linear_state();
                let r = self.check_expression(right)?;
                let post_rhs = self.snapshot_linear_state();
                let mut rhs_moves: Vec<(usize, String, Span)> = Vec::new();
                let mut deferred_rhs_uafs: Vec<(usize, String)> = Vec::new();
                let mut deferred_rhs_leaks: Vec<(usize, String)> = Vec::new();
                let mut empty_updates: Vec<(usize, String, bool)> = Vec::new();
                for (scope_idx, (scope, (before_map, after_map))) in self
                    .scopes
                    .iter()
                    .zip(pre_rhs.iter().zip(post_rhs.iter()))
                    .enumerate()
                {
                    for (name, sym) in &scope.symbols {
                        let was_consumed = before_map.get(name).map(|&(c, _, _)| c).unwrap_or(false);
                        let now_consumed = after_map
                            .get(name)
                            .map(|&(c, _, _)| c)
                            .unwrap_or(was_consumed);
                        let was_empty = before_map.get(name).map(|&(_, _, e)| e).unwrap_or(false);
                        let now_empty = after_map
                            .get(name)
                            .map(|&(_, _, e)| e)
                            .unwrap_or(was_empty);
                        if was_empty != now_empty || sym.empty_placeholder != (was_empty && now_empty)
                        {
                            empty_updates.push((scope_idx, name.clone(), was_empty && now_empty));
                        }
                        if was_consumed != now_consumed {
                            if self.is_symbol_linear(sym) {
                                rhs_moves.push((sym.span.start, name.clone(), sym.span));
                            } else if Self::type_has_var(&self.apply(&sym.ty)) {
                                if !was_consumed && now_consumed {
                                    deferred_rhs_uafs.push((scope_idx, name.clone()));
                                } else {
                                    deferred_rhs_leaks.push((scope_idx, name.clone()));
                                }
                            }
                        }
                    }
                }
                for (scope_idx, name, new_empty) in empty_updates {
                    if let Some(sym) = self.scopes[scope_idx].symbols.get_mut(&name) {
                        sym.empty_placeholder = new_empty;
                    }
                }
                for (scope_idx, name) in deferred_rhs_uafs {
                    if let Some(sym) = self.scopes[scope_idx].symbols.get_mut(&name) {
                        let s = sym.span;
                        sym.deferred_uaf.get_or_insert(s);
                    }
                }
                for (scope_idx, name) in deferred_rhs_leaks {
                    if let Some(sym) = self.scopes[scope_idx].symbols.get_mut(&name) {
                        let s = sym.span;
                        sym.deferred_leak.get_or_insert(s);
                    }
                }
                rhs_moves.sort_by_key(|(start, _, _)| *start);
                for (_, name, sym_span) in rhs_moves {
                    self.emit_or_fail(TypeError::new(
                        TypeErrorKind::LinearValueNotConsumed(name),
                        sym_span,
                    ))?;
                }
                self.unify(&SemType::Bool, &l, left.span)?;
                self.unify(&SemType::Bool, &r, right.span)?;
                Ok(SemType::Bool)
            }
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem => {
                let l = self.check_expression(left)?;
                let r = self.check_expr_with_expected(right, Some(&l))?;
                let lr = self.apply(&l);
                let rr = self.apply(&r);
                if *op == BinaryOp::Add && lr == SemType::Str && rr == SemType::Str {
                    return Ok(SemType::Str);
                }
                self.numeric_promote(&lr, &rr, span)
            }
        }
    }

    fn check_struct_lit(
        &mut self,
        name: &str,
        fields: &[(String, Expr)],
        span: Span,
    ) -> Result<SemType, TypeError> {
        let (def_mod_id, canonical_name) = if let Some((ns, sname)) = name.split_once("::") {
            if let Some(iface) = self.imports.get(ns)
                && let Some(et) = iface.types.get(sname)
            {
                match &et.kind {
                    ExportedTypeKind::Struct { .. } => (et.defining_mod_id, et.name.clone()),
                    ExportedTypeKind::Alias { resolved, .. } => {
                        if let SemType::Struct { mod_id, name: s } = self.apply(resolved) {
                            (mod_id, s)
                        } else {
                            return Err(TypeError::new(
                                TypeErrorKind::UndefinedSymbol(name.to_string()),
                                span,
                            ));
                        }
                    }
                    _ => {
                        return Err(TypeError::new(
                            TypeErrorKind::UndefinedSymbol(name.to_string()),
                            span,
                        ));
                    }
                }
            } else {
                return Err(TypeError::new(
                    TypeErrorKind::UndefinedSymbol(name.to_string()),
                    span,
                ));
            }
        } else {
            if self.ambiguous_imported_types.contains(name) {
                return Err(TypeError::new(
                    TypeErrorKind::Custom(format!(
                        "ambiguous imported form '{}'; qualify with '<alias>::{}'",
                        name, name
                    )),
                    span,
                ));
            }
            if let Some(&def_mod) = self.unqualified_type_mods.get(name) {
                if self.struct_schemas.contains_key(&(def_mod, name.to_string())) {
                    (def_mod, name.to_string())
                } else if let SemType::Struct { mod_id, name: s } =
                    self.resolve_type(&Type::Named(name.to_string()))
                {
                    (mod_id, s)
                } else {
                    (def_mod, name.to_string())
                }
            } else {
                (self.mod_id, name.to_string())
            }
        };

        let schema = match self
            .struct_schemas
            .get(&(def_mod_id, canonical_name.clone()))
            .cloned()
        {
            Some(s) => s,
            None => {
                return Err(TypeError::new(
                    TypeErrorKind::UndefinedSymbol(name.to_string()),
                    span,
                ));
            }
        };

        let mut subst = HashMap::new();
        let mut seen = HashSet::new();
        for (fname, fexpr) in fields {
            if !seen.insert(fname.clone()) {
                return Err(TypeError::new(
                    TypeErrorKind::Custom(format!(
                        "duplicate field '{}' in form '{}' literal",
                        fname, canonical_name
                    )),
                    fexpr.span,
                ));
            }
            if let Some((_, expected_ty, _)) = schema.fields.iter().find(|(n, _, _)| n == fname) {
                let inst_expected = self.instantiate_type(expected_ty, &mut subst);
                let val_ty = self.check_expr_with_expected(fexpr, Some(&inst_expected))?;
                self.unify(&inst_expected, &val_ty, fexpr.span)?;
            } else {
                return Err(TypeError::new(
                    TypeErrorKind::Custom(format!(
                        "form '{}' has no field '{}'",
                        canonical_name, fname
                    )),
                    fexpr.span,
                ));
            }
        }
        self.check_generic_subst(&subst, span)?;
        for (req_name, _, _) in &schema.fields {
            if !seen.contains(req_name) {
                return Err(TypeError::new(
                    TypeErrorKind::Custom(format!(
                        "missing field '{}' in form '{}' literal",
                        req_name, canonical_name
                    )),
                    span,
                ));
            }
        }
        Ok(SemType::Struct {
            mod_id: def_mod_id,
            name: canonical_name,
        })
    }

    fn check_call(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        span: Span,
    ) -> Result<SemType, TypeError> {
        // 0. Method call `recv.method(args)` (unless primordial `mem.reclaim` / `cpu.cycles`)
        if let ExprKind::MemberAccess { target, field } = &callee.kind {
            if let Some(prim_name) = crate::primordial::resolve_callee_name(callee)
                && crate::primordial::lookup_primordial(&prim_name).is_some()
            {
                return self.check_primordial_call(&prim_name, args, span);
            }
            return self.check_method_call(target, field, args, span);
        }

        // 1. Namespaced `ExprKind::Path` (`Option::Some`, `Result::Ok`, `mod::fn`, `Type::new`, etc.)
        if let ExprKind::Path(segs) = &callee.kind {
            return self.check_path_call(segs, args, span);
        }

        // 2. Identifier call resolution
        if let ExprKind::Ident(fn_name) = &callee.kind {
            // 2a. Local variable / param shadowing (must precede top-level fn_sigs!)
            if let Some(sym) = self.lookup_local(fn_name).cloned() {
                let resolved_sym_ty = self.apply(&sym.ty);
                match resolved_sym_ty {
                    SemType::Fn { params, ret } => {
                        if args.len() != params.len() {
                            return Err(TypeError::new(
                                TypeErrorKind::Custom(format!(
                                    "callable '{}' expects {} argument(s), found {}",
                                    fn_name,
                                    params.len(),
                                    args.len()
                                )),
                                span,
                            ));
                        }
                        for (arg, exp) in args.iter().zip(params.iter()) {
                            let aty = self.check_expr_with_expected(arg, Some(exp))?;
                            self.unify(exp, &aty, arg.span)?;
                        }
                        return Ok(self.apply(&ret));
                    }
                    SemType::TypeVar(_) => {
                        let mut arg_tys = Vec::with_capacity(args.len());
                        for arg in args {
                            arg_tys.push(self.check_expression(arg)?);
                        }
                        let ret_ty = self.fresh_var();
                        self.unify(
                            &resolved_sym_ty,
                            &SemType::Fn {
                                params: arg_tys,
                                ret: Box::new(ret_ty.clone()),
                            },
                            span,
                        )?;
                        return Ok(self.apply(&ret_ty));
                    }
                    other => {
                        return Err(TypeError::new(
                            TypeErrorKind::Custom(format!("type {:?} is not callable", other)),
                            callee.span,
                        ));
                    }
                }
            }

            // 2b. User-defined functions in scope (must precede built-ins for vault/vector.obs & vault/os.obs!)
            if let Some(sig) = self.fn_sigs.get(fn_name).cloned() {
                if args.len() != sig.params.len() {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom(format!(
                            "function '{}' expects {} argument(s), found {}",
                            fn_name,
                            sig.params.len(),
                            args.len()
                        )),
                        span,
                    ));
                }
                let mut subst = HashMap::new();
                let inst_params: Vec<SemType> = sig
                    .params
                    .iter()
                    .map(|p| self.instantiate_type(p, &mut subst))
                    .collect();
                let inst_ret = self.instantiate_type(&sig.ret, &mut subst);
                for (arg, exp) in args.iter().zip(inst_params.iter()) {
                    let aty = self.check_expr_with_expected(arg, Some(exp))?;
                    self.unify(exp, &aty, arg.span)?;
                }
                self.check_generic_subst(&subst, span)?;
                return Ok(self.apply(&inst_ret));
            }

            // 2c. Global canon binding of function type
            if let Some(sym) = self.lookup(fn_name).cloned() {
                let resolved_sym_ty = self.apply(&sym.ty);
                if let SemType::Fn { params, ret } = resolved_sym_ty {
                    if args.len() != params.len() {
                        return Err(TypeError::new(
                            TypeErrorKind::Custom(format!(
                                "callable '{}' expects {} argument(s), found {}",
                                fn_name,
                                params.len(),
                                args.len()
                            )),
                            span,
                        ));
                    }
                    for (arg, exp) in args.iter().zip(params.iter()) {
                        let aty = self.check_expr_with_expected(arg, Some(exp))?;
                        self.unify(exp, &aty, arg.span)?;
                    }
                    return Ok(self.apply(&ret));
                }
            }

            // 2c. Capability-gated host operations (borrow @Cap arg!)
            if let Some(cap_kind) = crate::capabilities::is_io_operation(fn_name) {
                return self.check_host_io_call(fn_name, cap_kind, args, span);
            }

            // 2d. Built-in stdlib & collection functions
            if let Some(ret) = self.check_builtin_stdlib_call(fn_name, args, span)? {
                return Ok(ret);
            }

            // 2e. Primordials
            if crate::primordial::lookup_primordial(fn_name).is_some() {
                return self.check_primordial_call(fn_name, args, span);
            }
        }

        // 3. First-class callable expression (e.g. `(|x| => x + 1)(41)` or `get_fn()(x)`)
        let callee_ty = self.check_expression(callee)?;
        let resolved_callee = self.apply(&callee_ty);
        if let SemType::Fn { params, ret } = resolved_callee {
            if args.len() != params.len() {
                return Err(TypeError::new(
                    TypeErrorKind::Custom(format!(
                        "function expects {} argument(s), found {}",
                        params.len(),
                        args.len()
                    )),
                    span,
                ));
            }
            for (arg, exp) in args.iter().zip(params.iter()) {
                let aty = self.check_expr_with_expected(arg, Some(exp))?;
                self.unify(exp, &aty, arg.span)?;
            }
            Ok(self.apply(&ret))
        } else {
            Err(TypeError::new(
                TypeErrorKind::Custom(format!("type {:?} is not callable", resolved_callee)),
                callee.span,
            ))
        }
    }

    fn check_path_call(
        &mut self,
        segs: &[String],
        args: &[Expr],
        span: Span,
    ) -> Result<SemType, TypeError> {
        if segs.len() == 2 {
            let (ns, sym) = (&segs[0], &segs[1]);
            if ns == "Option" && sym == "Some" {
                if args.len() != 1 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("Option::Some expects 1 argument".into()),
                        span,
                    ));
                }
                let ty = self.check_expression(&args[0])?;
                return Ok(SemType::Option(Box::new(self.apply(&ty))));
            }
            if ns == "Result" && sym == "Ok" {
                if args.len() != 1 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("Result::Ok expects 1 argument".into()),
                        span,
                    ));
                }
                let ok_ty = self.check_expression(&args[0])?;
                let err_ty = self.fresh_var();
                return Ok(SemType::Result(
                    Box::new(self.apply(&ok_ty)),
                    Box::new(err_ty),
                ));
            }
            if ns == "Result" && sym == "Err" {
                if args.len() != 1 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("Result::Err expects 1 argument".into()),
                        span,
                    ));
                }
                let err_ty = self.check_expression(&args[0])?;
                let ok_ty = self.fresh_var();
                return Ok(SemType::Result(
                    Box::new(ok_ty),
                    Box::new(self.apply(&err_ty)),
                ));
            }
            if ns == "Vec" && sym == "new" {
                if !args.is_empty() {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("Vec::new expects 0 arguments".into()),
                        span,
                    ));
                }
                return Ok(SemType::Vec(Box::new(self.fresh_var())));
            }
            if ns == "Map" && sym == "new" {
                if !args.is_empty() {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("Map::new expects 0 arguments".into()),
                        span,
                    ));
                }
                return Ok(SemType::Map(
                    Box::new(self.fresh_var()),
                    Box::new(self.fresh_var()),
                ));
            }

            // Imported module function: mod::fn(...)
            if let Some(iface) = self.imports.get(ns).cloned() {
                if let Some(exp_fn) = iface.functions.get(sym) {
                    if args.len() != exp_fn.params.len() {
                        return Err(TypeError::new(
                            TypeErrorKind::Custom(format!(
                                "function '{}::{}' expects {} argument(s), found {}",
                                ns,
                                sym,
                                exp_fn.params.len(),
                                args.len()
                            )),
                            span,
                        ));
                    }
                    let mut subst = HashMap::new();
                    let inst_params: Vec<SemType> = exp_fn
                        .params
                        .iter()
                        .map(|p| self.instantiate_type(p, &mut subst))
                        .collect();
                    let inst_ret = self.instantiate_type(&exp_fn.ret_type, &mut subst);
                    for (arg, exp) in args.iter().zip(inst_params.iter()) {
                        let aty = self.check_expr_with_expected(arg, Some(exp))?;
                        self.unify(exp, &aty, arg.span)?;
                    }
                    self.check_generic_subst(&subst, span)?;
                    return Ok(self.apply(&inst_ret));
                }
                return Err(TypeError::new(
                    TypeErrorKind::UndefinedSymbol(format!("{}::{}", ns, sym)),
                    span,
                ));
            }

            if self.ambiguous_imported_types.contains(ns) {
                return Err(TypeError::new(
                    TypeErrorKind::Custom(format!(
                        "ambiguous imported type '{}'; qualify with '<alias>::{}'",
                        ns, ns
                    )),
                    span,
                ));
            }

            // Enum variant constructor or associated function on impl: Type::Variant(...) / Type::fn(...)
            if let Some(&def_mod) = self.unqualified_type_mods.get(ns) {
                if let Some(schema) = self.enum_schemas.get(&(def_mod, ns.clone())).cloned() {
                    if let Some((_, ptys)) = schema.variants.iter().find(|(v, _)| v == sym) {
                        if args.len() != ptys.len() {
                            return Err(TypeError::new(
                                TypeErrorKind::Custom(format!(
                                    "variant '{}::{}' expects {} argument(s), found {}",
                                    ns,
                                    sym,
                                    ptys.len(),
                                    args.len()
                                )),
                                span,
                            ));
                        }
                        for (arg, exp) in args.iter().zip(ptys.iter()) {
                            let aty = self.check_expr_with_expected(arg, Some(exp))?;
                            self.unify(exp, &aty, arg.span)?;
                        }
                        return Ok(SemType::Enum {
                            mod_id: def_mod,
                            name: ns.clone(),
                        });
                    }
                    return Err(TypeError::new(
                        TypeErrorKind::UndefinedSymbol(format!("{}::{}", ns, sym)),
                        span,
                    ));
                }

                if let Some(sig) = self
                    .impl_methods
                    .get(&((def_mod, ns.clone()), sym.clone()))
                    .cloned()
                {
                    if args.len() != sig.params.len() {
                        return Err(TypeError::new(
                            TypeErrorKind::Custom(format!(
                                "function '{}::{}' expects {} argument(s), found {}",
                                ns,
                                sym,
                                sig.params.len(),
                                args.len()
                            )),
                            span,
                        ));
                    }
                    if sig.self_is_mut {
                        self.check_lvalue_mut(&args[0], span)?;
                    }
                    let mut subst = HashMap::new();
                    let inst_params: Vec<SemType> = sig
                        .params
                        .iter()
                        .map(|p| self.instantiate_type(p, &mut subst))
                        .collect();
                    let inst_ret = self.instantiate_type(&sig.ret, &mut subst);
                    for (arg, exp) in args.iter().zip(inst_params.iter()) {
                        let aty = self.check_expr_with_expected(arg, Some(exp))?;
                        self.unify(exp, &aty, arg.span)?;
                    }
                    self.check_generic_subst(&subst, span)?;
                    if sig.self_is_mut {
                        self.clear_empty_placeholder_target(&args[0]);
                    }
                    return Ok(self.apply(&inst_ret));
                }
            }

            return Err(TypeError::new(
                TypeErrorKind::UndefinedSymbol(format!("{}::{}", ns, sym)),
                span,
            ));
        }

        if segs.len() == 3 {
            let (mod_alias, tname, member) = (&segs[0], &segs[1], &segs[2]);
            if let Some(iface) = self.imports.get(mod_alias).cloned()
                && let Some(et) = iface.types.get(tname)
            {
                if let ExportedTypeKind::Enum { variants } = &et.kind
                    && let Some((_, ptys)) = variants.iter().find(|(v, _)| v == member)
                {
                    if args.len() != ptys.len() {
                        return Err(TypeError::new(
                            TypeErrorKind::Custom(format!(
                                "variant '{}::{}::{}' expects {} argument(s), found {}",
                                mod_alias,
                                tname,
                                member,
                                ptys.len(),
                                args.len()
                            )),
                            span,
                        ));
                    }
                    for (arg, exp) in args.iter().zip(ptys.iter()) {
                        let aty = self.check_expr_with_expected(arg, Some(exp))?;
                        self.unify(exp, &aty, arg.span)?;
                    }
                    return Ok(SemType::Enum {
                        mod_id: et.defining_mod_id,
                        name: et.name.clone(),
                    });
                }
                if let Some(exp_fn) = et.methods.get(member) {
                    if args.len() != exp_fn.params.len() {
                        return Err(TypeError::new(
                            TypeErrorKind::Custom(format!(
                                "function '{}::{}::{}' expects {} argument(s), found {}",
                                mod_alias,
                                tname,
                                member,
                                exp_fn.params.len(),
                                args.len()
                            )),
                            span,
                        ));
                    }
                    if exp_fn.self_is_mut {
                        self.check_lvalue_mut(&args[0], span)?;
                    }
                    let mut subst = HashMap::new();
                    let inst_params: Vec<SemType> = exp_fn
                        .params
                        .iter()
                        .map(|p| self.instantiate_type(p, &mut subst))
                        .collect();
                    let inst_ret = self.instantiate_type(&exp_fn.ret_type, &mut subst);
                    for (arg, exp) in args.iter().zip(inst_params.iter()) {
                        let aty = self.check_expr_with_expected(arg, Some(exp))?;
                        self.unify(exp, &aty, arg.span)?;
                    }
                    self.check_generic_subst(&subst, span)?;
                    if exp_fn.self_is_mut {
                        self.clear_empty_placeholder_target(&args[0]);
                    }
                    return Ok(self.apply(&inst_ret));
                }
                if let ExportedTypeKind::Alias { resolved, .. } = &et.kind
                    && let SemType::Struct { mod_id, name }
                    | SemType::Enum { mod_id, name } = resolved
                {
                    if let Some(schema) = self.enum_schemas.get(&(*mod_id, name.clone())).cloned()
                        && let Some((_, ptys)) = schema.variants.iter().find(|(v, _)| v == member)
                    {
                        if args.len() != ptys.len() {
                            return Err(TypeError::new(
                                TypeErrorKind::Custom(format!(
                                    "variant '{}::{}::{}' expects {} argument(s), found {}",
                                    mod_alias,
                                    tname,
                                    member,
                                    ptys.len(),
                                    args.len()
                                )),
                                span,
                            ));
                        }
                        for (arg, exp) in args.iter().zip(ptys.iter()) {
                            let aty = self.check_expr_with_expected(arg, Some(exp))?;
                            self.unify(exp, &aty, arg.span)?;
                        }
                        return Ok(SemType::Enum {
                            mod_id: *mod_id,
                            name: name.clone(),
                        });
                    }
                    if let Some(sig) = self
                        .impl_methods
                        .get(&((*mod_id, name.clone()), member.clone()))
                        .cloned()
                    {
                        if args.len() != sig.params.len() {
                            return Err(TypeError::new(
                                TypeErrorKind::Custom(format!(
                                    "function '{}::{}::{}' expects {} argument(s), found {}",
                                    mod_alias,
                                    tname,
                                    member,
                                    sig.params.len(),
                                    args.len()
                                )),
                                span,
                            ));
                        }
                        if sig.self_is_mut {
                            self.check_lvalue_mut(&args[0], span)?;
                        }
                        let mut subst = HashMap::new();
                        let inst_params: Vec<SemType> = sig
                            .params
                            .iter()
                            .map(|p| self.instantiate_type(p, &mut subst))
                            .collect();
                        let inst_ret = self.instantiate_type(&sig.ret, &mut subst);
                        for (arg, exp) in args.iter().zip(inst_params.iter()) {
                            let aty = self.check_expr_with_expected(arg, Some(exp))?;
                            self.unify(exp, &aty, arg.span)?;
                        }
                        self.check_generic_subst(&subst, span)?;
                        if sig.self_is_mut {
                            self.clear_empty_placeholder_target(&args[0]);
                        }
                        return Ok(self.apply(&inst_ret));
                    }
                }
            }
        }

        Err(TypeError::new(
            TypeErrorKind::UndefinedSymbol(segs.join("::")),
            span,
        ))
    }

    fn check_method_call(
        &mut self,
        target: &Expr,
        method: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<SemType, TypeError> {
        let target_ty = self.check_expression_borrow(target)?;
        let resolved = self.apply(&target_ty);

        let type_key: Option<(usize, String)> = match &resolved {
            SemType::Struct { mod_id, name }
            | SemType::Enum { mod_id, name }
            | SemType::Actor { mod_id, name } => Some((*mod_id, name.clone())),
            SemType::Custom(n) => {
                if self.ambiguous_imported_types.contains(n) {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom(format!(
                            "ambiguous imported type '{}'; qualify with '<alias>::{}'",
                            n, n
                        )),
                        span,
                    ));
                }
                self.unqualified_type_mods.get(n).map(|&mid| (mid, n.clone()))
            }
            _ => None,
        };
        if let Some((tmod, tname)) = type_key
            && let Some(sig) = self
                .impl_methods
                .get(&((tmod, tname.clone()), method.to_string()))
                .cloned()
        {
            if !sig.is_method {
                return Err(TypeError::new(
                    TypeErrorKind::Custom(format!(
                        "'{}::{}' is an associated function, not a method",
                        tname, method
                    )),
                    span,
                ));
            }
            if sig.self_is_mut {
                self.check_lvalue_mut(target, span)?;
            }
            let expected_args = sig.params.len().saturating_sub(1);
            if args.len() != expected_args {
                return Err(TypeError::new(
                    TypeErrorKind::Custom(format!(
                        "method '{}.{}' expects {} argument(s), found {}",
                        tname,
                        method,
                        expected_args,
                        args.len()
                    )),
                    span,
                ));
            }
            let mut subst = HashMap::new();
            let inst_params: Vec<SemType> = sig.params[1..]
                .iter()
                .map(|p| self.instantiate_type(p, &mut subst))
                .collect();
            let inst_ret = self.instantiate_type(&sig.ret, &mut subst);
            for (arg, exp) in args.iter().zip(inst_params.iter()) {
                let aty = self.check_expr_with_expected(arg, Some(exp))?;
                self.unify(exp, &aty, arg.span)?;
            }
            self.check_generic_subst(&subst, span)?;
            if sig.self_is_mut {
                self.clear_empty_placeholder_target(target);
            }
            return Ok(self.apply(&inst_ret));
        }

        match &resolved {
            SemType::Vec(elem) => match method {
                "push" if args.len() == 1 => {
                    let vty = self.check_expr_with_expected(&args[0], Some(elem))?;
                    self.unify(elem, &vty, args[0].span)?;
                    self.clear_empty_placeholder_target(target);
                    Ok(SemType::Unit)
                }
                "pop" if args.is_empty() => self.check_borrowed_container_elem(
                    elem,
                    span,
                    "cannot copy linear element out of borrowed Vec",
                ),
                "len" if args.is_empty() => Ok(SemType::I32),
                "get" if args.len() == 1 => {
                    let ity = self.check_expression(&args[0])?;
                    let ir = self.apply(&ity);
                    if !Self::is_integer_type(&ir) && !matches!(ir, SemType::TypeVar(_)) {
                        return Err(TypeError::new(
                            TypeErrorKind::TypeMismatch {
                                expected: SemType::I32,
                                found: ir,
                            },
                            args[0].span,
                        ));
                    }
                    self.check_borrowed_container_elem(
                        elem,
                        span,
                        "cannot copy linear element out of borrowed Vec",
                    )
                }
                _ => Err(TypeError::new(
                    TypeErrorKind::Custom(format!("Vec has no method '{}' with {} args", method, args.len())),
                    span,
                )),
            },
            SemType::Map(k, v) => match method {
                "insert" | "set" if args.len() == 2 => {
                    let kty = self.check_expr_with_expected(&args[0], Some(k))?;
                    self.unify(k, &kty, args[0].span)?;
                    let vty = self.check_expr_with_expected(&args[1], Some(v))?;
                    self.unify(v, &vty, args[1].span)?;
                    self.clear_empty_placeholder_target(target);
                    Ok(SemType::Unit)
                }
                "get" if args.len() == 1 => {
                    let kty = self.check_expr_with_expected(&args[0], Some(k))?;
                    self.unify(k, &kty, args[0].span)?;
                    let resolved_val = self.check_borrowed_container_elem(
                        v,
                        span,
                        "cannot copy linear value out of borrowed Map",
                    )?;
                    Ok(SemType::Option(Box::new(resolved_val)))
                }
                "contains" | "has" if args.len() == 1 => {
                    let kty = self.check_expr_with_expected(&args[0], Some(k))?;
                    self.unify(k, &kty, args[0].span)?;
                    Ok(SemType::Bool)
                }
                "len" if args.is_empty() => Ok(SemType::I32),
                _ => Err(TypeError::new(
                    TypeErrorKind::Custom(format!("Map has no method '{}' with {} args", method, args.len())),
                    span,
                )),
            },
            SemType::Str => match method {
                "len" if args.is_empty() => Ok(SemType::I32),
                "contains" if args.len() == 1 => {
                    let sty = self.check_expression(&args[0])?;
                    self.unify(&SemType::Str, &sty, args[0].span)?;
                    Ok(SemType::Bool)
                }
                "trim" if args.is_empty() => Ok(SemType::Str),
                "split" if args.len() == 1 => {
                    let sty = self.check_expression(&args[0])?;
                    self.unify(&SemType::Str, &sty, args[0].span)?;
                    Ok(SemType::Vec(Box::new(SemType::Str)))
                }
                _ => Err(TypeError::new(
                    TypeErrorKind::Custom(format!("strand has no method '{}' with {} args", method, args.len())),
                    span,
                )),
            },
            SemType::Struct { mod_id, name: sname } => {
                if let Some(schema) = self.struct_schemas.get(&(*mod_id, sname.clone())).cloned()
                    && let Some((_, fty, _)) = schema.fields.iter().find(|(n, _, _)| n == method)
                    && let SemType::Fn { params, ret } = self.apply(fty)
                {
                    if args.len() != params.len() {
                        return Err(TypeError::new(
                            TypeErrorKind::Custom(format!(
                                "callable field '{}.{}' expects {} argument(s), found {}",
                                sname,
                                method,
                                params.len(),
                                args.len()
                            )),
                            span,
                        ));
                    }
                    for (arg, exp) in args.iter().zip(params.iter()) {
                        let aty = self.check_expr_with_expected(arg, Some(exp))?;
                        self.unify(exp, &aty, arg.span)?;
                    }
                    return Ok(self.apply(&ret));
                }
                Err(TypeError::new(
                    TypeErrorKind::Custom(format!("form '{}' has no method '{}'", sname, method)),
                    span,
                ))
            }
            other => Err(TypeError::new(
                TypeErrorKind::Custom(format!(
                    "type {:?} has no method '{}'",
                    other, method
                )),
                span,
            )),
        }
    }

    fn check_host_io_call(
        &mut self,
        fn_name: &str,
        cap_kind: crate::capabilities::CapabilityKind,
        args: &[Expr],
        span: Span,
    ) -> Result<SemType, TypeError> {
        let expected_cap = cap_kind.required_type_name();
        let mut found_cap_arg: Option<bool> = None;

        for arg in args {
            // Borrow @Cap arguments on host ops at any position (does not move the binding, marks used_by_io)
            let is_cap_ident = if let ExprKind::Ident(ref name) = arg.kind {
                self.lookup(name).is_some_and(|sym| {
                    matches!(
                        self.apply(&sym.ty),
                        SemType::Linear(ref inner) if matches!(&**inner, SemType::Custom(cname) if cname == expected_cap)
                    )
                })
            } else {
                false
            };
            let ty = if is_cap_ident {
                self.check_expression_borrow(arg)?
            } else {
                self.check_expression(arg)?
            };
            let resolved = self.apply(&ty);
            match &resolved {
                SemType::Custom(name) if name == expected_cap => {
                    found_cap_arg = Some(false);
                }
                SemType::Linear(inner) => {
                    if let SemType::Custom(name) = &**inner
                        && name == expected_cap
                    {
                        found_cap_arg = Some(true);
                        if let ExprKind::Ident(ref sym_name) = arg.kind
                            && let Some(sym) = self.lookup_mut(sym_name)
                        {
                            sym.used_by_io = true;
                        }
                    }
                }
                _ => {}
            }
        }

        match found_cap_arg {
            Some(true) => {
                let ret = match fn_name {
                    "fs_read" | "fs_list_dir" | "http_get" | "net_tcp_read" | "os_env"
                    | "os_cwd" | "process_run" => SemType::Str,
                    "fs_exists" => SemType::Bool,
                    "os_args" => SemType::Vec(Box::new(SemType::Str)),
                    _ => SemType::I32,
                };
                Ok(ret)
            }
            Some(false) => Err(TypeError::new(
                TypeErrorKind::InvalidCapabilityType(expected_cap.to_string()),
                span,
            )),
            None => Err(TypeError::new(
                TypeErrorKind::MissingCapability(expected_cap.to_string()),
                span,
            )),
        }
    }

    fn check_builtin_stdlib_call(
        &mut self,
        fn_name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<SemType>, TypeError> {
        match fn_name {
            "vec_new" => {
                if !args.is_empty() {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("vec_new expects 0 arguments".into()),
                        span,
                    ));
                }
                Ok(Some(SemType::Vec(Box::new(self.fresh_var()))))
            }
            "vec_push" => {
                if args.len() != 2 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("vec_push expects 2 arguments".into()),
                        span,
                    ));
                }
                let vty = self.check_expression_borrow(&args[0])?;
                let elem = self.fresh_var();
                self.unify(&SemType::Vec(Box::new(elem.clone())), &vty, args[0].span)?;
                let expected_elem = self.apply(&elem);
                let item_ty = self.check_expr_with_expected(&args[1], Some(&expected_elem))?;
                self.unify(&expected_elem, &item_ty, args[1].span)?;
                self.clear_empty_placeholder_target(&args[0]);
                Ok(Some(SemType::Unit))
            }
            "vec_pop" => {
                if args.len() != 1 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("vec_pop expects 1 argument".into()),
                        span,
                    ));
                }
                let vty = self.check_expression_borrow(&args[0])?;
                let elem = self.fresh_var();
                self.unify(&SemType::Vec(Box::new(elem.clone())), &vty, args[0].span)?;
                let resolved_elem = self.check_borrowed_container_elem(
                    &elem,
                    span,
                    "cannot copy linear element out of borrowed Vec",
                )?;
                Ok(Some(resolved_elem))
            }
            "vec_len" => {
                if args.len() != 1 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("vec_len expects 1 argument".into()),
                        span,
                    ));
                }
                let vty = self.check_expression_borrow(&args[0])?;
                let elem = self.fresh_var();
                self.unify(&SemType::Vec(Box::new(elem)), &vty, args[0].span)?;
                Ok(Some(SemType::I32))
            }
            "vec_get" => {
                if args.len() != 2 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("vec_get expects 2 arguments".into()),
                        span,
                    ));
                }
                let vty = self.check_expression_borrow(&args[0])?;
                let elem = self.fresh_var();
                self.unify(&SemType::Vec(Box::new(elem.clone())), &vty, args[0].span)?;
                let ity = self.check_expression(&args[1])?;
                let ir = self.apply(&ity);
                if !Self::is_integer_type(&ir) && !matches!(ir, SemType::TypeVar(_)) {
                    return Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: SemType::I32,
                            found: ir,
                        },
                        args[1].span,
                    ));
                }
                let resolved_elem = self.check_borrowed_container_elem(
                    &elem,
                    span,
                    "cannot copy linear element out of borrowed Vec",
                )?;
                Ok(Some(resolved_elem))
            }
            "vec_set" => {
                if args.len() != 3 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("vec_set expects 3 arguments".into()),
                        span,
                    ));
                }
                let vty = self.check_expression_borrow(&args[0])?;
                let elem = self.fresh_var();
                self.unify(&SemType::Vec(Box::new(elem.clone())), &vty, args[0].span)?;
                let ity = self.check_expression(&args[1])?;
                let ir = self.apply(&ity);
                if !Self::is_integer_type(&ir) && !matches!(ir, SemType::TypeVar(_)) {
                    return Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: SemType::I32,
                            found: ir,
                        },
                        args[1].span,
                    ));
                }
                let expected_elem = self.apply(&elem);
                let val_ty = self.check_expr_with_expected(&args[2], Some(&expected_elem))?;
                self.unify(&expected_elem, &val_ty, args[2].span)?;
                self.clear_empty_placeholder_target(&args[0]);
                Ok(Some(SemType::Unit))
            }
            "map_new" => {
                if !args.is_empty() {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("map_new expects 0 arguments".into()),
                        span,
                    ));
                }
                Ok(Some(SemType::Map(
                    Box::new(self.fresh_var()),
                    Box::new(self.fresh_var()),
                )))
            }
            "map_insert" | "map_set" => {
                if args.len() != 3 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom(format!("{} expects 3 arguments", fn_name)),
                        span,
                    ));
                }
                let mty = self.check_expression_borrow(&args[0])?;
                let k = self.fresh_var();
                let v = self.fresh_var();
                self.unify(&SemType::Map(Box::new(k.clone()), Box::new(v.clone())), &mty, args[0].span)?;
                let ek = self.apply(&k);
                let kty = self.check_expr_with_expected(&args[1], Some(&ek))?;
                self.unify(&ek, &kty, args[1].span)?;
                let ev = self.apply(&v);
                let vty = self.check_expr_with_expected(&args[2], Some(&ev))?;
                self.unify(&ev, &vty, args[2].span)?;
                self.clear_empty_placeholder_target(&args[0]);
                Ok(Some(SemType::Unit))
            }
            "map_get" => {
                if args.len() != 2 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("map_get expects 2 arguments".into()),
                        span,
                    ));
                }
                let mty = self.check_expression_borrow(&args[0])?;
                let k = self.fresh_var();
                let v = self.fresh_var();
                self.unify(&SemType::Map(Box::new(k.clone()), Box::new(v.clone())), &mty, args[0].span)?;
                let ek = self.apply(&k);
                let kty = self.check_expr_with_expected(&args[1], Some(&ek))?;
                self.unify(&ek, &kty, args[1].span)?;
                let resolved_val = self.check_borrowed_container_elem(
                    &v,
                    span,
                    "cannot copy linear value out of borrowed Map",
                )?;
                Ok(Some(SemType::Option(Box::new(resolved_val))))
            }
            "map_contains" => {
                if args.len() != 2 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("map_contains expects 2 arguments".into()),
                        span,
                    ));
                }
                let mty = self.check_expression_borrow(&args[0])?;
                let k = self.fresh_var();
                let v = self.fresh_var();
                self.unify(&SemType::Map(Box::new(k.clone()), Box::new(v)), &mty, args[0].span)?;
                let ek = self.apply(&k);
                let kty = self.check_expr_with_expected(&args[1], Some(&ek))?;
                self.unify(&ek, &kty, args[1].span)?;
                Ok(Some(SemType::Bool))
            }
            "str_len" => {
                if args.len() != 1 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("str_len expects 1 argument".into()),
                        span,
                    ));
                }
                let sty = self.check_expression(&args[0])?;
                self.unify(&SemType::Str, &sty, args[0].span)?;
                Ok(Some(SemType::I32))
            }
            "str_contains" | "str_starts_with" | "str_ends_with" => {
                if args.len() != 2 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom(format!("{} expects 2 arguments", fn_name)),
                        span,
                    ));
                }
                for a in args {
                    let t = self.check_expression(a)?;
                    self.unify(&SemType::Str, &t, a.span)?;
                }
                Ok(Some(SemType::Bool))
            }
            "str_trim" => {
                if args.len() != 1 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("str_trim expects 1 argument".into()),
                        span,
                    ));
                }
                let t = self.check_expression(&args[0])?;
                self.unify(&SemType::Str, &t, args[0].span)?;
                Ok(Some(SemType::Str))
            }
            "str_from_int" => {
                if args.len() != 1 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("str_from_int expects 1 argument".into()),
                        span,
                    ));
                }
                let t = self.check_expression(&args[0])?;
                let tr = self.apply(&t);
                if !Self::is_integer_type(&tr) && !matches!(tr, SemType::TypeVar(_)) {
                    return Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: SemType::I32,
                            found: tr,
                        },
                        args[0].span,
                    ));
                }
                Ok(Some(SemType::Str))
            }
            "str_slice" => {
                if args.len() != 3 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("str_slice expects 3 arguments".into()),
                        span,
                    ));
                }
                let s = self.check_expression(&args[0])?;
                self.unify(&SemType::Str, &s, args[0].span)?;
                for idx_arg in &args[1..] {
                    let it = self.check_expression(idx_arg)?;
                    let ir = self.apply(&it);
                    if !Self::is_integer_type(&ir) && !matches!(ir, SemType::TypeVar(_)) {
                        return Err(TypeError::new(
                            TypeErrorKind::TypeMismatch {
                                expected: SemType::I32,
                                found: ir,
                            },
                            idx_arg.span,
                        ));
                    }
                }
                Ok(Some(SemType::Str))
            }
            "str_split" => {
                if args.len() != 2 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("str_split expects 2 arguments".into()),
                        span,
                    ));
                }
                for a in args {
                    let t = self.check_expression(a)?;
                    self.unify(&SemType::Str, &t, a.span)?;
                }
                Ok(Some(SemType::Vec(Box::new(SemType::Str))))
            }
            "str_replace" => {
                if args.len() != 3 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("str_replace expects 3 arguments".into()),
                        span,
                    ));
                }
                for a in args {
                    let t = self.check_expression(a)?;
                    self.unify(&SemType::Str, &t, a.span)?;
                }
                Ok(Some(SemType::Str))
            }
            "io_println" | "io_print" | "io_eprintln" => {
                if args.len() != 1 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom(format!("{} expects 1 argument", fn_name)),
                        span,
                    ));
                }
                self.check_expression(&args[0])?;
                Ok(Some(SemType::Unit))
            }
            "io_read_line" | "read_line" => {
                if !args.is_empty() {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom(format!("{} expects 0 arguments", fn_name)),
                        span,
                    ));
                }
                Ok(Some(SemType::Str))
            }
            "to_str" => {
                if args.len() != 1 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("to_str expects 1 argument".into()),
                        span,
                    ));
                }
                self.check_expression(&args[0])?;
                Ok(Some(SemType::Str))
            }
            "json_parse" => {
                if args.len() != 1 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("json_parse expects 1 argument".into()),
                        span,
                    ));
                }
                let t = self.check_expression(&args[0])?;
                self.unify(&SemType::Str, &t, args[0].span)?;
                Ok(Some(SemType::Custom("JsonValue".into())))
            }
            "json_stringify" => {
                if args.len() != 1 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("json_stringify expects 1 argument".into()),
                        span,
                    ));
                }
                self.check_expression(&args[0])?;
                Ok(Some(SemType::Str))
            }
            "crypto_sha256" => {
                if args.len() != 1 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("crypto_sha256 expects 1 argument".into()),
                        span,
                    ));
                }
                let t = self.check_expression(&args[0])?;
                self.unify(&SemType::Str, &t, args[0].span)?;
                Ok(Some(SemType::Str))
            }
            "crypto_random_bytes" | "random_bytes" => {
                if args.len() != 1 {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom(format!("{} expects 1 argument", fn_name)),
                        span,
                    ));
                }
                let t = self.check_expression(&args[0])?;
                let tr = self.apply(&t);
                if !Self::is_integer_type(&tr) && !matches!(tr, SemType::TypeVar(_)) {
                    return Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: SemType::I32,
                            found: tr,
                        },
                        args[0].span,
                    ));
                }
                Ok(Some(SemType::Vec(Box::new(SemType::I32))))
            }
            "time_now_ms" => {
                if !args.is_empty() {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom("time_now_ms expects 0 arguments".into()),
                        span,
                    ));
                }
                Ok(Some(SemType::I64))
            }
            _ => Ok(None),
        }
    }

    fn check_primordial_call(
        &mut self,
        fn_name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<SemType, TypeError> {
        if fn_name == "q_measure" {
            if args.len() != 1 {
                return Err(TypeError::new(
                    TypeErrorKind::Custom("q_measure expects exactly 1 qubit argument".into()),
                    span,
                ));
            }
            let arg_ty = self.check_expression(&args[0])?;
            self.unify(&SemType::Qubit, &arg_ty, args[0].span)?;
            return Ok(SemType::Bool);
        }
        if fn_name == "q_alloc" {
            if args.len() > 1 {
                return Err(TypeError::new(
                    TypeErrorKind::Custom("q_alloc expects 0 or 1 argument".into()),
                    span,
                ));
            }
            if let Some(arg) = args.first() {
                let arg_ty = self.check_expression(arg)?;
                let ar = self.apply(&arg_ty);
                if ar != SemType::Bool && ar != SemType::I32 {
                    return Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: SemType::Bool,
                            found: ar,
                        },
                        arg.span,
                    ));
                }
            }
            return Ok(SemType::Qubit);
        }
        if fn_name == "lament" || fn_name == "guard" {
            if args.is_empty() || args.len() > 2 {
                return Err(TypeError::new(
                    TypeErrorKind::Custom(format!("{} expects 1 or 2 arguments", fn_name)),
                    span,
                ));
            }
            let cond_ty = self.check_expression(&args[0])?;
            self.unify(&SemType::Bool, &cond_ty, args[0].span)?;
            if let Some(msg_arg) = args.get(1) {
                let mty = self.check_expression(msg_arg)?;
                self.unify(&SemType::Str, &mty, msg_arg.span)?;
            }
            return Ok(SemType::Unit);
        }

        let (_, ret_ty) = crate::primordial::lookup_primordial(fn_name).unwrap();
        for arg in args {
            self.check_expression(arg)?;
        }
        Ok(ret_ty)
    }

    fn check_closure(
        &mut self,
        params: &[ClosureParam],
        ret_type: Option<&Type>,
        body: &Expr,
        _span: Span,
    ) -> Result<SemType, TypeError> {
        let pre_snap = self.snapshot_linear_state();
        let outer_len = self.scopes.len();

        let expected_ret = ret_type
            .map(|t| self.resolve_type(t))
            .unwrap_or_else(|| self.fresh_var());
        let prev_ret = self.current_fn_ret.replace(expected_ret.clone());
        let prev_loops = std::mem::take(&mut self.loop_stack);
        let prev_fn_scope_start = std::mem::replace(&mut self.fn_scope_start, self.scopes.len());

        self.closure_borrows.push(ClosureBorrowContext {
            outer_len,
            borrows: Vec::new(),
        });
        self.enter_scope();
        let mut param_tys = Vec::with_capacity(params.len());
        let body_res: Result<SemType, TypeError> = (|| {
            for p in params {
                let pty = p
                    .ty
                    .as_ref()
                    .map(|t| self.resolve_type(t))
                    .unwrap_or_else(|| self.fresh_var());
                let is_linear = self.apply(&pty).is_linear();
                param_tys.push(pty.clone());
                self.define(Symbol {
                    name: p.name.clone(),
                    ty: pty,
                    is_mut: false,
                    is_linear,
                    consumed: false,
                    used_by_io: false,
                    auto_scrub: false,
                    deferred_uaf: None,
                    deferred_leak: None,
                    deferred_borrow: None,
                    empty_placeholder: false,
                    span: p.span,
                })?;
            }

            let body_ty = self.check_expr_with_mode(body, true)?;
            if self.apply(&body_ty) == SemType::Never {
                Ok(self.apply(&expected_ret))
            } else {
                self.unify(&expected_ret, &body_ty, body.span)
            }
        })();
        let exit_res = self.exit_scope();
        self.fn_scope_start = prev_fn_scope_start;
        self.current_fn_ret = prev_ret;
        self.loop_stack = prev_loops;
        let borrow_ctx = self
            .closure_borrows
            .pop()
            .expect("closure_borrows balanced");
        let final_ret = body_res?;
        exit_res?;

        // Disallow moving outer linear variables inside a closure
        let post_snap = self.snapshot_linear_state();
        let mut closure_moves = Vec::new();
        let mut deferred_outer: Vec<(usize, String)> = Vec::new();
        for (scope_idx, (scope, (before_map, after_map))) in self
            .scopes
            .iter()
            .take(outer_len)
            .zip(pre_snap.iter().zip(post_snap.iter()))
            .enumerate()
        {
            for (name, sym) in &scope.symbols {
                let was_consumed = before_map.get(name).map(|&(c, _, _)| c).unwrap_or(false);
                let now_consumed = after_map
                    .get(name)
                    .map(|&(c, _, _)| c)
                    .unwrap_or(was_consumed);
                if !was_consumed && now_consumed {
                    if self.is_symbol_linear(sym) {
                        closure_moves.push((sym.span.start, name.clone(), sym.span));
                    } else if Self::type_has_var(&self.apply(&sym.ty)) {
                        deferred_outer.push((scope_idx, name.clone()));
                    }
                }
            }
        }
        for (scope_idx, name) in deferred_outer {
            if let Some(sym) = self.scopes[scope_idx].symbols.get_mut(&name) {
                let s = sym.span;
                sym.deferred_uaf.get_or_insert(s);
            }
        }
        closure_moves.sort_by_key(|(start, _, _)| *start);
        for (_, name, sym_span) in closure_moves {
            self.emit_or_fail(TypeError::new(
                TypeErrorKind::LinearValueUsedAfterMove(name),
                sym_span,
            ))?;
        }

        // Disallow borrowing or reassigning outer linear (or TypeVar->linear) bindings in a closure
        let mut earliest_borrows: HashMap<(usize, String), Span> = HashMap::new();
        for (scope_idx, name, bspan) in borrow_ctx.borrows {
            earliest_borrows
                .entry((scope_idx, name))
                .and_modify(|prev| {
                    if bspan.start < prev.start {
                        *prev = bspan;
                    }
                })
                .or_insert(bspan);
        }
        let mut closure_borrows_sorted: Vec<(usize, String, Span)> = earliest_borrows
            .into_iter()
            .map(|((scope_idx, name), bspan)| (scope_idx, name, bspan))
            .collect();
        closure_borrows_sorted.sort_by_key(|(_, _, bspan)| bspan.start);

        let mut deferred_borrows: Vec<(usize, String, SemType, Span)> = Vec::new();
        let mut linear_borrow_errs: Vec<(String, Span)> = Vec::new();
        for (scope_idx, name, bspan) in closure_borrows_sorted {
            if let Some(sym) = self.scopes.get(scope_idx).and_then(|s| s.symbols.get(&name)) {
                let resolved_ty = self.apply(&sym.ty);
                if self.is_symbol_linear(sym) {
                    linear_borrow_errs.push((name, bspan));
                } else if Self::type_has_var(&resolved_ty) {
                    deferred_borrows.push((scope_idx, name, resolved_ty, bspan));
                }
            }
        }
        for (scope_idx, name, ty, bspan) in deferred_borrows {
            if let Some(sym) = self
                .scopes
                .get_mut(scope_idx)
                .and_then(|s| s.symbols.get_mut(&name))
            {
                match sym.deferred_borrow {
                    Some(prev) if prev.start <= bspan.start => {}
                    _ => sym.deferred_borrow = Some(bspan),
                }
            }
            self.deferred_borrow_copies
                .push((ty, bspan, "closure cannot borrow linear value"));
        }
        for (name, bspan) in linear_borrow_errs {
            self.emit_or_fail(TypeError::new(
                TypeErrorKind::InvalidCapabilityType(format!(
                    "closure cannot borrow linear value '{}'",
                    name
                )),
                bspan,
            ))?;
        }

        Ok(SemType::Fn {
            params: param_tys,
            ret: Box::new(self.apply(&final_ret)),
        })
    }

    fn check_try(&mut self, inner: &Expr, span: Span) -> Result<SemType, TypeError> {
        let inner_ty = self.check_expression(inner)?;
        let resolved = self.apply(&inner_ty);
        let fn_ret = self.current_fn_ret.clone().map(|t| self.apply(&t));

        match resolved {
            SemType::Result(ok_ty, err_ty) => match fn_ret {
                Some(SemType::Result(_, fn_err)) => {
                    self.unify(&fn_err, &err_ty, span)?;
                    self.check_early_return_leaks(self.fn_scope_start)?;
                    Ok(self.apply(&ok_ty))
                }
                _ => Err(TypeError::new(
                    TypeErrorKind::Custom(
                        "'?' on Result requires enclosing function to return Result<_, E>".into(),
                    ),
                    span,
                )),
            },
            SemType::Option(some_ty) => match fn_ret {
                Some(SemType::Option(_)) => {
                    self.check_early_return_leaks(self.fn_scope_start)?;
                    Ok(self.apply(&some_ty))
                }
                _ => Err(TypeError::new(
                    TypeErrorKind::Custom(
                        "'?' on Option requires enclosing function to return Option<_>".into(),
                    ),
                    span,
                )),
            },
            other => Err(TypeError::new(
                TypeErrorKind::Custom(format!(
                    "'?' operator requires Result or Option, found {:?}",
                    other
                )),
                span,
            )),
        }
    }

    fn check_if_div(
        &mut self,
        cond: &Expr,
        then_branch: &Block,
        else_branch: Option<&Block>,
        value_needed: bool,
        span: Span,
    ) -> Result<(SemType, BlockDiv), TypeError> {
        let cond_ty = match self.check_expression(cond) {
            Ok(t) => t,
            Err(e) => {
                self.emit_or_fail(e)?;
                SemType::Bool
            }
        };
        if let Err(e) = self.unify(&SemType::Bool, &cond_ty, cond.span) {
            self.emit_or_fail(e)?;
        }

        if else_branch.is_none() && value_needed {
            self.emit_or_fail(TypeError::new(
                TypeErrorKind::Custom(
                    "if expression without else branch cannot be used as a value".into(),
                ),
                span,
            ))?;
        }

        let pre_snap = self.snapshot_linear_state();
        let (then_ty, then_div) = match self.check_block_value_div(then_branch, value_needed) {
            Ok((t, d)) => (self.apply(&t), d),
            Err(e) => {
                self.emit_or_fail(e)?;
                (SemType::Unit, BlockDiv::Normal)
            }
        };
        let then_snap = self.snapshot_linear_state();
        let then_diverges = then_div != BlockDiv::Normal;

        self.restore_linear_state(&pre_snap);
        let (else_ty, else_div) = if let Some(eb) = else_branch {
            match self.check_block_value_div(eb, value_needed) {
                Ok((t, d)) => (self.apply(&t), d),
                Err(e) => {
                    self.emit_or_fail(e)?;
                    (SemType::Unit, BlockDiv::Normal)
                }
            }
        } else {
            (SemType::Unit, BlockDiv::Normal)
        };
        let else_diverges = else_div != BlockDiv::Normal;
        let else_snap = self.snapshot_linear_state();

        let loop_outer_len = self
            .loop_stack
            .last()
            .map(|ctx| ctx.outer_scope_len)
            .unwrap_or(0);
        if then_diverges && !else_diverges {
            self.restore_linear_state(&else_snap);
            if then_div == BlockDiv::DivergesLoop {
                self.preserve_outer_empty_clears_from_snap(&then_snap, loop_outer_len);
            }
        } else if !then_diverges && else_diverges {
            self.restore_linear_state(&then_snap);
            if else_div == BlockDiv::DivergesLoop {
                self.preserve_outer_empty_clears_from_snap(&else_snap, loop_outer_len);
            }
        } else if then_diverges && else_diverges {
            if then_div == BlockDiv::DivergesLoop || else_div == BlockDiv::DivergesLoop {
                let loop_snap = if then_div == BlockDiv::DivergesLoop {
                    &then_snap
                } else {
                    &else_snap
                };
                self.restore_linear_state_for_loop_exit(&pre_snap, loop_snap, loop_outer_len);
                if then_div == BlockDiv::DivergesLoop {
                    self.preserve_outer_empty_clears_from_snap(&then_snap, loop_outer_len);
                }
                if else_div == BlockDiv::DivergesLoop {
                    self.preserve_outer_empty_clears_from_snap(&else_snap, loop_outer_len);
                }
            }
        } else {
            let mut branch_errs: Vec<(usize, String, Span)> = Vec::new();
            let mut deferred_branch_errs: Vec<(usize, String)> = Vec::new();
            let mut empty_updates: Vec<(usize, String, bool)> = Vec::new();
            for (scope_idx, (scope, (pre_map, (then_map, else_map)))) in self
                .scopes
                .iter()
                .zip(pre_snap.iter().zip(then_snap.iter().zip(else_snap.iter())))
                .enumerate()
            {
                for (name, sym) in &scope.symbols {
                    let pre_c = pre_map.get(name).map(|&(c, _, _)| c).unwrap_or(false);
                    let then_c = then_map.get(name).map(|&(c, _, _)| c).unwrap_or(pre_c);
                    let else_c = else_map.get(name).map(|&(c, _, _)| c).unwrap_or(pre_c);
                    let pre_e = pre_map.get(name).map(|&(_, _, e)| e).unwrap_or(false);
                    let then_e = then_map.get(name).map(|&(_, _, e)| e).unwrap_or(pre_e);
                    let else_e = else_map.get(name).map(|&(_, _, e)| e).unwrap_or(pre_e);
                    let joined_e = then_e && else_e;
                    if sym.empty_placeholder != joined_e {
                        empty_updates.push((scope_idx, name.clone(), joined_e));
                    }
                    if then_c != else_c {
                        if self.is_symbol_linear(sym) {
                            branch_errs.push((sym.span.start, name.clone(), sym.span));
                        } else if Self::type_has_var(&self.apply(&sym.ty)) {
                            deferred_branch_errs.push((scope_idx, name.clone()));
                        }
                    }
                }
            }
            for (scope_idx, name, new_empty) in empty_updates {
                if let Some(sym) = self.scopes[scope_idx].symbols.get_mut(&name) {
                    sym.empty_placeholder = new_empty;
                }
            }
            for (scope_idx, name) in deferred_branch_errs {
                if let Some(sym) = self.scopes[scope_idx].symbols.get_mut(&name) {
                    let s = sym.span;
                    sym.deferred_uaf.get_or_insert(s);
                }
            }
            branch_errs.sort_by_key(|(start, _, _)| *start);
            for (_, name, s) in branch_errs {
                self.emit_or_fail(TypeError::new(
                    TypeErrorKind::LinearValueNotConsumed(name),
                    s,
                ))?;
            }
        }

        let out_div = if else_branch.is_none() {
            BlockDiv::Normal
        } else {
            match (then_div, else_div) {
                (BlockDiv::DivergesReturn, BlockDiv::DivergesReturn) => BlockDiv::DivergesReturn,
                (d1, d2) if d1 != BlockDiv::Normal && d2 != BlockDiv::Normal => {
                    BlockDiv::DivergesLoop
                }
                _ => BlockDiv::Normal,
            }
        };

        let ty = if else_branch.is_none() {
            SemType::Unit
        } else if value_needed || (then_ty != SemType::Unit && else_ty != SemType::Unit) {
            self.unify(&then_ty, &else_ty, span)?
        } else if then_diverges && else_diverges {
            SemType::Never
        } else {
            SemType::Unit
        };
        Ok((ty, out_div))
    }

    fn match_enum_pattern_qualifier(
        &self,
        segs: &[String],
        target_mod: usize,
        target_name: &str,
        pattern_span: Span,
    ) -> Result<(), TypeError> {
        match segs {
            [pat_enum, _var] => {
                if pat_enum != target_name {
                    return Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: SemType::Enum {
                                mod_id: target_mod,
                                name: target_name.to_string(),
                            },
                            found: SemType::Custom(segs.join("::")),
                        },
                        pattern_span,
                    ));
                }
                if self.ambiguous_imported_types.contains(pat_enum) {
                    return Err(TypeError::new(
                        TypeErrorKind::Custom(format!(
                            "ambiguous imported prism '{}'; qualify with '<alias>::{}'",
                            pat_enum, pat_enum
                        )),
                        pattern_span,
                    ));
                }
                if self.unqualified_type_mods.get(pat_enum).copied() != Some(target_mod) {
                    return Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: SemType::Enum {
                                mod_id: target_mod,
                                name: target_name.to_string(),
                            },
                            found: SemType::Custom(segs.join("::")),
                        },
                        pattern_span,
                    ));
                }
                Ok(())
            }
            [mod_alias, pat_enum, _var] => {
                let matches_target = if let Some(iface) = self.imports.get(mod_alias)
                    && let Some(et) = iface.types.get(pat_enum)
                {
                    match &et.kind {
                        ExportedTypeKind::Enum { .. } => {
                            et.defining_mod_id == target_mod && et.name == target_name
                        }
                        ExportedTypeKind::Alias { resolved, .. } => {
                            matches!(
                                self.apply(resolved),
                                SemType::Enum { mod_id, name }
                                    if mod_id == target_mod && name == target_name
                            )
                        }
                        _ => false,
                    }
                } else {
                    false
                };
                if matches_target {
                    Ok(())
                } else {
                    Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: SemType::Enum {
                                mod_id: target_mod,
                                name: target_name.to_string(),
                            },
                            found: SemType::Custom(segs.join("::")),
                        },
                        pattern_span,
                    ))
                }
            }
            _ => Err(TypeError::new(
                TypeErrorKind::TypeMismatch {
                    expected: SemType::Enum {
                        mod_id: target_mod,
                        name: target_name.to_string(),
                    },
                    found: SemType::Custom(segs.join("::")),
                },
                pattern_span,
            )),
        }
    }

    fn bind_match_pattern(
        &mut self,
        pattern: &Expr,
        target_ty: &SemType,
        covered_variants: &mut HashSet<String>,
        covered_bools: &mut (bool, bool),
        has_wildcard: &mut bool,
    ) -> Result<(), TypeError> {
        let resolved_target = self.apply(target_ty);
        match &pattern.kind {
            ExprKind::Ident(name) => {
                *has_wildcard = true;
                if name != "_" {
                    let is_linear = resolved_target.is_linear();
                    self.define(Symbol {
                        name: name.clone(),
                        ty: resolved_target,
                        is_mut: false,
                        is_linear,
                        consumed: false,
                        used_by_io: false,
                        auto_scrub: false,
                        deferred_uaf: None,
                        deferred_leak: None,
                        deferred_borrow: None,
                        empty_placeholder: false,
                        span: pattern.span,
                    })?;
                }
                Ok(())
            }
            ExprKind::Bool(b) => {
                self.unify(&SemType::Bool, &resolved_target, pattern.span)?;
                if *b {
                    covered_bools.0 = true;
                } else {
                    covered_bools.1 = true;
                }
                Ok(())
            }
            ExprKind::Int { .. } => {
                let ity = self.check_expression(pattern)?;
                self.unify(&resolved_target, &ity, pattern.span)?;
                Ok(())
            }
            ExprKind::Unary {
                op: UnaryOp::Neg, ..
            } => {
                let ity = self.check_expression(pattern)?;
                self.unify(&resolved_target, &ity, pattern.span)?;
                Ok(())
            }
            ExprKind::Str(_) | ExprKind::RawStr(_) => {
                self.unify(&SemType::Str, &resolved_target, pattern.span)?;
                Ok(())
            }
            ExprKind::Path(segs) => {
                let var_name = segs.last().map(String::as_str).unwrap_or("");
                match &resolved_target {
                    SemType::Option(_) if segs.len() == 2 && segs[0] == "Option" && segs[1] == "None" => {
                        covered_variants.insert("None".to_string());
                        Ok(())
                    }
                    SemType::Enum { mod_id, name: ename } => {
                        self.match_enum_pattern_qualifier(segs, *mod_id, ename, pattern.span)?;
                        if let Some(schema) = self.enum_schemas.get(&(*mod_id, ename.clone())).cloned()
                            && let Some((_, ptys)) = schema.variants.iter().find(|(v, _)| v == var_name)
                        {
                            if !ptys.is_empty() {
                                return Err(TypeError::new(
                                    TypeErrorKind::Custom(format!(
                                        "pattern '{}::{}' must bind {} payload field(s)",
                                        ename,
                                        var_name,
                                        ptys.len()
                                    )),
                                    pattern.span,
                                ));
                            }
                            covered_variants.insert(var_name.to_string());
                            Ok(())
                        } else {
                            Err(TypeError::new(
                                TypeErrorKind::Custom(format!(
                                    "unknown variant '{}' for prism '{}'",
                                    segs.join("::"),
                                    ename
                                )),
                                pattern.span,
                            ))
                        }
                    }
                    other => Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: other.clone(),
                            found: SemType::Custom(segs.join("::")),
                        },
                        pattern.span,
                    )),
                }
            }
            ExprKind::Call { callee, args } => {
                let segs = match &callee.kind {
                    ExprKind::Path(s) => s.as_slice(),
                    _ => {
                        return Err(TypeError::new(
                            TypeErrorKind::Custom("invalid match constructor pattern".into()),
                            pattern.span,
                        ));
                    }
                };
                let var_name = segs.last().map(String::as_str).unwrap_or("");
                match &resolved_target {
                    SemType::Option(inner)
                        if segs.len() == 2 && segs[0] == "Option" && segs[1] == "Some" =>
                    {
                        if args.len() != 1 {
                            return Err(TypeError::new(
                                TypeErrorKind::Custom("Option::Some pattern expects 1 binding".into()),
                                pattern.span,
                            ));
                        }
                        covered_variants.insert("Some".to_string());
                        let mut dummy_cov = HashSet::new();
                        let mut dummy_bools = (false, false);
                        let mut dummy_wild = false;
                        self.bind_match_pattern(
                            &args[0],
                            inner,
                            &mut dummy_cov,
                            &mut dummy_bools,
                            &mut dummy_wild,
                        )
                    }
                    SemType::Result(ok, err)
                        if segs.len() == 2
                            && segs[0] == "Result"
                            && (segs[1] == "Ok" || segs[1] == "Err") =>
                    {
                        if args.len() != 1 {
                            return Err(TypeError::new(
                                TypeErrorKind::Custom(format!(
                                    "Result::{} pattern expects 1 binding",
                                    var_name
                                )),
                                pattern.span,
                            ));
                        }
                        covered_variants.insert(var_name.to_string());
                        let payload_ty = if var_name == "Ok" { ok } else { err };
                        let mut dummy_cov = HashSet::new();
                        let mut dummy_bools = (false, false);
                        let mut dummy_wild = false;
                        self.bind_match_pattern(
                            &args[0],
                            payload_ty,
                            &mut dummy_cov,
                            &mut dummy_bools,
                            &mut dummy_wild,
                        )
                    }
                    SemType::Enum { mod_id, name: ename } => {
                        self.match_enum_pattern_qualifier(segs, *mod_id, ename, pattern.span)?;
                        let schema = self
                            .enum_schemas
                            .get(&(*mod_id, ename.clone()))
                            .cloned()
                            .ok_or_else(|| {
                                TypeError::new(TypeErrorKind::UndefinedSymbol(ename.clone()), pattern.span)
                            })?;
                        let ptys = schema
                            .variants
                            .iter()
                            .find(|(v, _)| v == var_name)
                            .map(|(_, p)| p.clone())
                            .ok_or_else(|| {
                                TypeError::new(
                                    TypeErrorKind::Custom(format!(
                                        "prism '{}' has no variant '{}'",
                                        ename, var_name
                                    )),
                                    pattern.span,
                                )
                            })?;
                        if args.len() != ptys.len() {
                            return Err(TypeError::new(
                                TypeErrorKind::Custom(format!(
                                    "variant '{}::{}' has {} field(s), pattern binds {}",
                                    ename,
                                    var_name,
                                    ptys.len(),
                                    args.len()
                                )),
                                pattern.span,
                            ));
                        }
                        covered_variants.insert(var_name.to_string());
                        for (arg, pty) in args.iter().zip(ptys.iter()) {
                            let mut dummy_cov = HashSet::new();
                            let mut dummy_bools = (false, false);
                            let mut dummy_wild = false;
                            self.bind_match_pattern(
                                arg,
                                pty,
                                &mut dummy_cov,
                                &mut dummy_bools,
                                &mut dummy_wild,
                            )?;
                        }
                        Ok(())
                    }
                    other => Err(TypeError::new(
                        TypeErrorKind::TypeMismatch {
                            expected: other.clone(),
                            found: SemType::Custom(segs.join("::")),
                        },
                        pattern.span,
                    )),
                }
            }
            _ => Err(TypeError::new(
                TypeErrorKind::Custom("unsupported match pattern".into()),
                pattern.span,
            )),
        }
    }

    fn check_match_div(
        &mut self,
        target: &Expr,
        arms: &[MatchArm],
        value_needed: bool,
        span: Span,
    ) -> Result<(SemType, BlockDiv), TypeError> {
        let target_ty = self.check_expression(target)?;
        let resolved_target = self.apply(&target_ty);

        let pre_snap = self.snapshot_linear_state();
        let mut covered_variants = HashSet::new();
        let mut covered_bools = (false, false);
        let mut has_wildcard = false;
        let mut arm_types = Vec::with_capacity(arms.len());
        let mut arm_snaps: Vec<Option<LinearSnap>> = Vec::with_capacity(arms.len());
        let mut all_arm_snaps: Vec<LinearSnap> = Vec::with_capacity(arms.len());
        let mut arm_divs: Vec<BlockDiv> = Vec::with_capacity(arms.len());

        for arm in arms {
            self.restore_linear_state(&pre_snap);
            self.enter_scope();
            if let Err(e) = self.bind_match_pattern(
                &arm.pattern,
                &resolved_target,
                &mut covered_variants,
                &mut covered_bools,
                &mut has_wildcard,
            ) {
                self.emit_or_fail(e)?;
            }
            let (arm_ty, arm_div) = match self.check_expr_with_mode_div(&arm.body, value_needed) {
                Ok((t, d)) => (self.apply(&t), d),
                Err(e) => {
                    self.emit_or_fail(e)?;
                    (SemType::Unit, BlockDiv::Normal)
                }
            };
            self.exit_scope()?;
            let snap = self.snapshot_linear_state();
            all_arm_snaps.push(snap.clone());
            if arm_div != BlockDiv::Normal {
                arm_snaps.push(None);
            } else {
                arm_snaps.push(Some(snap));
            }
            arm_divs.push(arm_div);
            arm_types.push(arm_ty);
        }

        if !has_wildcard {
            match &resolved_target {
                SemType::Option(_) => {
                    if !covered_variants.contains("Some") || !covered_variants.contains("None") {
                        self.emit_or_fail(TypeError::new(
                            TypeErrorKind::Custom(
                                "non-exhaustive match on Option (missing Some or None arm)".into(),
                            ),
                            span,
                        ))?;
                    }
                }
                SemType::Result(_, _) => {
                    if !covered_variants.contains("Ok") || !covered_variants.contains("Err") {
                        self.emit_or_fail(TypeError::new(
                            TypeErrorKind::Custom(
                                "non-exhaustive match on Result (missing Ok or Err arm)".into(),
                            ),
                            span,
                        ))?;
                    }
                }
                SemType::Bool => {
                    if !covered_bools.0 || !covered_bools.1 {
                        self.emit_or_fail(TypeError::new(
                            TypeErrorKind::Custom(
                                "non-exhaustive match on bool (missing true or false arm)".into(),
                            ),
                            span,
                        ))?;
                    }
                }
                SemType::Enum { mod_id, name: ename } => {
                    if let Some(schema) = self.enum_schemas.get(&(*mod_id, ename.clone())) {
                        for (vname, _) in &schema.variants {
                            if !covered_variants.contains(vname) {
                                self.emit_or_fail(TypeError::new(
                                    TypeErrorKind::Custom(format!(
                                        "non-exhaustive match on prism '{}': missing variant '{}'",
                                        ename, vname
                                    )),
                                    span,
                                ))?;
                                break;
                            }
                        }
                    }
                }
                SemType::I32
                | SemType::I64
                | SemType::U64
                | SemType::F32
                | SemType::F64
                | SemType::Str
                | SemType::Struct { .. }
                | SemType::Vec(_)
                | SemType::Map(_, _)
                | SemType::Fn { .. }
                | SemType::Actor { .. }
                | SemType::Unit
                | SemType::Qubit
                | SemType::Linear(_)
                | SemType::Range => {
                    self.emit_or_fail(TypeError::new(
                        TypeErrorKind::Custom(
                            "non-exhaustive match: add '_' wildcard arm".into(),
                        ),
                        span,
                    ))?;
                }
                _ => {}
            }
        }

        // Linear parity across non-diverging match arms
        let loop_outer_len = self
            .loop_stack
            .last()
            .map(|ctx| ctx.outer_scope_len)
            .unwrap_or(0);
        let non_div_snaps: Vec<&LinearSnap> = arm_snaps.iter().flatten().collect();
        let match_div = if let Some(first_snap) = non_div_snaps.first() {
            let mut mismatch_errs: Vec<(usize, String, Span)> = Vec::new();
            let mut deferred_mismatch: Vec<(usize, String)> = Vec::new();
            let mut empty_clears: Vec<(usize, String)> = Vec::new();
            for other_snap in &non_div_snaps[1..] {
                for (scope_idx, (scope, (pre_map, (first_map, other_map)))) in self
                    .scopes
                    .iter()
                    .zip(pre_snap.iter().zip(first_snap.iter().zip(other_snap.iter())))
                    .enumerate()
                {
                    for (name, sym) in &scope.symbols {
                        let pre_c = pre_map.get(name).map(|&(c, _, _)| c).unwrap_or(false);
                        let c1 = first_map.get(name).map(|&(c, _, _)| c).unwrap_or(pre_c);
                        let c2 = other_map.get(name).map(|&(c, _, _)| c).unwrap_or(pre_c);
                        if !other_map.get(name).map(|&(_, _, e)| e).unwrap_or(false) {
                            empty_clears.push((scope_idx, name.clone()));
                        }
                        if c1 != c2 {
                            if self.is_symbol_linear(sym) {
                                mismatch_errs.push((sym.span.start, name.clone(), sym.span));
                            } else if Self::type_has_var(&self.apply(&sym.ty)) {
                                deferred_mismatch.push((scope_idx, name.clone()));
                            }
                        }
                    }
                }
            }
            for (scope_idx, name) in deferred_mismatch {
                if let Some(sym) = self.scopes[scope_idx].symbols.get_mut(&name) {
                    let s = sym.span;
                    sym.deferred_uaf.get_or_insert(s);
                }
            }
            mismatch_errs.sort_by_key(|(start, _, _)| *start);
            mismatch_errs.dedup_by(|a, b| a.1 == b.1 && a.2 == b.2);
            for (_, name, s) in mismatch_errs {
                self.emit_or_fail(TypeError::new(
                    TypeErrorKind::LinearValueNotConsumed(name),
                    s,
                ))?;
            }
            self.restore_linear_state(first_snap);
            for (scope_idx, name) in empty_clears {
                if let Some(sym) = self.scopes[scope_idx].symbols.get_mut(&name) {
                    sym.empty_placeholder = false;
                }
            }
            for (arm_div, arm_snap) in arm_divs.iter().zip(all_arm_snaps.iter()) {
                if *arm_div == BlockDiv::DivergesLoop {
                    self.preserve_outer_empty_clears_from_snap(arm_snap, loop_outer_len);
                }
            }
            BlockDiv::Normal
        } else if arms.is_empty() {
            self.restore_linear_state(&pre_snap);
            BlockDiv::Normal
        } else if arm_divs.iter().all(|&d| d == BlockDiv::DivergesReturn) {
            if let Some(last_snap) = all_arm_snaps.last() {
                self.restore_linear_state(last_snap);
            }
            BlockDiv::DivergesReturn
        } else {
            let loop_snap = arm_divs
                .iter()
                .zip(all_arm_snaps.iter())
                .find(|(d, _)| **d == BlockDiv::DivergesLoop)
                .map(|(_, s)| s)
                .unwrap_or(&pre_snap);
            self.restore_linear_state_for_loop_exit(&pre_snap, loop_snap, loop_outer_len);
            for (arm_div, arm_snap) in arm_divs.iter().zip(all_arm_snaps.iter()) {
                if *arm_div == BlockDiv::DivergesLoop {
                    self.preserve_outer_empty_clears_from_snap(arm_snap, loop_outer_len);
                }
            }
            BlockDiv::DivergesLoop
        };

        let mut unified: Option<SemType> = None;
        for (idx, arm_ty) in arm_types.iter().enumerate() {
            if arm_divs[idx] != BlockDiv::Normal || *arm_ty == SemType::Never {
                continue;
            }
            unified = match unified {
                None => Some(arm_ty.clone()),
                Some(prev) => Some(self.unify(&prev, arm_ty, arms[idx].span)?),
            };
        }
        Ok((unified.unwrap_or(SemType::Never), match_div))
    }

    fn lower_block(&self, block: &Block, bound_locals: &HashSet<String>) -> Block {
        self.lower_block_depth(block, bound_locals, 0, &HashSet::new())
    }

    fn lower_block_depth(
        &self,
        block: &Block,
        bound_locals: &HashSet<String>,
        depth: usize,
        expanding_consts: &HashSet<String>,
    ) -> Block {
        let mut locals = bound_locals.clone();
        let mut stmts = Vec::with_capacity(block.stmts.len());
        for s in &block.stmts {
            stmts.push(self.lower_stmt_depth(s, &mut locals, depth, expanding_consts));
        }
        Block {
            stmts,
            span: block.span,
        }
    }

    fn lower_stmt_depth(
        &self,
        stmt: &Stmt,
        locals: &mut HashSet<String>,
        depth: usize,
        expanding_consts: &HashSet<String>,
    ) -> Stmt {
        match stmt {
            Stmt::Let {
                name,
                is_mut,
                ty,
                value,
                span,
            } => {
                let lowered_val = value
                    .as_ref()
                    .map(|v| self.lower_expr_depth(v, locals, depth, expanding_consts));
                locals.insert(name.clone());
                Stmt::Let {
                    name: name.clone(),
                    is_mut: *is_mut,
                    ty: ty.clone(),
                    value: lowered_val,
                    span: *span,
                }
            }
            Stmt::Return { value, span } => Stmt::Return {
                value: value
                    .as_ref()
                    .map(|v| self.lower_expr_depth(v, locals, depth, expanding_consts)),
                span: *span,
            },
            Stmt::WithCap {
                cap_type,
                binding,
                body,
                span,
            } => {
                let mut inner_locals = locals.clone();
                inner_locals.insert(binding.clone());
                Stmt::WithCap {
                    cap_type: cap_type.clone(),
                    binding: binding.clone(),
                    body: self.lower_block_depth(body, &inner_locals, depth, expanding_consts),
                    span: *span,
                }
            }
            Stmt::Region { name, body, span } => Stmt::Region {
                name: name.clone(),
                body: self.lower_block_depth(body, locals, depth, expanding_consts),
                span: *span,
            },
            Stmt::While { cond, body, span } => Stmt::While {
                cond: self.lower_expr_depth(cond, locals, depth, expanding_consts),
                body: self.lower_block_depth(body, locals, depth, expanding_consts),
                span: *span,
            },
            Stmt::For {
                var,
                iter,
                body,
                span,
            } => {
                let mut inner_locals = locals.clone();
                inner_locals.insert(var.clone());
                Stmt::For {
                    var: var.clone(),
                    iter: self.lower_expr_depth(iter, locals, depth, expanding_consts),
                    body: self.lower_block_depth(body, &inner_locals, depth, expanding_consts),
                    span: *span,
                }
            }
            Stmt::Break { span } => Stmt::Break { span: *span },
            Stmt::Continue { span } => Stmt::Continue { span: *span },
            Stmt::Expr {
                expr,
                has_semicolon,
                span,
            } => Stmt::Expr {
                expr: self.lower_expr_depth(expr, locals, depth, expanding_consts),
                has_semicolon: *has_semicolon,
                span: *span,
            },
        }
    }

    fn lower_expr(&self, expr: &Expr, locals: &HashSet<String>) -> Expr {
        self.lower_expr_depth(expr, locals, 0, &HashSet::new())
    }

    fn collect_pattern_bindings(pattern: &Expr, out: &mut HashSet<String>) {
        match &pattern.kind {
            ExprKind::Ident(name) if name != "_" => {
                out.insert(name.clone());
            }
            ExprKind::Call { args, .. } => {
                for a in args {
                    Self::collect_pattern_bindings(a, out);
                }
            }
            _ => {}
        }
    }

    fn lower_match_pattern(&self, pattern: &Expr) -> Expr {
        let kind = match &pattern.kind {
            ExprKind::Path(segs) => self.canonicalize_enum_path(segs),
            ExprKind::Call { callee, args } => {
                let lowered_callee = match &callee.kind {
                    ExprKind::Path(segs) => {
                        Expr::new(self.canonicalize_enum_path(segs), callee.span)
                    }
                    _ => callee.as_ref().clone(),
                };
                ExprKind::Call {
                    callee: Box::new(lowered_callee),
                    args: args.iter().map(|a| self.lower_match_pattern(a)).collect(),
                }
            }
            other => other.clone(),
        };
        Expr::new(kind, pattern.span)
    }

    fn canonicalize_enum_path(&self, segs: &[String]) -> ExprKind {
        if segs.len() == 2 {
            let ns = &segs[0];
            if !matches!(ns.as_str(), "Option" | "Result" | "Vec" | "Map")
                && let Some(canon) = self.resolve_canonical_struct_or_enum_name(ns)
            {
                return ExprKind::Path(vec![canon, segs[1].clone()]);
            }
        } else if segs.len() == 3 {
            let joined = format!("{}::{}", segs[0], segs[1]);
            if let Some(canon) = self.resolve_canonical_struct_or_enum_name(&joined) {
                return ExprKind::Path(vec![canon, segs[2].clone()]);
            }
        }
        ExprKind::Path(segs.to_vec())
    }

    fn lower_expr_depth(
        &self,
        expr: &Expr,
        locals: &HashSet<String>,
        depth: usize,
        expanding_consts: &HashSet<String>,
    ) -> Expr {
        const MAX_CONST_DEPTH: usize = 64;
        let kind = match &expr.kind {
            ExprKind::Ident(name) => {
                if !locals.contains(name) {
                    if depth < MAX_CONST_DEPTH
                        && !expanding_consts.contains(name)
                        && let Some(cval) = self.const_exprs.get(name)
                    {
                        let mut next_expanding = expanding_consts.clone();
                        next_expanding.insert(name.clone());
                        return self.lower_expr_depth(
                            cval,
                            &HashSet::new(),
                            depth + 1,
                            &next_expanding,
                        );
                    }
                    if !self.is_root && self.local_fn_names.contains(name) {
                        ExprKind::Ident(self.mangle_fn_name(name))
                    } else {
                        ExprKind::Ident(name.clone())
                    }
                } else {
                    ExprKind::Ident(name.clone())
                }
            }
            ExprKind::Path(segs) => {
                if segs.len() == 2 {
                    let (ns, sym) = (&segs[0], &segs[1]);
                    if let Some(iface) = self.imports.get(ns) {
                        if let Some(efn) = iface.functions.get(sym) {
                            ExprKind::Ident(efn.mangled_name.clone())
                        } else if let Some((_, cval)) = iface.canons.get(sym) {
                            if depth < MAX_CONST_DEPTH {
                                return self.lower_expr_depth(
                                    cval,
                                    &HashSet::new(),
                                    depth + 1,
                                    expanding_consts,
                                );
                            }
                            ExprKind::Path(segs.clone())
                        } else {
                            ExprKind::Path(segs.clone())
                        }
                    } else if let Some(&def_mod) = self.unqualified_type_mods.get(ns)
                        && let Some(sig) = self.impl_methods.get(&((def_mod, ns.clone()), sym.clone()))
                    {
                        ExprKind::Ident(sig.mangled_name.clone())
                    } else {
                        self.canonicalize_enum_path(segs)
                    }
                } else if segs.len() == 3 {
                    let (mod_alias, tname, member) = (&segs[0], &segs[1], &segs[2]);
                    if let Some(iface) = self.imports.get(mod_alias)
                        && let Some(et) = iface.types.get(tname)
                    {
                        if let Some(efn) = et.methods.get(member) {
                            ExprKind::Ident(efn.mangled_name.clone())
                        } else if let ExportedTypeKind::Alias { resolved, .. } = &et.kind
                            && let SemType::Struct { mod_id, name }
                            | SemType::Enum { mod_id, name } = resolved
                            && let Some(sig) =
                                self.impl_methods.get(&((*mod_id, name.clone()), member.clone()))
                        {
                            ExprKind::Ident(sig.mangled_name.clone())
                        } else {
                            self.canonicalize_enum_path(segs)
                        }
                    } else {
                        self.canonicalize_enum_path(segs)
                    }
                } else {
                    ExprKind::Path(segs.clone())
                }
            }
            ExprKind::Unary { op, expr: inner } => ExprKind::Unary {
                op: op.clone(),
                expr: Box::new(self.lower_expr_depth(inner, locals, depth, expanding_consts)),
            },
            ExprKind::Binary { op, left, right } => ExprKind::Binary {
                op: op.clone(),
                left: Box::new(self.lower_expr_depth(left, locals, depth, expanding_consts)),
                right: Box::new(self.lower_expr_depth(right, locals, depth, expanding_consts)),
            },
            ExprKind::Call { callee, args } => ExprKind::Call {
                callee: Box::new(self.lower_expr_depth(callee, locals, depth, expanding_consts)),
                args: args
                    .iter()
                    .map(|a| self.lower_expr_depth(a, locals, depth, expanding_consts))
                    .collect(),
            },
            ExprKind::MemberAccess { target, field } => ExprKind::MemberAccess {
                target: Box::new(self.lower_expr_depth(target, locals, depth, expanding_consts)),
                field: field.clone(),
            },
            ExprKind::StructLit { name, fields } => {
                let canon_name = self
                    .resolve_canonical_struct_or_enum_name(name)
                    .unwrap_or_else(|| name.clone());
                ExprKind::StructLit {
                    name: canon_name,
                    fields: fields
                        .iter()
                        .map(|(k, v)| {
                            (
                                k.clone(),
                                self.lower_expr_depth(v, locals, depth, expanding_consts),
                            )
                        })
                        .collect(),
                }
            }
            ExprKind::ArrayLit(elems) => ExprKind::ArrayLit(
                elems
                    .iter()
                    .map(|e| self.lower_expr_depth(e, locals, depth, expanding_consts))
                    .collect(),
            ),
            ExprKind::Index { target, index } => ExprKind::Index {
                target: Box::new(self.lower_expr_depth(target, locals, depth, expanding_consts)),
                index: Box::new(self.lower_expr_depth(index, locals, depth, expanding_consts)),
            },
            ExprKind::Range { start, end } => ExprKind::Range {
                start: Box::new(self.lower_expr_depth(start, locals, depth, expanding_consts)),
                end: Box::new(self.lower_expr_depth(end, locals, depth, expanding_consts)),
            },
            ExprKind::Closure {
                params,
                ret_type,
                body,
            } => {
                let mut inner_locals = locals.clone();
                for p in params {
                    inner_locals.insert(p.name.clone());
                }
                ExprKind::Closure {
                    params: params.clone(),
                    ret_type: ret_type.clone(),
                    body: Box::new(self.lower_expr_depth(
                        body,
                        &inner_locals,
                        depth,
                        expanding_consts,
                    )),
                }
            }
            ExprKind::Try(inner) => {
                ExprKind::Try(Box::new(self.lower_expr_depth(inner, locals, depth, expanding_consts)))
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => ExprKind::If {
                cond: Box::new(self.lower_expr_depth(cond, locals, depth, expanding_consts)),
                then_branch: self.lower_block_depth(then_branch, locals, depth, expanding_consts),
                else_branch: else_branch
                    .as_ref()
                    .map(|b| self.lower_block_depth(b, locals, depth, expanding_consts)),
            },
            ExprKind::Match { target, arms } => ExprKind::Match {
                target: Box::new(self.lower_expr_depth(target, locals, depth, expanding_consts)),
                arms: arms
                    .iter()
                    .map(|arm| {
                        let lowered_pat = self.lower_match_pattern(&arm.pattern);
                        let mut arm_locals = locals.clone();
                        Self::collect_pattern_bindings(&lowered_pat, &mut arm_locals);
                        MatchArm {
                            pattern: lowered_pat,
                            body: self.lower_expr_depth(
                                &arm.body,
                                &arm_locals,
                                depth,
                                expanding_consts,
                            ),
                            span: arm.span,
                        }
                    })
                    .collect(),
            },
            ExprKind::Spawn(t) => {
                let lowered_t = match &t.kind {
                    ExprKind::Ident(name) => {
                        let canon = self
                            .resolve_canonical_struct_or_enum_name(name)
                            .unwrap_or_else(|| self.mangle_actor_name(name));
                        Expr::new(ExprKind::Ident(canon), t.span)
                    }
                    ExprKind::Path(segs) if segs.len() == 2 => {
                        let joined = format!("{}::{}", segs[0], segs[1]);
                        if let Some(canon) = self.resolve_canonical_struct_or_enum_name(&joined) {
                            Expr::new(ExprKind::Ident(canon), t.span)
                        } else {
                            self.lower_expr_depth(t, locals, depth, expanding_consts)
                        }
                    }
                    _ => self.lower_expr_depth(t, locals, depth, expanding_consts),
                };
                ExprKind::Spawn(Box::new(lowered_t))
            }
            ExprKind::Send {
                target,
                msg,
                target_actor,
            } => {
                let lowered_target = self.lower_expr_depth(target, locals, depth, expanding_consts);
                let resolved_key = self
                    .resolved_sends
                    .get(&(expr.span.start, expr.span.end, expr.span.line, expr.span.col))
                    .cloned();
                let canon_actor = resolved_key
                    .as_ref()
                    .map(|(m, n)| self.canonical_type_name(*m, n))
                    .or_else(|| target_actor.clone());
                let is_target_handler = |hname: &str| -> bool {
                    if let Some(key) = &resolved_key {
                        self.actor_schemas
                            .get(key)
                            .is_some_and(|hs| hs.iter().any(|(hn, _)| hn == hname))
                    } else {
                        self.actor_schemas
                            .values()
                            .any(|hs| hs.iter().any(|(hn, _)| hn == hname))
                    }
                };
                let is_zero_arg_target_handler = |hname: &str| -> bool {
                    if let Some(key) = &resolved_key {
                        self.actor_schemas
                            .get(key)
                            .is_some_and(|hs| hs.iter().any(|(hn, ps)| hn == hname && ps.is_empty()))
                    } else {
                        self.actor_schemas
                            .values()
                            .any(|hs| hs.iter().any(|(hn, ps)| hn == hname && ps.is_empty()))
                    }
                };
                let lowered_msg = match &msg.kind {
                    ExprKind::Call { callee, args }
                        if matches!(&callee.kind, ExprKind::Ident(hname) if is_target_handler(hname)) =>
                    {
                        Expr::new(
                            ExprKind::Call {
                                callee: callee.clone(),
                                args: args
                                    .iter()
                                    .map(|a| self.lower_expr_depth(a, locals, depth, expanding_consts))
                                    .collect(),
                            },
                            msg.span,
                        )
                    }
                    ExprKind::Ident(hname)
                        if !locals.contains(hname)
                            && !self.repl_global_names.contains(hname)
                            && is_zero_arg_target_handler(hname) =>
                    {
                        msg.as_ref().clone()
                    }
                    _ => self.lower_expr_depth(msg, locals, depth, expanding_consts),
                };
                ExprKind::Send {
                    target: Box::new(lowered_target),
                    msg: Box::new(lowered_msg),
                    target_actor: canon_actor,
                }
            }
            ExprKind::Block(blk) => {
                ExprKind::Block(self.lower_block_depth(blk, locals, depth, expanding_consts))
            }
            other => other.clone(),
        };
        Expr::new(kind, expr.span)
    }

    pub fn check_program_recovering(&mut self, program: &Program) -> (TypedProgram, Vec<TypeError>) {
        self.recovering = true;
        self.errors.clear();
        self.resolved_sends.clear();
        self.deferred_borrow_copies.clear();
        self.deferred_symbol_checks.clear();
        self.closure_borrows.clear();
        let typed = self
            .check_program(program)
            .unwrap_or_else(|_| TypedProgram::default());
        self.deferred_borrow_copies.clear();
        self.deferred_symbol_checks.clear();
        self.closure_borrows.clear();
        self.recovering = false;
        (typed, std::mem::take(&mut self.errors))
    }

    fn seed_repl_global_bindings(&mut self, program: &Program, prior_bindings: &[ReplBindingSpec]) {
        let mut item_names = HashSet::new();
        for item in &program.items {
            match item {
                Item::Function(f) => {
                    item_names.insert(f.name.clone());
                }
                Item::Const(c) => {
                    item_names.insert(c.name.clone());
                }
                Item::Actor(a) => {
                    item_names.insert(a.name.clone());
                }
                Item::TypeDecl(TypeDecl::Struct { name, .. })
                | Item::TypeDecl(TypeDecl::Enum { name, .. })
                | Item::TypeDecl(TypeDecl::Alias { name, .. }) => {
                    item_names.insert(name.clone());
                }
                _ => {}
            }
        }
        for b in prior_bindings {
            if !b.consumed
                && !b.ty.is_linear()
                && !Self::type_has_var(&b.ty)
                && !item_names.contains(&b.name)
                && let Some(global) = self.scopes.first_mut()
            {
                self.repl_global_names.insert(b.name.clone());
                global.symbols.insert(
                    b.name.clone(),
                    Symbol {
                        name: b.name.clone(),
                        ty: b.ty.clone(),
                        is_mut: b.is_mut,
                        is_linear: false,
                        consumed: false,
                        used_by_io: false,
                        auto_scrub: false,
                        deferred_uaf: None,
                        deferred_leak: None,
                        deferred_borrow: None,
                        empty_placeholder: false,
                        span: Span::new(0, 0, 1, 1),
                    },
                );
            }
        }
    }

    fn check_repl_session_inner(
        &mut self,
        program: &Program,
        prior_bindings: &[ReplBindingSpec],
        prior_consumed_linear: &[String],
        prior_deferred_symbols: &[ReplDeferredSymbolCheck],
        prior_deferred_borrows: &[ReplDeferredBorrowCheck],
        entry_name: &str,
    ) -> Result<ReplCheckResult, TypeError> {
        self.seed_repl_global_bindings(program, prior_bindings);
        self.pass1_register(program)?;

        let mut functions = Vec::new();
        let mut actors = Vec::new();
        let mut final_bindings = Vec::new();
        let mut out_consumed_linear = Vec::new();
        let mut out_deferred_symbol_checks = Vec::new();
        let mut out_deferred_borrow_checks = Vec::new();

        for item in &program.items {
            match item {
                Item::Function(func) if func.name == entry_name => {
                    let prev_borrows = std::mem::take(&mut self.deferred_borrow_copies);
                    let prev_syms = std::mem::take(&mut self.deferred_symbol_checks);
                    let prev_fn_scope_start =
                        std::mem::replace(&mut self.fn_scope_start, self.scopes.len());
                    self.current_fn_ret = None;
                    let scope_base = self.scopes.len();
                    self.enter_scope();
                    let mut binding_order: Vec<String> =
                        prior_bindings.iter().map(|b| b.name.clone()).collect();

                    let body_res: Result<(), TypeError> = (|| {
                        let prior_binding_names: HashSet<&str> =
                            prior_bindings.iter().map(|b| b.name.as_str()).collect();
                        for name in prior_consumed_linear {
                            if prior_binding_names.contains(name.as_str()) {
                                continue;
                            }
                            self.define(Symbol {
                                name: name.clone(),
                                ty: SemType::Qubit,
                                is_mut: false,
                                is_linear: true,
                                consumed: true,
                                used_by_io: false,
                                auto_scrub: false,
                                deferred_uaf: None,
                                deferred_leak: None,
                                deferred_borrow: None,
                                empty_placeholder: false,
                                span: func.span,
                            })?;
                        }

                        let mut typevar_map: HashMap<u32, SemType> = HashMap::new();
                        for b in prior_bindings {
                            let remapped_ty = self.remap_type_vars(&b.ty, &mut typevar_map);
                            let is_linear = remapped_ty.is_linear();
                            let has_var = Self::type_has_var(&remapped_ty);
                            self.define(Symbol {
                                name: b.name.clone(),
                                ty: remapped_ty,
                                is_mut: b.is_mut,
                                is_linear,
                                consumed: b.consumed,
                                used_by_io: false,
                                auto_scrub: false,
                                deferred_uaf: b.deferred_uaf,
                                deferred_leak: b.deferred_leak,
                                deferred_borrow: b.deferred_borrow,
                                empty_placeholder: b.empty_placeholder && !is_linear && has_var,
                                span: func.span,
                            })?;
                        }
                        for dsc in prior_deferred_symbols {
                            let remapped_ty = self.remap_type_vars(&dsc.ty, &mut typevar_map);
                            let is_linear = dsc.is_linear || remapped_ty.is_linear();
                            self.deferred_symbol_checks.push(DeferredSymbolCheck {
                                name: dsc.name.clone(),
                                ty: remapped_ty,
                                is_linear,
                                span: dsc.span,
                                deferred_uaf: dsc.deferred_uaf,
                                deferred_leak: dsc.deferred_leak,
                                unconsumed: dsc.unconsumed,
                            });
                        }
                        for dbc in prior_deferred_borrows {
                            let remapped_ty = self.remap_type_vars(&dbc.ty, &mut typevar_map);
                            self.deferred_borrow_copies
                                .push((remapped_ty, dbc.span, dbc.message));
                        }

                        for stmt in &func.body.stmts {
                            if let Stmt::Let { name, .. } = stmt
                                && !binding_order.contains(name)
                            {
                                binding_order.push(name.clone());
                            }
                            self.check_statement(stmt)?;
                        }
                        Ok(())
                    })();

                    if let Err(e) = body_res {
                        self.scopes.truncate(scope_base);
                        self.deferred_borrow_copies = prev_borrows;
                        self.deferred_symbol_checks = prev_syms;
                        self.fn_scope_start = prev_fn_scope_start;
                        return Err(e);
                    }

                    let scope = self.scopes.pop().expect("cannot pop repl scope");
                    let mut uafs: Vec<(usize, String, Span)> = scope
                        .symbols
                        .values()
                        .filter(|sym| self.is_symbol_linear(sym))
                        .filter_map(|sym| sym.deferred_uaf.map(|s| (s.start, sym.name.clone(), s)))
                        .collect();
                    uafs.sort_by_key(|(start, _, _)| *start);
                    if let Some((_, name, uaf_span)) = uafs.into_iter().next() {
                        self.deferred_borrow_copies = prev_borrows;
                        self.deferred_symbol_checks = prev_syms;
                        self.fn_scope_start = prev_fn_scope_start;
                        return Err(TypeError::new(
                            TypeErrorKind::LinearValueUsedAfterMove(name),
                            uaf_span,
                        ));
                    }

                    let mut leaks: Vec<(usize, String, Span)> = scope
                        .symbols
                        .values()
                        .filter(|sym| self.is_symbol_linear(sym))
                        .filter_map(|sym| sym.deferred_leak.map(|s| (s.start, sym.name.clone(), s)))
                        .collect();
                    leaks.sort_by_key(|(start, _, _)| *start);
                    if let Some((_, name, leak_span)) = leaks.into_iter().next() {
                        self.deferred_borrow_copies = prev_borrows;
                        self.deferred_symbol_checks = prev_syms;
                        self.fn_scope_start = prev_fn_scope_start;
                        return Err(TypeError::new(
                            TypeErrorKind::LinearValueNotConsumed(name),
                            leak_span,
                        ));
                    }

                    let mut borrows: Vec<(usize, Span)> = scope
                        .symbols
                        .values()
                        .filter(|sym| self.is_symbol_linear(sym))
                        .filter_map(|sym| sym.deferred_borrow.map(|s| (s.start, s)))
                        .collect();
                    borrows.sort_by_key(|(start, _)| *start);
                    if let Some((_, borrow_span)) = borrows.into_iter().next() {
                        self.deferred_borrow_copies = prev_borrows;
                        self.deferred_symbol_checks = prev_syms;
                        self.fn_scope_start = prev_fn_scope_start;
                        return Err(TypeError::new(
                            TypeErrorKind::InvalidCapabilityType(
                                "closure cannot borrow linear value".into(),
                            ),
                            borrow_span,
                        ));
                    }

                    let mut seen = HashSet::new();
                    for name in &binding_order {
                        if !seen.insert(name.clone()) {
                            continue;
                        }
                        if let Some(sym) = scope.symbols.get(name) {
                            let resolved_ty = self.apply(&sym.ty);
                            let is_lin = self.is_symbol_linear(sym);
                            if is_lin && sym.consumed {
                                out_consumed_linear.push(sym.name.clone());
                                if sym.is_mut {
                                    final_bindings.push(ReplBindingSpec {
                                        name: sym.name.clone(),
                                        ty: resolved_ty,
                                        is_mut: true,
                                        consumed: true,
                                        deferred_uaf: None,
                                        deferred_leak: None,
                                        deferred_borrow: None,
                                        empty_placeholder: false,
                                    });
                                }
                            } else {
                                let keep_deferred = !is_lin && Self::type_has_var(&resolved_ty);
                                final_bindings.push(ReplBindingSpec {
                                    name: sym.name.clone(),
                                    ty: resolved_ty,
                                    is_mut: sym.is_mut,
                                    consumed: keep_deferred && sym.consumed,
                                    deferred_uaf: if keep_deferred {
                                        sym.deferred_uaf
                                    } else {
                                        None
                                    },
                                    deferred_leak: if keep_deferred {
                                        sym.deferred_leak
                                    } else {
                                        None
                                    },
                                    deferred_borrow: if keep_deferred {
                                        sym.deferred_borrow
                                    } else {
                                        None
                                    },
                                    empty_placeholder: keep_deferred && sym.empty_placeholder,
                                });
                            }
                        }
                    }
                    for name in prior_consumed_linear {
                        if seen.insert(name.clone())
                            && let Some(sym) = scope.symbols.get(name)
                            && self.is_symbol_linear(sym)
                            && sym.consumed
                        {
                            out_consumed_linear.push(sym.name.clone());
                        }
                    }

                    let pending_syms = std::mem::take(&mut self.deferred_symbol_checks);
                    for entry in pending_syms {
                        let resolved_ty = self.apply(&entry.ty);
                        let is_lin = entry.is_linear || resolved_ty.is_linear();
                        if is_lin {
                            self.deferred_symbol_checks.push(entry);
                        } else if Self::type_has_var(&resolved_ty)
                            && (entry.deferred_uaf.is_some()
                                || entry.deferred_leak.is_some()
                                || entry.unconsumed)
                        {
                            out_deferred_symbol_checks.push(ReplDeferredSymbolCheck {
                                name: entry.name,
                                ty: resolved_ty,
                                is_linear: false,
                                span: entry.span,
                                deferred_uaf: entry.deferred_uaf,
                                deferred_leak: entry.deferred_leak,
                                unconsumed: entry.unconsumed,
                            });
                        }
                    }

                    let pending_borrows = std::mem::take(&mut self.deferred_borrow_copies);
                    for (ty, bspan, msg) in pending_borrows {
                        let resolved_ty = self.apply(&ty);
                        if resolved_ty.is_linear() {
                            self.deferred_borrow_copies.push((resolved_ty, bspan, msg));
                        } else if Self::type_has_var(&resolved_ty) {
                            out_deferred_borrow_checks.push(ReplDeferredBorrowCheck {
                                ty: resolved_ty,
                                span: bspan,
                                message: msg,
                            });
                        }
                    }

                    let flush_res = self.flush_deferred_linear_checks();
                    self.deferred_borrow_copies = prev_borrows;
                    self.deferred_symbol_checks = prev_syms;
                    self.fn_scope_start = prev_fn_scope_start;
                    flush_res?;

                    let bound_locals: HashSet<String> =
                        prior_bindings.iter().map(|b| b.name.clone()).collect();
                    let lowered_body = self.lower_block(&func.body, &bound_locals);
                    functions.push(TypedFunction {
                        name: func.name.clone(),
                        params: func.params.clone(),
                        ret_type: SemType::Unit,
                        body: lowered_body,
                    });
                }
                Item::Function(func) => {
                    let typed_fn = self.check_function(func)?;
                    functions.push(typed_fn);
                }
                Item::Impl(imp) => {
                    for m in &imp.methods {
                        let typed_m = self.check_impl_method(&imp.target, &imp.type_params, m)?;
                        functions.push(typed_m);
                    }
                }
                Item::Actor(actor) => {
                    let typed_actor = self.check_actor(actor)?;
                    actors.push(typed_actor);
                }
                Item::Test(t) => {
                    let _ = self.check_test_decl(t)?;
                }
                Item::TypeDecl(TypeDecl::Struct {
                    name,
                    type_params,
                    fields,
                    ..
                }) => {
                    let prev_gen = std::mem::take(&mut self.active_generic_params);
                    self.active_generic_params = type_params.iter().cloned().collect();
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
                    self.active_generic_params = prev_gen;
                }
                Item::TypeDecl(TypeDecl::Enum {
                    name,
                    type_params,
                    variants,
                    ..
                }) => {
                    let prev_gen = std::mem::take(&mut self.active_generic_params);
                    self.active_generic_params = type_params.iter().cloned().collect();
                    for v in variants {
                        for fty_ast in &v.fields {
                            let fty = self.resolve_type(fty_ast);
                            if fty.is_linear() {
                                return Err(TypeError::new(
                                    TypeErrorKind::InvalidCapabilityType(format!(
                                        "cannot store linear payload inside non-linear prism '{}::{}'",
                                        name, v.name
                                    )),
                                    v.span,
                                ));
                            }
                        }
                    }
                    self.active_generic_params = prev_gen;
                }
                Item::TypeDecl(TypeDecl::Alias { .. })
                | Item::ModePragma { .. }
                | Item::Use(_)
                | Item::Const(_) => {}
            }
        }

        Ok(ReplCheckResult {
            typed: TypedProgram {
                functions,
                actors,
                tests: Vec::new(),
                ..Default::default()
            },
            final_bindings,
            consumed_linear: out_consumed_linear,
            deferred_symbol_checks: out_deferred_symbol_checks,
            deferred_borrow_checks: out_deferred_borrow_checks,
        })
    }
}

pub fn check_with_repl_globals(
    program: &Program,
    prior_bindings: &[ReplBindingSpec],
) -> Result<TypedProgram, TypeError> {
    let mut checker = TypeChecker::new();
    checker.seed_repl_global_bindings(program, prior_bindings);
    checker.check_program(program)
}

pub fn check(program: &Program) -> Result<TypedProgram, TypeError> {
    let mut checker = TypeChecker::new();
    checker.check_program(program)
}

pub fn check_recovering(program: &Program) -> (TypedProgram, Vec<TypeError>) {
    let mut checker = TypeChecker::new();
    checker.check_program_recovering(program)
}

pub fn check_module_recovering(
    program: &Program,
    mod_id: usize,
    is_root: bool,
    imports: HashMap<String, ModuleInterface>,
) -> (TypedProgram, ModuleInterface, Vec<TypeError>) {
    let mut checker = TypeChecker::with_module_env(mod_id, is_root, imports);
    let (typed, errs) = checker.check_program_recovering(program);
    let iface = checker.build_module_interface(program);
    (typed, iface, errs)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplDeferredSymbolCheck {
    pub name: String,
    pub ty: SemType,
    pub is_linear: bool,
    pub span: Span,
    pub deferred_uaf: Option<Span>,
    pub deferred_leak: Option<Span>,
    pub unconsumed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplDeferredBorrowCheck {
    pub ty: SemType,
    pub span: Span,
    pub message: &'static str,
}

#[derive(Debug, Clone)]
pub struct ReplBindingSpec {
    pub name: String,
    pub ty: SemType,
    pub is_mut: bool,
    pub consumed: bool,
    pub deferred_uaf: Option<Span>,
    pub deferred_leak: Option<Span>,
    pub deferred_borrow: Option<Span>,
    pub empty_placeholder: bool,
}

impl Default for ReplBindingSpec {
    fn default() -> Self {
        Self {
            name: String::new(),
            ty: SemType::Unit,
            is_mut: false,
            consumed: false,
            deferred_uaf: None,
            deferred_leak: None,
            deferred_borrow: None,
            empty_placeholder: false,
        }
    }
}

impl ReplBindingSpec {
    pub fn new(name: impl Into<String>, ty: SemType, is_mut: bool) -> Self {
        Self {
            name: name.into(),
            ty,
            is_mut,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ReplCheckResult {
    pub typed: TypedProgram,
    pub final_bindings: Vec<ReplBindingSpec>,
    pub consumed_linear: Vec<String>,
    pub deferred_symbol_checks: Vec<ReplDeferredSymbolCheck>,
    pub deferred_borrow_checks: Vec<ReplDeferredBorrowCheck>,
}

pub fn check_repl_session(
    program: &Program,
    prior_bindings: &[ReplBindingSpec],
    prior_consumed_linear: &[String],
    entry_name: &str,
) -> Result<ReplCheckResult, TypeError> {
    check_repl_session_with_obligations(
        program,
        prior_bindings,
        prior_consumed_linear,
        &[],
        &[],
        entry_name,
    )
}

pub fn check_repl_session_with_obligations(
    program: &Program,
    prior_bindings: &[ReplBindingSpec],
    prior_consumed_linear: &[String],
    prior_deferred_symbols: &[ReplDeferredSymbolCheck],
    prior_deferred_borrows: &[ReplDeferredBorrowCheck],
    entry_name: &str,
) -> Result<ReplCheckResult, TypeError> {
    let mut checker = TypeChecker::new();
    checker.check_repl_session_inner(
        program,
        prior_bindings,
        prior_consumed_linear,
        prior_deferred_symbols,
        prior_deferred_borrows,
        entry_name,
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolInfo {
    pub name: String,
    pub kind: String,
    pub ty: String,
    pub is_mut: bool,
    pub is_linear: bool,
    pub parent: Option<String>,
    pub line: usize,
    pub col: usize,
    pub end_line: usize,
    pub end_col: usize,
}

impl SymbolInfo {
    pub fn to_json(&self) -> crate::json::JsonValue {
        let mut obj = std::collections::BTreeMap::new();
        obj.insert("name".into(), self.name.clone().into());
        obj.insert("kind".into(), self.kind.clone().into());
        obj.insert("ty".into(), self.ty.clone().into());
        obj.insert("is_mut".into(), self.is_mut.into());
        obj.insert("is_linear".into(), self.is_linear.into());
        obj.insert(
            "parent".into(),
            match &self.parent {
                Some(p) => p.clone().into(),
                None => crate::json::JsonValue::Null,
            },
        );
        obj.insert("line".into(), (self.line as i64).into());
        obj.insert("col".into(), (self.col as i64).into());
        obj.insert("end_line".into(), (self.end_line as i64).into());
        obj.insert("end_col".into(), (self.end_col as i64).into());
        crate::json::JsonValue::Object(obj)
    }
}

fn format_sem_type(ty: &SemType) -> String {
    match ty {
        SemType::I32 => "quant".to_string(),
        SemType::I64 => "i64".to_string(),
        SemType::U64 => "u64".to_string(),
        SemType::F64 => "single".to_string(),
        SemType::F32 => "sink".to_string(),
        SemType::Bool => "tik".to_string(),
        SemType::Str => "strand".to_string(),
        SemType::Unit => "unit".to_string(),
        SemType::Qubit => "qubit".to_string(),
        SemType::Linear(inner) => format!("@{}", format_sem_type(inner)),
        SemType::Vec(elem) => format!("Vec<{}>", format_sem_type(elem)),
        SemType::Map(k, v) => format!("Map<{}, {}>", format_sem_type(k), format_sem_type(v)),
        SemType::Option(inner) => format!("Option<{}>", format_sem_type(inner)),
        SemType::Result(ok, err) => {
            format!("Result<{}, {}>", format_sem_type(ok), format_sem_type(err))
        }
        SemType::Range => "Range".to_string(),
        SemType::Fn { params, ret } => {
            let ps: Vec<String> = params.iter().map(format_sem_type).collect();
            format!("fn({}) => {}", ps.join(", "), format_sem_type(ret))
        }
        SemType::Struct { name: n, .. }
        | SemType::Enum { name: n, .. }
        | SemType::Actor { name: n, .. }
        | SemType::GenericParam(n)
        | SemType::Custom(n) => {
            n.clone()
        }
        SemType::TypeVar(id) => format!("?T{}", id),
        SemType::Never => "never".to_string(),
        SemType::Any => "any".to_string(),
    }
}

struct SymbolSpec<'a> {
    name: String,
    kind: &'a str,
    ty: String,
    is_mut: bool,
    is_linear: bool,
    parent: Option<String>,
    span: Span,
}

fn push_symbol(out: &mut Vec<SymbolInfo>, source: &str, spec: SymbolSpec<'_>) {
    let (line, col, end_line, end_col) =
        crate::diagnostics::span_positions(Some(source), spec.span);
    out.push(SymbolInfo {
        name: spec.name,
        kind: spec.kind.to_string(),
        ty: spec.ty,
        is_mut: spec.is_mut,
        is_linear: spec.is_linear,
        parent: spec.parent,
        line,
        col,
        end_line,
        end_col,
    });
}

fn collect_block_symbols(
    checker: &TypeChecker,
    block: &Block,
    parent: &str,
    source: &str,
    out: &mut Vec<SymbolInfo>,
) {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Let {
                name,
                is_mut,
                ty,
                value,
                span,
            } => {
                let (ty_str, is_linear) = if let Some(t) = ty {
                    let resolved = checker.resolve_type(t);
                    (format_sem_type(&resolved), resolved.is_linear())
                } else {
                    ("inferred".to_string(), false)
                };
                push_symbol(
                    out,
                    source,
                    SymbolSpec {
                        name: name.clone(),
                        kind: "local",
                        ty: ty_str,
                        is_mut: *is_mut,
                        is_linear,
                        parent: Some(parent.to_string()),
                        span: *span,
                    },
                );
                if let Some(expr) = value {
                    collect_expr_symbols(checker, expr, parent, source, out);
                }
            }
            Stmt::WithCap {
                cap_type,
                binding,
                body,
                span,
            } => {
                let resolved = checker.resolve_type(cap_type);
                push_symbol(
                    out,
                    source,
                    SymbolSpec {
                        name: binding.clone(),
                        kind: "cap",
                        ty: format_sem_type(&resolved),
                        is_mut: false,
                        is_linear: resolved.is_linear(),
                        parent: Some(parent.to_string()),
                        span: *span,
                    },
                );
                collect_block_symbols(checker, body, parent, source, out);
            }
            Stmt::Region { body, .. } => {
                collect_block_symbols(checker, body, parent, source, out);
            }
            Stmt::While { cond, body, .. } => {
                collect_expr_symbols(checker, cond, parent, source, out);
                collect_block_symbols(checker, body, parent, source, out);
            }
            Stmt::For {
                var,
                iter,
                body,
                span,
            } => {
                push_symbol(
                    out,
                    source,
                    SymbolSpec {
                        name: var.clone(),
                        kind: "local",
                        ty: "inferred".to_string(),
                        is_mut: false,
                        is_linear: false,
                        parent: Some(parent.to_string()),
                        span: *span,
                    },
                );
                collect_expr_symbols(checker, iter, parent, source, out);
                collect_block_symbols(checker, body, parent, source, out);
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
            Stmt::Expr { expr, .. } => {
                collect_expr_symbols(checker, expr, parent, source, out);
            }
            Stmt::Return {
                value: Some(expr), ..
            } => {
                collect_expr_symbols(checker, expr, parent, source, out);
            }
            Stmt::Return { value: None, .. } => {}
        }
    }
}

fn collect_expr_symbols(
    checker: &TypeChecker,
    expr: &Expr,
    parent: &str,
    source: &str,
    out: &mut Vec<SymbolInfo>,
) {
    match &expr.kind {
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            collect_expr_symbols(checker, cond, parent, source, out);
            collect_block_symbols(checker, then_branch, parent, source, out);
            if let Some(eb) = else_branch {
                collect_block_symbols(checker, eb, parent, source, out);
            }
        }
        ExprKind::Match { target, arms } => {
            collect_expr_symbols(checker, target, parent, source, out);
            for arm in arms {
                collect_expr_symbols(checker, &arm.body, parent, source, out);
            }
        }
        ExprKind::Closure { params, body, .. } => {
            for p in params {
                let ty_str = p
                    .ty
                    .as_ref()
                    .map(|t| format_sem_type(&checker.resolve_type(t)))
                    .unwrap_or_else(|| "inferred".to_string());
                push_symbol(
                    out,
                    source,
                    SymbolSpec {
                        name: p.name.clone(),
                        kind: "param",
                        ty: ty_str,
                        is_mut: false,
                        is_linear: false,
                        parent: Some(parent.to_string()),
                        span: p.span,
                    },
                );
            }
            collect_expr_symbols(checker, body, parent, source, out);
        }
        ExprKind::Unary { expr: inner, .. } | ExprKind::Try(inner) | ExprKind::Spawn(inner) => {
            collect_expr_symbols(checker, inner, parent, source, out);
        }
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
            collect_expr_symbols(checker, left, parent, source, out);
            collect_expr_symbols(checker, right, parent, source, out);
        }
        ExprKind::Call { callee, args } => {
            collect_expr_symbols(checker, callee, parent, source, out);
            for a in args {
                collect_expr_symbols(checker, a, parent, source, out);
            }
        }
        ExprKind::MemberAccess { target, .. } => {
            collect_expr_symbols(checker, target, parent, source, out);
        }
        ExprKind::StructLit { fields, .. } => {
            for (_, val) in fields {
                collect_expr_symbols(checker, val, parent, source, out);
            }
        }
        ExprKind::ArrayLit(elems) => {
            for e in elems {
                collect_expr_symbols(checker, e, parent, source, out);
            }
        }
        ExprKind::Block(blk) => {
            collect_block_symbols(checker, blk, parent, source, out);
        }
        _ => {}
    }
}

pub fn collect_symbols(program: &Program, source: &str) -> Vec<SymbolInfo> {
    let checker = TypeChecker::new();
    let mut out = Vec::new();

    for item in &program.items {
        match item {
            Item::ModePragma { .. } => {}
            Item::Use(u) => {
                let (default_name, target_str) = match &u.target {
                    UseTarget::FilePath(p) => {
                        let stem = std::path::Path::new(p)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("module")
                            .to_string();
                        (stem, p.clone())
                    }
                    UseTarget::ModulePath(segs) => {
                        let last = segs.last().cloned().unwrap_or_else(|| "module".into());
                        (last, segs.join("::"))
                    }
                };
                push_symbol(
                    &mut out,
                    source,
                    SymbolSpec {
                        name: u.alias.clone().unwrap_or(default_name),
                        kind: "module",
                        ty: target_str,
                        is_mut: false,
                        is_linear: false,
                        parent: None,
                        span: u.span,
                    },
                );
            }
            Item::Const(c) => {
                let ty_str = c
                    .ty
                    .as_ref()
                    .map(|t| format_sem_type(&checker.resolve_type(t)))
                    .unwrap_or_else(|| "inferred".to_string());
                push_symbol(
                    &mut out,
                    source,
                    SymbolSpec {
                        name: c.name.clone(),
                        kind: "const",
                        ty: ty_str,
                        is_mut: false,
                        is_linear: false,
                        parent: None,
                        span: c.span,
                    },
                );
            }
            Item::Function(f) => {
                let ret_ty = f
                    .ret_type
                    .as_ref()
                    .map(|t| format_sem_type(&checker.resolve_type(t)))
                    .unwrap_or_else(|| "unit".to_string());
                push_symbol(
                    &mut out,
                    source,
                    SymbolSpec {
                        name: f.name.clone(),
                        kind: "function",
                        ty: ret_ty,
                        is_mut: false,
                        is_linear: false,
                        parent: None,
                        span: f.span,
                    },
                );
                for p in &f.params {
                    let resolved = checker.resolve_type(&p.ty);
                    push_symbol(
                        &mut out,
                        source,
                        SymbolSpec {
                            name: p.name.clone(),
                            kind: "param",
                            ty: format_sem_type(&resolved),
                            is_mut: p.is_mut,
                            is_linear: p.is_linear || resolved.is_linear(),
                            parent: Some(f.name.clone()),
                            span: p.span,
                        },
                    );
                }
                collect_block_symbols(&checker, &f.body, &f.name, source, &mut out);
            }
            Item::Impl(imp) => {
                for m in &imp.methods {
                    let ret_ty = m
                        .ret_type
                        .as_ref()
                        .map(|t| format_sem_type(&checker.resolve_type(t)))
                        .unwrap_or_else(|| "unit".to_string());
                    push_symbol(
                        &mut out,
                        source,
                        SymbolSpec {
                            name: m.name.clone(),
                            kind: "method",
                            ty: ret_ty,
                            is_mut: false,
                            is_linear: false,
                            parent: Some(imp.target.clone()),
                            span: m.span,
                        },
                    );
                    let method_parent = format!("{}::{}", imp.target, m.name);
                    for p in &m.params {
                        let resolved = checker.resolve_type(&p.ty);
                        push_symbol(
                            &mut out,
                            source,
                            SymbolSpec {
                                name: p.name.clone(),
                                kind: "param",
                                ty: format_sem_type(&resolved),
                                is_mut: p.is_mut,
                                is_linear: p.is_linear || resolved.is_linear(),
                                parent: Some(method_parent.clone()),
                                span: p.span,
                            },
                        );
                    }
                    collect_block_symbols(&checker, &m.body, &method_parent, source, &mut out);
                }
            }
            Item::Actor(a) => {
                push_symbol(
                    &mut out,
                    source,
                    SymbolSpec {
                        name: a.name.clone(),
                        kind: "actor",
                        ty: a.name.clone(),
                        is_mut: false,
                        is_linear: false,
                        parent: None,
                        span: a.span,
                    },
                );
                for field in &a.state {
                    let resolved = checker.resolve_type(&field.ty);
                    push_symbol(
                        &mut out,
                        source,
                        SymbolSpec {
                            name: field.name.clone(),
                            kind: "field",
                            ty: format_sem_type(&resolved),
                            is_mut: true,
                            is_linear: resolved.is_linear(),
                            parent: Some(a.name.clone()),
                            span: field.span,
                        },
                    );
                }
                for h in &a.handlers {
                    push_symbol(
                        &mut out,
                        source,
                        SymbolSpec {
                            name: h.name.clone(),
                            kind: "msg_handler",
                            ty: "unit".to_string(),
                            is_mut: false,
                            is_linear: false,
                            parent: Some(a.name.clone()),
                            span: h.span,
                        },
                    );
                    let handler_parent = format!("{}::{}", a.name, h.name);
                    for p in &h.params {
                        let resolved = checker.resolve_type(&p.ty);
                        push_symbol(
                            &mut out,
                            source,
                            SymbolSpec {
                                name: p.name.clone(),
                                kind: "param",
                                ty: format_sem_type(&resolved),
                                is_mut: p.is_mut,
                                is_linear: p.is_linear || resolved.is_linear(),
                                parent: Some(handler_parent.clone()),
                                span: p.span,
                            },
                        );
                    }
                    if let Some(body) = &h.body {
                        collect_block_symbols(&checker, body, &handler_parent, source, &mut out);
                    }
                }
            }
            Item::TypeDecl(TypeDecl::Struct {
                name, fields, span, ..
            }) => {
                push_symbol(
                    &mut out,
                    source,
                    SymbolSpec {
                        name: name.clone(),
                        kind: "struct",
                        ty: name.clone(),
                        is_mut: false,
                        is_linear: false,
                        parent: None,
                        span: *span,
                    },
                );
                for field in fields {
                    let resolved = checker.resolve_type(&field.ty);
                    push_symbol(
                        &mut out,
                        source,
                        SymbolSpec {
                            name: field.name.clone(),
                            kind: "field",
                            ty: format_sem_type(&resolved),
                            is_mut: false,
                            is_linear: resolved.is_linear(),
                            parent: Some(name.clone()),
                            span: field.span,
                        },
                    );
                }
            }
            Item::TypeDecl(TypeDecl::Enum {
                name,
                variants,
                span,
                ..
            }) => {
                push_symbol(
                    &mut out,
                    source,
                    SymbolSpec {
                        name: name.clone(),
                        kind: "enum",
                        ty: name.clone(),
                        is_mut: false,
                        is_linear: false,
                        parent: None,
                        span: *span,
                    },
                );
                for v in variants {
                    push_symbol(
                        &mut out,
                        source,
                        SymbolSpec {
                            name: v.name.clone(),
                            kind: "field",
                            ty: name.clone(),
                            is_mut: false,
                            is_linear: false,
                            parent: Some(name.clone()),
                            span: v.span,
                        },
                    );
                }
            }
            Item::TypeDecl(TypeDecl::Alias { name, ty, span, .. }) => {
                push_symbol(
                    &mut out,
                    source,
                    SymbolSpec {
                        name: name.clone(),
                        kind: "type_alias",
                        ty: format_sem_type(&checker.resolve_type(ty)),
                        is_mut: false,
                        is_linear: false,
                        parent: None,
                        span: *span,
                    },
                );
            }
            Item::Test(t) => {
                push_symbol(
                    &mut out,
                    source,
                    SymbolSpec {
                        name: t.name.clone(),
                        kind: "test",
                        ty: "unit".to_string(),
                        is_mut: false,
                        is_linear: false,
                        parent: None,
                        span: t.span,
                    },
                );
                collect_block_symbols(&checker, &t.body, &t.name, source, &mut out);
            }
        }
    }

    out
}

pub fn symbols_to_json(symbols: &[SymbolInfo], file: &str) -> crate::json::JsonValue {
    let mut obj = std::collections::BTreeMap::new();
    obj.insert("file".into(), file.into());
    obj.insert(
        "symbols".into(),
        crate::json::JsonValue::Array(symbols.iter().map(SymbolInfo::to_json).collect()),
    );
    crate::json::JsonValue::Object(obj)
}

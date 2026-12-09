use crate::ast::{BinaryOp, Block, Expr, ExprKind, MatchArm, Stmt, Type, UnaryOp};
use crate::types::{SemType, TypedFunction, TypedProgram};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WasmAbi {
    #[default]
    Default,
    Pandora,
}

#[derive(Debug)]
pub enum WasmError {
    NoMainFunction,
    UnsupportedExpression(String),
    UnsupportedStatement(String),
    Codegen(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum WasmValType {
    I32 = 0x7F,
    I64 = 0x7E,
    F32 = 0x7D,
    F64 = 0x7C,
}

impl WasmValType {
    fn byte(self) -> u8 {
        self as u8
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ObsWasmTy {
    wasm: Option<WasmValType>,
    struct_name: Option<String>,
    enum_name: Option<String>,
    is_str: bool,
}

impl ObsWasmTy {
    fn unit() -> Self {
        Self {
            wasm: None,
            struct_name: None,
            enum_name: None,
            is_str: false,
        }
    }

    fn primitive(w: WasmValType) -> Self {
        Self {
            wasm: Some(w),
            struct_name: None,
            enum_name: None,
            is_str: false,
        }
    }

    fn strand() -> Self {
        Self {
            wasm: Some(WasmValType::I64),
            struct_name: None,
            enum_name: None,
            is_str: true,
        }
    }

    fn of_struct(name: String) -> Self {
        Self {
            wasm: Some(WasmValType::I32),
            struct_name: Some(name),
            enum_name: None,
            is_str: false,
        }
    }

    fn of_enum(name: String) -> Self {
        Self {
            wasm: Some(WasmValType::I32),
            struct_name: None,
            enum_name: Some(name),
            is_str: false,
        }
    }
}

pub fn encode_u_leb128(mut value: usize) -> Vec<u8> {
    let mut buf = Vec::new();
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if value == 0 {
            break;
        }
    }
    buf
}

pub fn encode_i_leb128(mut value: i64) -> Vec<u8> {
    let mut buf = Vec::new();
    loop {
        let byte = (value & 0x7F) as u8;
        value >>= 7;
        let sign_bit = (byte & 0x40) != 0;
        if (value == 0 && !sign_bit) || (value == -1 && sign_bit) {
            buf.push(byte);
            break;
        } else {
            buf.push(byte | 0x80);
        }
    }
    buf
}

fn emit_section(id: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(id);
    out.extend(encode_u_leb128(payload.len()));
    out.extend_from_slice(payload);
    out
}

fn parse_int_literal(raw: &str) -> i64 {
    let clean = raw.replace('_', "");
    if let Some(hex) = clean.strip_prefix("0x").or_else(|| clean.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).unwrap_or(0) as i64
    } else if let Some(bin) = clean.strip_prefix("0b").or_else(|| clean.strip_prefix("0B")) {
        u64::from_str_radix(bin, 2).unwrap_or(0) as i64
    } else if let Some(oct) = clean.strip_prefix("0o").or_else(|| clean.strip_prefix("0O")) {
        u64::from_str_radix(oct, 8).unwrap_or(0) as i64
    } else {
        clean
            .parse::<i64>()
            .or_else(|_| clean.parse::<u64>().map(|u| u as i64))
            .unwrap_or(0)
    }
}

fn parse_neg_int_literal(raw: &str) -> i64 {
    let clean = raw.replace('_', "");
    if clean.starts_with("0x")
        || clean.starts_with("0X")
        || clean.starts_with("0b")
        || clean.starts_with("0B")
        || clean.starts_with("0o")
        || clean.starts_with("0O")
    {
        parse_int_literal(raw).wrapping_neg()
    } else {
        format!("-{}", clean)
            .parse::<i64>()
            .unwrap_or_else(|_| (clean.parse::<u64>().unwrap_or(0) as i64).wrapping_neg())
    }
}

fn is_unsuffixed_numeric_literal(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Int { suffix: None, .. } | ExprKind::Float { suffix: None, .. } => true,
        ExprKind::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } => matches!(
            inner.kind,
            ExprKind::Int { suffix: None, .. } | ExprKind::Float { suffix: None, .. }
        ),
        _ => false,
    }
}

fn align_up(val: u32, align: u32) -> u32 {
    (val + align - 1) & !(align - 1)
}

#[derive(Debug, Clone)]
struct FnSigInfo {
    fn_idx: u32,
    params: Vec<ObsWasmTy>,
    ret: ObsWasmTy,
}

#[derive(Debug, Clone)]
struct LoopLabels {
    break_depth: usize,
    continue_depth: usize,
}

struct ModuleEmitter<'a> {
    fn_sigs: HashMap<String, FnSigInfo>,
    struct_layouts: HashMap<String, Vec<String>>,
    struct_field_types: HashMap<(String, String), ObsWasmTy>,
    enum_variants: BTreeMap<(String, String), (u32, usize)>,
    enum_variant_payload_tys: HashMap<(String, String, usize), ObsWasmTy>,
    data_buf: Vec<u8>,
    interned_strings: HashMap<String, (u32, u32)>,
    alloc_fn_idx: u32,
    str_eq_fn_idx: u32,
    str_concat_fn_idx: u32,
    _marker: std::marker::PhantomData<&'a TypedProgram>,
}

const DATA_BASE: u32 = 1024;

impl<'a> ModuleEmitter<'a> {
    fn new(program: &'a TypedProgram, user_fn_base: u32) -> Self {
        let mut struct_fields_set: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut enum_variants_set: BTreeMap<String, BTreeSet<(String, usize)>> = BTreeMap::new();

        for s in &program.structs {
            let entry = struct_fields_set.entry(s.name.clone()).or_default();
            for (fname, _) in &s.fields {
                entry.insert(fname.clone());
            }
        }
        for e in &program.enums {
            let entry = enum_variants_set.entry(e.name.clone()).or_default();
            for v in &e.variants {
                entry.insert((v.name.clone(), v.fields.len()));
            }
        }

        for func in &program.functions {
            scan_block_shapes(
                &func.body,
                &mut struct_fields_set,
                &mut enum_variants_set,
            );
        }

        let mut struct_layouts = HashMap::new();
        for (name, fields) in struct_fields_set {
            struct_layouts.insert(name, fields.into_iter().collect::<Vec<_>>());
        }

        let mut enum_variants = BTreeMap::new();
        for (ename, variants) in enum_variants_set {
            for (tag, (vname, arity)) in variants.into_iter().enumerate() {
                enum_variants.insert((ename.clone(), vname), (tag as u32, arity));
            }
        }

        let mut emitter = Self {
            fn_sigs: HashMap::new(),
            struct_layouts,
            struct_field_types: HashMap::new(),
            enum_variants,
            enum_variant_payload_tys: HashMap::new(),
            data_buf: Vec::new(),
            interned_strings: HashMap::new(),
            alloc_fn_idx: 0,
            str_eq_fn_idx: 1,
            str_concat_fn_idx: 2,
            _marker: std::marker::PhantomData,
        };

        // Seed declared struct field types and enum variant payload types before prescanning literals
        for s in &program.structs {
            let sname = emitter
                .resolve_struct_key(&s.name)
                .unwrap_or_else(|| s.name.clone());
            for (fname, fsem) in &s.fields {
                let fty = emitter.obs_ty_from_sem(fsem);
                if fty.wasm.is_some() {
                    emitter
                        .struct_field_types
                        .insert((sname.clone(), fname.clone()), fty);
                }
            }
        }
        for e in &program.enums {
            let ename = emitter
                .resolve_enum_key(&e.name)
                .unwrap_or_else(|| e.name.clone());
            for v in &e.variants {
                for (idx, psem) in v.fields.iter().enumerate() {
                    let pty = emitter.obs_ty_from_sem(psem);
                    if pty.wasm.is_some() {
                        emitter
                            .enum_variant_payload_tys
                            .insert((ename.clone(), v.name.clone(), idx), pty);
                    }
                }
            }
        }

        for (i, func) in program.functions.iter().enumerate() {
            let params: Vec<ObsWasmTy> = func
                .params
                .iter()
                .map(|p| emitter.obs_ty_from_ast(&p.ty))
                .collect();
            let ret = emitter.obs_ty_from_sem(&func.ret_type);
            emitter.fn_sigs.insert(
                func.name.clone(),
                FnSigInfo {
                    fn_idx: user_fn_base + i as u32,
                    params,
                    ret,
                },
            );
        }

        // Pre-pass field types from StructLit expressions (fallback for untyped/builtin shapes)
        for func in &program.functions {
            let mut env = HashMap::new();
            for (p, pty) in func
                .params
                .iter()
                .zip(emitter.fn_sigs[&func.name].params.iter())
            {
                env.insert(p.name.clone(), pty.clone());
            }
            emitter.prescan_block_types(&func.body, &mut env);
        }

        emitter
    }

    fn resolve_struct_key(&self, name: &str) -> Option<String> {
        if self.struct_layouts.contains_key(name) {
            return Some(name.to_string());
        }
        let short = name.rsplit("::").next().unwrap_or(name);
        if self.struct_layouts.contains_key(short) {
            return Some(short.to_string());
        }
        for k in self.struct_layouts.keys() {
            if k.ends_with(&format!("__{}", short)) {
                return Some(k.clone());
            }
        }
        None
    }

    fn resolve_enum_key(&self, name: &str) -> Option<String> {
        if self.enum_variants.keys().any(|(e, _)| e == name) {
            return Some(name.to_string());
        }
        let short = name.rsplit("::").next().unwrap_or(name);
        if self.enum_variants.keys().any(|(e, _)| e == short) {
            return Some(short.to_string());
        }
        for (e, _) in self.enum_variants.keys() {
            if e.ends_with(&format!("__{}", short)) {
                return Some(e.clone());
            }
        }
        None
    }

    fn obs_ty_from_sem(&self, sem: &SemType) -> ObsWasmTy {
        match sem {
            SemType::I32 | SemType::Bool | SemType::Qubit | SemType::Linear(_) => {
                ObsWasmTy::primitive(WasmValType::I32)
            }
            SemType::I64 | SemType::U64 => ObsWasmTy::primitive(WasmValType::I64),
            SemType::F32 => ObsWasmTy::primitive(WasmValType::F32),
            SemType::F64 => ObsWasmTy::primitive(WasmValType::F64),
            SemType::Str => ObsWasmTy::strand(),
            SemType::Struct { name, .. } => {
                let key = self
                    .resolve_struct_key(name)
                    .unwrap_or_else(|| name.clone());
                ObsWasmTy::of_struct(key)
            }
            SemType::Enum { name, .. } => {
                let key = self
                    .resolve_enum_key(name)
                    .unwrap_or_else(|| name.clone());
                ObsWasmTy::of_enum(key)
            }
            SemType::Option(_) => ObsWasmTy::of_enum("Option".to_string()),
            SemType::Result(_, _) => ObsWasmTy::of_enum("Result".to_string()),
            SemType::Unit | SemType::Never => ObsWasmTy::unit(),
            _ => ObsWasmTy::primitive(WasmValType::I32),
        }
    }

    fn obs_ty_from_ast(&self, ty: &Type) -> ObsWasmTy {
        match ty {
            Type::Named(n) => match n.as_str() {
                "quant" | "i32" | "bool" | "tik" | "thik" | "bhool" | "qubit" => {
                    ObsWasmTy::primitive(WasmValType::I32)
                }
                "i64" | "u64" => ObsWasmTy::primitive(WasmValType::I64),
                "f32" | "sink" => ObsWasmTy::primitive(WasmValType::F32),
                "f64" | "single" | "dhar" => ObsWasmTy::primitive(WasmValType::F64),
                "strand" | "String" | "string" | "hunk" | "still" => ObsWasmTy::strand(),
                "unit" | "void" => ObsWasmTy::unit(),
                other => {
                    if let Some(sk) = self.resolve_struct_key(other) {
                        ObsWasmTy::of_struct(sk)
                    } else if let Some(ek) = self.resolve_enum_key(other) {
                        ObsWasmTy::of_enum(ek)
                    } else {
                        ObsWasmTy::primitive(WasmValType::I32)
                    }
                }
            },
            Type::Linear(_) => ObsWasmTy::primitive(WasmValType::I32),
            Type::Generic { name, .. } => {
                if name == "Option" || name == "Result" {
                    ObsWasmTy::of_enum(name.clone())
                } else {
                    ObsWasmTy::primitive(WasmValType::I32)
                }
            }
            Type::Function { .. } => ObsWasmTy::primitive(WasmValType::I32),
        }
    }

    fn prescan_block_types(&mut self, block: &Block, env: &mut HashMap<String, ObsWasmTy>) {
        let saved_env = env.clone();
        for stmt in &block.stmts {
            match stmt {
                Stmt::Let {
                    name, ty, value, ..
                } => {
                    let inferred = if let Some(t) = ty {
                        self.obs_ty_from_ast(t)
                    } else if let Some(v) = value {
                        self.infer_expr_ty(v, env)
                    } else {
                        ObsWasmTy::primitive(WasmValType::I32)
                    };
                    if let Some(v) = value {
                        self.prescan_expr_types(v, env);
                    }
                    env.insert(name.clone(), inferred);
                }
                Stmt::Return { value: Some(v), .. } | Stmt::Expr { expr: v, .. } => {
                    self.prescan_expr_types(v, env);
                }
                Stmt::While { cond, body, .. } => {
                    self.prescan_expr_types(cond, env);
                    self.prescan_block_types(body, env);
                }
                Stmt::For {
                    var, iter, body, ..
                } => {
                    self.prescan_expr_types(iter, env);
                    let loop_ty = if let ExprKind::Range { start, end } = &iter.kind {
                        let st = self.infer_expr_ty(start, env);
                        let et = self.infer_expr_ty(end, env);
                        if st.wasm == Some(WasmValType::I64) || et.wasm == Some(WasmValType::I64) {
                            ObsWasmTy::primitive(WasmValType::I64)
                        } else {
                            ObsWasmTy::primitive(WasmValType::I32)
                        }
                    } else {
                        ObsWasmTy::primitive(WasmValType::I32)
                    };
                    let before_for = env.clone();
                    env.insert(var.clone(), loop_ty);
                    self.prescan_block_types(body, env);
                    *env = before_for;
                }
                Stmt::WithCap { binding, body, .. } => {
                    let before_cap = env.clone();
                    env.insert(binding.clone(), ObsWasmTy::primitive(WasmValType::I32));
                    self.prescan_block_types(body, env);
                    *env = before_cap;
                }
                Stmt::Region { body, .. } => {
                    self.prescan_block_types(body, env);
                }
                _ => {}
            }
        }
        *env = saved_env;
    }

    fn prescan_expr_types(&mut self, expr: &Expr, env: &mut HashMap<String, ObsWasmTy>) {
        match &expr.kind {
            ExprKind::StructLit { name, fields } => {
                let sname = self
                    .resolve_struct_key(name)
                    .unwrap_or_else(|| name.clone());
                for (fname, fexpr) in fields {
                    self.prescan_expr_types(fexpr, env);
                    let fty = self.infer_expr_ty(fexpr, env);
                    if fty.wasm.is_some() {
                        self.struct_field_types
                            .entry((sname.clone(), fname.clone()))
                            .or_insert(fty);
                    }
                }
            }
            ExprKind::Call { callee, args } => {
                self.prescan_expr_types(callee, env);
                for a in args {
                    self.prescan_expr_types(a, env);
                }
                if let ExprKind::Path(segs) = &callee.kind
                    && segs.len() >= 2
                {
                    let ename = self
                        .resolve_enum_key(&segs[segs.len() - 2])
                        .unwrap_or_else(|| segs[segs.len() - 2].clone());
                    let vname = &segs[segs.len() - 1];
                    for (idx, a) in args.iter().enumerate() {
                        let aty = self.infer_expr_ty(a, env);
                        self.enum_variant_payload_tys
                            .entry((ename.clone(), vname.clone(), idx))
                            .or_insert(aty);
                    }
                }
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                self.prescan_expr_types(cond, env);
                self.prescan_block_types(then_branch, env);
                if let Some(eb) = else_branch {
                    self.prescan_block_types(eb, env);
                }
            }
            ExprKind::Match { target, arms } => {
                self.prescan_expr_types(target, env);
                let target_ty = self.infer_expr_ty(target, env);
                for arm in arms {
                    let mut arm_env = env.clone();
                    self.bind_pattern_env(&arm.pattern, &target_ty, &mut arm_env);
                    self.prescan_expr_types(&arm.body, &mut arm_env);
                }
            }
            ExprKind::Unary { expr: inner, .. } | ExprKind::Try(inner) => {
                self.prescan_expr_types(inner, env);
            }
            ExprKind::Binary { left, right, .. }
            | ExprKind::Range {
                start: left,
                end: right,
            } => {
                self.prescan_expr_types(left, env);
                self.prescan_expr_types(right, env);
            }
            ExprKind::MemberAccess { target, .. } => {
                self.prescan_expr_types(target, env);
            }
            ExprKind::Block(b) => self.prescan_block_types(b, env),
            _ => {}
        }
    }

    fn bind_pattern_env(
        &self,
        pat: &Expr,
        target_ty: &ObsWasmTy,
        env: &mut HashMap<String, ObsWasmTy>,
    ) {
        match &pat.kind {
            ExprKind::Ident(vname) if vname != "_" => {
                env.insert(vname.clone(), target_ty.clone());
            }
            ExprKind::Call { callee, args } => {
                if let ExprKind::Path(segs) = &callee.kind
                    && segs.len() >= 2
                {
                    let ename = self
                        .resolve_enum_key(&segs[segs.len() - 2])
                        .unwrap_or_else(|| segs[segs.len() - 2].clone());
                    let vname = &segs[segs.len() - 1];
                    for (idx, a) in args.iter().enumerate() {
                        if let ExprKind::Ident(v) = &a.kind
                            && v != "_"
                        {
                            let ty = self
                                .enum_variant_payload_tys
                                .get(&(ename.clone(), vname.clone(), idx))
                                .cloned()
                                .unwrap_or_else(|| ObsWasmTy::primitive(WasmValType::I32));
                            env.insert(v.clone(), ty);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn infer_expr_ty(&self, expr: &Expr, env: &HashMap<String, ObsWasmTy>) -> ObsWasmTy {
        match &expr.kind {
            ExprKind::Int { suffix, .. } => match suffix.as_deref() {
                Some("i64") | Some("u64") => ObsWasmTy::primitive(WasmValType::I64),
                _ => ObsWasmTy::primitive(WasmValType::I32),
            },
            ExprKind::Float { suffix, .. } => match suffix.as_deref() {
                Some("f32") | Some("sink") => ObsWasmTy::primitive(WasmValType::F32),
                _ => ObsWasmTy::primitive(WasmValType::F64),
            },
            ExprKind::Bool(_) => ObsWasmTy::primitive(WasmValType::I32),
            ExprKind::Str(_) | ExprKind::RawStr(_) => ObsWasmTy::strand(),
            ExprKind::Ident(name) => env
                .get(name)
                .cloned()
                .unwrap_or_else(|| ObsWasmTy::primitive(WasmValType::I32)),
            ExprKind::Path(segs) => {
                if segs.len() >= 2
                    && let Some(ek) = self.resolve_enum_key(&segs[segs.len() - 2])
                {
                    return ObsWasmTy::of_enum(ek);
                }
                ObsWasmTy::primitive(WasmValType::I32)
            }
            ExprKind::Unary { op, expr: inner } => match op {
                UnaryOp::Not => ObsWasmTy::primitive(WasmValType::I32),
                UnaryOp::Neg => self.infer_expr_ty(inner, env),
            },
            ExprKind::Binary { op, left, right } => match op {
                BinaryOp::Eq
                | BinaryOp::NotEq
                | BinaryOp::Lt
                | BinaryOp::LtEq
                | BinaryOp::Gt
                | BinaryOp::GtEq
                | BinaryOp::And
                | BinaryOp::Or => ObsWasmTy::primitive(WasmValType::I32),
                BinaryOp::Assign
                | BinaryOp::AddAssign
                | BinaryOp::SubAssign
                | BinaryOp::MulAssign
                | BinaryOp::DivAssign
                | BinaryOp::RemAssign => ObsWasmTy::unit(),
                _ => {
                    let lt = self.infer_expr_ty(left, env);
                    if lt.is_str {
                        return ObsWasmTy::strand();
                    }
                    let rt = self.infer_expr_ty(right, env);
                    if rt.is_str {
                        return ObsWasmTy::strand();
                    }
                    if is_unsuffixed_numeric_literal(left) {
                        return rt;
                    }
                    lt
                }
            },
            ExprKind::StructLit { name, .. } => {
                let sk = self
                    .resolve_struct_key(name)
                    .unwrap_or_else(|| name.clone());
                ObsWasmTy::of_struct(sk)
            }
            ExprKind::MemberAccess { target, field } => {
                let tty = self.infer_expr_ty(target, env);
                if let Some(sname) = tty.struct_name
                    && let Some(fty) = self.struct_field_types.get(&(sname, field.clone()))
                {
                    return fty.clone();
                }
                ObsWasmTy::primitive(WasmValType::I32)
            }
            ExprKind::Call { callee, .. } => match &callee.kind {
                ExprKind::Ident(name) => match name.as_str() {
                    "str_len" | "nyx" | "cycles" | "pain" | "cpu.cycles" | "reclaim" | "ash"
                    | "mem.reclaim" | "tears" | "leaks" | "mem.leaks" | "scrub" | "lethes"
                    | "lost" | "chaos" | "sin" | "q_measure" | "q_alloc" => {
                        ObsWasmTy::primitive(WasmValType::I32)
                    }
                    "achlys" | "acheron" | "erebus" | "cocytus" | "elegy" | "noir" | "wept" => {
                        ObsWasmTy::strand()
                    }
                    "guard" | "lament" | "io_println" | "io_print" | "io_eprintln" => {
                        ObsWasmTy::unit()
                    }
                    other => self
                        .fn_sigs
                        .get(other)
                        .map(|s| s.ret.clone())
                        .unwrap_or_else(|| ObsWasmTy::primitive(WasmValType::I32)),
                },
                ExprKind::Path(segs) if segs.len() >= 2 => {
                    if let Some(ek) = self.resolve_enum_key(&segs[segs.len() - 2]) {
                        ObsWasmTy::of_enum(ek)
                    } else {
                        ObsWasmTy::primitive(WasmValType::I32)
                    }
                }
                _ => ObsWasmTy::primitive(WasmValType::I32),
            },
            ExprKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                let tt = self.infer_block_ty(then_branch, env);
                if tt.wasm.is_some() {
                    tt
                } else if let Some(eb) = else_branch {
                    self.infer_block_ty(eb, env)
                } else {
                    ObsWasmTy::unit()
                }
            }
            ExprKind::Match { target, arms } => {
                let target_ty = self.infer_expr_ty(target, env);
                for arm in arms {
                    let mut arm_env = env.clone();
                    self.bind_pattern_env(&arm.pattern, &target_ty, &mut arm_env);
                    let bt = self.infer_expr_ty(&arm.body, &arm_env);
                    if bt.wasm.is_some() {
                        return bt;
                    }
                }
                ObsWasmTy::unit()
            }
            ExprKind::Block(b) => self.infer_block_ty(b, env),
            _ => ObsWasmTy::primitive(WasmValType::I32),
        }
    }

    fn infer_block_ty(&self, block: &Block, env: &HashMap<String, ObsWasmTy>) -> ObsWasmTy {
        let mut local_env = env.clone();
        for (idx, stmt) in block.stmts.iter().enumerate() {
            let is_last = idx + 1 == block.stmts.len();
            match stmt {
                Stmt::Let {
                    name, ty, value, ..
                } => {
                    let t = if let Some(t) = ty {
                        self.obs_ty_from_ast(t)
                    } else if let Some(v) = value {
                        self.infer_expr_ty(v, &local_env)
                    } else {
                        ObsWasmTy::primitive(WasmValType::I32)
                    };
                    local_env.insert(name.clone(), t);
                }
                Stmt::Expr {
                    expr,
                    has_semicolon: false,
                    ..
                } if is_last => {
                    return self.infer_expr_ty(expr, &local_env);
                }
                Stmt::Expr { expr, .. } if is_last => {
                    if let ExprKind::If { .. } | ExprKind::Match { .. } = expr.kind {
                        return self.infer_expr_ty(expr, &local_env);
                    }
                }
                _ => {}
            }
        }
        ObsWasmTy::unit()
    }

    fn intern_string(&mut self, s: &str) -> (u32, u32) {
        if let Some(&entry) = self.interned_strings.get(s) {
            return entry;
        }
        let ptr = DATA_BASE + self.data_buf.len() as u32;
        let bytes = s.as_bytes();
        let len = bytes.len() as u32;
        self.data_buf.extend_from_slice(bytes);
        self.data_buf.push(0);
        self.interned_strings.insert(s.to_string(), (ptr, len));
        (ptr, len)
    }

    fn intern_packed_string(&mut self, s: &str) -> i64 {
        let (ptr, len) = self.intern_string(s);
        ((ptr as i64) << 32) | (len as i64)
    }
}

fn scan_block_shapes(
    block: &Block,
    structs: &mut BTreeMap<String, BTreeSet<String>>,
    enums: &mut BTreeMap<String, BTreeSet<(String, usize)>>,
) {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Let { value: Some(e), .. }
            | Stmt::Return { value: Some(e), .. }
            | Stmt::Expr { expr: e, .. } => {
                scan_expr_shapes(e, structs, enums);
            }
            Stmt::While { cond, body, .. } => {
                scan_expr_shapes(cond, structs, enums);
                scan_block_shapes(body, structs, enums);
            }
            Stmt::For { iter, body, .. } => {
                scan_expr_shapes(iter, structs, enums);
                scan_block_shapes(body, structs, enums);
            }
            Stmt::WithCap { body, .. } | Stmt::Region { body, .. } => {
                scan_block_shapes(body, structs, enums);
            }
            _ => {}
        }
    }
}

fn scan_expr_shapes(
    expr: &Expr,
    structs: &mut BTreeMap<String, BTreeSet<String>>,
    enums: &mut BTreeMap<String, BTreeSet<(String, usize)>>,
) {
    match &expr.kind {
        ExprKind::StructLit { name, fields } => {
            {
                let entry = structs.entry(name.clone()).or_default();
                for (fname, _) in fields {
                    entry.insert(fname.clone());
                }
            }
            for (_, fval) in fields {
                scan_expr_shapes(fval, structs, enums);
            }
        }
        ExprKind::Path(segs) if segs.len() == 2 => {
            if !matches!(segs[0].as_str(), "Vec" | "Map") {
                enums
                    .entry(segs[0].clone())
                    .or_default()
                    .insert((segs[1].clone(), 0));
            }
        }
        ExprKind::Call { callee, args } => {
            if let ExprKind::Path(segs) = &callee.kind
                && segs.len() == 2
                && !matches!(segs[0].as_str(), "Vec" | "Map")
            {
                enums
                    .entry(segs[0].clone())
                    .or_default()
                    .insert((segs[1].clone(), args.len()));
            } else {
                scan_expr_shapes(callee, structs, enums);
            }
            for a in args {
                scan_expr_shapes(a, structs, enums);
            }
        }
        ExprKind::Match { target, arms } => {
            scan_expr_shapes(target, structs, enums);
            for arm in arms {
                scan_pattern_shapes(&arm.pattern, enums);
                scan_expr_shapes(&arm.body, structs, enums);
            }
        }
        ExprKind::Unary { expr: inner, .. } | ExprKind::Try(inner) => {
            scan_expr_shapes(inner, structs, enums);
        }
        ExprKind::Binary { left, right, .. }
        | ExprKind::Range {
            start: left,
            end: right,
        }
        | ExprKind::Index {
            target: left,
            index: right,
        } => {
            scan_expr_shapes(left, structs, enums);
            scan_expr_shapes(right, structs, enums);
        }
        ExprKind::MemberAccess { target, .. } => {
            scan_expr_shapes(target, structs, enums);
        }
        ExprKind::ArrayLit(elems) => {
            for e in elems {
                scan_expr_shapes(e, structs, enums);
            }
        }
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            scan_expr_shapes(cond, structs, enums);
            scan_block_shapes(then_branch, structs, enums);
            if let Some(eb) = else_branch {
                scan_block_shapes(eb, structs, enums);
            }
        }
        ExprKind::Block(b) => scan_block_shapes(b, structs, enums),
        _ => {}
    }
}

fn scan_pattern_shapes(
    pat: &Expr,
    enums: &mut BTreeMap<String, BTreeSet<(String, usize)>>,
) {
    match &pat.kind {
        ExprKind::Path(segs) if segs.len() == 2 => {
            enums
                .entry(segs[0].clone())
                .or_default()
                .insert((segs[1].clone(), 0));
        }
        ExprKind::Call { callee, args } => {
            if let ExprKind::Path(segs) = &callee.kind
                && segs.len() == 2
            {
                enums
                    .entry(segs[0].clone())
                    .or_default()
                    .insert((segs[1].clone(), args.len()));
            }
        }
        _ => {}
    }
}

struct FnCompileCtx {
    param_count: usize,
    locals: Vec<WasmValType>,
    var_slots: HashMap<String, (u32, ObsWasmTy)>,
    block_depth: usize,
    loop_stack: Vec<LoopLabels>,
    ret_ty: ObsWasmTy,
}

impl FnCompileCtx {
    fn new(func: &TypedFunction, emitter: &ModuleEmitter<'_>) -> Self {
        let mut locals = Vec::new();
        let mut var_slots = HashMap::new();
        for p in &func.params {
            let pty = emitter.obs_ty_from_ast(&p.ty);
            if let Some(w) = pty.wasm {
                let slot = locals.len() as u32;
                locals.push(w);
                var_slots.insert(p.name.clone(), (slot, pty));
            }
        }
        let param_count = locals.len();
        Self {
            param_count,
            locals,
            var_slots,
            block_depth: 0,
            loop_stack: Vec::new(),
            ret_ty: emitter.obs_ty_from_sem(&func.ret_type),
        }
    }

    fn alloc_local(&mut self, name: String, ty: ObsWasmTy) -> Option<u32> {
        let w = ty.wasm?;
        let slot = self.locals.len() as u32;
        self.locals.push(w);
        self.var_slots.insert(name, (slot, ty));
        Some(slot)
    }

    fn alloc_temp(&mut self, w: WasmValType) -> u32 {
        let slot = self.locals.len() as u32;
        self.locals.push(w);
        slot
    }

    fn encode_local_decls(&self) -> Vec<u8> {
        let non_param = &self.locals[self.param_count..];
        if non_param.is_empty() {
            return encode_u_leb128(0);
        }
        let mut groups: Vec<(usize, WasmValType)> = Vec::new();
        for &w in non_param {
            if let Some((cnt, prev_w)) = groups.last_mut()
                && *prev_w == w
            {
                *cnt += 1;
                continue;
            }
            groups.push((1, w));
        }
        let mut out = encode_u_leb128(groups.len());
        for (cnt, w) in groups {
            out.extend(encode_u_leb128(cnt));
            out.push(w.byte());
        }
        out
    }
}

fn compile_function_body(
    func: &TypedFunction,
    emitter: &mut ModuleEmitter<'_>,
) -> Result<Vec<u8>, WasmError> {
    let mut ctx = FnCompileCtx::new(func, emitter);
    let mut insns = Vec::new();

    compile_block(&func.body, false, &mut ctx, emitter, &mut insns)?;

    if ctx.ret_ty.wasm.is_some() {
        let last = insns.last().copied();
        if last != Some(0x0F) && last != Some(0x00) {
            insns.push(0x00); // unreachable fallback when all paths already returned
        }
    }
    insns.push(0x0B); // function end

    let mut body = ctx.encode_local_decls();
    body.extend_from_slice(&insns);
    Ok(body)
}

fn compile_block(
    block: &Block,
    value_needed: bool,
    ctx: &mut FnCompileCtx,
    emitter: &mut ModuleEmitter<'_>,
    buf: &mut Vec<u8>,
) -> Result<ObsWasmTy, WasmError> {
    if block.stmts.is_empty() {
        return Ok(ObsWasmTy::unit());
    }
    let saved_vars = ctx.var_slots.clone();
    let last_idx = block.stmts.len() - 1;
    let mut out_ty = ObsWasmTy::unit();
    for (idx, stmt) in block.stmts.iter().enumerate() {
        let is_last_value = value_needed && idx == last_idx;
        if is_last_value {
            match stmt {
                Stmt::Expr { expr, .. } => {
                    out_ty = compile_expr(expr, true, None, ctx, emitter, buf)?;
                }
                _ => {
                    compile_stmt(stmt, ctx, emitter, buf)?;
                }
            }
        } else {
            compile_stmt(stmt, ctx, emitter, buf)?;
        }
    }
    ctx.var_slots = saved_vars;
    Ok(out_ty)
}

fn compile_stmt(
    stmt: &Stmt,
    ctx: &mut FnCompileCtx,
    emitter: &mut ModuleEmitter<'_>,
    buf: &mut Vec<u8>,
) -> Result<(), WasmError> {
    match stmt {
        Stmt::Let {
            name, ty, value, ..
        } => {
            let expected = ty.as_ref().map(|t| emitter.obs_ty_from_ast(t));
            if let Some(v) = value {
                let inferred = compile_expr(
                    v,
                    true,
                    expected.as_ref().and_then(|e| e.wasm),
                    ctx,
                    emitter,
                    buf,
                )?;
                let final_ty = expected.unwrap_or(inferred);
                if let Some(slot) = ctx.alloc_local(name.clone(), final_ty) {
                    buf.push(0x21); // local.set
                    buf.extend(encode_u_leb128(slot as usize));
                }
                Ok(())
            } else {
                let final_ty = expected.unwrap_or_else(|| ObsWasmTy::primitive(WasmValType::I32));
                if let Some(slot) = ctx.alloc_local(name.clone(), final_ty.clone()) {
                    emit_default_const(final_ty.wasm.unwrap(), buf);
                    buf.push(0x21);
                    buf.extend(encode_u_leb128(slot as usize));
                }
                Ok(())
            }
        }
        Stmt::Return { value, .. } => {
            if let Some(v) = value {
                let ret_w = ctx.ret_ty.wasm;
                let got = compile_expr(v, ret_w.is_some(), ret_w, ctx, emitter, buf)?;
                if ret_w.is_none() && got.wasm.is_some() {
                    buf.push(0x1A);
                }
            } else if let Some(w) = ctx.ret_ty.wasm {
                emit_default_const(w, buf);
            }
            buf.push(0x0F); // return
            Ok(())
        }
        Stmt::Expr { expr, .. } => {
            let ty = compile_expr(expr, false, None, ctx, emitter, buf)?;
            if ty.wasm.is_some() {
                buf.push(0x1A); // drop
            }
            Ok(())
        }
        Stmt::While { cond, body, .. } => {
            buf.push(0x02);
            buf.push(0x40);
            ctx.block_depth += 1;
            let break_depth = ctx.block_depth;

            buf.push(0x03);
            buf.push(0x40);
            ctx.block_depth += 1;
            let continue_depth = ctx.block_depth;

            ctx.loop_stack.push(LoopLabels {
                break_depth,
                continue_depth,
            });

            let cty = compile_expr(cond, true, Some(WasmValType::I32), ctx, emitter, buf)?;
            if cty.wasm != Some(WasmValType::I32) {
                return Err(WasmError::Codegen("while condition must be i32/bool".into()));
            }
            buf.push(0x45); // i32.eqz
            buf.push(0x0D); // br_if
            buf.extend(encode_u_leb128(ctx.block_depth - break_depth));

            compile_block(body, false, ctx, emitter, buf)?;

            buf.push(0x0C); // br loop head
            buf.extend(encode_u_leb128(ctx.block_depth - continue_depth));

            ctx.loop_stack.pop();
            buf.push(0x0B); // end loop
            ctx.block_depth -= 1;
            buf.push(0x0B); // end block
            ctx.block_depth -= 1;
            Ok(())
        }
        Stmt::For {
            var, iter, body, ..
        } => {
            let (start_expr, end_expr) = match &iter.kind {
                ExprKind::Range { start, end } => (start.as_ref(), end.as_ref()),
                _ => {
                    return Err(WasmError::UnsupportedStatement(
                        "for/scan in Wasm requires a..b range".into(),
                    ));
                }
            };
            let env_snap: HashMap<String, ObsWasmTy> = ctx
                .var_slots
                .iter()
                .map(|(k, (_, t))| (k.clone(), t.clone()))
                .collect();
            let st = emitter.infer_expr_ty(start_expr, &env_snap);
            let et = emitter.infer_expr_ty(end_expr, &env_snap);
            let range_w = if st.wasm == Some(WasmValType::I64) || et.wasm == Some(WasmValType::I64) {
                WasmValType::I64
            } else {
                WasmValType::I32
            };

            let saved_vars = ctx.var_slots.clone();
            let var_slot = ctx
                .alloc_local(var.clone(), ObsWasmTy::primitive(range_w))
                .expect("loop counter local");
            let end_slot = ctx.alloc_temp(range_w);

            let s_got = compile_expr(start_expr, true, Some(range_w), ctx, emitter, buf)?;
            if s_got.wasm != Some(range_w) {
                return Err(WasmError::Codegen("scan range start type mismatch".into()));
            }
            buf.push(0x21);
            buf.extend(encode_u_leb128(var_slot as usize));

            let e_got = compile_expr(end_expr, true, Some(range_w), ctx, emitter, buf)?;
            if e_got.wasm != Some(range_w) {
                return Err(WasmError::Codegen("scan range end type mismatch".into()));
            }
            buf.push(0x21);
            buf.extend(encode_u_leb128(end_slot as usize));

            buf.push(0x02); // outer break block
            buf.push(0x40);
            ctx.block_depth += 1;
            let break_depth = ctx.block_depth;

            buf.push(0x03); // loop head
            buf.push(0x40);
            ctx.block_depth += 1;
            let loop_head_depth = ctx.block_depth;

            // if !(var < end) break -> var >= end
            buf.push(0x20);
            buf.extend(encode_u_leb128(var_slot as usize));
            buf.push(0x20);
            buf.extend(encode_u_leb128(end_slot as usize));
            buf.push(if range_w == WasmValType::I64 {
                0x59 // i64.ge_s
            } else {
                0x4E // i32.ge_s
            });
            buf.push(0x0D);
            buf.extend(encode_u_leb128(ctx.block_depth - break_depth));

            // Inner block for `continue` target before increment
            buf.push(0x02);
            buf.push(0x40);
            ctx.block_depth += 1;
            let continue_depth = ctx.block_depth;

            ctx.loop_stack.push(LoopLabels {
                break_depth,
                continue_depth,
            });
            compile_block(body, false, ctx, emitter, buf)?;
            ctx.loop_stack.pop();

            buf.push(0x0B); // end continue block
            ctx.block_depth -= 1;

            // var += 1
            buf.push(0x20);
            buf.extend(encode_u_leb128(var_slot as usize));
            if range_w == WasmValType::I64 {
                buf.push(0x42);
                buf.extend(encode_i_leb128(1));
                buf.push(0x7C); // i64.add
            } else {
                buf.push(0x41);
                buf.extend(encode_i_leb128(1));
                buf.push(0x6A); // i32.add
            }
            buf.push(0x21);
            buf.extend(encode_u_leb128(var_slot as usize));

            buf.push(0x0C);
            buf.extend(encode_u_leb128(ctx.block_depth - loop_head_depth));

            buf.push(0x0B); // end loop
            ctx.block_depth -= 1;
            buf.push(0x0B); // end break block
            ctx.block_depth -= 1;
            ctx.var_slots = saved_vars;
            Ok(())
        }
        Stmt::Break { .. } => {
            let lbl = ctx
                .loop_stack
                .last()
                .ok_or_else(|| WasmError::UnsupportedStatement("break outside loop".into()))?;
            buf.push(0x0C);
            buf.extend(encode_u_leb128(ctx.block_depth - lbl.break_depth));
            Ok(())
        }
        Stmt::Continue { .. } => {
            let lbl = ctx
                .loop_stack
                .last()
                .ok_or_else(|| WasmError::UnsupportedStatement("continue outside loop".into()))?;
            buf.push(0x0C);
            buf.extend(encode_u_leb128(ctx.block_depth - lbl.continue_depth));
            Ok(())
        }
        Stmt::WithCap { binding, body, .. } => {
            let saved_vars = ctx.var_slots.clone();
            if let Some(slot) = ctx.alloc_local(binding.clone(), ObsWasmTy::primitive(WasmValType::I32)) {
                buf.push(0x41);
                buf.extend(encode_i_leb128(1));
                buf.push(0x21);
                buf.extend(encode_u_leb128(slot as usize));
            }
            compile_block(body, false, ctx, emitter, buf)?;
            ctx.var_slots = saved_vars;
            Ok(())
        }
        Stmt::Region { body, .. } => {
            compile_block(body, false, ctx, emitter, buf)?;
            Ok(())
        }
    }
}

fn emit_default_const(w: WasmValType, buf: &mut Vec<u8>) {
    match w {
        WasmValType::I32 => {
            buf.push(0x41);
            buf.extend(encode_i_leb128(0));
        }
        WasmValType::I64 => {
            buf.push(0x42);
            buf.extend(encode_i_leb128(0));
        }
        WasmValType::F32 => {
            buf.push(0x43);
            buf.extend_from_slice(&0.0f32.to_le_bytes());
        }
        WasmValType::F64 => {
            buf.push(0x44);
            buf.extend_from_slice(&0.0f64.to_le_bytes());
        }
    }
}

fn compile_expr(
    expr: &Expr,
    value_needed: bool,
    expected_w: Option<WasmValType>,
    ctx: &mut FnCompileCtx,
    emitter: &mut ModuleEmitter<'_>,
    buf: &mut Vec<u8>,
) -> Result<ObsWasmTy, WasmError> {
    match &expr.kind {
        ExprKind::Int { raw, suffix } => {
            let val = parse_int_literal(raw);
            let is_i64 = matches!(suffix.as_deref(), Some("i64" | "u64"))
                || expected_w == Some(WasmValType::I64);
            if is_i64 {
                buf.push(0x42);
                buf.extend(encode_i_leb128(val));
                Ok(ObsWasmTy::primitive(WasmValType::I64))
            } else {
                buf.push(0x41);
                buf.extend(encode_i_leb128((val as i32) as i64));
                Ok(ObsWasmTy::primitive(WasmValType::I32))
            }
        }
        ExprKind::Float { raw, suffix } => {
            let clean = raw.replace('_', "");
            let is_f32 = matches!(suffix.as_deref(), Some("f32" | "sink"))
                || expected_w == Some(WasmValType::F32);
            if is_f32 {
                let v = clean.parse::<f32>().unwrap_or(0.0);
                buf.push(0x43);
                buf.extend_from_slice(&v.to_le_bytes());
                Ok(ObsWasmTy::primitive(WasmValType::F32))
            } else {
                let v = clean.parse::<f64>().unwrap_or(0.0);
                buf.push(0x44);
                buf.extend_from_slice(&v.to_le_bytes());
                Ok(ObsWasmTy::primitive(WasmValType::F64))
            }
        }
        ExprKind::Bool(b) => {
            buf.push(0x41);
            buf.extend(encode_i_leb128(if *b { 1 } else { 0 }));
            Ok(ObsWasmTy::primitive(WasmValType::I32))
        }
        ExprKind::Str(s) | ExprKind::RawStr(s) => {
            let packed = emitter.intern_packed_string(s);
            buf.push(0x42);
            buf.extend(encode_i_leb128(packed));
            Ok(ObsWasmTy::strand())
        }
        ExprKind::Ident(name) => {
            if let Some((slot, ty)) = ctx.var_slots.get(name).cloned() {
                buf.push(0x20);
                buf.extend(encode_u_leb128(slot as usize));
                Ok(ty)
            } else {
                Err(WasmError::UnsupportedExpression(format!(
                    "unbound identifier '{}' in Wasm codegen",
                    name
                )))
            }
        }
        ExprKind::Path(segs) => {
            if segs.len() >= 2 {
                let ename = emitter
                    .resolve_enum_key(&segs[segs.len() - 2])
                    .unwrap_or_else(|| segs[segs.len() - 2].clone());
                let vname = &segs[segs.len() - 1];
                let (tag, _) = emitter
                    .enum_variants
                    .get(&(ename.clone(), vname.clone()))
                    .copied()
                    .unwrap_or((0, 0));
                buf.push(0x41);
                buf.extend(encode_i_leb128(8));
                buf.push(0x10);
                buf.extend(encode_u_leb128(emitter.alloc_fn_idx as usize));
                let ptr_slot = ctx.alloc_temp(WasmValType::I32);
                buf.push(0x22); // local.tee
                buf.extend(encode_u_leb128(ptr_slot as usize));
                buf.push(0x41);
                buf.extend(encode_i_leb128(tag as i64));
                buf.push(0x36); // i32.store
                buf.push(0x02);
                buf.extend(encode_u_leb128(0));
                buf.push(0x20);
                buf.extend(encode_u_leb128(ptr_slot as usize));
                Ok(ObsWasmTy::of_enum(ename))
            } else {
                Err(WasmError::UnsupportedExpression(format!(
                    "unsupported path {:?} in Wasm codegen",
                    segs
                )))
            }
        }
        ExprKind::Unary { op, expr: inner } => match op {
            UnaryOp::Not => {
                let ty = compile_expr(inner, true, Some(WasmValType::I32), ctx, emitter, buf)?;
                match ty.wasm {
                    Some(WasmValType::I64) => buf.push(0x50),
                    _ => buf.push(0x45),
                }
                Ok(ObsWasmTy::primitive(WasmValType::I32))
            }
            UnaryOp::Neg => {
                if let ExprKind::Int { raw, suffix } = &inner.kind {
                    let val = parse_neg_int_literal(raw);
                    let is_i64 = matches!(suffix.as_deref(), Some("i64" | "u64"))
                        || expected_w == Some(WasmValType::I64);
                    if is_i64 {
                        buf.push(0x42);
                        buf.extend(encode_i_leb128(val));
                        return Ok(ObsWasmTy::primitive(WasmValType::I64));
                    } else {
                        buf.push(0x41);
                        buf.extend(encode_i_leb128((val as i32) as i64));
                        return Ok(ObsWasmTy::primitive(WasmValType::I32));
                    }
                }
                let ty = compile_expr(inner, true, expected_w, ctx, emitter, buf)?;
                match ty.wasm {
                    Some(WasmValType::I32) => {
                        let tmp = ctx.alloc_temp(WasmValType::I32);
                        buf.push(0x21);
                        buf.extend(encode_u_leb128(tmp as usize));
                        buf.push(0x41);
                        buf.extend(encode_i_leb128(0));
                        buf.push(0x20);
                        buf.extend(encode_u_leb128(tmp as usize));
                        buf.push(0x6B);
                    }
                    Some(WasmValType::I64) => {
                        let tmp = ctx.alloc_temp(WasmValType::I64);
                        buf.push(0x21);
                        buf.extend(encode_u_leb128(tmp as usize));
                        buf.push(0x42);
                        buf.extend(encode_i_leb128(0));
                        buf.push(0x20);
                        buf.extend(encode_u_leb128(tmp as usize));
                        buf.push(0x7D);
                    }
                    Some(WasmValType::F32) => buf.push(0x8C),
                    Some(WasmValType::F64) => buf.push(0x9A),
                    None => {}
                }
                Ok(ty)
            }
        },
        ExprKind::Binary { op, left, right } => compile_binary(
            op,
            left,
            right,
            value_needed,
            expected_w,
            ctx,
            emitter,
            buf,
        ),
        ExprKind::StructLit { name, fields } => {
            let sname = emitter
                .resolve_struct_key(name)
                .unwrap_or_else(|| name.clone());
            let layout = emitter
                .struct_layouts
                .get(&sname)
                .cloned()
                .unwrap_or_else(|| fields.iter().map(|(k, _)| k.clone()).collect());
            let size = (layout.len().max(1) * 8) as i64;
            buf.push(0x41);
            buf.extend(encode_i_leb128(size));
            buf.push(0x10);
            buf.extend(encode_u_leb128(emitter.alloc_fn_idx as usize));
            let ptr_slot = ctx.alloc_temp(WasmValType::I32);
            buf.push(0x21);
            buf.extend(encode_u_leb128(ptr_slot as usize));

            for (fname, fexpr) in fields {
                let idx = layout.iter().position(|n| n == fname).unwrap_or(0);
                let offset = idx * 8;
                let expected_f = emitter
                    .struct_field_types
                    .get(&(sname.clone(), fname.clone()))
                    .and_then(|t| t.wasm);
                buf.push(0x20);
                buf.extend(encode_u_leb128(ptr_slot as usize));
                let fty = compile_expr(fexpr, true, expected_f, ctx, emitter, buf)?;
                emit_store(fty.wasm.unwrap_or(WasmValType::I32), offset, buf);
            }
            buf.push(0x20);
            buf.extend(encode_u_leb128(ptr_slot as usize));
            Ok(ObsWasmTy::of_struct(sname))
        }
        ExprKind::MemberAccess { target, field } => {
            let tty = compile_expr(target, true, Some(WasmValType::I32), ctx, emitter, buf)?;
            let sname = tty
                .struct_name
                .as_deref()
                .and_then(|s| emitter.resolve_struct_key(s))
                .unwrap_or_default();
            let layout = emitter
                .struct_layouts
                .get(&sname)
                .cloned()
                .unwrap_or_default();
            let idx = layout.iter().position(|n| n == field).unwrap_or(0);
            let offset = idx * 8;
            let fty = emitter
                .struct_field_types
                .get(&(sname, field.clone()))
                .cloned()
                .unwrap_or_else(|| ObsWasmTy::primitive(WasmValType::I32));
            emit_load(fty.wasm.unwrap_or(WasmValType::I32), offset, buf);
            Ok(fty)
        }
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            let branch_ty = if value_needed {
                let env_snapshot: HashMap<String, ObsWasmTy> = ctx
                    .var_slots
                    .iter()
                    .map(|(k, (_, t))| (k.clone(), t.clone()))
                    .collect();
                let tt = emitter.infer_block_ty(then_branch, &env_snapshot);
                if tt.wasm.is_some() {
                    tt
                } else if let Some(eb) = else_branch {
                    emitter.infer_block_ty(eb, &env_snapshot)
                } else {
                    ObsWasmTy::unit()
                }
            } else {
                ObsWasmTy::unit()
            };

            let cty = compile_expr(cond, true, Some(WasmValType::I32), ctx, emitter, buf)?;
            if cty.wasm != Some(WasmValType::I32) {
                return Err(WasmError::Codegen("if condition must be bool/i32".into()));
            }
            buf.push(0x04);
            buf.push(branch_ty.wasm.map(|w| w.byte()).unwrap_or(0x40));
            ctx.block_depth += 1;

            let then_needs = value_needed && branch_ty.wasm.is_some();
            compile_block(then_branch, then_needs, ctx, emitter, buf)?;
            if let Some(eb) = else_branch {
                buf.push(0x05);
                compile_block(eb, then_needs, ctx, emitter, buf)?;
            } else if then_needs {
                buf.push(0x05);
                buf.push(0x00);
            }
            buf.push(0x0B);
            ctx.block_depth -= 1;
            Ok(if value_needed {
                branch_ty
            } else {
                ObsWasmTy::unit()
            })
        }
        ExprKind::Match { target, arms } => {
            compile_match(target, arms, value_needed, ctx, emitter, buf)
        }
        ExprKind::Call { callee, args } => compile_call(callee, args, ctx, emitter, buf),
        ExprKind::Block(b) => compile_block(b, value_needed, ctx, emitter, buf),
        other => Err(WasmError::UnsupportedExpression(format!("{:?}", other))),
    }
}

#[allow(clippy::too_many_arguments)]
fn compile_binary(
    op: &BinaryOp,
    left: &Expr,
    right: &Expr,
    value_needed: bool,
    expected_w: Option<WasmValType>,
    ctx: &mut FnCompileCtx,
    emitter: &mut ModuleEmitter<'_>,
    buf: &mut Vec<u8>,
) -> Result<ObsWasmTy, WasmError> {
    match op {
        BinaryOp::Assign
        | BinaryOp::AddAssign
        | BinaryOp::SubAssign
        | BinaryOp::MulAssign
        | BinaryOp::DivAssign
        | BinaryOp::RemAssign => {
            let compound = match op {
                BinaryOp::Assign => None,
                BinaryOp::AddAssign => Some(BinaryOp::Add),
                BinaryOp::SubAssign => Some(BinaryOp::Sub),
                BinaryOp::MulAssign => Some(BinaryOp::Mul),
                BinaryOp::DivAssign => Some(BinaryOp::Div),
                BinaryOp::RemAssign => Some(BinaryOp::Rem),
                _ => None,
            };
            match &left.kind {
                ExprKind::Ident(name) => {
                    let (slot, lty) = ctx.var_slots.get(name).cloned().ok_or_else(|| {
                        WasmError::UnsupportedExpression(format!(
                            "assignment to unbound variable '{}'",
                            name
                        ))
                    })?;
                    let lw = lty.wasm.unwrap_or(WasmValType::I32);
                    if let Some(bin_op) = compound {
                        buf.push(0x20);
                        buf.extend(encode_u_leb128(slot as usize));
                        let rty = compile_expr(right, true, Some(lw), ctx, emitter, buf)?;
                        if lty.is_str {
                            if bin_op == BinaryOp::Add && rty.is_str {
                                buf.push(0x10);
                                buf.extend(encode_u_leb128(emitter.str_concat_fn_idx as usize));
                            } else {
                                return Err(WasmError::UnsupportedExpression(format!(
                                    "unsupported strand compound assignment {:?} in Wasm",
                                    op
                                )));
                            }
                        } else {
                            if rty.is_str || rty.wasm != lty.wasm {
                                return Err(WasmError::Codegen(format!(
                                    "mismatched Wasm assignment operand types {:?} and {:?}",
                                    lty.wasm, rty.wasm
                                )));
                            }
                            emit_numeric_binop(&bin_op, lw, buf)?;
                        }
                    } else {
                        compile_expr(right, true, Some(lw), ctx, emitter, buf)?;
                    }
                    if value_needed {
                        buf.push(0x22); // local.tee
                        buf.extend(encode_u_leb128(slot as usize));
                        Ok(lty)
                    } else {
                        buf.push(0x21); // local.set
                        buf.extend(encode_u_leb128(slot as usize));
                        Ok(ObsWasmTy::unit())
                    }
                }
                ExprKind::MemberAccess { target, field } => {
                    let tty =
                        compile_expr(target, true, Some(WasmValType::I32), ctx, emitter, buf)?;
                    let sname = tty
                        .struct_name
                        .as_deref()
                        .and_then(|s| emitter.resolve_struct_key(s))
                        .unwrap_or_default();
                    let layout = emitter
                        .struct_layouts
                        .get(&sname)
                        .cloned()
                        .unwrap_or_default();
                    let idx = layout.iter().position(|n| n == field).unwrap_or(0);
                    let offset = idx * 8;
                    let fty = emitter
                        .struct_field_types
                        .get(&(sname, field.clone()))
                        .cloned()
                        .unwrap_or_else(|| ObsWasmTy::primitive(WasmValType::I32));
                    let fw = fty.wasm.unwrap_or(WasmValType::I32);
                    let ptr_slot = ctx.alloc_temp(WasmValType::I32);
                    buf.push(0x22);
                    buf.extend(encode_u_leb128(ptr_slot as usize));
                    if let Some(bin_op) = compound {
                        buf.push(0x20);
                        buf.extend(encode_u_leb128(ptr_slot as usize));
                        emit_load(fw, offset, buf);
                        compile_expr(right, true, Some(fw), ctx, emitter, buf)?;
                        emit_numeric_binop(&bin_op, fw, buf)?;
                    } else {
                        compile_expr(right, true, Some(fw), ctx, emitter, buf)?;
                    }
                    let val_slot = ctx.alloc_temp(fw);
                    buf.push(0x21);
                    buf.extend(encode_u_leb128(val_slot as usize));
                    buf.push(0x20);
                    buf.extend(encode_u_leb128(ptr_slot as usize));
                    buf.push(0x20);
                    buf.extend(encode_u_leb128(val_slot as usize));
                    emit_store(fw, offset, buf);
                    if value_needed {
                        buf.push(0x20);
                        buf.extend(encode_u_leb128(val_slot as usize));
                        Ok(fty)
                    } else {
                        Ok(ObsWasmTy::unit())
                    }
                }
                _ => Err(WasmError::UnsupportedExpression(
                    "unsupported assignment target in Wasm".into(),
                )),
            }
        }
        BinaryOp::And => {
            compile_expr(left, true, Some(WasmValType::I32), ctx, emitter, buf)?;
            buf.push(0x04);
            buf.push(0x7F); // i32
            ctx.block_depth += 1;
            compile_expr(right, true, Some(WasmValType::I32), ctx, emitter, buf)?;
            buf.push(0x05);
            buf.push(0x41);
            buf.extend(encode_i_leb128(0));
            buf.push(0x0B);
            ctx.block_depth -= 1;
            Ok(ObsWasmTy::primitive(WasmValType::I32))
        }
        BinaryOp::Or => {
            compile_expr(left, true, Some(WasmValType::I32), ctx, emitter, buf)?;
            buf.push(0x04);
            buf.push(0x7F); // i32
            ctx.block_depth += 1;
            buf.push(0x41);
            buf.extend(encode_i_leb128(1));
            buf.push(0x05);
            compile_expr(right, true, Some(WasmValType::I32), ctx, emitter, buf)?;
            buf.push(0x0B);
            ctx.block_depth -= 1;
            Ok(ObsWasmTy::primitive(WasmValType::I32))
        }
        _ => {
            let left_expected = if expected_w.is_some() && !is_unsuffixed_numeric_literal(left) {
                expected_w
            } else if is_unsuffixed_numeric_literal(left) {
                let env_snap: HashMap<String, ObsWasmTy> = ctx
                    .var_slots
                    .iter()
                    .map(|(k, (_, t))| (k.clone(), t.clone()))
                    .collect();
                let rt = emitter.infer_expr_ty(right, &env_snap);
                rt.wasm.or(expected_w)
            } else {
                expected_w
            };
            let lty = compile_expr(left, true, left_expected, ctx, emitter, buf)?;
            let lw = lty.wasm.unwrap_or(WasmValType::I32);
            let rty = compile_expr(right, true, Some(lw), ctx, emitter, buf)?;
            if lty.is_str && rty.is_str {
                return match op {
                    BinaryOp::Eq | BinaryOp::NotEq => {
                        buf.push(0x10);
                        buf.extend(encode_u_leb128(emitter.str_eq_fn_idx as usize));
                        if matches!(op, BinaryOp::NotEq) {
                            buf.push(0x45); // i32.eqz
                        }
                        Ok(ObsWasmTy::primitive(WasmValType::I32))
                    }
                    BinaryOp::Add => {
                        buf.push(0x10);
                        buf.extend(encode_u_leb128(emitter.str_concat_fn_idx as usize));
                        Ok(ObsWasmTy::strand())
                    }
                    _ => Err(WasmError::UnsupportedExpression(format!(
                        "unsupported strand binary op {:?} in Wasm",
                        op
                    ))),
                };
            }
            if lty.is_str != rty.is_str || lty.wasm != rty.wasm {
                return Err(WasmError::Codegen(format!(
                    "mismatched Wasm operand types {:?} and {:?} for {:?}",
                    lty.wasm, rty.wasm, op
                )));
            }
            let op_w = lty.wasm.unwrap_or(WasmValType::I32);
            emit_numeric_binop(op, op_w, buf)?;
            match op {
                BinaryOp::Eq
                | BinaryOp::NotEq
                | BinaryOp::Lt
                | BinaryOp::LtEq
                | BinaryOp::Gt
                | BinaryOp::GtEq => Ok(ObsWasmTy::primitive(WasmValType::I32)),
                _ => Ok(lty),
            }
        }
    }
}

fn emit_numeric_binop(op: &BinaryOp, w: WasmValType, buf: &mut Vec<u8>) -> Result<(), WasmError> {
    let opcode = match (w, op) {
        (WasmValType::I32, BinaryOp::Add) => 0x6A,
        (WasmValType::I32, BinaryOp::Sub) => 0x6B,
        (WasmValType::I32, BinaryOp::Mul) => 0x6C,
        (WasmValType::I32, BinaryOp::Div) => 0x6D,
        (WasmValType::I32, BinaryOp::Rem) => 0x6F,
        (WasmValType::I32, BinaryOp::BitAnd) => 0x71,
        (WasmValType::I32, BinaryOp::BitOr) => 0x72,
        (WasmValType::I32, BinaryOp::BitXor) => 0x73,
        (WasmValType::I32, BinaryOp::Shl) => 0x74,
        (WasmValType::I32, BinaryOp::Eq) => 0x46,
        (WasmValType::I32, BinaryOp::NotEq) => 0x47,
        (WasmValType::I32, BinaryOp::Lt) => 0x48,
        (WasmValType::I32, BinaryOp::Gt) => 0x4A,
        (WasmValType::I32, BinaryOp::LtEq) => 0x4C,
        (WasmValType::I32, BinaryOp::GtEq) => 0x4E,

        (WasmValType::I64, BinaryOp::Add) => 0x7C,
        (WasmValType::I64, BinaryOp::Sub) => 0x7D,
        (WasmValType::I64, BinaryOp::Mul) => 0x7E,
        (WasmValType::I64, BinaryOp::Div) => 0x7F,
        (WasmValType::I64, BinaryOp::Rem) => 0x81,
        (WasmValType::I64, BinaryOp::BitAnd) => 0x83,
        (WasmValType::I64, BinaryOp::BitOr) => 0x84,
        (WasmValType::I64, BinaryOp::BitXor) => 0x85,
        (WasmValType::I64, BinaryOp::Shl) => 0x86,
        (WasmValType::I64, BinaryOp::Eq) => 0x51,
        (WasmValType::I64, BinaryOp::NotEq) => 0x52,
        (WasmValType::I64, BinaryOp::Lt) => 0x53,
        (WasmValType::I64, BinaryOp::Gt) => 0x55,
        (WasmValType::I64, BinaryOp::LtEq) => 0x57,
        (WasmValType::I64, BinaryOp::GtEq) => 0x59,

        (WasmValType::F32, BinaryOp::Add) => 0x92,
        (WasmValType::F32, BinaryOp::Sub) => 0x93,
        (WasmValType::F32, BinaryOp::Mul) => 0x94,
        (WasmValType::F32, BinaryOp::Div) => 0x95,
        (WasmValType::F32, BinaryOp::Eq) => 0x5B,
        (WasmValType::F32, BinaryOp::NotEq) => 0x5C,
        (WasmValType::F32, BinaryOp::Lt) => 0x5D,
        (WasmValType::F32, BinaryOp::Gt) => 0x5E,
        (WasmValType::F32, BinaryOp::LtEq) => 0x5F,
        (WasmValType::F32, BinaryOp::GtEq) => 0x60,

        (WasmValType::F64, BinaryOp::Add) => 0xA0,
        (WasmValType::F64, BinaryOp::Sub) => 0xA1,
        (WasmValType::F64, BinaryOp::Mul) => 0xA2,
        (WasmValType::F64, BinaryOp::Div) => 0xA3,
        (WasmValType::F64, BinaryOp::Eq) => 0x61,
        (WasmValType::F64, BinaryOp::NotEq) => 0x62,
        (WasmValType::F64, BinaryOp::Lt) => 0x63,
        (WasmValType::F64, BinaryOp::Gt) => 0x64,
        (WasmValType::F64, BinaryOp::LtEq) => 0x65,
        (WasmValType::F64, BinaryOp::GtEq) => 0x66,

        _ => {
            return Err(WasmError::UnsupportedExpression(format!(
                "unsupported binary op {:?} for {:?}",
                op, w
            )));
        }
    };
    buf.push(opcode);
    Ok(())
}

fn emit_load(w: WasmValType, offset: usize, buf: &mut Vec<u8>) {
    let (op, align) = match w {
        WasmValType::I32 => (0x28, 2),
        WasmValType::I64 => (0x29, 3),
        WasmValType::F32 => (0x2A, 2),
        WasmValType::F64 => (0x2B, 3),
    };
    buf.push(op);
    buf.extend(encode_u_leb128(align));
    buf.extend(encode_u_leb128(offset));
}

fn emit_store(w: WasmValType, offset: usize, buf: &mut Vec<u8>) {
    let (op, align) = match w {
        WasmValType::I32 => (0x36, 2),
        WasmValType::I64 => (0x37, 3),
        WasmValType::F32 => (0x38, 2),
        WasmValType::F64 => (0x39, 3),
    };
    buf.push(op);
    buf.extend(encode_u_leb128(align));
    buf.extend(encode_u_leb128(offset));
}

fn compile_match(
    target: &Expr,
    arms: &[MatchArm],
    value_needed: bool,
    ctx: &mut FnCompileCtx,
    emitter: &mut ModuleEmitter<'_>,
    buf: &mut Vec<u8>,
) -> Result<ObsWasmTy, WasmError> {
    let tty = compile_expr(target, true, None, ctx, emitter, buf)?;
    let tw = tty.wasm.unwrap_or(WasmValType::I32);
    let t_slot = ctx.alloc_temp(tw);
    buf.push(0x21);
    buf.extend(encode_u_leb128(t_slot as usize));

    let res_ty = if value_needed {
        let env_snapshot: HashMap<String, ObsWasmTy> = ctx
            .var_slots
            .iter()
            .map(|(k, (_, t))| (k.clone(), t.clone()))
            .collect();
        let mut found = ObsWasmTy::unit();
        for arm in arms {
            let mut arm_env = env_snapshot.clone();
            emitter.bind_pattern_env(&arm.pattern, &tty, &mut arm_env);
            let bt = emitter.infer_expr_ty(&arm.body, &arm_env);
            if bt.wasm.is_some() {
                found = bt;
                break;
            }
        }
        found
    } else {
        ObsWasmTy::unit()
    };

    let res_bt = res_ty.wasm.map(|w| w.byte()).unwrap_or(0x40);
    buf.push(0x02); // outer block
    buf.push(res_bt);
    ctx.block_depth += 1;
    let end_depth = ctx.block_depth;

    for arm in arms {
        buf.push(0x02); // arm block (empty)
        buf.push(0x40);
        ctx.block_depth += 1;

        let saved_vars = ctx.var_slots.clone();
        match &arm.pattern.kind {
            ExprKind::Ident(name) if name == "_" => {}
            ExprKind::Ident(name) => {
                if let Some(slot) = ctx.alloc_local(name.clone(), tty.clone()) {
                    buf.push(0x20);
                    buf.extend(encode_u_leb128(t_slot as usize));
                    buf.push(0x21);
                    buf.extend(encode_u_leb128(slot as usize));
                }
            }
            ExprKind::Int { raw, .. } => {
                let v = parse_int_literal(raw);
                buf.push(0x20);
                buf.extend(encode_u_leb128(t_slot as usize));
                if tw == WasmValType::I64 {
                    buf.push(0x42);
                    buf.extend(encode_i_leb128(v));
                    buf.push(0x52); // i64.ne
                } else {
                    buf.push(0x41);
                    buf.extend(encode_i_leb128((v as i32) as i64));
                    buf.push(0x47); // i32.ne
                }
                buf.push(0x0D);
                buf.extend(encode_u_leb128(0));
            }
            ExprKind::Bool(b) => {
                buf.push(0x20);
                buf.extend(encode_u_leb128(t_slot as usize));
                buf.push(0x41);
                buf.extend(encode_i_leb128(if *b { 1 } else { 0 }));
                buf.push(0x47);
                buf.push(0x0D);
                buf.extend(encode_u_leb128(0));
            }
            ExprKind::Path(segs) if segs.len() >= 2 => {
                let ename = emitter
                    .resolve_enum_key(&segs[segs.len() - 2])
                    .unwrap_or_else(|| segs[segs.len() - 2].clone());
                let vname = &segs[segs.len() - 1];
                let (tag, _) = emitter
                    .enum_variants
                    .get(&(ename, vname.clone()))
                    .copied()
                    .unwrap_or((0, 0));
                buf.push(0x20);
                buf.extend(encode_u_leb128(t_slot as usize));
                emit_load(WasmValType::I32, 0, buf);
                buf.push(0x41);
                buf.extend(encode_i_leb128(tag as i64));
                buf.push(0x47); // i32.ne
                buf.push(0x0D);
                buf.extend(encode_u_leb128(0));
            }
            ExprKind::Call { callee, args } => {
                if let ExprKind::Path(segs) = &callee.kind
                    && segs.len() >= 2
                {
                    let ename = emitter
                        .resolve_enum_key(&segs[segs.len() - 2])
                        .unwrap_or_else(|| segs[segs.len() - 2].clone());
                    let vname = &segs[segs.len() - 1];
                    let (tag, _) = emitter
                        .enum_variants
                        .get(&(ename.clone(), vname.clone()))
                        .copied()
                        .unwrap_or((0, args.len()));
                    buf.push(0x20);
                    buf.extend(encode_u_leb128(t_slot as usize));
                    emit_load(WasmValType::I32, 0, buf);
                    buf.push(0x41);
                    buf.extend(encode_i_leb128(tag as i64));
                    buf.push(0x47);
                    buf.push(0x0D);
                    buf.extend(encode_u_leb128(0));

                    for (idx, pat_arg) in args.iter().enumerate() {
                        if let ExprKind::Ident(v) = &pat_arg.kind
                            && v != "_"
                        {
                            let pty = emitter
                                .enum_variant_payload_tys
                                .get(&(ename.clone(), vname.clone(), idx))
                                .cloned()
                                .unwrap_or_else(|| ObsWasmTy::primitive(WasmValType::I32));
                            let pw = pty.wasm.unwrap_or(WasmValType::I32);
                            if let Some(slot) = ctx.alloc_local(v.clone(), pty) {
                                buf.push(0x20);
                                buf.extend(encode_u_leb128(t_slot as usize));
                                emit_load(pw, (1 + idx) * 8, buf);
                                buf.push(0x21);
                                buf.extend(encode_u_leb128(slot as usize));
                            }
                        }
                    }
                }
            }
            _ => {
                return Err(WasmError::UnsupportedExpression(format!(
                    "unsupported match pattern in Wasm: {:?}",
                    arm.pattern
                )));
            }
        }

        let arm_needs = value_needed && res_ty.wasm.is_some();
        let body_ty = compile_expr(&arm.body, arm_needs, res_ty.wasm, ctx, emitter, buf)?;
        if !arm_needs && body_ty.wasm.is_some() {
            buf.push(0x1A);
        }
        ctx.var_slots = saved_vars;

        buf.push(0x0C); // br out of match block
        buf.extend(encode_u_leb128(ctx.block_depth - end_depth));

        buf.push(0x0B); // end arm block
        ctx.block_depth -= 1;
    }

    buf.push(0x00); // unreachable if no arm matched
    buf.push(0x0B); // end outer match block
    ctx.block_depth -= 1;
    Ok(if value_needed {
        res_ty
    } else {
        ObsWasmTy::unit()
    })
}

fn compile_call(
    callee: &Expr,
    args: &[Expr],
    ctx: &mut FnCompileCtx,
    emitter: &mut ModuleEmitter<'_>,
    buf: &mut Vec<u8>,
) -> Result<ObsWasmTy, WasmError> {
    if let ExprKind::Path(segs) = &callee.kind
        && segs.len() >= 2
    {
        let ename = emitter
            .resolve_enum_key(&segs[segs.len() - 2])
            .unwrap_or_else(|| segs[segs.len() - 2].clone());
        let vname = &segs[segs.len() - 1];
        let (tag, _) = emitter
            .enum_variants
            .get(&(ename.clone(), vname.clone()))
            .copied()
            .unwrap_or((0, args.len()));
        let size = ((1 + args.len()) * 8) as i64;
        buf.push(0x41);
        buf.extend(encode_i_leb128(size));
        buf.push(0x10);
        buf.extend(encode_u_leb128(emitter.alloc_fn_idx as usize));
        let ptr_slot = ctx.alloc_temp(WasmValType::I32);
        buf.push(0x22);
        buf.extend(encode_u_leb128(ptr_slot as usize));
        buf.push(0x41);
        buf.extend(encode_i_leb128(tag as i64));
        emit_store(WasmValType::I32, 0, buf);
        for (idx, a) in args.iter().enumerate() {
            buf.push(0x20);
            buf.extend(encode_u_leb128(ptr_slot as usize));
            let expected_p = emitter
                .enum_variant_payload_tys
                .get(&(ename.clone(), vname.clone(), idx))
                .and_then(|t| t.wasm);
            let aty = compile_expr(a, true, expected_p, ctx, emitter, buf)?;
            emit_store(aty.wasm.unwrap_or(WasmValType::I32), (1 + idx) * 8, buf);
        }
        buf.push(0x20);
        buf.extend(encode_u_leb128(ptr_slot as usize));
        return Ok(ObsWasmTy::of_enum(ename));
    }

    let name = match &callee.kind {
        ExprKind::Ident(n) => n.as_str(),
        _ => {
            return Err(WasmError::UnsupportedExpression(format!(
                "unsupported call callee {:?} in Wasm",
                callee
            )));
        }
    };

    match name {
        "str_len" => {
            if let Some(arg) = args.first() {
                compile_expr(arg, true, Some(WasmValType::I64), ctx, emitter, buf)?;
                buf.push(0xA7); // i32.wrap_i64 (low 32 bits = len)
            } else {
                buf.push(0x41);
                buf.extend(encode_i_leb128(0));
            }
            Ok(ObsWasmTy::primitive(WasmValType::I32))
        }
        "guard" | "lament" => {
            if let Some(cond) = args.first() {
                compile_expr(cond, true, Some(WasmValType::I32), ctx, emitter, buf)?;
                buf.push(0x45); // i32.eqz
                buf.push(0x04);
                buf.push(0x40);
                buf.push(0x00); // unreachable
                buf.push(0x0B);
            }
            for a in args.iter().skip(1) {
                let t = compile_expr(a, false, None, ctx, emitter, buf)?;
                if t.wasm.is_some() {
                    buf.push(0x1A);
                }
            }
            Ok(ObsWasmTy::unit())
        }
        "scrub" | "lethes" => {
            for a in args {
                let t = compile_expr(a, false, None, ctx, emitter, buf)?;
                if t.wasm.is_some() {
                    buf.push(0x1A);
                }
            }
            buf.push(0x41);
            buf.extend(encode_i_leb128(0));
            Ok(ObsWasmTy::primitive(WasmValType::I32))
        }
        "nyx" => {
            buf.push(0x41);
            buf.extend(encode_i_leb128(1337));
            Ok(ObsWasmTy::primitive(WasmValType::I32))
        }
        "cycles" | "pain" | "cpu.cycles" => {
            buf.push(0x41);
            buf.extend(encode_i_leb128(1));
            Ok(ObsWasmTy::primitive(WasmValType::I32))
        }
        "reclaim" | "ash" | "mem.reclaim" | "tears" | "leaks" | "mem.leaks" | "sin" | "lost" => {
            for a in args {
                let t = compile_expr(a, false, None, ctx, emitter, buf)?;
                if t.wasm.is_some() {
                    buf.push(0x1A);
                }
            }
            buf.push(0x41);
            buf.extend(encode_i_leb128(0));
            Ok(ObsWasmTy::primitive(WasmValType::I32))
        }
        "achlys" | "acheron" | "erebus" | "cocytus" | "elegy" | "noir" | "wept" => {
            for a in args {
                let t = compile_expr(a, false, None, ctx, emitter, buf)?;
                if t.wasm.is_some() {
                    buf.push(0x1A);
                }
            }
            let packed = emitter.intern_packed_string("achlys#0");
            buf.push(0x42);
            buf.extend(encode_i_leb128(packed));
            Ok(ObsWasmTy::strand())
        }
        "io_println" | "io_print" | "io_eprintln" => {
            for a in args {
                let t = compile_expr(a, false, None, ctx, emitter, buf)?;
                if t.wasm.is_some() {
                    buf.push(0x1A);
                }
            }
            Ok(ObsWasmTy::unit())
        }
        _ => {
            let sig = emitter.fn_sigs.get(name).cloned().ok_or_else(|| {
                WasmError::UnsupportedExpression(format!("unknown call target '{}' in Wasm", name))
            })?;
            for (idx, a) in args.iter().enumerate() {
                let exp_w = sig.params.get(idx).and_then(|p| p.wasm);
                compile_expr(a, true, exp_w, ctx, emitter, buf)?;
            }
            buf.push(0x10);
            buf.extend(encode_u_leb128(sig.fn_idx as usize));
            Ok(sig.ret)
        }
    }
}

fn build_obs_alloc_body() -> Vec<u8> {
    // Signature: (len: i32 [local 0]) -> i32
    // Locals: 1=aligned(i32), 2=old_ptr(i32), 3=new_ptr(i32), 4=cur_bytes(i32)
    let mut b = Vec::new();
    // 1 local declaration group: (4, i32)
    b.extend(encode_u_leb128(1));
    b.extend(encode_u_leb128(4));
    b.push(WasmValType::I32.byte());

    // if len < 0 { unreachable }
    b.extend([0x20, 0x00, 0x41, 0x00, 0x48, 0x04, 0x40, 0x00, 0x0B]);

    // aligned = (len + 15) & -16
    b.extend([0x20, 0x00]);
    b.push(0x41);
    b.extend(encode_i_leb128(15));
    b.push(0x6A);
    b.push(0x41);
    b.extend(encode_i_leb128(-16));
    b.push(0x71);
    b.extend([0x21, 0x01]);

    // if aligned <u len { unreachable } (32-bit align wraparound guard)
    b.extend([0x20, 0x01, 0x20, 0x00, 0x49, 0x04, 0x40, 0x00, 0x0B]);

    // old_ptr = global.get 0
    b.extend([0x23, 0x00, 0x21, 0x02]);
    // new_ptr = old_ptr + aligned
    b.extend([0x20, 0x02, 0x20, 0x01, 0x6A, 0x21, 0x03]);
    // if new_ptr <u old_ptr { unreachable } (32-bit pointer wraparound guard)
    b.extend([0x20, 0x03, 0x20, 0x02, 0x49, 0x04, 0x40, 0x00, 0x0B]);

    // cur_bytes = memory.size 0 << 16
    b.extend([0x3F, 0x00, 0x41, 0x10, 0x74, 0x21, 0x04]);

    // if new_ptr >u cur_bytes
    b.extend([0x20, 0x03, 0x20, 0x04, 0x4B, 0x04, 0x40]);
    // needed_pages = (((new_ptr - cur_bytes) - 1) >>u 16) + 1  (overflow-safe for any diff >= 1)
    b.extend([0x20, 0x03, 0x20, 0x04, 0x6B]);
    b.push(0x41);
    b.extend(encode_i_leb128(1));
    b.push(0x6B); // - 1
    b.push(0x41);
    b.extend(encode_i_leb128(16));
    b.push(0x76); // >>u 16
    b.push(0x41);
    b.extend(encode_i_leb128(1));
    b.push(0x6A); // + 1
    b.extend([0x40, 0x00]); // memory.grow 0
    b.push(0x41);
    b.extend(encode_i_leb128(-1));
    b.extend([0x46, 0x04, 0x40, 0x00, 0x0B]); // if == -1 unreachable
    b.push(0x0B); // end if

    // global.set 0 (new_ptr)
    b.extend([0x20, 0x03, 0x24, 0x00]);
    // return old_ptr
    b.extend([0x20, 0x02, 0x0B]);
    b
}

fn build_str_eq_body() -> Vec<u8> {
    // Signature: (a: i64 [local 0], b: i64 [local 1]) -> i32
    // Locals: 2=len_a(i32), 3=ptr_a(i32), 4=ptr_b(i32), 5=i(i32)
    let mut b = Vec::new();
    b.extend(encode_u_leb128(1));
    b.extend(encode_u_leb128(4));
    b.push(WasmValType::I32.byte());

    // len_a = i32.wrap_i64(a); if len_a != i32.wrap_i64(b) { return 0; }
    b.extend([0x20, 0x00, 0xA7, 0x22, 0x02]);
    b.extend([0x20, 0x01, 0xA7, 0x47, 0x04, 0x40, 0x41, 0x00, 0x0F, 0x0B]);

    // ptr_a = i32.wrap_i64(a >> 32)
    b.extend([0x20, 0x00, 0x42, 0x20, 0x88, 0xA7, 0x21, 0x03]);
    // ptr_b = i32.wrap_i64(b >> 32)
    b.extend([0x20, 0x01, 0x42, 0x20, 0x88, 0xA7, 0x21, 0x04]);
    // i = 0
    b.extend([0x41, 0x00, 0x21, 0x05]);

    // block { loop { if i >= len_a break; if mem[ptr_a+i] != mem[ptr_b+i] return 0; i+=1; br 0; } }
    b.extend([0x02, 0x40, 0x03, 0x40]);
    b.extend([0x20, 0x05, 0x20, 0x02, 0x4E, 0x0D, 0x01]);
    b.extend([0x20, 0x03, 0x20, 0x05, 0x6A, 0x2D, 0x00, 0x00]); // i32.load8_u
    b.extend([0x20, 0x04, 0x20, 0x05, 0x6A, 0x2D, 0x00, 0x00]); // i32.load8_u
    b.extend([0x47, 0x04, 0x40, 0x41, 0x00, 0x0F, 0x0B]);
    b.extend([0x20, 0x05, 0x41, 0x01, 0x6A, 0x21, 0x05]);
    b.extend([0x0C, 0x00, 0x0B, 0x0B]);

    b.extend([0x41, 0x01, 0x0B]);
    b
}

fn build_str_concat_body() -> Vec<u8> {
    // Signature: (a: i64 [local 0], b: i64 [local 1]) -> i64
    // Locals: 2=len_a, 3=len_b, 4=total_len, 5=out_ptr, 6=ptr_a, 7=ptr_b, 8=i (all i32)
    let mut b = Vec::new();
    b.extend(encode_u_leb128(1));
    b.extend(encode_u_leb128(7));
    b.push(WasmValType::I32.byte());

    // len_a = i32.wrap_i64(a); len_b = i32.wrap_i64(b)
    b.extend([0x20, 0x00, 0xA7, 0x21, 0x02]);
    b.extend([0x20, 0x01, 0xA7, 0x21, 0x03]);
    // total_len = len_a + len_b; if total_len <u len_a { unreachable }
    b.extend([0x20, 0x02, 0x20, 0x03, 0x6A, 0x22, 0x04]);
    b.extend([0x20, 0x02, 0x49, 0x04, 0x40, 0x00, 0x0B]);
    // if (total_len + 1) <u total_len { unreachable }
    b.extend([0x20, 0x04, 0x41, 0x01, 0x6A, 0x20, 0x04, 0x49, 0x04, 0x40, 0x00, 0x0B]);
    // out_ptr = __obs_alloc(total_len + 1)
    b.extend([0x20, 0x04, 0x41, 0x01, 0x6A, 0x10, 0x00, 0x21, 0x05]);

    // ptr_a = i32.wrap_i64(a >> 32); ptr_b = i32.wrap_i64(b >> 32)
    b.extend([0x20, 0x00, 0x42, 0x20, 0x88, 0xA7, 0x21, 0x06]);
    b.extend([0x20, 0x01, 0x42, 0x20, 0x88, 0xA7, 0x21, 0x07]);

    // copy a: i = 0; loop { if i >=u len_a break; mem[out_ptr + i] = mem[ptr_a + i]; i += 1; }
    b.extend([0x41, 0x00, 0x21, 0x08]);
    b.extend([0x02, 0x40, 0x03, 0x40]);
    b.extend([0x20, 0x08, 0x20, 0x02, 0x4F, 0x0D, 0x01]);
    b.extend([0x20, 0x05, 0x20, 0x08, 0x6A]);
    b.extend([0x20, 0x06, 0x20, 0x08, 0x6A, 0x2D, 0x00, 0x00]);
    b.extend([0x3A, 0x00, 0x00]);
    b.extend([0x20, 0x08, 0x41, 0x01, 0x6A, 0x21, 0x08]);
    b.extend([0x0C, 0x00, 0x0B, 0x0B]);

    // copy b: i = 0; loop { if i >=u len_b break; mem[out_ptr + len_a + i] = mem[ptr_b + i]; i += 1; }
    b.extend([0x41, 0x00, 0x21, 0x08]);
    b.extend([0x02, 0x40, 0x03, 0x40]);
    b.extend([0x20, 0x08, 0x20, 0x03, 0x4F, 0x0D, 0x01]);
    b.extend([0x20, 0x05, 0x20, 0x02, 0x6A, 0x20, 0x08, 0x6A]);
    b.extend([0x20, 0x07, 0x20, 0x08, 0x6A, 0x2D, 0x00, 0x00]);
    b.extend([0x3A, 0x00, 0x00]);
    b.extend([0x20, 0x08, 0x41, 0x01, 0x6A, 0x21, 0x08]);
    b.extend([0x0C, 0x00, 0x0B, 0x0B]);

    // NUL terminator + return (out_ptr << 32) | total_len
    b.extend([0x20, 0x05, 0x20, 0x04, 0x6A, 0x41, 0x00, 0x3A, 0x00, 0x00]);
    b.extend([0x20, 0x05, 0xAD, 0x42, 0x20, 0x86, 0x20, 0x04, 0xAD, 0x84, 0x0B]);
    b
}

fn build_pandora_run_body(
    target_fn_idx: u32,
    takes_str: bool,
    returns_str: bool,
    has_ret: bool,
) -> Vec<u8> {
    // Signature: (ptr: i32 [local 0], len: i32 [local 1]) -> i64
    let mut b = Vec::new();
    b.extend(encode_u_leb128(0));
    if takes_str {
        b.extend([0x20, 0x00, 0xAD]); // i64.extend_i32_u(ptr)
        b.extend([0x42, 0x20, 0x86]); // i64.const 32; i64.shl
        b.extend([0x20, 0x01, 0xAD, 0x84]); // i64.extend_i32_u(len); i64.or
    }
    b.push(0x10);
    b.extend(encode_u_leb128(target_fn_idx as usize));
    if !returns_str {
        if has_ret {
            b.push(0x1A); // drop non-strand return value
        }
        b.push(0x42);
        b.extend(encode_i_leb128(0));
    }
    b.push(0x0B);
    b
}

pub fn emit_wasm(program: &TypedProgram) -> Result<Vec<u8>, WasmError> {
    emit_wasm_with_abi(program, WasmAbi::Default)
}

pub fn emit_wasm_with_abi(program: &TypedProgram, abi: WasmAbi) -> Result<Vec<u8>, WasmError> {
    let default_entry_idx = program
        .functions
        .iter()
        .position(|f| matches!(f.name.as_str(), "main" | "nexus" | "apex"));

    let pandora_target = if abi == WasmAbi::Pandora {
        let p_idx = program
            .functions
            .iter()
            .position(|f| f.name == "pandora_entry")
            .or(default_entry_idx)
            .ok_or(WasmError::NoMainFunction)?;
        let f = &program.functions[p_idx];
        let is_pandora_named = f.name == "pandora_entry";
        let takes_str = f.params.len() == 1
            && matches!(
                &f.params[0].ty,
                Type::Named(n) if matches!(n.as_str(), "strand" | "String" | "string" | "hunk" | "still")
            );
        if is_pandora_named && !takes_str {
            return Err(WasmError::Codegen(
                "pandora_entry must accept exactly 1 strand parameter".into(),
            ));
        }
        if !is_pandora_named && !f.params.is_empty() && !takes_str {
            return Err(WasmError::Codegen(
                "Pandora ABI entry function must accept 0 parameters or 1 strand parameter".into(),
            ));
        }
        let returns_str = matches!(f.ret_type, SemType::Str);
        let has_ret = !matches!(f.ret_type, SemType::Unit | SemType::Never);
        Some((p_idx, takes_str, returns_str, has_ret))
    } else {
        if default_entry_idx.is_none() {
            return Err(WasmError::NoMainFunction);
        }
        None
    };

    const USER_FN_BASE: u32 = 3; // 0 = __obs_alloc, 1 = __obs_str_eq, 2 = __obs_str_concat
    let mut emitter = ModuleEmitter::new(program, USER_FN_BASE);

    // Compile all functions first so string literals are interned before Global/Data sections.
    let mut fn_bodies: Vec<Vec<u8>> = Vec::with_capacity(3 + program.functions.len() + 1);
    fn_bodies.push(build_obs_alloc_body());
    fn_bodies.push(build_str_eq_body());
    fn_bodies.push(build_str_concat_body());
    for func in &program.functions {
        fn_bodies.push(compile_function_body(func, &mut emitter)?);
    }
    if let Some((p_idx, takes_str, returns_str, has_ret)) = pandora_target {
        let target_wasm_idx = USER_FN_BASE + p_idx as u32;
        fn_bodies.push(build_pandora_run_body(
            target_wasm_idx,
            takes_str,
            returns_str,
            has_ret,
        ));
    }

    // Deduplicate function signatures -> Section 1 (Type)
    let mut sigs: Vec<(Vec<WasmValType>, Option<WasmValType>)> = Vec::new();
    let mut sig_map: HashMap<(Vec<WasmValType>, Option<WasmValType>), usize> = HashMap::new();
    let mut intern_sig = |params: Vec<WasmValType>, ret: Option<WasmValType>| -> usize {
        let key = (params, ret);
        if let Some(&idx) = sig_map.get(&key) {
            return idx;
        }
        let idx = sigs.len();
        sigs.push(key.clone());
        sig_map.insert(key, idx);
        idx
    };

    let mut fn_type_indices: Vec<usize> = Vec::with_capacity(fn_bodies.len());
    // 0: __obs_alloc: (i32) -> i32
    fn_type_indices.push(intern_sig(vec![WasmValType::I32], Some(WasmValType::I32)));
    // 1: __obs_str_eq: (i64, i64) -> i32
    fn_type_indices.push(intern_sig(
        vec![WasmValType::I64, WasmValType::I64],
        Some(WasmValType::I32),
    ));
    // 2: __obs_str_concat: (i64, i64) -> i64
    fn_type_indices.push(intern_sig(
        vec![WasmValType::I64, WasmValType::I64],
        Some(WasmValType::I64),
    ));
    // 3..3+N: user functions
    for func in &program.functions {
        let sig = &emitter.fn_sigs[&func.name];
        let p_w: Vec<WasmValType> = sig.params.iter().filter_map(|p| p.wasm).collect();
        let r_w = sig.ret.wasm;
        fn_type_indices.push(intern_sig(p_w, r_w));
    }
    // 3+N (Pandora): pandora_run: (i32, i32) -> i64
    if abi == WasmAbi::Pandora {
        fn_type_indices.push(intern_sig(
            vec![WasmValType::I32, WasmValType::I32],
            Some(WasmValType::I64),
        ));
    }

    let mut wasm = Vec::new();
    // Magic & Version
    wasm.extend_from_slice(&[0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00]);

    // Section 1: Type
    let mut type_payload = encode_u_leb128(sigs.len());
    for (params, ret) in &sigs {
        type_payload.push(0x60);
        type_payload.extend(encode_u_leb128(params.len()));
        for p in params {
            type_payload.push(p.byte());
        }
        if let Some(r) = ret {
            type_payload.push(0x01);
            type_payload.push(r.byte());
        } else {
            type_payload.push(0x00);
        }
    }
    wasm.extend(emit_section(1, &type_payload));

    // Section 3: Function
    let mut func_payload = encode_u_leb128(fn_type_indices.len());
    for &tidx in &fn_type_indices {
        func_payload.extend(encode_u_leb128(tidx));
    }
    wasm.extend(emit_section(3, &func_payload));

    // Section 5: Memory
    let initial_heap_ptr = align_up(DATA_BASE + emitter.data_buf.len() as u32, 16);
    let initial_pages = initial_heap_ptr.div_ceil(65536).max(4);
    let mut mem_payload = encode_u_leb128(1);
    mem_payload.push(0x00); // min only
    mem_payload.extend(encode_u_leb128(initial_pages as usize));
    wasm.extend(emit_section(5, &mem_payload));

    // Section 6: Global (__heap_ptr)
    let mut global_payload = encode_u_leb128(1);
    global_payload.push(WasmValType::I32.byte());
    global_payload.push(0x01); // mutable
    global_payload.push(0x41); // i32.const
    global_payload.extend(encode_i_leb128(initial_heap_ptr as i64));
    global_payload.push(0x0B);
    wasm.extend(emit_section(6, &global_payload));

    // Section 7: Export
    let mut exports: Vec<(String, u8, u32)> = Vec::new();
    exports.push(("memory".to_string(), 0x02, 0));
    match abi {
        WasmAbi::Default => {
            let entry_pos = default_entry_idx.expect("verified above");
            let mut has_main = false;
            for (i, func) in program.functions.iter().enumerate() {
                if func.name == "main" {
                    has_main = true;
                }
                exports.push((func.name.clone(), 0x00, USER_FN_BASE + i as u32));
            }
            if !has_main {
                exports.push(("main".to_string(), 0x00, USER_FN_BASE + entry_pos as u32));
            }
        }
        WasmAbi::Pandora => {
            exports.push(("pandora_alloc".to_string(), 0x00, 0));
            let run_idx = USER_FN_BASE + program.functions.len() as u32;
            exports.push(("pandora_run".to_string(), 0x00, run_idx));
            for (i, func) in program.functions.iter().enumerate() {
                if !matches!(func.name.as_str(), "memory" | "pandora_alloc" | "pandora_run") {
                    exports.push((func.name.clone(), 0x00, USER_FN_BASE + i as u32));
                }
            }
        }
    }
    let mut export_payload = encode_u_leb128(exports.len());
    for (name, kind, idx) in exports {
        let nb = name.as_bytes();
        export_payload.extend(encode_u_leb128(nb.len()));
        export_payload.extend_from_slice(nb);
        export_payload.push(kind);
        export_payload.extend(encode_u_leb128(idx as usize));
    }
    wasm.extend(emit_section(7, &export_payload));

    // Section 10: Code
    let mut code_payload = encode_u_leb128(fn_bodies.len());
    for body in &fn_bodies {
        code_payload.extend(encode_u_leb128(body.len()));
        code_payload.extend_from_slice(body);
    }
    wasm.extend(emit_section(10, &code_payload));

    // Section 11: Data (if non-empty)
    if !emitter.data_buf.is_empty() {
        let mut data_payload = encode_u_leb128(1);
        data_payload.push(0x00); // active segment memidx 0
        data_payload.push(0x41); // i32.const DATA_BASE
        data_payload.extend(encode_i_leb128(DATA_BASE as i64));
        data_payload.push(0x0B);
        data_payload.extend(encode_u_leb128(emitter.data_buf.len()));
        data_payload.extend_from_slice(&emitter.data_buf);
        wasm.extend(emit_section(11, &data_payload));
    }

    Ok(wasm)
}

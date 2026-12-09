use crate::token::Span;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    ModePragma {
        mode: String,
        span: Span,
    },
    Use(UseDecl),
    Const(ConstDecl),
    Function(Function),
    Actor(Actor),
    TypeDecl(TypeDecl),
    Impl(ImplBlock),
    Test(TestDecl),
}

impl Item {
    pub fn span(&self) -> Span {
        match self {
            Item::ModePragma { span, .. } => *span,
            Item::Use(u) => u.span,
            Item::Const(c) => c.span,
            Item::Function(f) => f.span,
            Item::Actor(a) => a.span,
            Item::TypeDecl(td) => match td {
                TypeDecl::Struct { span, .. }
                | TypeDecl::Enum { span, .. }
                | TypeDecl::Alias { span, .. } => *span,
            },
            Item::Impl(i) => i.span,
            Item::Test(t) => t.span,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestDecl {
    pub name: String,
    pub body: Block,
    pub doc: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UseTarget {
    FilePath(String),
    ModulePath(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UseDecl {
    pub target: UseTarget,
    pub alias: Option<String>,
    pub doc: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConstDecl {
    pub name: String,
    pub ty: Option<Type>,
    pub value: Expr,
    pub doc: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImplBlock {
    pub target: String,
    pub type_params: Vec<String>,
    pub methods: Vec<Function>,
    pub doc: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    pub name: String,
    pub type_params: Vec<String>,
    pub params: Vec<Param>,
    pub ret_type: Option<Type>,
    pub body: Block,
    pub doc: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    pub name: String,
    pub is_mut: bool,
    pub is_linear: bool,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub name: String,
    pub state: Vec<Field>,
    pub handlers: Vec<MsgHandler>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsgHandler {
    pub name: String,
    pub params: Vec<Param>,
    pub body: Option<Block>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumVariant {
    pub name: String,
    pub fields: Vec<Type>,
    pub doc: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeDecl {
    Struct {
        name: String,
        type_params: Vec<String>,
        fields: Vec<Field>,
        doc: Option<String>,
        span: Span,
    },
    Enum {
        name: String,
        type_params: Vec<String>,
        variants: Vec<EnumVariant>,
        doc: Option<String>,
        span: Span,
    },
    Alias {
        name: String,
        type_params: Vec<String>,
        ty: Type,
        doc: Option<String>,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    Named(String),
    Linear(Box<Type>),
    Generic {
        name: String,
        args: Vec<Type>,
    },
    Function {
        params: Vec<Type>,
        ret: Box<Type>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stmt {
    Let {
        name: String,
        is_mut: bool,
        ty: Option<Type>,
        value: Option<Expr>,
        span: Span,
    },
    Return {
        value: Option<Expr>,
        span: Span,
    },
    WithCap {
        cap_type: Type,
        binding: String,
        body: Block,
        span: Span,
    },
    Region {
        name: String,
        body: Block,
        span: Span,
    },
    While {
        cond: Expr,
        body: Block,
        span: Span,
    },
    For {
        var: String,
        iter: Expr,
        body: Block,
        span: Span,
    },
    Break {
        span: Span,
    },
    Continue {
        span: Span,
    },
    Expr {
        expr: Expr,
        has_semicolon: bool,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BinaryOp {
    Add,       // +
    Sub,       // -
    Mul,       // *
    Div,       // /
    Rem,       // %
    BitAnd,    // &
    BitOr,     // |
    BitXor,    // ^
    Shl,       // <<
    Eq,        // ==
    NotEq,     // !=
    Lt,        // <
    LtEq,      // <=
    Gt,        // >
    GtEq,      // >=
    And,       // &&
    Or,        // ||
    Assign,    // =
    AddAssign, // +=
    SubAssign, // -=
    MulAssign, // *=
    DivAssign, // /=
    RemAssign, // %=
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnaryOp {
    Not, // !
    Neg, // -
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

impl Expr {
    pub fn new(kind: ExprKind, span: Span) -> Self {
        Self { kind, span }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosureParam {
    pub name: String,
    pub ty: Option<Type>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExprKind {
    Ident(String),
    Path(Vec<String>),
    Int { raw: String, suffix: Option<String> },
    Float { raw: String, suffix: Option<String> },
    Str(String),
    RawStr(String),
    Bool(bool),
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    MemberAccess {
        target: Box<Expr>,
        field: String,
    },
    StructLit {
        name: String,
        fields: Vec<(String, Expr)>,
    },
    ArrayLit(Vec<Expr>),
    Index {
        target: Box<Expr>,
        index: Box<Expr>,
    },
    Range {
        start: Box<Expr>,
        end: Box<Expr>,
    },
    Closure {
        params: Vec<ClosureParam>,
        ret_type: Option<Type>,
        body: Box<Expr>,
    },
    Try(Box<Expr>),
    If {
        cond: Box<Expr>,
        then_branch: Block,
        else_branch: Option<Block>,
    },
    Match {
        target: Box<Expr>,
        arms: Vec<MatchArm>,
    },
    Spawn(Box<Expr>),
    Send {
        target: Box<Expr>,
        msg: Box<Expr>,
        target_actor: Option<String>,
    },
    Block(Block),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchArm {
    pub pattern: Expr,
    pub body: Expr,
    pub span: Span,
}

fn span_to_json(span: Span, source: &str) -> crate::json::JsonValue {
    let (line, col, end_line, end_col) = crate::diagnostics::span_positions(Some(source), span);
    let mut obj = std::collections::BTreeMap::new();
    obj.insert("start".into(), crate::json::JsonValue::Int(span.start as i64));
    obj.insert("end".into(), crate::json::JsonValue::Int(span.end as i64));
    obj.insert("line".into(), crate::json::JsonValue::Int(line as i64));
    obj.insert("col".into(), crate::json::JsonValue::Int(col as i64));
    obj.insert("end_line".into(), crate::json::JsonValue::Int(end_line as i64));
    obj.insert("end_col".into(), crate::json::JsonValue::Int(end_col as i64));
    crate::json::JsonValue::Object(obj)
}

fn type_to_json(ty: &Type) -> crate::json::JsonValue {
    let mut obj = std::collections::BTreeMap::new();
    match ty {
        Type::Named(name) => {
            obj.insert("kind".into(), "named".into());
            obj.insert("name".into(), name.clone().into());
        }
        Type::Linear(inner) => {
            obj.insert("kind".into(), "linear".into());
            obj.insert("inner".into(), type_to_json(inner));
        }
        Type::Generic { name, args } => {
            obj.insert("kind".into(), "generic".into());
            obj.insert("name".into(), name.clone().into());
            obj.insert(
                "args".into(),
                crate::json::JsonValue::Array(args.iter().map(type_to_json).collect()),
            );
        }
        Type::Function { params, ret } => {
            obj.insert("kind".into(), "function".into());
            obj.insert(
                "params".into(),
                crate::json::JsonValue::Array(params.iter().map(type_to_json).collect()),
            );
            obj.insert("ret".into(), type_to_json(ret));
        }
    }
    crate::json::JsonValue::Object(obj)
}

fn param_to_json(p: &Param, source: &str) -> crate::json::JsonValue {
    let mut obj = std::collections::BTreeMap::new();
    obj.insert("name".into(), p.name.clone().into());
    obj.insert("is_mut".into(), p.is_mut.into());
    obj.insert("is_linear".into(), p.is_linear.into());
    obj.insert("ty".into(), type_to_json(&p.ty));
    obj.insert("span".into(), span_to_json(p.span, source));
    crate::json::JsonValue::Object(obj)
}

fn field_to_json(f: &Field, source: &str) -> crate::json::JsonValue {
    let mut obj = std::collections::BTreeMap::new();
    obj.insert("name".into(), f.name.clone().into());
    obj.insert("ty".into(), type_to_json(&f.ty));
    obj.insert("span".into(), span_to_json(f.span, source));
    crate::json::JsonValue::Object(obj)
}

fn expr_to_json(expr: &Expr, source: &str) -> crate::json::JsonValue {
    let mut obj = std::collections::BTreeMap::new();
    obj.insert("span".into(), span_to_json(expr.span, source));
    match &expr.kind {
        ExprKind::Ident(name) => {
            obj.insert("kind".into(), "ident".into());
            obj.insert("name".into(), name.clone().into());
        }
        ExprKind::Path(segments) => {
            obj.insert("kind".into(), "path".into());
            obj.insert(
                "segments".into(),
                crate::json::JsonValue::Array(
                    segments.iter().cloned().map(crate::json::JsonValue::Str).collect(),
                ),
            );
        }
        ExprKind::Int { raw, suffix } => {
            obj.insert("kind".into(), "int".into());
            obj.insert("raw".into(), raw.clone().into());
            obj.insert("suffix".into(), suffix.clone().into());
        }
        ExprKind::Float { raw, suffix } => {
            obj.insert("kind".into(), "float".into());
            obj.insert("raw".into(), raw.clone().into());
            obj.insert("suffix".into(), suffix.clone().into());
        }
        ExprKind::Str(s) => {
            obj.insert("kind".into(), "str".into());
            obj.insert("value".into(), s.clone().into());
        }
        ExprKind::RawStr(s) => {
            obj.insert("kind".into(), "raw_str".into());
            obj.insert("value".into(), s.clone().into());
        }
        ExprKind::Bool(b) => {
            obj.insert("kind".into(), "bool".into());
            obj.insert("value".into(), (*b).into());
        }
        ExprKind::Unary { op, expr: inner } => {
            obj.insert("kind".into(), "unary".into());
            obj.insert("op".into(), format!("{:?}", op).into());
            obj.insert("expr".into(), expr_to_json(inner, source));
        }
        ExprKind::Binary { op, left, right } => {
            obj.insert("kind".into(), "binary".into());
            obj.insert("op".into(), format!("{:?}", op).into());
            obj.insert("left".into(), expr_to_json(left, source));
            obj.insert("right".into(), expr_to_json(right, source));
        }
        ExprKind::Call { callee, args } => {
            obj.insert("kind".into(), "call".into());
            obj.insert("callee".into(), expr_to_json(callee, source));
            obj.insert(
                "args".into(),
                crate::json::JsonValue::Array(args.iter().map(|a| expr_to_json(a, source)).collect()),
            );
        }
        ExprKind::MemberAccess { target, field } => {
            obj.insert("kind".into(), "member_access".into());
            obj.insert("target".into(), expr_to_json(target, source));
            obj.insert("field".into(), field.clone().into());
        }
        ExprKind::StructLit { name, fields } => {
            obj.insert("kind".into(), "struct_lit".into());
            obj.insert("name".into(), name.clone().into());
            let fields_json = fields
                .iter()
                .map(|(fname, val)| {
                    let mut fobj = std::collections::BTreeMap::new();
                    fobj.insert("name".into(), fname.clone().into());
                    fobj.insert("value".into(), expr_to_json(val, source));
                    crate::json::JsonValue::Object(fobj)
                })
                .collect();
            obj.insert("fields".into(), crate::json::JsonValue::Array(fields_json));
        }
        ExprKind::ArrayLit(elems) => {
            obj.insert("kind".into(), "array_lit".into());
            obj.insert(
                "elements".into(),
                crate::json::JsonValue::Array(elems.iter().map(|e| expr_to_json(e, source)).collect()),
            );
        }
        ExprKind::Index { target, index } => {
            obj.insert("kind".into(), "index".into());
            obj.insert("target".into(), expr_to_json(target, source));
            obj.insert("index".into(), expr_to_json(index, source));
        }
        ExprKind::Range { start, end } => {
            obj.insert("kind".into(), "range".into());
            obj.insert("start".into(), expr_to_json(start, source));
            obj.insert("end".into(), expr_to_json(end, source));
        }
        ExprKind::Closure {
            params,
            ret_type,
            body,
        } => {
            obj.insert("kind".into(), "closure".into());
            let params_json = params
                .iter()
                .map(|p| {
                    let mut pobj = std::collections::BTreeMap::new();
                    pobj.insert("name".into(), p.name.clone().into());
                    pobj.insert(
                        "ty".into(),
                        p.ty.as_ref()
                            .map(type_to_json)
                            .unwrap_or(crate::json::JsonValue::Null),
                    );
                    pobj.insert("span".into(), span_to_json(p.span, source));
                    crate::json::JsonValue::Object(pobj)
                })
                .collect();
            obj.insert("params".into(), crate::json::JsonValue::Array(params_json));
            obj.insert(
                "ret_type".into(),
                ret_type
                    .as_ref()
                    .map(type_to_json)
                    .unwrap_or(crate::json::JsonValue::Null),
            );
            obj.insert("body".into(), expr_to_json(body, source));
        }
        ExprKind::Try(inner) => {
            obj.insert("kind".into(), "try".into());
            obj.insert("expr".into(), expr_to_json(inner, source));
        }
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            obj.insert("kind".into(), "if".into());
            obj.insert("cond".into(), expr_to_json(cond, source));
            obj.insert("then_branch".into(), block_to_json(then_branch, source));
            obj.insert(
                "else_branch".into(),
                else_branch
                    .as_ref()
                    .map(|b| block_to_json(b, source))
                    .unwrap_or(crate::json::JsonValue::Null),
            );
        }
        ExprKind::Match { target, arms } => {
            obj.insert("kind".into(), "match".into());
            obj.insert("target".into(), expr_to_json(target, source));
            let arms_json = arms
                .iter()
                .map(|arm| {
                    let mut a = std::collections::BTreeMap::new();
                    a.insert("pattern".into(), expr_to_json(&arm.pattern, source));
                    a.insert("body".into(), expr_to_json(&arm.body, source));
                    a.insert("span".into(), span_to_json(arm.span, source));
                    crate::json::JsonValue::Object(a)
                })
                .collect();
            obj.insert("arms".into(), crate::json::JsonValue::Array(arms_json));
        }
        ExprKind::Spawn(target) => {
            obj.insert("kind".into(), "spawn".into());
            obj.insert("target".into(), expr_to_json(target, source));
        }
        ExprKind::Send { target, msg, .. } => {
            obj.insert("kind".into(), "send".into());
            obj.insert("target".into(), expr_to_json(target, source));
            obj.insert("msg".into(), expr_to_json(msg, source));
        }
        ExprKind::Block(blk) => {
            obj.insert("kind".into(), "block".into());
            obj.insert("block".into(), block_to_json(blk, source));
        }
    }
    crate::json::JsonValue::Object(obj)
}

fn stmt_to_json(stmt: &Stmt, source: &str) -> crate::json::JsonValue {
    let mut obj = std::collections::BTreeMap::new();
    match stmt {
        Stmt::Let {
            name,
            is_mut,
            ty,
            value,
            span,
        } => {
            obj.insert("kind".into(), "let".into());
            obj.insert("name".into(), name.clone().into());
            obj.insert("is_mut".into(), (*is_mut).into());
            obj.insert(
                "ty".into(),
                ty.as_ref()
                    .map(type_to_json)
                    .unwrap_or(crate::json::JsonValue::Null),
            );
            obj.insert(
                "value".into(),
                value
                    .as_ref()
                    .map(|v| expr_to_json(v, source))
                    .unwrap_or(crate::json::JsonValue::Null),
            );
            obj.insert("span".into(), span_to_json(*span, source));
        }
        Stmt::Return { value, span } => {
            obj.insert("kind".into(), "return".into());
            obj.insert(
                "value".into(),
                value
                    .as_ref()
                    .map(|v| expr_to_json(v, source))
                    .unwrap_or(crate::json::JsonValue::Null),
            );
            obj.insert("span".into(), span_to_json(*span, source));
        }
        Stmt::WithCap {
            cap_type,
            binding,
            body,
            span,
        } => {
            obj.insert("kind".into(), "with_cap".into());
            obj.insert("cap_type".into(), type_to_json(cap_type));
            obj.insert("binding".into(), binding.clone().into());
            obj.insert("body".into(), block_to_json(body, source));
            obj.insert("span".into(), span_to_json(*span, source));
        }
        Stmt::Region { name, body, span } => {
            obj.insert("kind".into(), "region".into());
            obj.insert("name".into(), name.clone().into());
            obj.insert("body".into(), block_to_json(body, source));
            obj.insert("span".into(), span_to_json(*span, source));
        }
        Stmt::While { cond, body, span } => {
            obj.insert("kind".into(), "while".into());
            obj.insert("cond".into(), expr_to_json(cond, source));
            obj.insert("body".into(), block_to_json(body, source));
            obj.insert("span".into(), span_to_json(*span, source));
        }
        Stmt::For {
            var,
            iter,
            body,
            span,
        } => {
            obj.insert("kind".into(), "for".into());
            obj.insert("var".into(), var.clone().into());
            obj.insert("iter".into(), expr_to_json(iter, source));
            obj.insert("body".into(), block_to_json(body, source));
            obj.insert("span".into(), span_to_json(*span, source));
        }
        Stmt::Break { span } => {
            obj.insert("kind".into(), "break".into());
            obj.insert("span".into(), span_to_json(*span, source));
        }
        Stmt::Continue { span } => {
            obj.insert("kind".into(), "continue".into());
            obj.insert("span".into(), span_to_json(*span, source));
        }
        Stmt::Expr {
            expr,
            has_semicolon,
            span,
        } => {
            obj.insert("kind".into(), "expr".into());
            obj.insert("has_semicolon".into(), (*has_semicolon).into());
            obj.insert("expr".into(), expr_to_json(expr, source));
            obj.insert("span".into(), span_to_json(*span, source));
        }
    }
    crate::json::JsonValue::Object(obj)
}

fn block_to_json(block: &Block, source: &str) -> crate::json::JsonValue {
    let mut obj = std::collections::BTreeMap::new();
    obj.insert(
        "stmts".into(),
        crate::json::JsonValue::Array(block.stmts.iter().map(|s| stmt_to_json(s, source)).collect()),
    );
    obj.insert("span".into(), span_to_json(block.span, source));
    crate::json::JsonValue::Object(obj)
}

fn fn_to_json(f: &Function, source: &str) -> crate::json::JsonValue {
    let mut obj = std::collections::BTreeMap::new();
    obj.insert("kind".into(), "function".into());
    obj.insert("name".into(), f.name.clone().into());
    obj.insert(
        "type_params".into(),
        crate::json::JsonValue::Array(
            f.type_params
                .iter()
                .cloned()
                .map(crate::json::JsonValue::Str)
                .collect(),
        ),
    );
    obj.insert(
        "params".into(),
        crate::json::JsonValue::Array(f.params.iter().map(|p| param_to_json(p, source)).collect()),
    );
    obj.insert(
        "ret_type".into(),
        f.ret_type
            .as_ref()
            .map(type_to_json)
            .unwrap_or(crate::json::JsonValue::Null),
    );
    obj.insert("body".into(), block_to_json(&f.body, source));
    obj.insert(
        "doc".into(),
        f.doc
            .as_ref()
            .map(|d| crate::json::JsonValue::Str(d.clone()))
            .unwrap_or(crate::json::JsonValue::Null),
    );
    obj.insert("span".into(), span_to_json(f.span, source));
    crate::json::JsonValue::Object(obj)
}

fn item_to_json(item: &Item, source: &str) -> crate::json::JsonValue {
    let mut obj = std::collections::BTreeMap::new();
    match item {
        Item::ModePragma { mode, span } => {
            obj.insert("kind".into(), "mode_pragma".into());
            obj.insert("mode".into(), mode.clone().into());
            obj.insert("span".into(), span_to_json(*span, source));
        }
        Item::Use(u) => {
            obj.insert("kind".into(), "use".into());
            let target_val = match &u.target {
                UseTarget::FilePath(p) => crate::json::JsonValue::Str(p.clone()),
                UseTarget::ModulePath(segs) => crate::json::JsonValue::Str(segs.join("::")),
            };
            obj.insert("target".into(), target_val);
            obj.insert(
                "alias".into(),
                u.alias
                    .as_ref()
                    .map(|a| crate::json::JsonValue::Str(a.clone()))
                    .unwrap_or(crate::json::JsonValue::Null),
            );
            obj.insert(
                "doc".into(),
                u.doc
                    .as_ref()
                    .map(|d| crate::json::JsonValue::Str(d.clone()))
                    .unwrap_or(crate::json::JsonValue::Null),
            );
            obj.insert("span".into(), span_to_json(u.span, source));
        }
        Item::Const(c) => {
            obj.insert("kind".into(), "const".into());
            obj.insert("name".into(), c.name.clone().into());
            obj.insert(
                "ty".into(),
                c.ty.as_ref()
                    .map(type_to_json)
                    .unwrap_or(crate::json::JsonValue::Null),
            );
            obj.insert("value".into(), expr_to_json(&c.value, source));
            obj.insert(
                "doc".into(),
                c.doc
                    .as_ref()
                    .map(|d| crate::json::JsonValue::Str(d.clone()))
                    .unwrap_or(crate::json::JsonValue::Null),
            );
            obj.insert("span".into(), span_to_json(c.span, source));
        }
        Item::Function(f) => return fn_to_json(f, source),
        Item::Actor(a) => {
            obj.insert("kind".into(), "actor".into());
            obj.insert("name".into(), a.name.clone().into());
            obj.insert(
                "state".into(),
                crate::json::JsonValue::Array(a.state.iter().map(|f| field_to_json(f, source)).collect()),
            );
            let handlers = a
                .handlers
                .iter()
                .map(|h| {
                    let mut hobj = std::collections::BTreeMap::new();
                    hobj.insert("name".into(), h.name.clone().into());
                    hobj.insert(
                        "params".into(),
                        crate::json::JsonValue::Array(h.params.iter().map(|p| param_to_json(p, source)).collect()),
                    );
                    hobj.insert(
                        "body".into(),
                        h.body
                            .as_ref()
                            .map(|b| block_to_json(b, source))
                            .unwrap_or(crate::json::JsonValue::Null),
                    );
                    hobj.insert("span".into(), span_to_json(h.span, source));
                    crate::json::JsonValue::Object(hobj)
                })
                .collect();
            obj.insert("handlers".into(), crate::json::JsonValue::Array(handlers));
            obj.insert("span".into(), span_to_json(a.span, source));
        }
        Item::TypeDecl(TypeDecl::Struct {
            name,
            type_params,
            fields,
            doc,
            span,
        }) => {
            obj.insert("kind".into(), "struct".into());
            obj.insert("name".into(), name.clone().into());
            obj.insert(
                "type_params".into(),
                crate::json::JsonValue::Array(
                    type_params
                        .iter()
                        .cloned()
                        .map(crate::json::JsonValue::Str)
                        .collect(),
                ),
            );
            obj.insert(
                "fields".into(),
                crate::json::JsonValue::Array(fields.iter().map(|f| field_to_json(f, source)).collect()),
            );
            obj.insert(
                "doc".into(),
                doc.as_ref()
                    .map(|d| crate::json::JsonValue::Str(d.clone()))
                    .unwrap_or(crate::json::JsonValue::Null),
            );
            obj.insert("span".into(), span_to_json(*span, source));
        }
        Item::TypeDecl(TypeDecl::Enum {
            name,
            type_params,
            variants,
            doc,
            span,
        }) => {
            obj.insert("kind".into(), "enum".into());
            obj.insert("name".into(), name.clone().into());
            obj.insert(
                "type_params".into(),
                crate::json::JsonValue::Array(
                    type_params
                        .iter()
                        .cloned()
                        .map(crate::json::JsonValue::Str)
                        .collect(),
                ),
            );
            let variants_json = variants
                .iter()
                .map(|v| {
                    let mut vobj = std::collections::BTreeMap::new();
                    vobj.insert("name".into(), v.name.clone().into());
                    vobj.insert(
                        "fields".into(),
                        crate::json::JsonValue::Array(v.fields.iter().map(type_to_json).collect()),
                    );
                    vobj.insert(
                        "doc".into(),
                        v.doc
                            .as_ref()
                            .map(|d| crate::json::JsonValue::Str(d.clone()))
                            .unwrap_or(crate::json::JsonValue::Null),
                    );
                    vobj.insert("span".into(), span_to_json(v.span, source));
                    crate::json::JsonValue::Object(vobj)
                })
                .collect();
            obj.insert("variants".into(), crate::json::JsonValue::Array(variants_json));
            obj.insert(
                "doc".into(),
                doc.as_ref()
                    .map(|d| crate::json::JsonValue::Str(d.clone()))
                    .unwrap_or(crate::json::JsonValue::Null),
            );
            obj.insert("span".into(), span_to_json(*span, source));
        }
        Item::TypeDecl(TypeDecl::Alias {
            name,
            type_params,
            ty,
            doc,
            span,
        }) => {
            obj.insert("kind".into(), "type_alias".into());
            obj.insert("name".into(), name.clone().into());
            obj.insert(
                "type_params".into(),
                crate::json::JsonValue::Array(
                    type_params
                        .iter()
                        .cloned()
                        .map(crate::json::JsonValue::Str)
                        .collect(),
                ),
            );
            obj.insert("ty".into(), type_to_json(ty));
            obj.insert(
                "doc".into(),
                doc.as_ref()
                    .map(|d| crate::json::JsonValue::Str(d.clone()))
                    .unwrap_or(crate::json::JsonValue::Null),
            );
            obj.insert("span".into(), span_to_json(*span, source));
        }
        Item::Impl(imp) => {
            obj.insert("kind".into(), "impl".into());
            obj.insert("target".into(), imp.target.clone().into());
            obj.insert(
                "type_params".into(),
                crate::json::JsonValue::Array(
                    imp.type_params
                        .iter()
                        .cloned()
                        .map(crate::json::JsonValue::Str)
                        .collect(),
                ),
            );
            obj.insert(
                "methods".into(),
                crate::json::JsonValue::Array(imp.methods.iter().map(|m| fn_to_json(m, source)).collect()),
            );
            obj.insert(
                "doc".into(),
                imp.doc
                    .as_ref()
                    .map(|d| crate::json::JsonValue::Str(d.clone()))
                    .unwrap_or(crate::json::JsonValue::Null),
            );
            obj.insert("span".into(), span_to_json(imp.span, source));
        }
        Item::Test(t) => {
            obj.insert("kind".into(), "test".into());
            obj.insert("name".into(), t.name.clone().into());
            obj.insert("body".into(), block_to_json(&t.body, source));
            obj.insert(
                "doc".into(),
                t.doc
                    .as_ref()
                    .map(|d| crate::json::JsonValue::Str(d.clone()))
                    .unwrap_or(crate::json::JsonValue::Null),
            );
            obj.insert("span".into(), span_to_json(t.span, source));
        }
    }
    crate::json::JsonValue::Object(obj)
}

pub fn program_to_json(program: &Program, file: &str, source: &str) -> crate::json::JsonValue {
    let mut obj = std::collections::BTreeMap::new();
    obj.insert("file".into(), file.into());
    obj.insert(
        "items".into(),
        crate::json::JsonValue::Array(program.items.iter().map(|i| item_to_json(i, source)).collect()),
    );
    crate::json::JsonValue::Object(obj)
}

use crate::token::Span;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SemType {
    I32,
    I64,
    U64,
    F64,
    F32,
    Bool,
    Str,
    Unit,
    Qubit,
    Linear(Box<SemType>),
    Vec(Box<SemType>),
    Map(Box<SemType>, Box<SemType>),
    Option(Box<SemType>),
    Result(Box<SemType>, Box<SemType>),
    Range,
    Fn {
        params: Vec<SemType>,
        ret: Box<SemType>,
    },
    Struct { mod_id: usize, name: String },
    Enum { mod_id: usize, name: String },
    Actor { mod_id: usize, name: String },
    GenericParam(String),
    TypeVar(u32),
    Never,
    Any,
    Custom(String),
}

impl SemType {
    pub fn is_linear(&self) -> bool {
        match self {
            SemType::Linear(_) | SemType::Qubit => true,
            SemType::Vec(elem) => elem.is_linear(),
            SemType::Map(k, v) => k.is_linear() || v.is_linear(),
            SemType::Option(inner) => inner.is_linear(),
            SemType::Result(ok, err) => ok.is_linear() || err.is_linear(),
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedMsgHandler {
    pub name: String,
    pub params: Vec<crate::ast::Param>,
    pub body: Option<crate::ast::Block>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedActor {
    pub name: String,
    pub state: Vec<crate::ast::Field>,
    pub handlers: Vec<TypedMsgHandler>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedTest {
    pub name: String,
    pub body: crate::ast::Block,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedStruct {
    pub name: String,
    pub fields: Vec<(String, SemType)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedEnumVariant {
    pub name: String,
    pub fields: Vec<SemType>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedEnum {
    pub name: String,
    pub variants: Vec<TypedEnumVariant>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TypedProgram {
    pub functions: Vec<TypedFunction>,
    pub actors: Vec<TypedActor>,
    pub tests: Vec<TypedTest>,
    pub structs: Vec<TypedStruct>,
    pub enums: Vec<TypedEnum>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedFunction {
    pub name: String,
    pub params: Vec<crate::ast::Param>,
    pub ret_type: SemType,
    pub body: crate::ast::Block,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeError {
    pub kind: TypeErrorKind,
    pub span: Span,
}

impl TypeError {
    pub fn new(kind: TypeErrorKind, span: Span) -> Self {
        Self { kind, span }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeErrorKind {
    UndefinedSymbol(String),
    CannotAssignImmutable(String),
    TypeMismatch { expected: SemType, found: SemType },
    LinearValueNotConsumed(String),
    LinearValueUsedAfterMove(String),
    MissingCapability(String),
    InvalidCapabilityType(String),
    Custom(String),
}

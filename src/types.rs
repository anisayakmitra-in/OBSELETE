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
    Custom(String),
}

impl SemType {
    pub fn is_linear(&self) -> bool {
        matches!(self, SemType::Linear(_) | SemType::Qubit)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedProgram {
    pub functions: Vec<TypedFunction>,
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

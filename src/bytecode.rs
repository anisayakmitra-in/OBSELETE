use crate::primordial::PrimordialOp;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Unit,
}

#[derive(Debug, Clone, PartialEq)]
pub enum OpCode {
    // Stack & Constants
    LoadConst(u32),
    LoadLocal(u32),
    StoreLocal(u32),

    // Arithmetic & Logic
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Equal,
    NotEqual,
    LessThan,
    LessEqual,
    GreaterThan,
    GreaterEqual,
    Not,
    Neg,
    And,
    Or,

    // Control Flow
    Jump(usize),
    JumpIfFalse(usize),
    Return,

    // Function Calls
    Call(u32, u32), // fn_index, arg_count
    Ret,

    // Primordial Chthonic Primitives
    Primordial(PrimordialOp, u32), // op, arg_count

    // Concurrency
    SpawnActor(u32),
    SendMsg(u32),

    Halt,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledFunction {
    pub name: String,
    pub arity: usize,
    pub instructions: Vec<OpCode>,
    pub num_locals: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BytecodeModule {
    pub constants: Vec<Value>,
    pub functions: Vec<CompiledFunction>,
    pub entry_point: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodegenError {
    pub message: String,
}

impl CodegenError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

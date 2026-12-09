use crate::capabilities::CapabilityKind;
use crate::primordial::{BuiltinOp, HostOp, PrimordialOp};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Unit,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FieldDefault {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    EmptyVec,
    EmptyMap,
    OptionNone,
    Unit,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActorHandlerInfo {
    pub name: String,
    pub fn_idx: Option<u32>,
    pub arity: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActorTemplate {
    pub name: String,
    pub field_names: Vec<String>,
    pub default_fields: Vec<FieldDefault>,
    pub handlers: Vec<ActorHandlerInfo>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum OpCode {
    // Stack & Constants
    LoadConst(u32),
    LoadLocal(u32),
    StoreLocal(u32),
    LoadGlobal(u32),
    StoreGlobal(u32),
    Dup,
    Dup2,
    Pop,

    // Arithmetic, Bitwise & Logic
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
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
    JumpIfTrue(usize),
    Return,
    Trap(u32),

    // Function & Method Calls, Closures
    Call(u32, u32), // fn_index, arg_count
    Ret,
    MakeClosure(u32, u32), // closure_idx, capture_count
    LoadFnRef(u32),        // fn_name const_idx
    CallValue(u32),        // arity
    CallMethod(u32, u32),  // method_name const_idx, arity

    // Composite Heap, Enums, Pattern Matching & Try
    AllocStruct(u32),                  // struct_template_idx
    GetField(u32),                     // field_name const_idx
    SetField(u32),                     // field_name const_idx
    AllocVec(u32),                     // element count
    AllocMap,                          // empty map
    IndexGet,                          // pops index, target; pushes elem
    IndexSet,                          // pops val, index, target; pushes val
    MakeRange,                         // pops end, start; pushes Range
    MakeEnum(u32, u32, u32),           // type_name const, variant const, payload_arity
    CheckEnumVariant(u32, u32, u32),   // type_name const, variant const, expected_arity
    ExtractEnumField(u32),             // field_idx
    TryUnwrap,                         // Option/Result ? operator

    // Iterators (`scan x over iter`)
    IterInit,
    IterGet,

    // Primordial, Capability & Host/Stdlib Runtime
    Primordial(PrimordialOp, u32), // op, arg_count
    HostCall(HostOp, u32),         // op, arg_count
    BuiltinCall(BuiltinOp, u32),   // op, arg_count
    AllocCap(CapabilityKind),
    AutoScrubCap(u32), // local slot
    ZeroLocal(u32),    // local slot
    ZeroActorField(u32),

    // Concurrency (Actors)
    SpawnActor(u32),     // actor_template_idx
    SendMsg(u32, u32),   // handler_name const_idx (or u32::MAX for raw), arg_count
    LoadActorField(u32), // field_idx
    StoreActorField(u32),

    Halt,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledFunction {
    pub name: String,
    pub arity: usize,
    pub instructions: Vec<OpCode>,
    pub num_locals: usize,
    pub qubit_param_slots: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BytecodeModule {
    pub constants: Vec<Value>,
    pub functions: Vec<CompiledFunction>,
    pub closures: Vec<Arc<CompiledFunction>>,
    pub struct_templates: Vec<(String, Vec<String>)>,
    pub actors: Vec<ActorTemplate>,
    pub entry_point: Option<usize>,
    pub repl_global_names: Vec<String>,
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

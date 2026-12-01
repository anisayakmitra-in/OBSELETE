#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub col: usize,
}

impl Span {
    pub const fn new(start: usize, end: usize, line: usize, col: usize) -> Self {
        Self { start, end, line, col }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

impl Token {
    pub const fn new(kind: TokenKind, span: Span) -> Self {
        Self { kind, span }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    // Sovereign & Standard Keywords
    Ani,        // ani (Atomic Nodal Instruction - replaces fn)
    Fn,         // fn (legacy fallback)
    Let,
    Mut,
    If,
    Else,
    Match,
    Return,
    While,
    For,
    In,
    Type,
    Struct,
    Enum,
    Const,
    True,
    False,

    // OBSELETE Unique Keywords
    AtMode,     // @mode
    Actor,      // actor
    Spawn,      // spawn
    Send,       // send
    Msg,        // msg
    Region,     // region
    Comptime,   // comptime
    Linear,     // linear
    Asm,        // asm
    With,       // with
    As,         // as

    // Literals & Identifiers
    Ident(String),
    Int { raw: String, suffix: Option<String> },
    Float { raw: String, suffix: Option<String> },
    Str(String),
    RawStr(String),

    // Operators & Punctuation
    Plus,       // +
    Minus,      // -
    Star,       // *
    Slash,      // /
    Percent,    // %
    EqEq,       // ==
    BangEq,     // !=
    Lt,         // <
    LtEq,       // <=
    Gt,         // >
    GtEq,       // >=
    AmpAmp,     // &&
    PipePipe,   // ||
    Bang,       // !
    Eq,         // =
    Arrow,      // ->
    FatArrow,   // =>
    Pipe,       // |
    ColonColon, // ::
    Question,   // ?
    Dot,        // .
    Comma,      // ,
    Colon,      // :
    Semicolon,  // ;
    BindImm,    // :=
    BindMut,    // :~
    PipeConsume,// >>
    At,         // @

    // Delimiters
    LParen,     // (
    RParen,     // )
    LBrace,     // {
    RBrace,     // }
    LBracket,   // [
    RBracket,   // ]

    // End of File
    Eof,
}

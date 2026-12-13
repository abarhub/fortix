#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    // Literals
    Int(i64),
    Float(f64),
    Str(String),
    InterpStr(String),

    // Identifiers
    Word(String),
    Ident(String),
    Var(String),

    // Keywords
    If,
    Else,
    For,
    In,
    While,
    And,
    Or,
    Not,
    True,
    False,
    Each,
    Where,
    Map,
    Count,
    Fn,
    Return,
    Native,
    Break,
    Continue,
    Source,

    // Operators
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Assign,
    Eq,
    Ne,
    Gt,
    Lt,
    Ge,
    Le,

    // Delimiters
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Colon,
    Pipe,
    Semi,
    Dot,
    DotDot,
    Arrow,
    DArrow,

    Newline,
    Eof,
}

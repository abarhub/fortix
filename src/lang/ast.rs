pub type Block = Vec<Stmt>;
pub type Param = (String, Option<Expr>);

#[derive(Debug, Clone)]
pub enum Stmt {
    Assign {
        name: String,
        value: Expr,
    },
    Pipeline(Pipeline),
    If {
        cond: Expr,
        then_block: Block,
        else_block: Option<Block>,
    },
    For {
        var: String,
        index_var: Option<String>,
        iter: Expr,
        body: Block,
    },
    DestructArray {
        names: Vec<String>,
        rest: Option<String>,
        value: Expr,
    },
    DestructMap {
        keys: Vec<String>,
        value: Expr,
    },
    While {
        cond: Expr,
        body: Block,
    },
    FnDef {
        name: String,
        params: Vec<Param>,
        body: Block,
    },
    Return(Option<Expr>),
    NativeDef {
        name: String,
        params: Vec<Param>,
    },
    Break,
    Continue,
    Throw(Expr),
    Source(Expr),
    TryCatch {
        try_block: Block,
        catch_var: String,
        catch_block: Block,
    },
    Match {
        expr: Expr,
        arms: Vec<MatchArm>,
    },
    With {
        var: String,
        expr: Expr,
        body: Block,
    },
}

#[derive(Debug, Clone)]
pub struct MatchArm {
    pub pattern: MatchPattern,
    pub body: Block,
}

#[derive(Debug, Clone)]
pub enum MatchPattern {
    Value(Expr),
    Wildcard,
    Or(Vec<MatchPattern>),
    Range(Expr, Expr),
    Guard { name: String, cond: Expr },
}

#[derive(Debug, Clone)]
pub struct Pipeline {
    pub steps: Vec<PipeStep>,
    pub redirect: Option<Redirect>,
}

#[derive(Debug, Clone)]
pub enum PipeStep {
    Command(Command),
    Expr(Expr),
    Each(Block),
    EachLambda(Expr),
    Where(Expr),
    WhereLambda(Expr),
    Map(Expr),
    MapLambda(Expr),
    SortBy(Expr),
    Count,
}

#[derive(Debug, Clone)]
pub struct Command {
    pub name: String,
    pub args: Vec<Arg>,
}

#[derive(Debug, Clone)]
pub enum Arg {
    Word(String),
    Str(String),
    InterpStr(String),
    Var(String),
    Expr(Expr),
    Spread(String),
}

#[derive(Debug, Clone)]
pub struct Redirect {
    pub append: bool,
    pub target: String,
}

#[derive(Debug, Clone)]
pub enum Expr {
    Int(i64),
    Float(f64),
    Str(String),
    InterpStr(String),
    Bool(bool),
    Var(String),
    BinOp {
        left: Box<Expr>,
        op: BinOp,
        right: Box<Expr>,
    },
    UnaryOp {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    Range {
        from: Box<Expr>,
        to: Box<Expr>,
    },
    Call {
        name: String,
        args: Vec<Expr>,
    },
    Array(Vec<Expr>),
    MapLiteral(Vec<(String, Expr)>),
    Index {
        expr: Box<Expr>,
        index: Box<Expr>,
    },
    Closure {
        params: Vec<Param>,
        body: Block,
    },
    PipeExpr(Pipeline),
    Spread(Box<Expr>),
    IfExpr {
        cond: Box<Expr>,
        then_expr: Box<Expr>,
        else_expr: Box<Expr>,
    },
    Ternary {
        cond: Box<Expr>,
        then_expr: Box<Expr>,
        else_expr: Box<Expr>,
    },
    Null,
    NullCoalesce {
        left: Box<Expr>,
        right: Box<Expr>,
    },
    OptionalChain {
        expr: Box<Expr>,
        field: String,
    },
    IsCheck {
        expr: Box<Expr>,
        type_name: String,
    },
    InCheck {
        elem: Box<Expr>,
        collection: Box<Expr>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Gt,
    Lt,
    Ge,
    Le,
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UnaryOp {
    Neg,
    Not,
}

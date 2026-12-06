#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub slots: Vec<Slot>,
    pub body: Vec<Stmt>,
}

impl Program {
    pub fn slot(&self, id: SlotId) -> &Slot {
        &self.slots[id.index()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SlotId(pub u32);

impl SlotId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub kind: SlotKind,
    pub name: Option<String>,
}

/// `var` slots start as `undefined`; `let` and `const` slots start uninitialized until their `init` statement runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotKind {
    Var,
    Let,
    Const,
    Temp,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Init { slot: SlotId, value: Expr },
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64),
    Boolean(bool),
    Null,
    Undefined,
    /// The UTF-16 code units of a string; lone surrogates are kept.
    String(Vec<u16>),
    /// With `tdz_check`, reading the slot before its `init` statement throws a ReferenceError.
    Load {
        slot: SlotId,
        tdz_check: bool,
    },
    /// With `tdz_check`, writing the slot before its `init` statement throws a ReferenceError. The value of the
    /// expression is the stored value.
    Store {
        slot: SlotId,
        value: Box<Expr>,
        tdz_check: bool,
    },
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// Reads the property `key` of `object`; reading one of `undefined` or `null` throws a TypeError.
    Get {
        object: Box<Expr>,
        key: Box<Expr>,
    },
    /// Evaluates every expression in order; the value is the last one's.
    Sequence(Vec<Expr>),
    ConsoleLog(Vec<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    ToNumber,
    ToString,
    Not,
    TypeOf,
    Void,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    LooseEq,
    StrictEq,
    Lt,
    Le,
    Gt,
    Ge,
}

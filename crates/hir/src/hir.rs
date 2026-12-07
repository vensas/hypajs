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

/// A statement that `break` or `continue` can jump to: a loop, or a labeled block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TargetId(pub u32);

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Init {
        slot: SlotId,
        value: Expr,
    },
    Expr(Expr),
    /// `break` to `target` leaves the block.
    Block {
        target: Option<TargetId>,
        body: Vec<Stmt>,
    },
    If {
        test: Expr,
        consequent: Vec<Stmt>,
        alternate: Vec<Stmt>,
    },
    /// Runs `body` while `test` holds (forever without a test), and `update` after each run of the body. With
    /// `test_first` false the body runs once before the first test. `continue` to `target` jumps to the update.
    Loop {
        target: TargetId,
        test: Option<Expr>,
        update: Option<Expr>,
        body: Vec<Stmt>,
        test_first: bool,
    },
    Break(TargetId),
    Continue(TargetId),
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
    /// `test ? consequent : alternate`; only the chosen branch is evaluated.
    Conditional {
        test: Box<Expr>,
        consequent: Box<Expr>,
        alternate: Box<Expr>,
    },
    /// Evaluates `right` only when `left` does not decide the result; the value is the operand that decided it.
    Logical {
        op: LogicalOp,
        left: Box<Expr>,
        right: Box<Expr>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogicalOp {
    And,
    Or,
    Nullish,
}

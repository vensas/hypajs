#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub slots: Vec<Slot>,
    pub body: Vec<Stmt>,
    pub functions: Vec<Function>,
}

impl Program {
    pub fn slot(&self, id: SlotId) -> &Slot {
        &self.slots[id.index()]
    }

    pub fn function(&self, id: FunctionId) -> &Function {
        &self.functions[id.index()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FunctionId(pub u32);

impl FunctionId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// A function declaration, function expression or arrow function. Its slots belong to its own frame. It also reads
/// and writes shared program slots and, through their cells, the captured slots of enclosing functions and blocks.
#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    /// Empty for an anonymous function.
    pub name: String,
    /// The slot of each parameter, in order. A parameter beyond the arguments of a call is `undefined`.
    pub params: Vec<SlotId>,
    /// The name of a named function expression, bound to the function itself.
    pub self_slot: Option<SlotId>,
    /// Every slot of the function's frame, parameters and `self_slot` included.
    pub locals: Vec<SlotId>,
    /// The captured slots of enclosing functions and blocks that the function or a function inside it uses. A new
    /// function object holds the cell of each, in this order.
    pub captures: Vec<SlotId>,
    pub body: Vec<Stmt>,
    /// The source text, which ToString of the function returns.
    pub source: String,
    pub kind: FunctionKind,
    /// Strict code keeps a `this` of `undefined` or `null`; sloppy code replaces it with the global object.
    pub strict: bool,
}

/// What a function is, which decides where its `this` comes from and whether `new` can call it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FunctionKind {
    /// A function declaration or function expression: a constructor with its own `this`.
    Normal,
    /// An arrow function: it uses the `this` of the enclosing function or of the top level.
    Arrow,
    /// A method of an object literal: it has its own `this` and is no constructor.
    Method,
}

impl FunctionKind {
    pub fn is_constructor(self) -> bool {
        self == FunctionKind::Normal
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
    /// A slot of the program that a function uses. It outlives the frame of `main`.
    pub shared: bool,
    /// A slot of a function or block that a function inside it uses. It lives in a heap cell, which the frame and
    /// every function object that captures it point to; any other slot stays in the frame.
    pub captured: bool,
}

/// `var` slots start as `undefined`; `let` and `const` slots start uninitialized until their `init` statement runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotKind {
    Var,
    Let,
    Const,
    Param,
    Temp,
}

/// Whether an access to a `let` or `const` slot is before its `init` statement, which throws a ReferenceError.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tdz {
    /// The access is after the `init` statement.
    Never,
    /// The access is before the `init` statement.
    Always,
    /// A function accesses a shared or captured slot: whether the `init` statement ran is known only when the access
    /// runs.
    Check,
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
    /// Gives a captured slot a new cell at the start of its scope, so each entry into the scope has its own variable.
    /// The cell holds `undefined` for a `var` and the uninitialized marker for a `let` or `const`. A captured parameter
    /// or function name gets its cell when the function starts.
    NewCell(SlotId),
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
    /// Each slot in `fresh`, a captured `let` or `const` of a `for` header, moves to a new cell holding its current
    /// value before the first test and before each update, so each iteration has its own variable.
    Loop {
        target: TargetId,
        test: Option<Expr>,
        update: Option<Expr>,
        body: Vec<Stmt>,
        test_first: bool,
        fresh: Vec<SlotId>,
    },
    Break(TargetId),
    Continue(TargetId),
    /// Ends the function with the value; only in a function body.
    Return(Expr),
    /// Throws the value. The nearest enclosing `catch` receives it; without one the function throws it to its
    /// caller, and the program reports it as uncaught.
    Throw(Expr),
    /// Runs `body`. When it throws, `catch` runs; its first statement stores [`Expr::Caught`] in the variable of
    /// `catch (e)`. `finally` runs after `body` and `catch` however they end: normally, by a throw, or by a `break`,
    /// `continue` or `return` out of them. When `finally` ends normally, the throw or the jump carries on.
    Try {
        body: Vec<Stmt>,
        catch: Option<Vec<Stmt>>,
        finally: Option<Vec<Stmt>>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64),
    Boolean(bool),
    Null,
    Undefined,
    /// The UTF-16 code units of a string; lone surrogates are kept.
    String(Vec<u16>),
    /// Reading the slot before its `init` statement throws a ReferenceError.
    Load {
        slot: SlotId,
        tdz: Tdz,
    },
    /// Writing the slot before its `init` statement throws a ReferenceError. The value of the expression is the
    /// stored value.
    Store {
        slot: SlotId,
        value: Box<Expr>,
        tdz: Tdz,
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
    /// Reads the property `key` of `object` along its prototype chain; reading one of `undefined` or `null` throws
    /// a TypeError.
    Get {
        object: Box<Expr>,
        key: Box<Expr>,
    },
    /// Evaluates `object`, `key` and `value` in order and writes the property; writing one of `undefined` or `null`
    /// throws a TypeError. The value of the expression is the stored value.
    Set {
        object: Box<Expr>,
        key: Box<Expr>,
        value: Box<Expr>,
    },
    /// Removes the own property `key` of `object`; the value is whether it is gone. Deleting one of `undefined` or
    /// `null` throws a TypeError.
    Delete {
        object: Box<Expr>,
        key: Box<Expr>,
    },
    /// `key in object`: whether `object` or its prototype chain has the property. An `object` that is no object
    /// throws a TypeError.
    Has {
        key: Box<Expr>,
        object: Box<Expr>,
    },
    /// A new object whose prototype is `Object.prototype`, with the properties of an object literal in order.
    Object(Vec<Property>),
    /// `Object.prototype`.
    ObjectPrototype,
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
    /// A new function object for the function.
    Function(FunctionId),
    /// Evaluates the callee, then the arguments, and calls the callee. A callee that is not a function throws a
    /// TypeError that names it with `text`.
    Call {
        callee: Box<Expr>,
        arguments: Vec<Expr>,
        text: String,
    },
    /// `object[key](arguments)`: evaluates the object and the key, reads the property, evaluates the arguments and
    /// calls the property's value with the object as `this`. A value that is not a function throws a TypeError that
    /// names it with `text`.
    CallMethod {
        object: Box<Expr>,
        key: Box<Expr>,
        arguments: Vec<Expr>,
        text: String,
    },
    /// `new callee(arguments)`: evaluates the callee, then the arguments, and constructs. A callee that is no
    /// constructor throws a TypeError that names it with `text`.
    New {
        callee: Box<Expr>,
        arguments: Vec<Expr>,
        text: String,
    },
    /// The `this` of the call of the function being run; only in a function that is no arrow. An arrow reads the
    /// `this` of its enclosing function from a captured slot that the enclosing function initializes with `This`.
    This,
    /// The `this` of the program's top level, also in an arrow function outside every other function.
    ModuleThis,
    /// `value instanceof target`. A target that is not callable, or whose `prototype` is no object, throws a
    /// TypeError.
    InstanceOf {
        value: Box<Expr>,
        target: Box<Expr>,
    },
    /// A new array whose prototype is `Array.prototype`, with one element per entry in order; `None` is a hole.
    Array(Vec<Option<Expr>>),
    /// The iterator a `for`-`of` loop takes from the value. A value that is not iterable throws a TypeError that
    /// names it with `text`.
    Iterate {
        value: Box<Expr>,
        text: String,
    },
    /// The iterator a `for`-`in` loop takes from the value: over its enumerable string keys and those of its
    /// prototypes, skipping a key the value no longer has when the loop reaches it.
    EnumerateKeys(Box<Expr>),
    /// Moves the iterator to its next element; the value is whether there is one.
    IteratorStep(Box<Expr>),
    /// The element the iterator moved to last.
    IteratorValue(Box<Expr>),
    /// The exception the enclosing `catch` received; only in a `catch` body.
    Caught,
    /// A read of a name that no scope declares and that is no global; it throws a ReferenceError.
    Undeclared(String),
    /// The global error constructor.
    ErrorConstructor(ErrorConstructor),
}

/// The error constructors a program can use. Calling one with or without `new` makes an error object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorConstructor {
    Error,
    TypeError,
    RangeError,
    ReferenceError,
}

impl ErrorConstructor {
    pub fn from_name(name: &str) -> Option<ErrorConstructor> {
        match name {
            "Error" => Some(ErrorConstructor::Error),
            "TypeError" => Some(ErrorConstructor::TypeError),
            "RangeError" => Some(ErrorConstructor::RangeError),
            "ReferenceError" => Some(ErrorConstructor::ReferenceError),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ErrorConstructor::Error => "Error",
            ErrorConstructor::TypeError => "TypeError",
            ErrorConstructor::RangeError => "RangeError",
            ErrorConstructor::ReferenceError => "ReferenceError",
        }
    }
}

/// One entry of an object literal.
#[derive(Debug, Clone, PartialEq)]
pub enum Property {
    /// `key: value`, a shorthand `key` or a computed `[key]: value`: evaluates the key, then the value, and gives the
    /// object the own property.
    Init { key: Expr, value: Expr },
    /// `[key]: value` whose value is an anonymous function or arrow: the function is named after the key.
    NamedInit { key: Expr, value: Expr },
    /// `__proto__: value`: an object or `null` becomes the prototype; any other value is ignored.
    Proto(Expr),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    ToNumber,
    ToString,
    Not,
    TypeOf,
    Void,
    BitNot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Exp,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    UShr,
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

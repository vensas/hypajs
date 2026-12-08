use std::collections::{HashMap, HashSet};

use hypajs_parser::SourceError;
use oxc_ast::ast::{
    Argument, ArrayExpression, ArrayExpressionElement, ArrowFunctionBody, ArrowFunctionExpression,
    AssignmentExpression, AssignmentOperator, AssignmentTarget, BinaryExpression, BinaryOperator,
    BindingIdentifier, BindingPattern, CallExpression, CatchClause, Expression, ForInStatement,
    ForOfStatement, ForStatement, ForStatementInit, ForStatementLeft, FormalParameters, Function,
    FunctionBody, IdentifierReference, LabelIdentifier, LogicalOperator, MemberExpression,
    NewExpression, ObjectExpression, ObjectMethodKind, ObjectMethodProperty, ObjectPropertyKind,
    Program, SimpleAssignmentTarget, Statement, StaticMemberExpression, SwitchStatement,
    TemplateLiteral, UnaryExpression, UnaryOperator, UpdateExpression, UpdateOperator,
    VariableDeclaration, VariableDeclarationKind,
};
use oxc_span::{GetSpan, Span};

use crate::hir::{
    self, BinaryOp, ErrorConstructor, Expr, FunctionId, FunctionKind, LogicalOp, Property, Slot,
    SlotId, SlotKind, Stmt, TargetId, Tdz, UnaryOp,
};

// Non-writable properties of the global object: a script cannot rebind them.
const GLOBAL_CONSTANTS: [&str; 3] = ["undefined", "NaN", "Infinity"];

// The globals of a Node 26 script (`Object.getOwnPropertyNames(globalThis)`) and the variables of its CommonJS module
// wrapper that hypajs does not have yet. Reading one is a build error, because reading any other undeclared name
// throws a ReferenceError where Node would find the global.
const NODE_GLOBALS: &[&str] = &[
    "AbortController",
    "AbortSignal",
    "AggregateError",
    "Array",
    "ArrayBuffer",
    "AsyncDisposableStack",
    "Atomics",
    "BigInt",
    "BigInt64Array",
    "BigUint64Array",
    "Blob",
    "Boolean",
    "BroadcastChannel",
    "Buffer",
    "ByteLengthQueuingStrategy",
    "CloseEvent",
    "CompressionStream",
    "CountQueuingStrategy",
    "Crypto",
    "CryptoKey",
    "CustomEvent",
    "DOMException",
    "DataView",
    "Date",
    "DecompressionStream",
    "DisposableStack",
    "ErrorEvent",
    "EvalError",
    "Event",
    "EventTarget",
    "File",
    "FinalizationRegistry",
    "Float16Array",
    "Float32Array",
    "Float64Array",
    "FormData",
    "Function",
    "Headers",
    "Int16Array",
    "Int32Array",
    "Int8Array",
    "Intl",
    "Iterator",
    "JSON",
    "Map",
    "Math",
    "MessageChannel",
    "MessageEvent",
    "MessagePort",
    "Navigator",
    "Number",
    "Object",
    "Performance",
    "PerformanceEntry",
    "PerformanceMark",
    "PerformanceMeasure",
    "PerformanceObserver",
    "PerformanceObserverEntryList",
    "PerformanceResourceTiming",
    "Promise",
    "Proxy",
    "QuotaExceededError",
    "ReadableByteStreamController",
    "ReadableStream",
    "ReadableStreamBYOBReader",
    "ReadableStreamBYOBRequest",
    "ReadableStreamDefaultController",
    "ReadableStreamDefaultReader",
    "Reflect",
    "RegExp",
    "Request",
    "Response",
    "Set",
    "SharedArrayBuffer",
    "Storage",
    "String",
    "SubtleCrypto",
    "SuppressedError",
    "Symbol",
    "SyntaxError",
    "Temporal",
    "TextDecoder",
    "TextDecoderStream",
    "TextEncoder",
    "TextEncoderStream",
    "TransformStream",
    "TransformStreamDefaultController",
    "URIError",
    "URL",
    "URLPattern",
    "URLSearchParams",
    "Uint16Array",
    "Uint32Array",
    "Uint8Array",
    "Uint8ClampedArray",
    "WeakMap",
    "WeakRef",
    "WeakSet",
    "WebAssembly",
    "WebSocket",
    "WritableStream",
    "WritableStreamDefaultController",
    "WritableStreamDefaultWriter",
    "atob",
    "btoa",
    "clearImmediate",
    "clearInterval",
    "clearTimeout",
    "console",
    "crypto",
    "decodeURI",
    "decodeURIComponent",
    "encodeURI",
    "encodeURIComponent",
    "escape",
    "eval",
    "fetch",
    "global",
    "globalThis",
    "isFinite",
    "isNaN",
    "localStorage",
    "navigator",
    "parseFloat",
    "parseInt",
    "performance",
    "process",
    "queueMicrotask",
    "sessionStorage",
    "setImmediate",
    "setInterval",
    "setTimeout",
    "structuredClone",
    "unescape",
    "__dirname",
    "__filename",
    "arguments",
    "exports",
    "module",
    "require",
];

pub(crate) fn lower_program(program: &Program<'_>) -> Result<hir::Program, Vec<SourceError>> {
    let mut lowerer = Lowerer {
        source: program.source_text,
        slots: Vec::new(),
        initialized: Vec::new(),
        checked_tdz: HashSet::new(),
        scopes: vec![Scope::new()],
        targets: Vec::new(),
        next_target: 0,
        errors: Vec::new(),
        functions: Vec::new(),
        function: None,
        outer: Vec::new(),
        strict: program.source_type.is_strict() || program.has_use_strict_directive(),
    };
    lowerer.declare(&program.body);
    let body = lowerer.function_body(&program.body);
    if lowerer.errors.is_empty() {
        Ok(hir::Program {
            slots: lowerer.slots,
            body,
            functions: lowerer.functions,
        })
    } else {
        Err(lowerer.errors)
    }
}

/// The program's scope holds every `var` and the top-level `let` and `const` declarations; the scope of a block or
/// a `for` header holds its own `let` and `const` declarations.
type Scope = HashMap<String, SlotId>;

/// An enclosing statement that `break` (and, for a loop, `continue`) can jump to.
struct Target {
    id: TargetId,
    labels: Vec<String>,
    is_loop: bool,
    /// A `switch`, which an unlabeled `break` leaves but an unlabeled `continue` passes.
    is_switch: bool,
}

/// The function being lowered.
struct FunctionFrame {
    locals: Vec<SlotId>,
    /// The name of a named function expression and its slot.
    self_name: Option<(String, SlotId)>,
    /// The captured slots of enclosing functions and blocks that the function or a function inside it uses.
    captures: Vec<SlotId>,
    kind: FunctionKind,
    /// The slot that holds the function's `this` for the arrows inside it that use `this`.
    this_slot: Option<SlotId>,
}

/// The state of an enclosing function, or of the program, while a function inside it is lowered.
struct Frame {
    scopes: Vec<Scope>,
    targets: Vec<Target>,
    function: Option<FunctionFrame>,
    strict: bool,
}

/// What a name refers to where it is used.
enum Binding {
    /// A slot of the function or program being lowered.
    Local(SlotId),
    /// A slot of the program's scope, used from a function.
    Shared(SlotId),
    /// A slot of an enclosing function or block; `depth` indexes the frame in `outer` that owns it.
    Captured {
        slot: SlotId,
        depth: usize,
    },
    Missing,
}

/// The body of a function: a block, or the expression of an arrow function.
enum Body<'b, 'a> {
    Block(&'b FunctionBody<'a>),
    Expression(&'b Expression<'a>),
}

struct Lowerer<'s> {
    source: &'s str,
    slots: Vec<Slot>,
    initialized: Vec<bool>,
    /// The `let` and `const` slots of a `switch` body: a jump to a later case skips their `init` statements, so an
    /// access the lowering can't prove to follow the `init` is checked when it runs.
    checked_tdz: HashSet<SlotId>,
    /// The scopes of the function or program being lowered.
    scopes: Vec<Scope>,
    targets: Vec<Target>,
    next_target: u32,
    errors: Vec<SourceError>,
    functions: Vec<hir::Function>,
    function: Option<FunctionFrame>,
    /// The enclosing functions, outermost (the program) first.
    outer: Vec<Frame>,
    /// Whether the code being lowered is strict.
    strict: bool,
}

impl Lowerer<'_> {
    /// Declares the names of a program or function body in source order: its top-level declarations, its function
    /// declarations and every `var`, which is hoisted out of blocks and loops.
    fn declare(&mut self, statements: &[Statement<'_>]) {
        for statement in statements {
            if let Statement::FunctionDeclaration(function) = statement {
                if let Some(id) = &function.id {
                    self.declare_name(&id.name, SlotKind::Var, id.span.start);
                }
            } else if let Statement::VariableDeclaration(declaration) = statement {
                let Some(kind) = slot_kind(declaration.kind) else {
                    continue;
                };
                for (name, offset) in bound_names(declaration) {
                    self.declare_name(name, kind, offset);
                }
            } else {
                let mut names = Vec::new();
                var_names(statement, &mut names);
                for (name, offset) in names {
                    self.declare_name(name, SlotKind::Var, offset);
                }
            }
        }
    }

    fn declare_name(&mut self, name: &str, kind: SlotKind, offset: u32) {
        if self.function.is_none() && GLOBAL_CONSTANTS.contains(&name) {
            self.unsupported(offset, &format!("declaring the global constant `{name}`"));
        }
        match self.scopes[0].get(name) {
            Some(&existing) => {
                let existing = self.slots[existing.index()].kind;
                if kind != SlotKind::Var || !matches!(existing, SlotKind::Var | SlotKind::Param) {
                    self.already_declared(name, offset);
                }
            }
            None => {
                let slot = self.new_slot(kind, Some(name.to_owned()));
                self.scopes[0].insert(name.to_owned(), slot);
            }
        }
    }

    fn already_declared(&mut self, name: &str, offset: u32) {
        self.error(offset, format!("`{name}` has already been declared"));
    }

    /// Opens the scope of a block or a `for` header with the `let` and `const` names of `declarations`. A name
    /// declared twice there, or also declared with `var` inside `statements`, is an error at the later declaration.
    fn enter_scope(
        &mut self,
        declarations: &[&VariableDeclaration<'_>],
        statements: &[&Statement<'_>],
    ) {
        let mut scope = Scope::new();
        let mut offsets: HashMap<String, u32> = HashMap::new();
        for declaration in declarations {
            let Some(kind) = slot_kind(declaration.kind) else {
                continue;
            };
            if kind == SlotKind::Var {
                continue;
            }
            for (name, offset) in bound_names(declaration) {
                if scope.contains_key(name) {
                    self.already_declared(name, offset);
                } else {
                    let slot = self.new_slot(kind, Some(name.to_owned()));
                    scope.insert(name.to_owned(), slot);
                    offsets.insert(name.to_owned(), offset);
                }
            }
        }
        let mut vars = Vec::new();
        for statement in statements {
            var_names(statement, &mut vars);
        }
        for (name, offset) in vars {
            if let Some(lexical_offset) = offsets.remove(name) {
                self.already_declared(name, offset.max(lexical_offset));
            }
        }
        self.scopes.push(scope);
    }

    fn find(&self, name: &str) -> Binding {
        if let Some(slot) = self
            .scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name).copied())
            .or_else(|| self_slot(self.function.as_ref(), name))
        {
            return Binding::Local(slot);
        }
        for (depth, frame) in self.outer.iter().enumerate().rev() {
            for (index, scope) in frame.scopes.iter().enumerate().rev() {
                if let Some(&slot) = scope.get(name) {
                    return if depth == 0 && index == 0 {
                        Binding::Shared(slot)
                    } else {
                        Binding::Captured { slot, depth }
                    };
                }
            }
            if let Some(slot) = self_slot(frame.function.as_ref(), name) {
                return Binding::Captured { slot, depth };
            }
        }
        Binding::Missing
    }

    /// Finds the binding of a name that is read or written. A program slot that a function uses becomes shared; a
    /// slot of an enclosing function or block becomes captured, and every function between its owner and the use
    /// captures it, so that each can pass the slot's cell on to the function inside it.
    fn resolve(&mut self, name: &str) -> Binding {
        let binding = self.find(name);
        match binding {
            Binding::Shared(slot) => self.slots[slot.index()].shared = true,
            Binding::Captured { slot, depth } => {
                self.slots[slot.index()].captured = true;
                let inner = self.outer[depth + 1..]
                    .iter_mut()
                    .filter_map(|frame| frame.function.as_mut())
                    .chain(self.function.as_mut());
                for function in inner {
                    if !function.captures.contains(&slot) {
                        function.captures.push(slot);
                    }
                }
            }
            Binding::Local(_) | Binding::Missing => {}
        }
        binding
    }

    /// The captured slots of a scope that is being left, in declaration order, without parameters, which get their
    /// cells when the function starts.
    fn captured_slots(&self, scope: &Scope) -> Vec<SlotId> {
        let mut slots: Vec<SlotId> = scope
            .values()
            .copied()
            .filter(|slot| {
                let slot = &self.slots[slot.index()];
                slot.captured && slot.kind != SlotKind::Param
            })
            .collect();
        slots.sort();
        slots
    }

    /// Prepends a `cell` statement for each captured slot of `scope` to `body`.
    fn with_cells(&self, scope: &Scope, body: Vec<Stmt>) -> Vec<Stmt> {
        self.captured_slots(scope)
            .into_iter()
            .map(Stmt::NewCell)
            .chain(body)
            .collect()
    }

    fn new_slot(&mut self, kind: SlotKind, name: Option<String>) -> SlotId {
        let id = SlotId(u32::try_from(self.slots.len()).expect("fewer than 2^32 slots"));
        self.slots.push(Slot {
            kind,
            name,
            shared: false,
            captured: false,
        });
        self.initialized.push(false);
        if let Some(function) = &mut self.function {
            function.locals.push(id);
        }
        id
    }

    fn error(&mut self, offset: u32, message: String) {
        // A `var` that clashes with both a block's and the program's `let` is reported once.
        if !self
            .errors
            .iter()
            .any(|error| error.offset == offset && error.message == message)
        {
            self.errors.push(SourceError { offset, message });
        }
    }

    fn unsupported(&mut self, offset: u32, construct: &str) -> Expr {
        self.error(offset, format!("{construct} is not supported yet"));
        Expr::Undefined
    }

    fn statements(&mut self, statements: &[Statement<'_>]) -> Vec<Stmt> {
        let mut body = Vec::new();
        for statement in statements {
            self.statement(statement, &mut body);
        }
        body
    }

    /// Lowers the statements of a program or function body whose names `declare` declared. Its function declarations
    /// are hoisted: their functions are stored before the first statement runs.
    fn function_body(&mut self, statements: &[Statement<'_>]) -> Vec<Stmt> {
        let mut body = Vec::new();
        for statement in statements {
            if let Statement::FunctionDeclaration(function) = statement
                && let Some(id) = &function.id
                && let Some(&slot) = self.scopes[0].get(id.name.as_str())
            {
                let value = self.function(function, &id.name, None, FunctionKind::Normal);
                body.push(Stmt::Expr(Expr::Store {
                    slot,
                    value: Box::new(value),
                    tdz: Tdz::Never,
                }));
            }
        }
        for statement in statements {
            if !matches!(statement, Statement::FunctionDeclaration(_)) {
                self.statement(statement, &mut body);
            }
        }
        body
    }

    /// Lowers the statements of a block in the block's own scope.
    fn block(&mut self, statements: &[Statement<'_>]) -> Vec<Stmt> {
        let declarations: Vec<&VariableDeclaration<'_>> = statements
            .iter()
            .filter_map(|statement| match statement {
                Statement::VariableDeclaration(declaration) => Some(&**declaration),
                _ => None,
            })
            .collect();
        let nested: Vec<&Statement<'_>> = statements.iter().collect();
        self.enter_scope(&declarations, &nested);
        let body = self.statements(statements);
        let scope = self
            .scopes
            .pop()
            .expect("the block's scope was entered above");
        self.with_cells(&scope, body)
    }

    /// Lowers the body of an `if`, a loop or a labeled statement; a block statement there lowers to its statements.
    fn substatement(&mut self, statement: &Statement<'_>) -> Vec<Stmt> {
        if let Statement::BlockStatement(block) = statement {
            return self.block(&block.body);
        }
        let mut body = Vec::new();
        self.statement(statement, &mut body);
        body
    }

    fn statement(&mut self, statement: &Statement<'_>, body: &mut Vec<Stmt>) {
        match statement {
            Statement::ExpressionStatement(statement) => {
                body.push(Stmt::Expr(self.expression(&statement.expression)));
            }
            Statement::EmptyStatement(_) => {}
            Statement::VariableDeclaration(declaration) => {
                self.variable_declaration(declaration, body);
            }
            Statement::BlockStatement(block) => {
                let block = self.block(&block.body);
                body.push(Stmt::Block {
                    target: None,
                    body: block,
                });
            }
            Statement::IfStatement(statement) => {
                let test = self.expression(&statement.test);
                let consequent = self.substatement(&statement.consequent);
                let alternate = statement
                    .alternate
                    .as_ref()
                    .map(|alternate| self.substatement(alternate))
                    .unwrap_or_default();
                body.push(Stmt::If {
                    test,
                    consequent,
                    alternate,
                });
            }
            Statement::WhileStatement(_)
            | Statement::DoWhileStatement(_)
            | Statement::ForStatement(_)
            | Statement::ForInStatement(_)
            | Statement::ForOfStatement(_) => self.loop_statement(statement, Vec::new(), body),
            Statement::SwitchStatement(statement) => self.switch_statement(statement, body),
            Statement::LabeledStatement(_) => self.labeled(statement, body),
            Statement::BreakStatement(statement) => {
                if let Some(target) =
                    self.break_target(statement.label.as_ref(), statement.span.start)
                {
                    body.push(Stmt::Break(target));
                }
            }
            Statement::ContinueStatement(statement) => {
                if let Some(target) =
                    self.continue_target(statement.label.as_ref(), statement.span.start)
                {
                    body.push(Stmt::Continue(target));
                }
            }
            Statement::ReturnStatement(statement) => {
                if self.function.is_none() {
                    self.error(statement.span.start, "Illegal return statement".to_owned());
                    return;
                }
                let value = statement
                    .argument
                    .as_ref()
                    .map_or(Expr::Undefined, |argument| self.expression(argument));
                body.push(Stmt::Return(value));
            }
            Statement::ThrowStatement(statement) => {
                body.push(Stmt::Throw(self.expression(&statement.argument)));
            }
            Statement::TryStatement(statement) => {
                let block = self.block(&statement.block.body);
                let catch = statement
                    .handler
                    .as_ref()
                    .map(|handler| self.catch_clause(handler));
                let finally = statement
                    .finalizer
                    .as_ref()
                    .map(|finalizer| self.block(&finalizer.body));
                body.push(Stmt::Try {
                    body: block,
                    catch,
                    finally,
                });
            }
            _ => {
                self.unsupported(statement.span().start, statement_name(statement));
            }
        }
    }

    /// `catch (e) { ... }` stores the caught exception in `e`, a variable of its own scope around the block.
    fn catch_clause(&mut self, handler: &CatchClause<'_>) -> Vec<Stmt> {
        let Some(param) = &handler.param else {
            return self.block(&handler.body.body);
        };
        let BindingPattern::BindingIdentifier(id) = &param.pattern else {
            self.unsupported(param.pattern.span().start, "destructuring");
            return self.block(&handler.body.body);
        };
        let name = id.name.as_str();
        for statement in &handler.body.body {
            if let Statement::VariableDeclaration(declaration) = statement
                && declaration.kind != VariableDeclarationKind::Var
            {
                for (declared, offset) in bound_names(declaration) {
                    if declared == name {
                        self.already_declared(name, offset);
                    }
                }
            }
            let mut vars = Vec::new();
            var_names(statement, &mut vars);
            for (declared, offset) in vars {
                if declared == name {
                    self.unsupported(offset, "a `var` with the name of its catch parameter");
                }
            }
        }
        let slot = self.new_slot(SlotKind::Let, Some(id.name.to_string()));
        self.initialized[slot.index()] = true;
        self.scopes.push(Scope::from([(id.name.to_string(), slot)]));
        let mut body = vec![Stmt::Init {
            slot,
            value: Expr::Caught,
        }];
        body.extend(self.block(&handler.body.body));
        let scope = self
            .scopes
            .pop()
            .expect("the catch parameter's scope was entered above");
        self.with_cells(&scope, body)
    }

    fn enter_target(&mut self, labels: Vec<String>, is_loop: bool) -> TargetId {
        let id = TargetId(self.next_target);
        self.next_target += 1;
        self.targets.push(Target {
            id,
            labels,
            is_loop,
            is_switch: false,
        });
        id
    }

    /// `A: B: statement` gives `statement` both labels. A loop is its own target; any other statement becomes a
    /// block that `break A` leaves.
    fn labeled(&mut self, mut statement: &Statement<'_>, body: &mut Vec<Stmt>) {
        let mut labels: Vec<String> = Vec::new();
        while let Statement::LabeledStatement(labeled) = statement {
            let name = labeled.label.name.as_str();
            if labels.iter().any(|label| label == name) || self.find_label(name).is_some() {
                self.error(
                    labeled.label.span.start,
                    format!("Label '{name}' has already been declared"),
                );
            }
            labels.push(name.to_owned());
            statement = &labeled.body;
        }
        match statement {
            Statement::WhileStatement(_)
            | Statement::DoWhileStatement(_)
            | Statement::ForStatement(_)
            | Statement::ForInStatement(_)
            | Statement::ForOfStatement(_) => self.loop_statement(statement, labels, body),
            _ => {
                let target = self.enter_target(labels, false);
                let inner = self.substatement(statement);
                self.targets.pop();
                body.push(Stmt::Block {
                    target: Some(target),
                    body: inner,
                });
            }
        }
    }

    fn find_label(&self, name: &str) -> Option<&Target> {
        self.targets
            .iter()
            .rev()
            .find(|target| target.labels.iter().any(|label| label == name))
    }

    fn innermost_loop(&self) -> Option<TargetId> {
        self.targets
            .iter()
            .rev()
            .find(|target| target.is_loop)
            .map(|target| target.id)
    }

    fn break_target(
        &mut self,
        label: Option<&LabelIdentifier<'_>>,
        offset: u32,
    ) -> Option<TargetId> {
        let Some(label) = label else {
            let target = self
                .targets
                .iter()
                .rev()
                .find(|target| target.is_loop || target.is_switch)
                .map(|target| target.id);
            if target.is_none() {
                self.error(offset, "Illegal break statement".to_owned());
            }
            return target;
        };
        self.labeled_target(label).map(|(id, _)| id)
    }

    fn continue_target(
        &mut self,
        label: Option<&LabelIdentifier<'_>>,
        offset: u32,
    ) -> Option<TargetId> {
        let Some(label) = label else {
            let target = self.innermost_loop();
            if target.is_none() {
                self.error(
                    offset,
                    "Illegal continue statement: no surrounding iteration statement".to_owned(),
                );
            }
            return target;
        };
        let (id, is_loop) = self.labeled_target(label)?;
        if !is_loop {
            self.error(
                offset,
                format!(
                    "Illegal continue statement: '{}' does not denote an iteration statement",
                    label.name
                ),
            );
            return None;
        }
        Some(id)
    }

    fn labeled_target(&mut self, label: &LabelIdentifier<'_>) -> Option<(TargetId, bool)> {
        let name = label.name.as_str();
        let found = self
            .find_label(name)
            .map(|target| (target.id, target.is_loop));
        if found.is_none() {
            self.error(label.span.start, format!("Undefined label '{name}'"));
        }
        found
    }

    /// The parts of a loop are lowered in source order, so a read of a `let` that comes before its declaration in
    /// the source is checked. The body is a scope that every iteration enters afresh: its `init` statements run
    /// again, so each iteration has its own `let` variables.
    fn loop_statement(
        &mut self,
        statement: &Statement<'_>,
        labels: Vec<String>,
        body: &mut Vec<Stmt>,
    ) {
        match statement {
            Statement::WhileStatement(statement) => {
                let target = self.enter_target(labels, true);
                let test = self.expression(&statement.test);
                let inner = self.substatement(&statement.body);
                self.targets.pop();
                body.push(Stmt::Loop {
                    target,
                    test: Some(test),
                    update: None,
                    body: inner,
                    test_first: true,
                    fresh: Vec::new(),
                });
            }
            Statement::DoWhileStatement(statement) => {
                let target = self.enter_target(labels, true);
                let inner = self.substatement(&statement.body);
                let test = self.expression(&statement.test);
                self.targets.pop();
                body.push(Stmt::Loop {
                    target,
                    test: Some(test),
                    update: None,
                    body: inner,
                    test_first: false,
                    fresh: Vec::new(),
                });
            }
            Statement::ForStatement(statement) => self.for_statement(statement, labels, body),
            Statement::ForOfStatement(statement) => self.for_of_statement(statement, labels, body),
            Statement::ForInStatement(statement) => self.for_in_statement(statement, labels, body),
            _ => unreachable!("only loops are lowered as loops"),
        }
    }

    /// `switch` lowers to a block that `break` leaves. The tests run in order until one is strictly equal to the
    /// discriminant, which selects its case, or else the `default` case, or else none. Each case's statements run
    /// when the selected case is that one or an earlier one, which is the fall-through.
    fn switch_statement(&mut self, statement: &SwitchStatement<'_>, body: &mut Vec<Stmt>) {
        let discriminant = self.expression(&statement.discriminant);
        let declarations: Vec<&VariableDeclaration<'_>> = statement
            .cases
            .iter()
            .flat_map(|case| &case.consequent)
            .filter_map(|statement| match statement {
                Statement::VariableDeclaration(declaration) => Some(&**declaration),
                _ => None,
            })
            .collect();
        let nested: Vec<&Statement<'_>> = statement
            .cases
            .iter()
            .flat_map(|case| &case.consequent)
            .collect();
        self.enter_scope(&declarations, &nested);
        let lexical: Vec<SlotId> = self
            .scopes
            .last()
            .expect("the switch's scope was entered above")
            .values()
            .copied()
            .collect();
        self.checked_tdz.extend(&lexical);
        let target = TargetId(self.next_target);
        self.next_target += 1;
        self.targets.push(Target {
            id: target,
            labels: Vec::new(),
            is_loop: false,
            is_switch: true,
        });
        let value = self.new_slot(SlotKind::Temp, None);
        let selected = self.new_slot(SlotKind::Temp, None);
        let load = |slot| Expr::Load {
            slot,
            tdz: Tdz::Never,
        };
        let select = |case: usize| {
            vec![Stmt::Expr(Expr::Store {
                slot: selected,
                value: Box::new(Expr::Number(case as f64)),
                tdz: Tdz::Never,
            })]
        };
        let tests: Vec<(usize, Expr)> = statement
            .cases
            .iter()
            .enumerate()
            .filter_map(|(index, case)| case.test.as_ref().map(|test| (index, test)))
            .map(|(index, test)| (index, self.expression(test)))
            .collect();
        let fallback = statement
            .cases
            .iter()
            .position(|case| case.test.is_none())
            .unwrap_or(statement.cases.len());
        let selection =
            tests
                .into_iter()
                .rev()
                .fold(select(fallback), |alternate, (index, test)| {
                    vec![Stmt::If {
                        test: Expr::Binary {
                            op: BinaryOp::StrictEq,
                            left: Box::new(load(value)),
                            right: Box::new(test),
                        },
                        consequent: select(index),
                        alternate,
                    }]
                });
        let mut inner = vec![Stmt::Expr(Expr::Store {
            slot: value,
            value: Box::new(discriminant),
            tdz: Tdz::Never,
        })];
        inner.extend(selection);
        for (index, case) in statement.cases.iter().enumerate() {
            for slot in &lexical {
                self.initialized[slot.index()] = false;
            }
            let consequent = self.statements(&case.consequent);
            inner.push(Stmt::If {
                test: Expr::Binary {
                    op: BinaryOp::Le,
                    left: Box::new(load(selected)),
                    right: Box::new(Expr::Number(index as f64)),
                },
                consequent,
                alternate: Vec::new(),
            });
        }
        self.targets.pop();
        let scope = self
            .scopes
            .pop()
            .expect("the switch's scope was entered above");
        // A cell is the only per-entry storage a slot has, so each entry into the switch starts its `let` and
        // `const` variables uninitialized again, also when a jump skips their `init` statements.
        for slot in &lexical {
            self.slots[slot.index()].captured = true;
        }
        body.push(Stmt::Block {
            target: Some(target),
            body: self.with_cells(&scope, inner),
        });
    }

    /// `for (target of value) body` lowers to a loop over an iterator in a temporary. A `let` or `const` target gets
    /// its own scope: `value` is evaluated in it, before the variable is initialized, and each iteration enters it
    /// afresh, so each has its own variable.
    fn for_of_statement(
        &mut self,
        statement: &ForOfStatement<'_>,
        labels: Vec<String>,
        body: &mut Vec<Stmt>,
    ) {
        if statement.r#await {
            self.unsupported(statement.span.start, "`for await`");
            return;
        }
        self.for_each(
            &statement.left,
            &statement.right,
            &statement.body,
            labels,
            body,
            |lowerer, value| {
                let text = lowerer.iterable_text(&statement.right);
                Expr::Iterate {
                    value: Box::new(value),
                    text,
                }
            },
        );
    }

    /// `for (target in value) body` loops like `for`-`of`, over the keys `for`-`in` enumerates.
    fn for_in_statement(
        &mut self,
        statement: &ForInStatement<'_>,
        labels: Vec<String>,
        body: &mut Vec<Stmt>,
    ) {
        if let ForStatementLeft::VariableDeclaration(declaration) = &statement.left
            && declaration
                .declarations
                .iter()
                .any(|declarator| declarator.init.is_some())
        {
            self.unsupported(
                declaration.span.start,
                "an initializer in a `for`-`in` head",
            );
            return;
        }
        self.for_each(
            &statement.left,
            &statement.right,
            &statement.body,
            labels,
            body,
            |_, value| Expr::EnumerateKeys(Box::new(value)),
        );
    }

    /// Lowers a loop over an iterator in a temporary, which `iterator_of` makes from the value. A `let` or `const`
    /// target gets its own scope: `value` is evaluated in it, before the variable is initialized, and each iteration
    /// enters it afresh, so each has its own variable.
    fn for_each(
        &mut self,
        left: &ForStatementLeft<'_>,
        right: &Expression<'_>,
        loop_body: &Statement<'_>,
        labels: Vec<String>,
        body: &mut Vec<Stmt>,
        iterator_of: impl FnOnce(&mut Self, Expr) -> Expr,
    ) {
        let declaration = match left {
            ForStatementLeft::VariableDeclaration(declaration) => Some(&**declaration),
            _ => None,
        };
        let lexical =
            declaration.filter(|declaration| declaration.kind != VariableDeclarationKind::Var);
        if let Some(declaration) = lexical {
            self.enter_scope(&[declaration], &[loop_body]);
        }
        let iterator = self.new_slot(SlotKind::Temp, None);
        let value = self.expression(right);
        let value = iterator_of(self, value);
        let load_iterator = || {
            Box::new(Expr::Load {
                slot: iterator,
                tdz: Tdz::Never,
            })
        };
        let start = Stmt::Expr(Expr::Store {
            slot: iterator,
            value: Box::new(value),
            tdz: Tdz::Never,
        });
        let element = Expr::IteratorValue(load_iterator());
        let assign = match declaration {
            Some(declaration) => self.for_of_declaration(declaration, element),
            None => self.for_of_target(left, element),
        };
        let target = self.enter_target(labels, true);
        let inner = self.substatement(loop_body);
        self.targets.pop();
        let mut iteration: Vec<Stmt> = assign.into_iter().collect();
        iteration.extend(inner);
        let (start, iteration) = match lexical {
            Some(_) => {
                let scope = self
                    .scopes
                    .pop()
                    .expect("the declaration's scope was entered above");
                (
                    self.with_cells(&scope, vec![start]),
                    self.with_cells(&scope, iteration),
                )
            }
            None => (vec![start], iteration),
        };
        body.extend(start);
        body.push(Stmt::Loop {
            target,
            test: Some(Expr::IteratorStep(load_iterator())),
            update: None,
            body: iteration,
            test_first: true,
            fresh: Vec::new(),
        });
    }

    /// The statement that stores the element in the variable a `for`-`of` declaration declares.
    fn for_of_declaration(
        &mut self,
        declaration: &VariableDeclaration<'_>,
        element: Expr,
    ) -> Option<Stmt> {
        let Some(kind) = slot_kind(declaration.kind) else {
            self.unsupported(declaration.span.start, "a `using` declaration");
            return None;
        };
        let [declarator] = declaration.declarations.as_slice() else {
            return None;
        };
        let BindingPattern::BindingIdentifier(id) = &declarator.id else {
            self.unsupported(declarator.id.span().start, "destructuring");
            return None;
        };
        let scope = if kind == SlotKind::Var {
            self.scopes.first()
        } else {
            self.scopes.last()
        };
        let slot = scope
            .and_then(|scope| scope.get(id.name.as_str()))
            .copied()?;
        if kind == SlotKind::Var {
            return Some(Stmt::Expr(Expr::Store {
                slot,
                value: Box::new(element),
                tdz: Tdz::Never,
            }));
        }
        self.initialized[slot.index()] = true;
        Some(Stmt::Init {
            slot,
            value: element,
        })
    }

    /// The statement that assigns the element to the variable or property a `for`-`of` loop names.
    fn for_of_target(&mut self, left: &ForStatementLeft<'_>, element: Expr) -> Option<Stmt> {
        let target = left.as_assignment_target()?;
        if let Some(member) = target.as_member_expression() {
            let (object, key) = self.member(member)?;
            return Some(Stmt::Expr(Expr::Set {
                object: Box::new(object),
                key: Box::new(key),
                value: Box::new(element),
            }));
        }
        let AssignmentTarget::AssignmentTargetIdentifier(identifier) = target else {
            self.unsupported(target.span().start, assignment_target_name(target));
            return None;
        };
        let (slot, tdz) = self.writable_slot(identifier)?;
        Some(Stmt::Expr(Expr::Store {
            slot,
            value: Box::new(element),
            tdz,
        }))
    }

    /// A `for` whose header declares `let` or `const` lowers to a block with the declaration and the loop. The loop
    /// gives each iteration fresh copies of the header's captured variables.
    fn for_statement(
        &mut self,
        statement: &ForStatement<'_>,
        labels: Vec<String>,
        body: &mut Vec<Stmt>,
    ) {
        let lexical = match &statement.init {
            Some(ForStatementInit::VariableDeclaration(declaration))
                if declaration.kind != VariableDeclarationKind::Var =>
            {
                Some(&**declaration)
            }
            _ => None,
        };
        if let Some(declaration) = lexical {
            self.enter_scope(&[declaration], &[&statement.body]);
        }
        let mut header = Vec::new();
        match &statement.init {
            Some(ForStatementInit::VariableDeclaration(declaration)) => {
                self.variable_declaration(declaration, &mut header);
            }
            Some(init) => {
                if let Some(expression) = init.as_expression() {
                    header.push(Stmt::Expr(self.expression(expression)));
                }
            }
            None => {}
        }
        let target = self.enter_target(labels, true);
        let test = statement.test.as_ref().map(|test| self.expression(test));
        let update = statement
            .update
            .as_ref()
            .map(|update| self.expression(update));
        let inner = self.substatement(&statement.body);
        self.targets.pop();
        let fresh = match lexical {
            Some(_) => self.captured_slots(self.scopes.last().expect("the header's scope")),
            None => Vec::new(),
        };
        header.push(Stmt::Loop {
            target,
            test,
            update,
            body: inner,
            test_first: true,
            fresh,
        });
        if lexical.is_some() {
            let scope = self
                .scopes
                .pop()
                .expect("the header's scope was entered above");
            body.push(Stmt::Block {
                target: None,
                body: self.with_cells(&scope, header),
            });
        } else {
            body.extend(header);
        }
    }

    fn variable_declaration(
        &mut self,
        declaration: &VariableDeclaration<'_>,
        body: &mut Vec<Stmt>,
    ) {
        let Some(kind) = slot_kind(declaration.kind) else {
            self.unsupported(declaration.span.start, "a `using` declaration");
            return;
        };
        for declarator in &declaration.declarations {
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                self.unsupported(declarator.id.span().start, "destructuring");
                continue;
            };
            let name = id.name.as_str();
            let scope = if kind == SlotKind::Var {
                self.scopes.first()
            } else {
                self.scopes.last()
            };
            let Some(slot) = scope.and_then(|scope| scope.get(name)).copied() else {
                continue;
            };
            let value = declarator
                .init
                .as_ref()
                .map(|init| self.named_expression(init, name));
            if kind == SlotKind::Var {
                if let Some(value) = value {
                    body.push(Stmt::Expr(Expr::Store {
                        slot,
                        value: Box::new(value),
                        tdz: Tdz::Never,
                    }));
                }
            } else {
                body.push(Stmt::Init {
                    slot,
                    value: value.unwrap_or(Expr::Undefined),
                });
                self.initialized[slot.index()] = true;
            }
        }
    }

    fn expression(&mut self, expression: &Expression<'_>) -> Expr {
        match expression {
            Expression::ParenthesizedExpression(parenthesized) => {
                self.expression(&parenthesized.expression)
            }
            Expression::NumericLiteral(literal) => Expr::Number(literal.value),
            Expression::BooleanLiteral(literal) => Expr::Boolean(literal.value),
            Expression::NullLiteral(_) => Expr::Null,
            Expression::StringLiteral(literal) => {
                Expr::String(literal.value.encode_utf16().collect())
            }
            Expression::TemplateLiteral(template) => self.template(template),
            Expression::StaticMemberExpression(member) if self.is_object_prototype(member) => {
                Expr::ObjectPrototype
            }
            Expression::StaticMemberExpression(member)
                if member.property.name == "constructor"
                    && self.function_prototype_object(&member.object).is_some() =>
            {
                let function = self
                    .function_prototype_object(&member.object)
                    .expect("matched above");
                self.dynamic_code(function)
            }
            Expression::ComputedMemberExpression(member)
                if self.function_prototype_object(&member.object).is_some() =>
            {
                let function = self
                    .function_prototype_object(&member.object)
                    .expect("matched above");
                self.expression(&member.expression);
                self.dynamic_code(function)
            }
            Expression::StaticMemberExpression(member) if self.is_function_prototype(member) => {
                let Expression::Identifier(function) = member.object.without_parentheses() else {
                    unreachable!("`is_function_prototype` matched the identifier `Function`");
                };
                self.undeclared(function)
            }
            Expression::StaticMemberExpression(member) if !member.optional => Expr::Get {
                object: Box::new(self.expression(&member.object)),
                key: Box::new(property_name(&member.property.name)),
            },
            Expression::ComputedMemberExpression(member) if !member.optional => Expr::Get {
                object: Box::new(self.expression(&member.object)),
                key: Box::new(self.expression(&member.expression)),
            },
            Expression::ObjectExpression(object) => self.object_literal(object),
            Expression::ArrayExpression(array) => self.array_literal(array),
            Expression::Identifier(identifier) => self.read(identifier),
            Expression::UnaryExpression(unary) => self.unary(unary),
            Expression::BinaryExpression(binary) => self.binary(binary),
            Expression::AssignmentExpression(assignment) => self.assignment(assignment),
            Expression::UpdateExpression(update) => self.update(update),
            Expression::SequenceExpression(sequence) => Expr::Sequence(
                sequence
                    .expressions
                    .iter()
                    .map(|expression| self.expression(expression))
                    .collect(),
            ),
            Expression::CallExpression(call) => self.call(call),
            Expression::NewExpression(new) => self.new_expression(new),
            Expression::ThisExpression(_) => self.this(),
            Expression::ConditionalExpression(conditional) => Expr::Conditional {
                test: Box::new(self.expression(&conditional.test)),
                consequent: Box::new(self.expression(&conditional.consequent)),
                alternate: Box::new(self.expression(&conditional.alternate)),
            },
            Expression::FunctionExpression(function) => self.function_expression(function, ""),
            Expression::ArrowFunctionExpression(arrow) => self.arrow(arrow, ""),
            Expression::LogicalExpression(logical) => Expr::Logical {
                op: match logical.operator {
                    LogicalOperator::And => LogicalOp::And,
                    LogicalOperator::Or => LogicalOp::Or,
                    LogicalOperator::Coalesce => LogicalOp::Nullish,
                },
                left: Box::new(self.expression(&logical.left)),
                right: Box::new(self.expression(&logical.right)),
            },
            _ => self.unsupported(expression.span().start, expression_name(expression)),
        }
    }

    /// `Object.prototype` where the program declares no `Object` of its own. No other use of `Object` is supported.
    fn is_object_prototype(&self, member: &StaticMemberExpression<'_>) -> bool {
        !member.optional
            && member.property.name == "prototype"
            && member.object.without_parentheses().is_specific_id("Object")
            && matches!(self.find("Object"), Binding::Missing)
    }

    /// `Function.prototype` where the program declares no `Function` of its own. It runs no code from a string,
    /// so it stays a construct that is not supported yet rather than a rejected one.
    fn is_function_prototype(&self, member: &StaticMemberExpression<'_>) -> bool {
        !member.optional
            && member.property.name == "prototype"
            && member
                .object
                .without_parentheses()
                .is_specific_id("Function")
            && matches!(self.find("Function"), Binding::Missing)
    }

    /// The identifier `Function` when `object` is `Function.prototype`, whose `constructor` is `Function`; a computed
    /// key may name it.
    fn function_prototype_object<'e>(
        &self,
        object: &'e Expression<'_>,
    ) -> Option<&'e IdentifierReference<'e>> {
        let Expression::StaticMemberExpression(member) = object.without_parentheses() else {
            return None;
        };
        if !self.is_function_prototype(member) {
            return None;
        }
        match member.object.without_parentheses() {
            Expression::Identifier(identifier) => Some(identifier),
            _ => None,
        }
    }

    /// The entries of an object literal in source order. `__proto__: value` with a name or string key sets the
    /// prototype; a shorthand or computed `__proto__` is an ordinary property.
    fn object_literal(&mut self, object: &ObjectExpression<'_>) -> Expr {
        let mut properties = Vec::with_capacity(object.properties.len());
        let mut has_proto = false;
        for property in &object.properties {
            let property = match property {
                ObjectPropertyKind::ObjectProperty(property) => property,
                ObjectPropertyKind::MethodProperty(method) => {
                    match method.kind {
                        ObjectMethodKind::Method => {
                            if let Some(property) = self.method(method) {
                                properties.push(property);
                            }
                        }
                        ObjectMethodKind::Get => {
                            self.unsupported(method.span.start, "a getter");
                        }
                        ObjectMethodKind::Set => {
                            self.unsupported(method.span.start, "a setter");
                        }
                    }
                    continue;
                }
                ObjectPropertyKind::SpreadProperty(spread) => {
                    self.unsupported(spread.span.start, "a spread property");
                    continue;
                }
            };
            let name = property.key.literal_name();
            if !property.shorthand && property.key.is_specific_literal_name("__proto__") {
                if has_proto {
                    self.error(
                        property.span.start,
                        "Duplicate __proto__ fields are not allowed in object literals".to_string(),
                    );
                }
                has_proto = true;
                properties.push(Property::Proto(self.expression(&property.value)));
                continue;
            }
            let (key, value) = match name {
                Some(name) => {
                    let key = Expr::String(name.as_js_str().encode_utf16().collect());
                    let value = match name.as_str() {
                        Some(name) => self.named_expression(&property.value, name),
                        None => self.expression(&property.value),
                    };
                    (key, value)
                }
                None => match property.key.as_expression() {
                    Some(key) => {
                        let key = self.expression(key);
                        if is_anonymous_function(&property.value) {
                            let value = self.named_expression(&property.value, "");
                            properties.push(Property::NamedInit { key, value });
                            continue;
                        }
                        (key, self.expression(&property.value))
                    }
                    None => {
                        self.unsupported(property.key.span().start, "a private name");
                        continue;
                    }
                },
            };
            properties.push(Property::Init { key, value });
        }
        Expr::Object(properties)
    }

    /// `key() {}` in an object literal: a method named after its key, or, for a computed key, named when the object
    /// is made.
    fn method(&mut self, method: &ObjectMethodProperty<'_>) -> Option<Property> {
        if let Some(name) = method.key.literal_name() {
            let key = Expr::String(name.as_js_str().encode_utf16().collect());
            let value = match name.as_str() {
                Some(name) => self.function(&method.value, name, None, FunctionKind::Method),
                None => self.function(&method.value, "", None, FunctionKind::Method),
            };
            return Some(Property::Init { key, value });
        }
        let Some(key) = method.key.as_expression() else {
            self.unsupported(method.key.span().start, "a private name");
            return None;
        };
        let key = self.expression(key);
        let value = self.function(&method.value, "", None, FunctionKind::Method);
        Some(Property::NamedInit { key, value })
    }

    /// The elements of an array literal in source order; an elision is a hole.
    fn array_literal(&mut self, array: &ArrayExpression<'_>) -> Expr {
        let mut elements = Vec::with_capacity(array.elements.len());
        for element in &array.elements {
            match element {
                ArrayExpressionElement::SpreadElement(spread) => {
                    self.unsupported(spread.span.start, "a spread element");
                }
                ArrayExpressionElement::Elision(_) => elements.push(None),
                _ => {
                    if let Some(expression) = element.as_expression() {
                        elements.push(Some(self.expression(expression)));
                    }
                }
            }
        }
        Expr::Array(elements)
    }

    /// The object and the key of a property reference.
    fn member(&mut self, member: &MemberExpression<'_>) -> Option<(Expr, Expr)> {
        if let Some(function) = self.function_prototype_object(member.object()) {
            let constructor = match member {
                MemberExpression::StaticMemberExpression(member) => {
                    member.property.name == "constructor"
                }
                MemberExpression::ComputedMemberExpression(member) => {
                    self.expression(&member.expression);
                    true
                }
                MemberExpression::PrivateFieldExpression(_) => false,
            };
            if constructor {
                self.dynamic_code(function);
                return None;
            }
        }
        match member {
            MemberExpression::StaticMemberExpression(member) => Some((
                self.expression(&member.object),
                property_name(&member.property.name),
            )),
            MemberExpression::ComputedMemberExpression(member) => Some((
                self.expression(&member.object),
                self.expression(&member.expression),
            )),
            MemberExpression::PrivateFieldExpression(field) => {
                self.unsupported(field.span.start, "property access");
                None
            }
        }
    }

    /// Stores an operand of a property update in a temporary, so that it is evaluated once; a literal stays as it is.
    fn evaluate_once(&mut self, operand: Expr, setup: &mut Vec<Expr>) -> Expr {
        if matches!(operand, Expr::String(_) | Expr::Number(_)) {
            return operand;
        }
        let temp = self.new_slot(SlotKind::Temp, None);
        setup.push(Expr::Store {
            slot: temp,
            value: Box::new(operand),
            tdz: Tdz::Never,
        });
        Expr::Load {
            slot: temp,
            tdz: Tdz::Never,
        }
    }

    /// `object[key] op= value` and `++object[key]`: evaluates the object and the key once, reads the property, and
    /// writes what `update` makes of the old value. `result` turns the write into the value of the expression.
    fn update_property(
        &mut self,
        member: &MemberExpression<'_>,
        update: impl FnOnce(&mut Self, Expr) -> Expr,
        result: impl FnOnce(&mut Self, Expr) -> Vec<Expr>,
    ) -> Expr {
        let Some((object, key)) = self.member(member) else {
            return Expr::Undefined;
        };
        let mut sequence = Vec::new();
        let object = self.evaluate_once(object, &mut sequence);
        let key = self.evaluate_once(key, &mut sequence);
        let old_value = Expr::Get {
            object: Box::new(object.clone()),
            key: Box::new(key.clone()),
        };
        let value = update(self, old_value);
        let set = Expr::Set {
            object: Box::new(object),
            key: Box::new(key),
            value: Box::new(value),
        };
        sequence.extend(result(self, set));
        Expr::Sequence(sequence)
    }

    /// Lowers the value assigned to `name` in a declaration or an assignment: an anonymous function takes the name.
    fn named_expression(&mut self, expression: &Expression<'_>, name: &str) -> Expr {
        match expression.without_parentheses() {
            Expression::FunctionExpression(function) if function.id.is_none() => {
                self.function_expression(function, name)
            }
            Expression::ArrowFunctionExpression(arrow) => self.arrow(arrow, name),
            _ => self.expression(expression),
        }
    }

    fn function_expression(&mut self, function: &Function<'_>, inferred_name: &str) -> Expr {
        match &function.id {
            Some(id) => self.function(function, &id.name, Some(id), FunctionKind::Normal),
            None => self.function(function, inferred_name, None, FunctionKind::Normal),
        }
    }

    fn function(
        &mut self,
        function: &Function<'_>,
        name: &str,
        self_name: Option<&BindingIdentifier<'_>>,
        kind: FunctionKind,
    ) -> Expr {
        if function.generator {
            return self.unsupported(function.span.start, "a generator function");
        }
        if function.r#async {
            return self.unsupported(function.span.start, "an async function");
        }
        let Some(body) = &function.body else {
            return self.unsupported(function.span.start, "a function without a body");
        };
        self.lower_function(
            name,
            self_name,
            &function.params,
            Body::Block(body),
            function.span,
            kind,
        )
    }

    fn arrow(&mut self, arrow: &ArrowFunctionExpression<'_>, name: &str) -> Expr {
        if arrow.r#async {
            return self.unsupported(arrow.span.start, "an async function");
        }
        let body = match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => Body::Block(body),
            body => match body.as_expression() {
                Some(expression) => Body::Expression(expression),
                None => return self.unsupported(arrow.span.start, "this arrow function"),
            },
        };
        self.lower_function(
            name,
            None,
            &arrow.params,
            body,
            arrow.span,
            FunctionKind::Arrow,
        )
    }

    /// Lowers a function in its own frame: its parameters, `var`s and top-level `let`s are the root scope. A name of
    /// an enclosing function or block is captured; one of the program's root scope is shared. The function is strict
    /// when its enclosing code is or its body says `"use strict"`.
    fn lower_function(
        &mut self,
        name: &str,
        self_name: Option<&BindingIdentifier<'_>>,
        params: &FormalParameters<'_>,
        body: Body<'_, '_>,
        span: Span,
        kind: FunctionKind,
    ) -> Expr {
        let strict =
            self.strict || matches!(body, Body::Block(block) if block.has_use_strict_directive());
        self.outer.push(Frame {
            scopes: std::mem::replace(&mut self.scopes, vec![Scope::new()]),
            targets: std::mem::take(&mut self.targets),
            function: self.function.replace(FunctionFrame {
                locals: Vec::new(),
                self_name: None,
                captures: Vec::new(),
                kind,
                this_slot: None,
            }),
            strict: std::mem::replace(&mut self.strict, strict),
        });
        let self_slot = self_name.map(|id| {
            let slot = self.new_slot(SlotKind::Const, Some(id.name.to_string()));
            self.initialized[slot.index()] = true;
            if let Some(function) = &mut self.function {
                function.self_name = Some((id.name.to_string(), slot));
            }
            slot
        });
        let mut param_slots = Vec::with_capacity(params.items.len());
        for param in &params.items {
            if let Some(initializer) = &param.initializer {
                self.unsupported(initializer.span().start, "a default parameter value");
            }
            let BindingPattern::BindingIdentifier(id) = &param.pattern else {
                self.unsupported(param.pattern.span().start, "destructuring");
                continue;
            };
            let slot = match self.scopes[0].get(id.name.as_str()) {
                Some(&slot) => slot,
                None => {
                    let slot = self.new_slot(SlotKind::Param, Some(id.name.to_string()));
                    self.scopes[0].insert(id.name.to_string(), slot);
                    slot
                }
            };
            param_slots.push(slot);
        }
        if let Some(rest) = &params.rest {
            self.unsupported(rest.span.start, "a rest parameter");
        }
        let body = match body {
            Body::Block(block) => {
                self.declare(&block.statements);
                self.function_body(&block.statements)
            }
            Body::Expression(expression) => vec![Stmt::Return(self.expression(expression))],
        };
        let mut body = self.with_cells(&self.scopes[0], body);
        let frame = self
            .outer
            .pop()
            .expect("the enclosing frame was pushed above");
        self.scopes = frame.scopes;
        self.targets = frame.targets;
        self.strict = frame.strict;
        let function = std::mem::replace(&mut self.function, frame.function)
            .expect("the function frame was set above");
        if let Some(slot) = function.this_slot {
            body.splice(
                0..0,
                [
                    Stmt::NewCell(slot),
                    Stmt::Init {
                        slot,
                        value: Expr::This,
                    },
                ],
            );
        }
        let id =
            FunctionId(u32::try_from(self.functions.len()).expect("fewer than 2^32 functions"));
        self.functions.push(hir::Function {
            name: name.to_owned(),
            params: param_slots,
            self_slot,
            locals: function.locals,
            captures: function.captures,
            body,
            source: self.source[span.start as usize..span.end as usize].to_owned(),
            kind,
            strict,
        });
        Expr::Function(id)
    }

    /// `` `a${x}b` `` lowers to `"a" + ToString(x) + "b"`; a template starts with its first string, or with its
    /// first substitution when that string is empty.
    fn template(&mut self, template: &TemplateLiteral<'_>) -> Expr {
        let mut quasis = template.quasis.iter().map(|quasi| {
            quasi
                .value
                .cooked
                .map_or_else(Vec::new, |cooked| cooked.encode_utf16().collect())
        });
        let mut value = Expr::String(quasis.next().unwrap_or_default());
        for (expression, quasi) in template.expressions.iter().zip(quasis) {
            let substitution = Expr::Unary {
                op: UnaryOp::ToString,
                operand: Box::new(self.expression(expression)),
            };
            value = match value {
                Expr::String(units) if units.is_empty() => substitution,
                value => Expr::Binary {
                    op: BinaryOp::Add,
                    left: Box::new(value),
                    right: Box::new(substitution),
                },
            };
            if !quasi.is_empty() {
                value = Expr::Binary {
                    op: BinaryOp::Add,
                    left: Box::new(value),
                    right: Box::new(Expr::String(quasi)),
                };
            }
        }
        value
    }

    fn read(&mut self, identifier: &IdentifierReference<'_>) -> Expr {
        let name = identifier.name.as_str();
        match self.resolve(name) {
            Binding::Local(slot) => Expr::Load {
                slot,
                tdz: self.tdz(slot, false),
            },
            Binding::Shared(slot) => Expr::Load {
                slot,
                tdz: self.tdz(slot, true),
            },
            Binding::Captured { slot, .. } => Expr::Load {
                slot,
                tdz: self.tdz(slot, true),
            },
            Binding::Missing => match name {
                "undefined" => Expr::Undefined,
                "NaN" => Expr::Number(f64::NAN),
                "Infinity" => Expr::Number(f64::INFINITY),
                "arguments" if self.function.is_some() => {
                    self.unsupported(identifier.span.start, "`arguments`")
                }
                // A value of the global `eval` or `Function` can reach a call that runs a string as code.
                name if is_dynamic_code(name) => self.dynamic_code(identifier),
                _ => match ErrorConstructor::from_name(name) {
                    Some(constructor) => Expr::ErrorConstructor(constructor),
                    None if NODE_GLOBALS.contains(&name) => self.undeclared(identifier),
                    None => Expr::Undeclared(name.to_owned()),
                },
            },
        }
    }

    /// Whether reading the name throws a ReferenceError because no scope declares it and it is no global.
    fn is_undeclared(&self, name: &str) -> bool {
        matches!(self.find(name), Binding::Missing)
            && !GLOBAL_CONSTANTS.contains(&name)
            && !NODE_GLOBALS.contains(&name)
            && ErrorConstructor::from_name(name).is_none()
    }

    fn dynamic_code(&mut self, identifier: &IdentifierReference<'_>) -> Expr {
        self.error(
            identifier.span.start,
            format!(
                "`{}` is not supported: all code must be known at build time",
                identifier.name
            ),
        );
        Expr::Undefined
    }

    fn undeclared(&mut self, identifier: &IdentifierReference<'_>) -> Expr {
        self.error(
            identifier.span.start,
            format!(
                "`{}` is not supported yet: it is not declared in this file",
                identifier.name
            ),
        );
        Expr::Undefined
    }

    /// A `let` or `const` that a function uses from the program or an enclosing function or block may be accessed
    /// before or after its `init` statement ran; any other slot is in its temporal dead zone where the lowering has
    /// not passed its `init` statement yet.
    fn tdz(&self, slot: SlotId, outside: bool) -> Tdz {
        if !matches!(
            self.slots[slot.index()].kind,
            SlotKind::Let | SlotKind::Const
        ) {
            Tdz::Never
        } else if outside {
            Tdz::Check
        } else if self.initialized[slot.index()] {
            Tdz::Never
        } else if self.checked_tdz.contains(&slot) {
            Tdz::Check
        } else {
            Tdz::Always
        }
    }

    fn unary(&mut self, unary: &UnaryExpression<'_>) -> Expr {
        if unary.operator == UnaryOperator::Typeof
            && let Expression::Identifier(identifier) = unary.argument.without_parentheses()
            && self.is_undeclared(&identifier.name)
        {
            return Expr::String("undefined".encode_utf16().collect());
        }
        let op = match unary.operator {
            UnaryOperator::UnaryNegation => UnaryOp::Neg,
            UnaryOperator::UnaryPlus => UnaryOp::ToNumber,
            UnaryOperator::LogicalNot => UnaryOp::Not,
            UnaryOperator::Typeof => UnaryOp::TypeOf,
            UnaryOperator::Void => UnaryOp::Void,
            UnaryOperator::Delete => return self.delete(unary),
            UnaryOperator::BitwiseNot => UnaryOp::BitNot,
        };
        Expr::Unary {
            op,
            operand: Box::new(self.expression(&unary.argument)),
        }
    }

    /// `delete object[key]` removes a property; deleting any other value than a variable is `true`.
    fn delete(&mut self, unary: &UnaryExpression<'_>) -> Expr {
        let argument = unary.argument.without_parentheses();
        if let Some(member) = argument.as_member_expression()
            && !member.optional()
        {
            let Some((object, key)) = self.member(member) else {
                return Expr::Undefined;
            };
            return Expr::Delete {
                object: Box::new(object),
                key: Box::new(key),
            };
        }
        if matches!(argument, Expression::Identifier(_)) {
            return self.unsupported(unary.span.start, "the `delete` operator on a variable");
        }
        Expr::Sequence(vec![self.expression(argument), Expr::Boolean(true)])
    }

    fn binary(&mut self, binary: &BinaryExpression<'_>) -> Expr {
        if binary.operator == BinaryOperator::In {
            return Expr::Has {
                key: Box::new(self.expression(&binary.left)),
                object: Box::new(self.expression(&binary.right)),
            };
        }
        if binary.operator == BinaryOperator::Instanceof {
            if let Expression::Identifier(target) = binary.right.without_parentheses()
                && target.name == "Function"
                && matches!(self.find("Function"), Binding::Missing)
            {
                self.expression(&binary.left);
                return self.undeclared(target);
            }
            return Expr::InstanceOf {
                value: Box::new(self.expression(&binary.left)),
                target: Box::new(self.expression(&binary.right)),
            };
        }
        let (op, negate) = match binary.operator {
            BinaryOperator::Addition => (BinaryOp::Add, false),
            BinaryOperator::Subtraction => (BinaryOp::Sub, false),
            BinaryOperator::Multiplication => (BinaryOp::Mul, false),
            BinaryOperator::Division => (BinaryOp::Div, false),
            BinaryOperator::Remainder => (BinaryOp::Rem, false),
            BinaryOperator::Exponential => (BinaryOp::Exp, false),
            BinaryOperator::BitwiseAnd => (BinaryOp::BitAnd, false),
            BinaryOperator::BitwiseOR => (BinaryOp::BitOr, false),
            BinaryOperator::BitwiseXOR => (BinaryOp::BitXor, false),
            BinaryOperator::ShiftLeft => (BinaryOp::Shl, false),
            BinaryOperator::ShiftRight => (BinaryOp::Shr, false),
            BinaryOperator::ShiftRightZeroFill => (BinaryOp::UShr, false),
            BinaryOperator::Equality => (BinaryOp::LooseEq, false),
            BinaryOperator::Inequality => (BinaryOp::LooseEq, true),
            BinaryOperator::StrictEquality => (BinaryOp::StrictEq, false),
            BinaryOperator::StrictInequality => (BinaryOp::StrictEq, true),
            BinaryOperator::LessThan => (BinaryOp::Lt, false),
            BinaryOperator::LessEqualThan => (BinaryOp::Le, false),
            BinaryOperator::GreaterThan => (BinaryOp::Gt, false),
            BinaryOperator::GreaterEqualThan => (BinaryOp::Ge, false),
            _ => {
                let operator = format!("the `{}` operator", binary.operator.as_str());
                return self.unsupported(binary.span.start, &operator);
            }
        };
        let compared = Expr::Binary {
            op,
            left: Box::new(self.expression(&binary.left)),
            right: Box::new(self.expression(&binary.right)),
        };
        if negate {
            Expr::Unary {
                op: UnaryOp::Not,
                operand: Box::new(compared),
            }
        } else {
            compared
        }
    }

    fn assignment(&mut self, assignment: &AssignmentExpression<'_>) -> Expr {
        let op = match assignment.operator {
            AssignmentOperator::Assign => None,
            AssignmentOperator::Addition => Some(BinaryOp::Add),
            AssignmentOperator::Subtraction => Some(BinaryOp::Sub),
            AssignmentOperator::Multiplication => Some(BinaryOp::Mul),
            AssignmentOperator::Division => Some(BinaryOp::Div),
            AssignmentOperator::Remainder => Some(BinaryOp::Rem),
            AssignmentOperator::Exponential => Some(BinaryOp::Exp),
            AssignmentOperator::BitwiseAnd => Some(BinaryOp::BitAnd),
            AssignmentOperator::BitwiseOR => Some(BinaryOp::BitOr),
            AssignmentOperator::BitwiseXOR => Some(BinaryOp::BitXor),
            AssignmentOperator::ShiftLeft => Some(BinaryOp::Shl),
            AssignmentOperator::ShiftRight => Some(BinaryOp::Shr),
            AssignmentOperator::ShiftRightZeroFill => Some(BinaryOp::UShr),
            AssignmentOperator::LogicalAnd => {
                return self.logical_assignment(assignment, LogicalOp::And);
            }
            AssignmentOperator::LogicalOr => {
                return self.logical_assignment(assignment, LogicalOp::Or);
            }
            AssignmentOperator::LogicalNullish => {
                return self.logical_assignment(assignment, LogicalOp::Nullish);
            }
        };
        if let Some(member) = assignment.left.as_member_expression() {
            return self.assign_property(member, op, &assignment.right);
        }
        let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
            return self.unsupported(
                assignment.left.span().start,
                assignment_target_name(&assignment.left),
            );
        };
        let Some((slot, tdz)) = self.writable_slot(target) else {
            self.expression(&assignment.right);
            return Expr::Undefined;
        };
        let value = match op {
            None => self.named_expression(&assignment.right, &target.name),
            Some(op) => Expr::Binary {
                op,
                left: Box::new(Expr::Load { slot, tdz }),
                right: Box::new(self.expression(&assignment.right)),
            },
        };
        Expr::Store {
            slot,
            value: Box::new(value),
            tdz,
        }
    }

    /// `target op= value` is `target op (target = value)`: when the target's value decides, neither the value is
    /// evaluated nor the target written. A property's object and key are evaluated once.
    fn logical_assignment(&mut self, assignment: &AssignmentExpression<'_>, op: LogicalOp) -> Expr {
        if let Some(member) = assignment.left.as_member_expression() {
            let Some((object, key)) = self.member(member) else {
                return Expr::Undefined;
            };
            let mut sequence = Vec::new();
            let object = self.evaluate_once(object, &mut sequence);
            let key = self.evaluate_once(key, &mut sequence);
            sequence.push(Expr::Logical {
                op,
                left: Box::new(Expr::Get {
                    object: Box::new(object.clone()),
                    key: Box::new(key.clone()),
                }),
                right: Box::new(Expr::Set {
                    object: Box::new(object),
                    key: Box::new(key),
                    value: Box::new(self.expression(&assignment.right)),
                }),
            });
            return Expr::Sequence(sequence);
        }
        let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
            return self.unsupported(
                assignment.left.span().start,
                assignment_target_name(&assignment.left),
            );
        };
        let Some((slot, tdz)) = self.writable_slot(target) else {
            self.expression(&assignment.right);
            return Expr::Undefined;
        };
        Expr::Logical {
            op,
            left: Box::new(Expr::Load { slot, tdz }),
            right: Box::new(Expr::Store {
                slot,
                value: Box::new(self.named_expression(&assignment.right, &target.name)),
                tdz,
            }),
        }
    }

    /// `object[key] = value` evaluates the object, the key and the value in order; a compound assignment reads the
    /// property between the key and the value.
    fn assign_property(
        &mut self,
        member: &MemberExpression<'_>,
        op: Option<BinaryOp>,
        right: &Expression<'_>,
    ) -> Expr {
        let Some(op) = op else {
            let Some((object, key)) = self.member(member) else {
                self.expression(right);
                return Expr::Undefined;
            };
            return Expr::Set {
                object: Box::new(object),
                key: Box::new(key),
                value: Box::new(self.expression(right)),
            };
        };
        self.update_property(
            member,
            |lowerer, old_value| Expr::Binary {
                op,
                left: Box::new(old_value),
                right: Box::new(lowerer.expression(right)),
            },
            |_, set| vec![set],
        )
    }

    /// `object[key]++` gives the old numeric value through a temporary, `++object[key]` the new one.
    fn update_member(
        &mut self,
        update: &UpdateExpression<'_>,
        member: &MemberExpression<'_>,
    ) -> Expr {
        let op = match update.operator {
            UpdateOperator::Increment => BinaryOp::Add,
            UpdateOperator::Decrement => BinaryOp::Sub,
        };
        let old = (!update.prefix).then(|| self.new_slot(SlotKind::Temp, None));
        self.update_property(
            member,
            |_, old_value| {
                let number = Expr::Unary {
                    op: UnaryOp::ToNumber,
                    operand: Box::new(old_value),
                };
                let number = match old {
                    Some(slot) => Expr::Store {
                        slot,
                        value: Box::new(number),
                        tdz: Tdz::Never,
                    },
                    None => number,
                };
                Expr::Binary {
                    op,
                    left: Box::new(number),
                    right: Box::new(Expr::Number(1.0)),
                }
            },
            |_, set| match old {
                Some(slot) => vec![
                    set,
                    Expr::Load {
                        slot,
                        tdz: Tdz::Never,
                    },
                ],
                None => vec![set],
            },
        )
    }

    fn update(&mut self, update: &UpdateExpression<'_>) -> Expr {
        if let Some(member) = update.argument.as_member_expression() {
            return self.update_member(update, member);
        }
        let SimpleAssignmentTarget::AssignmentTargetIdentifier(target) = &update.argument else {
            return self.unsupported(update.argument.span().start, "this update target");
        };
        let Some((slot, tdz)) = self.writable_slot(target) else {
            return Expr::Undefined;
        };
        let op = match update.operator {
            UpdateOperator::Increment => BinaryOp::Add,
            UpdateOperator::Decrement => BinaryOp::Sub,
        };
        let old_value = Expr::Unary {
            op: UnaryOp::ToNumber,
            operand: Box::new(Expr::Load { slot, tdz }),
        };
        let store = |value: Expr| Expr::Store {
            slot,
            value: Box::new(Expr::Binary {
                op,
                left: Box::new(value),
                right: Box::new(Expr::Number(1.0)),
            }),
            tdz,
        };
        if update.prefix {
            return store(old_value);
        }
        let temp = self.new_slot(SlotKind::Temp, None);
        let load_temp = || Expr::Load {
            slot: temp,
            tdz: Tdz::Never,
        };
        Expr::Sequence(vec![
            Expr::Store {
                slot: temp,
                value: Box::new(old_value),
                tdz: Tdz::Never,
            },
            store(load_temp()),
            load_temp(),
        ])
    }

    fn writable_slot(&mut self, target: &IdentifierReference<'_>) -> Option<(SlotId, Tdz)> {
        let name = target.name.as_str();
        let (slot, outside) = match self.resolve(name) {
            Binding::Local(slot) => (slot, false),
            Binding::Shared(slot) | Binding::Captured { slot, .. } => (slot, true),
            Binding::Missing => {
                if is_dynamic_code(name) {
                    self.dynamic_code(target);
                } else {
                    self.undeclared(target);
                }
                return None;
            }
        };
        if self.slots[slot.index()].kind == SlotKind::Const {
            self.error(
                target.span.start,
                format!("cannot assign to `{name}` because it is a constant"),
            );
            return None;
        }
        Some((slot, self.tdz(slot, outside)))
    }

    /// A call through a property is a method call, which passes the object as `this`. `console.log(...)` is the only
    /// method of `console`.
    fn call(&mut self, call: &CallExpression<'_>) -> Expr {
        if !call.optional && self.is_console_log(&call.callee) {
            return Expr::ConsoleLog(self.arguments(&call.arguments));
        }
        if call.optional || self.is_console_method(&call.callee) {
            return self.unsupported(call.span.start, "a call other than `console.log(...)`");
        }
        if let Some(member) = call.callee.without_parentheses().as_member_expression() {
            let Some((object, key)) = self.member(member) else {
                return Expr::Undefined;
            };
            return Expr::CallMethod {
                object: Box::new(object),
                key: Box::new(key),
                arguments: self.arguments(&call.arguments),
                text: self.callee_text(&call.callee),
            };
        }
        let callee = self.expression(&call.callee);
        Expr::Call {
            callee: Box::new(callee),
            arguments: self.arguments(&call.arguments),
            text: self.callee_text(&call.callee),
        }
    }

    fn new_expression(&mut self, new: &NewExpression<'_>) -> Expr {
        Expr::New {
            callee: Box::new(self.expression(&new.callee)),
            arguments: self.arguments(&new.arguments),
            text: self.callee_text(&new.callee),
        }
    }

    /// `this` of a function that is no arrow is the `this` of its call, and at the top level the module's `this`. An
    /// arrow uses the `this` of the innermost enclosing function that is no arrow: that function stores it in a slot
    /// that the arrow, and every function between them, captures.
    fn this(&mut self) -> Expr {
        match &self.function {
            None => return Expr::ModuleThis,
            Some(function) if function.kind != FunctionKind::Arrow => return Expr::This,
            Some(_) => {}
        }
        let depth = self
            .outer
            .iter()
            .rposition(|frame| {
                frame
                    .function
                    .as_ref()
                    .is_none_or(|function| function.kind != FunctionKind::Arrow)
            })
            .expect("the program's frame is the outermost");
        let Some(owner) = self.outer[depth].function.as_mut() else {
            return Expr::ModuleThis;
        };
        let slot = match owner.this_slot {
            Some(slot) => slot,
            None => {
                let slot = SlotId(u32::try_from(self.slots.len()).expect("fewer than 2^32 slots"));
                self.slots.push(Slot {
                    kind: SlotKind::Const,
                    name: Some("this".to_owned()),
                    shared: false,
                    captured: true,
                });
                self.initialized.push(true);
                owner.locals.push(slot);
                owner.this_slot = Some(slot);
                slot
            }
        };
        let inner = self.outer[depth + 1..]
            .iter_mut()
            .filter_map(|frame| frame.function.as_mut())
            .chain(self.function.as_mut());
        for function in inner {
            if !function.captures.contains(&slot) {
                function.captures.push(slot);
            }
        }
        Expr::Load {
            slot,
            tdz: Tdz::Never,
        }
    }

    fn arguments(&mut self, arguments: &[Argument<'_>]) -> Vec<Expr> {
        let mut args = Vec::with_capacity(arguments.len());
        for argument in arguments {
            match argument {
                Argument::SpreadElement(spread) => {
                    args.push(self.unsupported(spread.span.start, "a spread argument"));
                }
                _ => {
                    if let Some(expression) = argument.as_expression() {
                        args.push(self.expression(expression));
                    }
                }
            }
        }
        args
    }

    /// How V8 names a callee that is not a function in its TypeError.
    fn callee_text(&self, callee: &Expression<'_>) -> String {
        match callee.without_parentheses() {
            Expression::Identifier(identifier) => identifier.name.to_string(),
            Expression::NumericLiteral(literal) => {
                self.source[literal.span.start as usize..literal.span.end as usize].to_owned()
            }
            Expression::StringLiteral(literal) => format!("\"{}\"", literal.value.display()),
            Expression::BooleanLiteral(literal) => literal.value.to_string(),
            Expression::NullLiteral(_) => "null".to_owned(),
            Expression::CallExpression(call) => format!("{}(...)", self.callee_text(&call.callee)),
            Expression::StaticMemberExpression(member) => {
                format!(
                    "{}.{}",
                    self.callee_text(&member.object),
                    member.property.name
                )
            }
            Expression::ComputedMemberExpression(member) => {
                let object = self.callee_text(&member.object);
                match member.expression.without_parentheses() {
                    Expression::StringLiteral(key) => format!("{object}.{}", key.value.display()),
                    key => format!("{object}[{}]", self.callee_text(key)),
                }
            }
            _ => "(intermediate value)".to_owned(),
        }
    }

    /// How V8 names a value that is not iterable in its TypeError.
    fn iterable_text(&self, value: &Expression<'_>) -> String {
        match value.without_parentheses() {
            Expression::CallExpression(call) => format!(
                "{} is not a function or its return value",
                self.callee_text(&call.callee)
            ),
            Expression::ObjectExpression(object) if object.properties.is_empty() => "{}".to_owned(),
            Expression::ObjectExpression(_) => "{(intermediate value)}".to_owned(),
            value => self.callee_text(value),
        }
    }

    /// `console.<name>(...)` other than `console.log`, where the program declares no `console` of its own.
    fn is_console_method(&self, callee: &Expression<'_>) -> bool {
        callee
            .without_parentheses()
            .as_member_expression()
            .is_some_and(|member| {
                member
                    .object()
                    .without_parentheses()
                    .is_specific_id("console")
            })
            && matches!(self.find("console"), Binding::Missing)
    }

    fn is_console_log(&self, callee: &Expression<'_>) -> bool {
        let Expression::StaticMemberExpression(member) = callee.without_parentheses() else {
            return false;
        };
        !member.optional
            && member.property.name == "log"
            && member
                .object
                .without_parentheses()
                .is_specific_id("console")
            && matches!(self.find("console"), Binding::Missing)
    }
}

fn property_name(name: &str) -> Expr {
    Expr::String(name.encode_utf16().collect())
}

/// An expression that `named_expression` would name: an arrow or a function expression without its own name.
fn is_anonymous_function(expression: &Expression<'_>) -> bool {
    match expression.without_parentheses() {
        Expression::FunctionExpression(function) => function.id.is_none(),
        Expression::ArrowFunctionExpression(_) => true,
        _ => false,
    }
}

fn self_slot(function: Option<&FunctionFrame>, name: &str) -> Option<SlotId> {
    function
        .and_then(|function| function.self_name.as_ref())
        .filter(|(self_name, _)| self_name == name)
        .map(|&(_, slot)| slot)
}

fn slot_kind(kind: VariableDeclarationKind) -> Option<SlotKind> {
    match kind {
        VariableDeclarationKind::Var => Some(SlotKind::Var),
        VariableDeclarationKind::Let => Some(SlotKind::Let),
        VariableDeclarationKind::Const => Some(SlotKind::Const),
        VariableDeclarationKind::Using | VariableDeclarationKind::AwaitUsing => None,
    }
}

/// The names a `var`, `let` or `const` declaration binds, with their offsets; destructuring is reported when the
/// declaration is lowered.
fn bound_names<'a>(
    declaration: &'a VariableDeclaration<'_>,
) -> impl Iterator<Item = (&'a str, u32)> {
    declaration
        .declarations
        .iter()
        .filter_map(|declarator| match &declarator.id {
            BindingPattern::BindingIdentifier(id) => Some((id.name.as_str(), id.span.start)),
            _ => None,
        })
}

/// The globals whose values run a string as code.
fn is_dynamic_code(name: &str) -> bool {
    matches!(name, "eval" | "Function")
}

/// Collects the names that `var` declarations in `statement` and the statements nested in it bind, in source order.
fn var_names<'a>(statement: &'a Statement<'_>, names: &mut Vec<(&'a str, u32)>) {
    match statement {
        Statement::VariableDeclaration(declaration)
            if declaration.kind == VariableDeclarationKind::Var =>
        {
            names.extend(bound_names(declaration));
        }
        Statement::BlockStatement(block) => {
            for statement in &block.body {
                var_names(statement, names);
            }
        }
        Statement::IfStatement(statement) => {
            var_names(&statement.consequent, names);
            if let Some(alternate) = &statement.alternate {
                var_names(alternate, names);
            }
        }
        Statement::WhileStatement(statement) => var_names(&statement.body, names),
        Statement::DoWhileStatement(statement) => var_names(&statement.body, names),
        Statement::ForStatement(statement) => {
            if let Some(ForStatementInit::VariableDeclaration(declaration)) = &statement.init
                && declaration.kind == VariableDeclarationKind::Var
            {
                names.extend(bound_names(declaration));
            }
            var_names(&statement.body, names);
        }
        Statement::ForOfStatement(statement) => {
            if let ForStatementLeft::VariableDeclaration(declaration) = &statement.left
                && declaration.kind == VariableDeclarationKind::Var
            {
                names.extend(bound_names(declaration));
            }
            var_names(&statement.body, names);
        }
        Statement::ForInStatement(statement) => {
            if let ForStatementLeft::VariableDeclaration(declaration) = &statement.left
                && declaration.kind == VariableDeclarationKind::Var
            {
                names.extend(bound_names(declaration));
            }
            var_names(&statement.body, names);
        }
        Statement::SwitchStatement(statement) => {
            for statement in statement.cases.iter().flat_map(|case| &case.consequent) {
                var_names(statement, names);
            }
        }
        Statement::LabeledStatement(statement) => var_names(&statement.body, names),
        Statement::TryStatement(statement) => {
            let blocks = std::iter::once(&statement.block)
                .chain(statement.handler.as_ref().map(|handler| &handler.body))
                .chain(&statement.finalizer);
            for block in blocks {
                for statement in &block.body {
                    var_names(statement, names);
                }
            }
        }
        _ => {}
    }
}

fn statement_name(statement: &Statement<'_>) -> &'static str {
    match statement {
        Statement::BlockStatement(_) => "a block statement",
        Statement::BreakStatement(_) => "`break`",
        Statement::ContinueStatement(_) => "`continue`",
        Statement::DebuggerStatement(_) => "`debugger`",
        Statement::DoWhileStatement(_) => "a `do`-`while` loop",
        Statement::ForInStatement(_) => "a `for`-`in` loop",
        Statement::ForOfStatement(_) => "a `for`-`of` loop",
        Statement::ForStatement(_) => "a `for` loop",
        Statement::IfStatement(_) => "an `if` statement",
        Statement::LabeledStatement(_) => "a labeled statement",
        Statement::ReturnStatement(_) => "`return`",
        Statement::SwitchStatement(_) => "a `switch` statement",
        Statement::ThrowStatement(_) => "`throw`",
        Statement::TryStatement(_) => "a `try` statement",
        Statement::WhileStatement(_) => "a `while` loop",
        Statement::WithStatement(_) => "a `with` statement",
        Statement::FunctionDeclaration(_) => "a function declaration in a block",
        Statement::ClassDeclaration(_) => "a class declaration",
        Statement::ImportDeclaration(_) => "an `import` declaration",
        Statement::ExportAllDeclaration(_)
        | Statement::ExportDefaultDeclaration(_)
        | Statement::ExportDeclaration(_)
        | Statement::ExportNamedDeclaration(_)
        | Statement::ExportFromDeclaration(_) => "an `export` declaration",
        Statement::ExpressionStatement(_)
        | Statement::EmptyStatement(_)
        | Statement::VariableDeclaration(_) => "this statement",
        Statement::TSTypeAliasDeclaration(_)
        | Statement::TSInterfaceDeclaration(_)
        | Statement::TSEnumDeclaration(_)
        | Statement::TSExternalModuleDeclaration(_)
        | Statement::TSNamespaceDeclaration(_)
        | Statement::TSGlobalDeclaration(_)
        | Statement::TSImportEqualsDeclaration(_)
        | Statement::TSExportAssignment(_)
        | Statement::TSNamespaceExportDeclaration(_) => "a TypeScript declaration",
    }
}

fn expression_name(expression: &Expression<'_>) -> &'static str {
    match expression {
        Expression::BigIntLiteral(_) => "a BigInt literal",
        Expression::RegExpLiteral(_) => "a regular expression literal",
        Expression::Super(_) => "`super`",
        Expression::ArrayExpression(_) => "an array literal",
        Expression::AwaitExpression(_) => "`await`",
        Expression::ChainExpression(_) => "optional chaining",
        Expression::ClassExpression(_) => "a class expression",
        Expression::ConditionalExpression(_) => "the conditional operator `?:`",
        Expression::ImportExpression(_) => "`import()`",
        Expression::NewExpression(_) => "`new`",
        Expression::ObjectExpression(_) => "an object literal",
        Expression::TaggedTemplateExpression(_) => "a tagged template",
        Expression::ThisExpression(_) => "`this`",
        Expression::YieldExpression(_) => "`yield`",
        Expression::PrivateInExpression(_) => "a private `in` check",
        Expression::ImportMeta(_) => "`import.meta`",
        Expression::NewTarget(_) => "`new.target`",
        Expression::JSXElement(_) | Expression::JSXFragment(_) => "JSX",
        Expression::V8IntrinsicExpression(_) => "a V8 intrinsic",
        Expression::ComputedMemberExpression(_)
        | Expression::StaticMemberExpression(_)
        | Expression::PrivateFieldExpression(_) => "property access",
        Expression::TSAsExpression(_)
        | Expression::TSSatisfiesExpression(_)
        | Expression::TSTypeAssertion(_)
        | Expression::TSNonNullExpression(_)
        | Expression::TSInstantiationExpression(_) => "a TypeScript expression",
        Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::StringLiteral(_)
        | Expression::TemplateLiteral(_)
        | Expression::Identifier(_)
        | Expression::AssignmentExpression(_)
        | Expression::BinaryExpression(_)
        | Expression::CallExpression(_)
        | Expression::ArrowFunctionExpression(_)
        | Expression::FunctionExpression(_)
        | Expression::LogicalExpression(_)
        | Expression::ParenthesizedExpression(_)
        | Expression::SequenceExpression(_)
        | Expression::UnaryExpression(_)
        | Expression::UpdateExpression(_) => "this expression",
    }
}

fn assignment_target_name(target: &AssignmentTarget<'_>) -> &'static str {
    match target {
        AssignmentTarget::ArrayAssignmentTarget(_)
        | AssignmentTarget::ObjectAssignmentTarget(_) => "destructuring",
        AssignmentTarget::TSAsExpression(_)
        | AssignmentTarget::TSSatisfiesExpression(_)
        | AssignmentTarget::TSNonNullExpression(_)
        | AssignmentTarget::TSTypeAssertion(_) => "a TypeScript expression",
        AssignmentTarget::AssignmentTargetIdentifier(_)
        | AssignmentTarget::ComputedMemberExpression(_)
        | AssignmentTarget::StaticMemberExpression(_)
        | AssignmentTarget::PrivateFieldExpression(_) => "property access",
    }
}

#[cfg(test)]
mod tests {
    use super::property_name;
    use crate::{Diagnostic, Expr, FunctionId, FunctionKind, Property, SlotId, Stmt, Tdz, lower};

    fn body(source: &str) -> Vec<String> {
        let program = lower(source).unwrap_or_else(|errors| panic!("{source}: {errors:?}"));
        program
            .to_string()
            .split_once("body\n")
            .expect("text has a body")
            .1
            .lines()
            .map(|line| line.trim().to_owned())
            .collect()
    }

    fn errors(source: &str) -> Vec<Diagnostic> {
        match lower(source) {
            Ok(program) => panic!("{source} lowered to\n{program}"),
            Err(errors) => errors,
        }
    }

    fn only_error(source: &str) -> (usize, usize, String) {
        let errors = errors(source);
        assert_eq!(errors.len(), 1, "{source}: {errors:?}");
        let position = errors[0].position.expect("error has a position");
        (position.line, position.column, errors[0].message.clone())
    }

    #[test]
    fn literals_lower_to_constants() {
        assert_eq!(
            body("1; 0.5; true; false; null; undefined; NaN; Infinity;"),
            [
                "expr 1",
                "expr 0.5",
                "expr true",
                "expr false",
                "expr null",
                "expr undefined",
                "expr NaN",
                "expr Infinity"
            ]
        );
    }

    #[test]
    fn declarations_get_one_slot_per_name() {
        let program = lower("var a = 1; let b; const c = 2; var a;").expect("lowers");

        assert_eq!(
            program.to_string(),
            "slots\n  $0 var a\n  $1 let b\n  $2 const c\nbody\n  \
             expr (store $0:a 1)\n  init $1:b undefined\n  init $2:c 2\n"
        );
    }

    #[test]
    fn var_can_be_read_before_its_declaration_without_a_check() {
        assert_eq!(
            body("a; var a = 1;"),
            ["expr (load $0:a)", "expr (store $0:a 1)"]
        );
    }

    #[test]
    fn read_before_let_declaration_is_tdz_checked() {
        assert_eq!(
            body("a; let a = 1;"),
            ["expr (load-tdz $0:a)", "init $0:a 1"]
        );
    }

    #[test]
    fn read_before_const_declaration_is_tdz_checked() {
        assert_eq!(
            body("console.log(c); const c = 1;"),
            ["expr (console.log (load-tdz $0:c))", "init $0:c 1"]
        );
    }

    #[test]
    fn read_in_own_initializer_is_tdz_checked() {
        assert_eq!(
            body("let a = a + 1;"),
            ["init $0:a (add (load-tdz $0:a) 1)"]
        );
    }

    #[test]
    fn read_of_an_earlier_declarator_in_the_same_declaration_is_not_checked() {
        assert_eq!(
            body("let a = 1, b = a;"),
            ["init $0:a 1", "init $1:b (load $0:a)"]
        );
    }

    #[test]
    fn read_after_declaration_is_not_checked() {
        assert_eq!(
            body("let a; a; const c = 1; c;"),
            [
                "init $0:a undefined",
                "expr (load $0:a)",
                "init $1:c 1",
                "expr (load $1:c)"
            ]
        );
    }

    #[test]
    fn assignment_before_let_declaration_is_tdz_checked() {
        assert_eq!(
            body("a = 2; a += 1; let a;"),
            [
                "expr (store-tdz $0:a 2)",
                "expr (store-tdz $0:a (add (load-tdz $0:a) 1))",
                "init $0:a undefined"
            ]
        );
    }

    #[test]
    fn compound_assignment_desugars_to_load_operation_store() {
        assert_eq!(
            body("var x; x -= 1; x *= 2; x /= 3; x %= 4; x += 5;"),
            [
                "expr (store $0:x (sub (load $0:x) 1))",
                "expr (store $0:x (mul (load $0:x) 2))",
                "expr (store $0:x (div (load $0:x) 3))",
                "expr (store $0:x (rem (load $0:x) 4))",
                "expr (store $0:x (add (load $0:x) 5))"
            ]
        );
    }

    #[test]
    fn prefix_update_stores_the_numeric_value_plus_one() {
        assert_eq!(
            body("let i = 0; ++i; --i;"),
            [
                "init $0:i 0",
                "expr (store $0:i (add (to-number (load $0:i)) 1))",
                "expr (store $0:i (sub (to-number (load $0:i)) 1))"
            ]
        );
    }

    #[test]
    fn postfix_update_returns_the_old_numeric_value_through_a_temporary() {
        let program = lower("let i = 0; console.log(i++);").expect("lowers");

        assert_eq!(
            program.to_string(),
            "slots\n  $0 let i\n  $1 temp\nbody\n  init $0:i 0\n  expr (console.log \
             (sequence (store $1 (to-number (load $0:i))) (store $0:i (add (load $1) 1)) (load $1)))\n"
        );
    }

    #[test]
    fn operators_map_to_runtime_operations() {
        assert_eq!(
            body("1 + 2 - 3 * 4 / 5 % 6;"),
            ["expr (sub (add 1 2) (rem (div (mul 3 4) 5) 6))"]
        );
        assert_eq!(
            body("1 == 2; 1 === 2; 1 < 2; 1 <= 2; 1 > 2; 1 >= 2;"),
            [
                "expr (loose-eq 1 2)",
                "expr (strict-eq 1 2)",
                "expr (lt 1 2)",
                "expr (le 1 2)",
                "expr (gt 1 2)",
                "expr (ge 1 2)"
            ]
        );
        assert_eq!(
            body("-1; +true; !0; typeof null; void 0;"),
            [
                "expr (neg 1)",
                "expr (to-number true)",
                "expr (not 0)",
                "expr (typeof null)",
                "expr (void 0)"
            ]
        );
    }

    #[test]
    fn inequality_desugars_to_negated_equality() {
        assert_eq!(
            body("1 != 2; 1 !== 2;"),
            ["expr (not (loose-eq 1 2))", "expr (not (strict-eq 1 2))"]
        );
    }

    #[test]
    fn parentheses_and_comma_operator_are_lowered() {
        assert_eq!(body("((1)), (2, 3);"), ["expr (sequence 1 (sequence 2 3))"]);
    }

    #[test]
    fn console_log_takes_any_number_of_arguments() {
        assert_eq!(
            body("console.log(); console.log(1, true, null);"),
            ["expr (console.log)", "expr (console.log 1 true null)"]
        );
    }

    #[test]
    fn empty_statements_and_directives_produce_nothing() {
        assert_eq!(body("'use strict';;;"), Vec::<String>::new());
    }

    #[test]
    fn assigning_to_a_const_is_an_error_with_position() {
        for (source, column) in [
            ("const c = 1;\nc = 2;", 1),
            ("const c = 1;\nc += 2;", 1),
            ("const c = 1;\nc |= 2;", 1),
            ("const c = 1;\nc ||= 2;", 1),
            ("const c = 1;\nc ??= 2;", 1),
            ("const c = 1;\nc++;", 1),
            ("const c = 1;\n--c;", 3),
            ("c = 2;\nconst c = 1;", 1),
        ] {
            let (line, actual_column, message) = only_error(source);
            let expected_line = if source.starts_with("const") { 2 } else { 1 };

            assert_eq!((line, actual_column), (expected_line, column), "{source}");
            assert_eq!(message, "cannot assign to `c` because it is a constant");
        }
    }

    #[test]
    fn redeclaring_a_lexical_name_is_an_error() {
        for source in [
            "let a;\nlet a;",
            "const a = 1;\nlet a;",
            "var a;\nlet a;",
            "let a;\nvar a;",
        ] {
            let (line, column, message) = only_error(source);

            assert_eq!((line, column), (2, 5), "{source}");
            assert_eq!(message, "`a` has already been declared");
        }
    }

    #[test]
    fn unsupported_constructs_are_errors_that_name_them() {
        for (source, construct) in [
            (
                "var o; for (var k = 1 in o) {}",
                "an initializer in a `for`-`in` head",
            ),
            ("var o; for (var [v] of o) {}", "destructuring"),
            ("var o, v; for ([v] of o) {}", "destructuring"),
            (
                "async function f(o) { for await (var v of o) {} }",
                "an async function",
            ),
            ("var o; [...o];", "a spread element"),
            (
                "if (1) { function f() {} }",
                "a function declaration in a block",
            ),
            ("function* g() {}", "a generator function"),
            ("async function g() {}", "an async function"),
            ("(function (a = 1) {});", "a default parameter value"),
            ("(function (...a) {});", "a rest parameter"),
            ("((a, [b]) => a);", "destructuring"),
            ("(function () { arguments; });", "`arguments`"),
            ("class A {}", "a class declaration"),
            ("var t; t`a`;", "a tagged template"),
            ("var o; o?.length;", "optional chaining"),
            ("1n;", "a BigInt literal"),
            ("/a/;", "a regular expression literal"),
            ("({ get a() {} });", "a getter"),
            ("({ set a(v) {} });", "a setter"),
            ("var o; ({ ...o });", "a spread property"),
            ("var o; delete o;", "the `delete` operator on a variable"),
            ("async () => 1;", "an async function"),
            ("console.error(1);", "a call other than `console.log(...)`"),
            ("console?.log(1);", "optional chaining"),
            ("console.log?.(1);", "optional chaining"),
            ("var a; console.log(...a);", "a spread argument"),
            ("var a, b; [a] = b;", "destructuring"),
            ("let [a] = 1;", "destructuring"),
            ("try {} catch ([e]) {}", "destructuring"),
            ("import a from 'a';", "an `import` declaration"),
            ("export const b = 1;", "an `export` declaration"),
        ] {
            let errors = errors(source);

            assert!(
                errors
                    .iter()
                    .any(|error| error.message == format!("{construct} is not supported yet")),
                "{source}: {errors:?}"
            );
            assert!(
                errors.iter().all(|error| error.position.is_some()),
                "{source}: {errors:?}"
            );
        }
    }

    #[test]
    fn undeclared_globals_and_writes_are_errors_that_name_them() {
        let (line, column, message) = only_error("1;\n  Math;");

        assert_eq!((line, column), (2, 3));
        assert_eq!(
            message,
            "`Math` is not supported yet: it is not declared in this file"
        );
        assert_eq!(
            only_error("x = 1;").2,
            "`x` is not supported yet: it is not declared in this file"
        );
        for source in ["Object;", "Object.keys;", "Object['prototype'];"] {
            assert_eq!(
                only_error(source).2,
                "`Object` is not supported yet: it is not declared in this file"
            );
        }
        for name in [
            "parseInt",
            "globalThis",
            "require",
            "SyntaxError",
            "arguments",
        ] {
            assert_eq!(
                only_error(&format!("{name};")).2,
                format!("`{name}` is not supported yet: it is not declared in this file")
            );
        }
        assert_eq!(
            only_error("typeof Math;").2,
            "`Math` is not supported yet: it is not declared in this file"
        );
    }

    #[test]
    fn reading_any_other_undeclared_name_throws_and_typeof_gives_undefined() {
        assert_eq!(
            body("x; (function () { return y; });"),
            [
                "expr (undeclared x)",
                "expr (function #0)",
                "function #0",
                "body",
                "return (undeclared y)"
            ]
        );
        assert_eq!(
            body("typeof x; typeof (y); typeof undefined; var v; typeof v;"),
            [
                "expr \"undefined\"",
                "expr \"undefined\"",
                "expr (typeof undefined)",
                "expr (typeof (load $0:v))"
            ]
        );
    }

    #[test]
    fn error_constructors_are_globals_that_new_constructs() {
        assert_eq!(
            body("Error; new TypeError('m'); RangeError(1); new (ReferenceError)(); typeof Error;"),
            [
                "expr Error",
                "expr (new TypeError \"m\")",
                "expr (call RangeError 1)",
                "expr (new ReferenceError)",
                "expr (typeof Error)"
            ]
        );
        assert_eq!(
            body("var Error = 1; Error;"),
            ["expr (store $0:Error 1)", "expr (load $0:Error)"]
        );
    }

    #[test]
    fn throw_and_try_lower_to_their_own_statements() {
        assert_eq!(
            text("try { throw 1; } catch (e) { e; } finally { 2; }"),
            "slots\n  $0 let e\nbody\n  try\n    throw 1\n  catch\n    init $0:e caught\n    expr (load $0:e)\n  \
             finally\n    expr 2\n"
        );
        assert_eq!(body("try {} catch { 1; }"), ["try", "catch", "expr 1"]);
        assert_eq!(body("try { 1; } finally {}"), ["try", "expr 1", "finally"]);
    }

    #[test]
    fn a_captured_catch_variable_gets_a_cell_before_it_is_initialized() {
        assert_eq!(
            body("try {} catch (e) { (() => e); }"),
            [
                "try",
                "catch",
                "cell $0:e",
                "init $0:e caught",
                "expr (function #0)",
                "function #0 arrow",
                "captures $0:e",
                "body",
                "return (load-checked $0:e)"
            ]
        );
    }

    #[test]
    fn a_var_in_try_catch_or_finally_is_hoisted() {
        assert_eq!(
            text("a; b; c; try { var a; } catch { var b; } finally { var c; }"),
            "slots\n  $0 var a\n  $1 var b\n  $2 var c\nbody\n  expr (load $0:a)\n  expr (load $1:b)\n  \
             expr (load $2:c)\n  try\n  catch\n  finally\n"
        );
        assert_eq!(
            only_error("{ let a; try { var a; } catch {} }").2,
            "`a` has already been declared"
        );
    }

    #[test]
    fn a_declaration_with_the_name_of_its_catch_parameter_is_an_error() {
        assert_eq!(
            only_error("try {} catch (e) { let e = 2; }"),
            (1, 24, "`e` has already been declared".to_owned())
        );
        assert_eq!(
            only_error("try {} catch (e) { if (e) { var e = 2; } }"),
            (
                1,
                33,
                "a `var` with the name of its catch parameter is not supported yet".to_owned()
            )
        );
        assert_eq!(
            body("try {} catch (e) { { let e = 1; } var f; }"),
            ["try", "catch", "init $1:e caught", "block", "init $2:e 1"]
        );
    }

    #[test]
    fn declaring_a_global_constant_is_an_error() {
        for (source, name) in [
            ("var undefined = 1;", "undefined"),
            ("let NaN = 1;", "NaN"),
            ("const Infinity = 1;", "Infinity"),
        ] {
            let (line, column, message) = only_error(source);

            assert_eq!((line, column), (1, source.find(name).expect("name") + 1));
            assert_eq!(
                message,
                format!("declaring the global constant `{name}` is not supported yet")
            );
        }
    }

    #[test]
    fn every_error_is_reported_in_source_order() {
        let errors = errors("class A {}\nconst c = 1;\nc = 1n;\n");
        let positions: Vec<(usize, usize)> = errors
            .iter()
            .map(|error| {
                let position = error.position.expect("error has a position");
                (position.line, position.column)
            })
            .collect();

        assert_eq!(positions, [(1, 1), (3, 1), (3, 5)], "{errors:?}");
    }

    #[test]
    fn right_hand_side_of_a_rejected_assignment_is_still_checked() {
        let errors = errors("const c = 1;\nc = Math;\nr = 1n;\n");
        let messages: Vec<&str> = errors.iter().map(|error| error.message.as_str()).collect();

        assert_eq!(
            messages,
            [
                "cannot assign to `c` because it is a constant",
                "`Math` is not supported yet: it is not declared in this file",
                "`r` is not supported yet: it is not declared in this file",
                "a BigInt literal is not supported yet"
            ]
        );
    }

    #[test]
    fn string_literals_lower_to_their_utf16_code_units() {
        assert_eq!(
            body(r#"0; 'a'; "b\"c"; ''; 'é\u{1F600}'; '\ud800';"#),
            [
                "expr 0",
                r#"expr "a""#,
                r#"expr "b\"c""#,
                r#"expr """#,
                "expr \"\u{e9}\u{1F600}\"",
                r#"expr "\u{D800}""#
            ]
        );
        let program = lower("0; '\\ud83d\\ude00x';").expect("lowers");
        assert_eq!(
            program.body[1],
            Stmt::Expr(Expr::String(vec![0xD83D, 0xDE00, 0x78]))
        );
    }

    #[test]
    fn template_literals_add_each_substitution_as_a_string() {
        assert_eq!(
            body("var x; `a`; ``; `a${x}b`; `${x}`; `${x}${1}`; `\\n${x}`;"),
            [
                r#"expr "a""#,
                r#"expr """#,
                r#"expr (add (add "a" (to-string (load $0:x))) "b")"#,
                "expr (to-string (load $0:x))",
                "expr (add (to-string (load $0:x)) (to-string 1))",
                r#"expr (add "\u{A}" (to-string (load $0:x)))"#
            ]
        );
    }

    #[test]
    fn length_and_computed_member_reads_lower_to_get() {
        assert_eq!(
            body("var s; s.length; s[0]; 'ab'[s]; s.length.length;"),
            [
                r#"expr (get (load $0:s) "length")"#,
                "expr (get (load $0:s) 0)",
                r#"expr (get "ab" (load $0:s))"#,
                r#"expr (get (get (load $0:s) "length") "length")"#
            ]
        );
    }

    #[test]
    fn parse_errors_are_reported_before_lowering() {
        let (_, _, message) = only_error("let a = ;");

        assert_eq!(message, "Unexpected token");
    }

    fn text(source: &str) -> String {
        lower(source)
            .unwrap_or_else(|errors| panic!("{source}: {errors:?}"))
            .to_string()
    }

    fn messages(source: &str) -> Vec<(usize, usize, String)> {
        errors(source)
            .into_iter()
            .map(|error| {
                let position = error.position.expect("error has a position");
                (position.line, position.column, error.message)
            })
            .collect()
    }

    #[test]
    fn if_lowers_its_branches_in_place() {
        assert_eq!(
            text("var a; if (a) a = 1; else { a = 2; } if (a) {}"),
            "slots\n  $0 var a\nbody\n  if (load $0:a)\n    expr (store $0:a 1)\n  else\n    \
             expr (store $0:a 2)\n  if (load $0:a)\n"
        );
    }

    #[test]
    fn loops_lower_to_one_loop_form() {
        assert_eq!(
            text("var i; while (i) i; do { i; } while (i); for (i = 0; i; i++) {} for (;;) {}"),
            "slots\n  $0 var i\n  $1 temp\nbody\n  loop #0 while (load $0:i)\n    expr (load $0:i)\n  \
             loop #1 do-while (load $0:i)\n    expr (load $0:i)\n  expr (store $0:i 0)\n  \
             loop #2 while (load $0:i) update (sequence (store $1 (to-number (load $0:i))) \
             (store $0:i (add (load $1) 1)) (load $1))\n  loop #3\n"
        );
    }

    #[test]
    fn a_for_with_a_let_header_is_a_block_around_the_loop() {
        assert_eq!(
            text("for (let i = 0; i < 2; ++i) { let i = 1; }"),
            "slots\n  $0 let i\n  $1 let i\nbody\n  block\n    init $0:i 0\n    \
             loop #0 while (lt (load $0:i) 2) update (store $0:i (add (to-number (load $0:i)) 1))\n      \
             init $1:i 1\n"
        );
    }

    #[test]
    fn a_var_in_a_for_header_is_hoisted_to_the_program() {
        assert_eq!(
            text("i; for (var i = 0; ;) break;"),
            "slots\n  $0 var i\nbody\n  expr (load $0:i)\n  expr (store $0:i 0)\n  loop #0\n    break #0\n"
        );
    }

    #[test]
    fn a_let_in_a_loop_body_is_initialized_in_every_iteration() {
        assert_eq!(
            text("while (1) { x; let x; x = 1; }"),
            "slots\n  $0 let x\nbody\n  loop #0 while 1\n    expr (load-tdz $0:x)\n    \
             init $0:x undefined\n    expr (store $0:x 1)\n"
        );
    }

    #[test]
    fn let_and_const_are_scoped_to_their_block() {
        assert_eq!(
            text("let a = 1; { a; const a = 2; a; { let a = 3; } } a;"),
            "slots\n  $0 let a\n  $1 const a\n  $2 let a\nbody\n  init $0:a 1\n  block\n    \
             expr (load-tdz $1:a)\n    init $1:a 2\n    expr (load $1:a)\n    block\n      init $2:a 3\n  \
             expr (load $0:a)\n"
        );
    }

    #[test]
    fn a_var_in_a_block_is_hoisted_to_the_program() {
        assert_eq!(
            text("v; { var v = 1; if (v) { var w; } } w;"),
            "slots\n  $0 var v\n  $1 var w\nbody\n  expr (load $0:v)\n  block\n    \
             expr (store $0:v 1)\n    if (load $0:v)\n  expr (load $1:w)\n"
        );
    }

    #[test]
    fn a_name_declared_in_a_block_is_not_visible_after_it() {
        assert_eq!(
            body("{ let a; }\na;"),
            ["block", "init $0:a undefined", "expr (undeclared a)"]
        );
    }

    #[test]
    fn redeclarations_follow_block_scoping() {
        for (source, line, column) in [
            ("{ let a;\n  let a; }", 2, 7),
            ("{ let a;\n  var a; }", 2, 7),
            ("{ var a;\n  let a; }", 2, 7),
            ("let a;\n{ var a; }", 2, 7),
            ("{ var a; }\nlet a;", 2, 5),
            ("{ let a;\n  { var a; } }", 2, 9),
            ("for (let a;;) {\n  var a; }", 2, 7),
            ("{ const a = 1;\n  if (1) { var a; } }", 2, 16),
        ] {
            assert_eq!(
                messages(source),
                [(line, column, "`a` has already been declared".to_owned())],
                "{source}"
            );
        }
        for source in [
            "{ let a; } let a;",
            "let a; { let a; }",
            "{ let a; } { let a; }",
            "{ let a; } var a;",
            "for (let a;;) { let a; break; }",
            "var a; { var a; }",
        ] {
            assert!(lower(source).is_ok(), "{source}");
        }
    }

    #[test]
    fn break_and_continue_jump_to_the_innermost_loop_or_their_label() {
        assert_eq!(
            text(
                "outer: while (1) { inner: for (;;) { break; continue; break outer; continue outer; } }\n\
                 block: { if (1) break block; }"
            ),
            "slots\nbody\n  loop #0 while 1\n    loop #1\n      break #1\n      continue #1\n      break #0\n      \
             continue #0\n  block #2\n    if 1\n      break #2\n"
        );
    }

    #[test]
    fn several_labels_name_one_target() {
        assert_eq!(
            text("a: b: while (1) { continue a; break b; }"),
            "slots\nbody\n  loop #0 while 1\n    continue #0\n    break #0\n"
        );
    }

    #[test]
    fn invalid_jumps_and_labels_are_errors() {
        for (source, message) in [
            ("break;", "Illegal break statement"),
            ("L: { break; }", "Illegal break statement"),
            (
                "continue;",
                "Illegal continue statement: no surrounding iteration statement",
            ),
            (
                "L: { while (1) continue L; }",
                "Illegal continue statement: 'L' does not denote an iteration statement",
            ),
            ("while (1) break M;", "Undefined label 'M'"),
            ("while (1) continue M;", "Undefined label 'M'"),
            ("L: { L: ; }", "Label 'L' has already been declared"),
            ("L: L: ;", "Label 'L' has already been declared"),
        ] {
            let errors = messages(source);

            assert_eq!(errors.len(), 1, "{source}: {errors:?}");
            assert_eq!(errors[0].2, message, "{source}");
        }
        assert!(lower("L: ; L: ;").is_ok());
    }

    #[test]
    fn conditional_and_logical_operators_keep_their_operands() {
        assert_eq!(
            body("var a; a ? 1 : 2; a && 1; a || 2; a ?? 3;"),
            [
                "expr (cond (load $0:a) 1 2)",
                "expr (and (load $0:a) 1)",
                "expr (or (load $0:a) 2)",
                "expr (nullish (load $0:a) 3)"
            ]
        );
    }

    #[test]
    fn a_function_declaration_is_stored_before_the_first_statement() {
        assert_eq!(
            text("f(1);\nfunction f(a) { return a; }"),
            "slots\n  $0 var f\n  $1 param a\nbody\n  expr (store $0:f (function #0))\n  \
             expr (call (load $0:f) 1)\nfunction #0 f\n  params $1:a\n  body\n    return (load $1:a)\n"
        );
    }

    #[test]
    fn a_program_slot_that_a_function_uses_is_shared() {
        assert_eq!(
            text("function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }"),
            "slots\n  $0 var fib shared\n  $1 param n\nbody\n  expr (store $0:fib (function #0))\n\
             function #0 fib\n  params $1:n\n  body\n    return (cond (lt (load $1:n) 2) (load $1:n) \
             (add (call (load $0:fib) (sub (load $1:n) 1)) (call (load $0:fib) (sub (load $1:n) 2))))\n"
        );
    }

    #[test]
    fn a_function_checks_a_program_let_when_it_runs() {
        assert_eq!(
            text("function f() { x = 2; return x; }\nlet x = 1;"),
            "slots\n  $0 var f\n  $1 let x shared\nbody\n  expr (store $0:f (function #0))\n  init $1:x 1\n\
             function #0 f\n  body\n    expr (store-checked $1:x 2)\n    return (load-checked $1:x)\n"
        );
    }

    #[test]
    fn a_function_checks_its_own_let_like_the_program() {
        assert_eq!(
            text("(function () { x; let x; x; });"),
            "slots\n  $0 let x\nbody\n  expr (function #0)\nfunction #0\n  body\n    expr (load-tdz $0:x)\n    \
             init $0:x undefined\n    expr (load $0:x)\n"
        );
    }

    #[test]
    fn anonymous_functions_take_the_name_they_are_assigned_to() {
        assert_eq!(
            text(
                "let g = function () {};\nvar h;\nh = (() => 1);\nconst k = function named() { return named; };"
            ),
            "slots\n  $0 let g\n  $1 var h\n  $2 const k\n  $3 const named\nbody\n  init $0:g (function #0)\n  \
             expr (store $1:h (function #1))\n  init $2:k (function #2)\nfunction #0 g\n  body\nfunction #1 h arrow\n  \
             body\n    return 1\nfunction #2 named\n  self $3:named\n  body\n    return (load $3:named)\n"
        );
    }

    #[test]
    fn a_call_evaluates_the_callee_and_its_arguments() {
        assert_eq!(
            body("var f; f(); f(1, 2)(3); (f)(f);"),
            [
                "expr (call (load $0:f))",
                "expr (call (call (load $0:f) 1 2) 3)",
                "expr (call (load $0:f) (load $0:f))"
            ]
        );
    }

    #[test]
    fn the_callee_text_names_the_callee_like_v8() {
        let program = lower("var f; f(); f(1)(); (1)(); 'a'(); null(); (f, f)();").expect("lowers");
        let texts: Vec<&str> = program
            .body
            .iter()
            .map(|statement| match statement {
                Stmt::Expr(Expr::Call { text, .. }) => text.as_str(),
                other => panic!("{other:?}"),
            })
            .collect();

        assert_eq!(
            texts,
            ["f", "f(...)", "1", "\"a\"", "null", "(intermediate value)"]
        );
    }

    #[test]
    fn parameters_and_vars_of_a_function_share_its_root_scope() {
        assert_eq!(
            text("(function (a, a) { var a; var undefined; });"),
            "slots\n  $0 param a\n  $1 var undefined\nbody\n  expr (function #0)\nfunction #0\n  \
             params $0:a $0:a\n  body\n"
        );
        assert_eq!(
            only_error("(function (a) {\n  let a; });").2,
            "`a` has already been declared"
        );
        assert_eq!(
            only_error("let f;\nfunction f() {}").2,
            "`f` has already been declared"
        );
    }

    #[test]
    fn an_arrow_function_with_an_expression_body_returns_it() {
        assert_eq!(
            text("((x) => x * 2);"),
            "slots\n  $0 param x\nbody\n  expr (function #0)\nfunction #0 arrow\n  params $0:x\n  body\n    \
             return (mul (load $0:x) 2)\n"
        );
    }

    #[test]
    fn a_variable_of_an_enclosing_function_is_captured_through_a_cell() {
        assert_eq!(
            text("(function (a) {\n  let b = 1;\n  let c = 2;\n  return () => a + b;\n});"),
            "slots\n  $0 param a captured\n  $1 let b captured\n  $2 let c\nbody\n  expr (function #1)\n\
             function #0 arrow\n  captures $0:a $1:b\n  body\n    return (add (load $0:a) (load-checked $1:b))\n\
             function #1\n  params $0:a\n  body\n    cell $1:b\n    init $1:b 1\n    init $2:c 2\n    \
             return (function #0)\n"
        );
    }

    #[test]
    fn every_function_between_the_owner_and_the_use_captures_the_slot() {
        assert_eq!(
            text("(function () { var x; (() => () => { x = 1; }); });"),
            "slots\n  $0 var x captured\nbody\n  expr (function #2)\nfunction #0 arrow\n  captures $0:x\n  body\n    \
             expr (store $0:x 1)\nfunction #1 arrow\n  captures $0:x\n  body\n    return (function #0)\nfunction #2\n  \
             body\n    cell $0:x\n    expr (function #1)\n"
        );
    }

    #[test]
    fn a_captured_block_variable_gets_a_cell_at_the_start_of_its_block() {
        assert_eq!(
            text("while (1) { let a; let b; (() => a); }"),
            "slots\n  $0 let a captured\n  $1 let b\nbody\n  loop #0 while 1\n    cell $0:a\n    \
             init $0:a undefined\n    init $1:b undefined\n    expr (function #0)\nfunction #0 arrow\n  captures $0:a\n  \
             body\n    return (load-checked $0:a)\n"
        );
    }

    #[test]
    fn a_for_loop_copies_its_captured_header_variables_per_iteration() {
        assert_eq!(
            text("for (let i = 0, j = 0; ; ) (() => i);"),
            "slots\n  $0 let i captured\n  $1 let j\nbody\n  block\n    cell $0:i\n    init $0:i 0\n    \
             init $1:j 0\n    loop #0 fresh $0:i\n      expr (function #0)\nfunction #0 arrow\n  captures $0:i\n  body\n    \
             return (load-checked $0:i)\n"
        );
        assert_eq!(
            text("for (var i = 0; ; ) (() => i);"),
            "slots\n  $0 var i shared\nbody\n  expr (store $0:i 0)\n  loop #0\n    expr (function #0)\n\
             function #0 arrow\n  body\n    return (load $0:i)\n"
        );
    }

    #[test]
    fn a_nested_function_and_a_function_expression_can_call_themselves_from_inner_functions() {
        assert_eq!(
            text("(function () { function f() { return f; } });"),
            "slots\n  $0 var f captured\nbody\n  expr (function #1)\nfunction #0 f\n  captures $0:f\n  body\n    \
             return (load $0:f)\nfunction #1\n  body\n    cell $0:f\n    expr (store $0:f (function #0))\n"
        );
        assert_eq!(
            text("(function h() { return () => h; });"),
            "slots\n  $0 const h captured\nbody\n  expr (function #1)\nfunction #0 arrow\n  captures $0:h\n  body\n    \
             return (load-checked $0:h)\nfunction #1 h\n  self $0:h\n  body\n    return (function #0)\n"
        );
    }

    #[test]
    fn assigning_to_a_captured_const_is_an_error() {
        assert_eq!(
            messages("(function () {\n  const c = 1;\n  (() => { c = 2; });\n});"),
            [(
                3,
                12,
                "cannot assign to `c` because it is a constant".to_owned()
            )]
        );
    }

    #[test]
    fn jumps_do_not_leave_a_function() {
        assert_eq!(
            messages("L: while (1) {\n  (function () { break L; });\n}"),
            [(2, 24, "Undefined label 'L'".to_owned())]
        );
    }

    #[test]
    fn a_return_without_a_value_returns_undefined() {
        assert_eq!(
            text("(function () { return; });"),
            "slots\nbody\n  expr (function #0)\nfunction #0\n  body\n    return undefined\n"
        );
    }

    #[test]
    fn assigning_to_the_name_of_a_function_expression_is_an_error() {
        assert_eq!(
            messages("(function g() {\n  g = 1;\n});"),
            [(
                2,
                3,
                "cannot assign to `g` because it is a constant".to_owned()
            )]
        );
    }

    #[test]
    fn object_literals_list_their_entries_in_order() {
        assert_eq!(
            body(
                "var p, a = 1; ({}); ({ a, 'b-c': 2, 1.5: 3, [a]: 4, __proto__: p, ['__proto__']: 5 });"
            ),
            [
                "expr (store $1:a 1)",
                "expr (object)",
                r#"expr (object ("a" (load $1:a)) ("b-c" 2) ("1.5" 3) ((load $1:a) 4) (__proto__ (load $0:p)) ("__proto__" 5))"#
            ]
        );
    }

    #[test]
    fn a_shorthand_or_string_proto_key_follows_the_literal_rules() {
        assert_eq!(
            body("var __proto__; ({ __proto__ }); ({ '__proto__': 1 });"),
            [
                r#"expr (object ("__proto__" (load $0:__proto__)))"#,
                "expr (object (__proto__ 1))"
            ]
        );
    }

    #[test]
    fn a_function_in_an_object_literal_takes_the_key_as_its_name() {
        let program = lower("({ f: () => 1, 'g h': function () {}, 2: () => 2, ['k']: () => 3 });")
            .expect("lowers");
        let names: Vec<&str> = program
            .functions
            .iter()
            .map(|function| function.name.as_str())
            .collect();

        assert_eq!(names, ["f", "g h", "2", ""]);
    }

    #[test]
    fn an_anonymous_function_under_a_computed_key_is_named_at_run_time() {
        assert_eq!(
            body("var k; ({ [k]: () => 1, ['m']: function g() {}, [k]: 2 });")[0],
            r#"expr (object (named (load $0:k) (function #0)) ("m" (function #1)) ((load $0:k) 2))"#
        );
    }

    #[test]
    fn a_second_proto_entry_in_an_object_literal_is_an_error() {
        assert_eq!(
            messages(
                "var __proto__; ({ __proto__: null, ['__proto__']: 1, __proto__, '__proto__': null });"
            ),
            [(
                1,
                65,
                "Duplicate __proto__ fields are not allowed in object literals".to_string()
            )]
        );
    }

    #[test]
    fn property_reads_writes_deletes_and_in_lower_to_their_own_expressions() {
        assert_eq!(
            body(
                "var o, k; o.x; o[k]; o.x = 1; o[k] = 2; delete o.x; delete o[k]; delete 1; k in o;"
            ),
            [
                r#"expr (get (load $0:o) "x")"#,
                "expr (get (load $0:o) (load $1:k))",
                r#"expr (set (load $0:o) "x" 1)"#,
                "expr (set (load $0:o) (load $1:k) 2)",
                r#"expr (delete (load $0:o) "x")"#,
                "expr (delete (load $0:o) (load $1:k))",
                "expr (sequence 1 true)",
                "expr (in (load $1:k) (load $0:o))"
            ]
        );
    }

    #[test]
    fn a_compound_assignment_to_a_property_evaluates_object_and_key_once() {
        assert_eq!(
            body("var o, k; o.x += 1; o[k] *= 2;"),
            [
                r#"expr (sequence (store $2 (load $0:o)) (set (load $2) "x" (add (get (load $2) "x") 1)))"#,
                "expr (sequence (store $3 (load $0:o)) (store $4 (load $1:k)) \
                 (set (load $3) (load $4) (mul (get (load $3) (load $4)) 2)))"
            ]
        );
    }

    #[test]
    fn updating_a_property_stores_the_numeric_value_plus_or_minus_one() {
        assert_eq!(
            body("var o; ++o.x; o.y--;"),
            [
                r#"expr (sequence (store $1 (load $0:o)) (set (load $1) "x" (add (to-number (get (load $1) "x")) 1)))"#,
                r#"expr (sequence (store $3 (load $0:o)) (set (load $3) "y" (sub (store $2 (to-number (get (load $3) "y"))) 1)) (load $2))"#
            ]
        );
    }

    #[test]
    fn array_literals_list_their_elements_and_holes_in_order() {
        assert_eq!(
            body("var x; [1, , x, [], ]; [,]; [];"),
            [
                "expr (array 1 hole (load $0:x) (array))",
                "expr (array hole)",
                "expr (array)"
            ]
        );
    }

    #[test]
    fn a_call_through_a_property_is_a_method_call() {
        assert_eq!(
            body("var o, k; o.f(1, 2); o[k](); var console; console.log(1);"),
            [
                r#"expr (call-method (load $0:o) "f" 1 2)"#,
                "expr (call-method (load $0:o) (load $1:k))",
                r#"expr (call-method (load $2:console) "log" 1)"#
            ]
        );
    }

    fn texts(source: &str) -> Vec<String> {
        let program = lower(source).expect("lowers");
        let mut texts = Vec::new();
        for statement in &program.body {
            let Stmt::Expr(expression) = statement else {
                continue;
            };
            let text = match expression {
                Expr::CallMethod { text, .. } => text,
                Expr::Store { value, .. } => match &**value {
                    Expr::Iterate { text, .. } => text,
                    _ => continue,
                },
                _ => continue,
            };
            texts.push(text.clone());
        }
        texts
    }

    #[test]
    fn a_method_and_an_iterable_are_named_like_v8() {
        assert_eq!(
            texts("var o, k, f; o.a.b(); o['x'](); o[0](); o[k](); o.f(1)(); f().g();"),
            ["o.a.b", "o.x", "o[0]", "o[k]", "f(...).g"]
        );
        assert_eq!(
            texts(
                "var o, f; for (var x of o.a) {} for (x of f()) {} for (x of {}) {} for (x of 5) {}"
            ),
            ["o.a", "f is not a function or its return value", "{}", "5"]
        );
    }

    #[test]
    fn for_of_loops_over_an_iterator_in_a_temporary() {
        assert_eq!(
            body("var a, o; for (var x of a) continue; for (o.p of a);"),
            [
                "expr (store $3 (iterate (load $0:a)))",
                "loop #0 while (iterator-step (load $3))",
                "expr (store $2:x (iterator-value (load $3)))",
                "continue #0",
                "expr (store $4 (iterate (load $0:a)))",
                "loop #1 while (iterator-step (load $4))",
                r#"expr (set (load $1:o) "p" (iterator-value (load $4)))"#
            ]
        );
    }

    #[test]
    fn a_for_of_let_is_new_in_every_iteration_and_in_its_tdz_in_the_value() {
        assert_eq!(
            text("for (let x of x) (() => x);"),
            "slots\n  $0 let x captured\n  $1 temp\nbody\n  cell $0:x\n  expr (store $1 (iterate (load-tdz $0:x)))\n  \
             loop #0 while (iterator-step (load $1))\n    cell $0:x\n    init $0:x (iterator-value (load $1))\n    \
             expr (function #0)\nfunction #0 arrow\n  captures $0:x\n  body\n    return (load-checked $0:x)\n"
        );
    }

    #[test]
    fn assigning_to_a_const_in_a_for_of_head_is_an_error() {
        assert_eq!(
            messages("const c = 1; for (c of []);"),
            [(
                1,
                19,
                "cannot assign to `c` because it is a constant".to_owned()
            )]
        );
    }

    #[test]
    fn object_prototype_is_its_own_expression_unless_object_is_declared() {
        assert_eq!(
            body("Object.prototype; Object.prototype.x = 1;"),
            [
                "expr object-prototype",
                r#"expr (set object-prototype "x" 1)"#
            ]
        );
        assert_eq!(
            body("var Object; Object.prototype;"),
            [r#"expr (get (load $0:Object) "prototype")"#]
        );
    }

    #[test]
    fn this_is_the_call_s_this_in_a_function_and_the_module_s_at_top_level() {
        assert_eq!(
            text("this; (function () { return this; }); ({ m() { return this; } });"),
            "slots\nbody\n  expr module-this\n  expr (function #0)\n  expr (object (\"m\" (function #1)))\n\
             function #0\n  body\n    return this\nfunction #1 m method\n  body\n    return this\n"
        );
    }

    #[test]
    fn an_arrow_captures_the_this_of_its_innermost_enclosing_function() {
        assert_eq!(
            text("(function () { return () => () => this; }); (() => this);"),
            "slots\n  $0 const this captured\nbody\n  expr (function #2)\n  expr (function #3)\n\
             function #0 arrow\n  captures $0:this\n  body\n    return (load $0:this)\n\
             function #1 arrow\n  captures $0:this\n  body\n    return (function #0)\n\
             function #2\n  body\n    cell $0:this\n    init $0:this this\n    return (function #1)\n\
             function #3 arrow\n  body\n    return module-this\n"
        );
    }

    #[test]
    fn a_function_is_strict_when_it_or_its_enclosing_code_says_use_strict() {
        let strict = |source: &str| -> Vec<bool> {
            lower(source)
                .expect("lowers")
                .functions
                .iter()
                .map(|function| function.strict)
                .collect()
        };

        assert_eq!(strict("(function () {});"), [false]);
        assert_eq!(strict("'use strict'; (function () {});"), [true]);
        assert_eq!(
            strict("(function () { 'use strict'; return function () {}; }); (() => 1);"),
            [true, true, false]
        );
        assert_eq!(strict("1; 'use strict'; (function () {});"), [false]);
    }

    #[test]
    fn methods_are_named_after_their_key_and_no_constructors() {
        let program = lower("var k; ({ a() {}, 'b c'() {}, 1() {}, [k]() {} });").expect("lowers");

        assert_eq!(
            program.body[0].clone(),
            Stmt::Expr(Expr::Object(vec![
                Property::Init {
                    key: property_name("a"),
                    value: Expr::Function(FunctionId(0)),
                },
                Property::Init {
                    key: property_name("b c"),
                    value: Expr::Function(FunctionId(1)),
                },
                Property::Init {
                    key: property_name("1"),
                    value: Expr::Function(FunctionId(2)),
                },
                Property::NamedInit {
                    key: Expr::Load {
                        slot: SlotId(0),
                        tdz: Tdz::Never,
                    },
                    value: Expr::Function(FunctionId(3)),
                },
            ]))
        );
        let names: Vec<&str> = program
            .functions
            .iter()
            .map(|function| function.name.as_str())
            .collect();
        assert_eq!(names, ["a", "b c", "1", ""]);
        assert!(program.functions.iter().all(
            |function| function.kind == FunctionKind::Method && !function.kind.is_constructor()
        ));
    }

    #[test]
    fn new_constructs_any_callee_and_instanceof_has_its_own_expression() {
        assert_eq!(
            body("var F, o; new F(1); new o.m; new (() => 1)(); o instanceof F;"),
            [
                "expr (new (load $0:F) 1)",
                "expr (new (get (load $1:o) \"m\"))",
                "expr (new (function #0))",
                "expr (instanceof (load $1:o) (load $0:F))",
                "function #0 arrow",
                "body",
                "return 1"
            ]
        );
        let texts: Vec<String> = lower("var F, o; new F(); new o.m(); new (() => 1)(); new 5;")
            .expect("lowers")
            .body
            .into_iter()
            .filter_map(|statement| match statement {
                Stmt::Expr(Expr::New { text, .. }) => Some(text),
                _ => None,
            })
            .collect();
        assert_eq!(texts, ["F", "o.m", "(intermediate value)", "5"]);
    }

    #[test]
    fn every_use_of_the_global_eval_or_function_is_rejected_with_its_position() {
        for (source, column, name) in [
            ("var x;\n(0, eval)(x);", 5, "eval"),
            ("var x;\nvar e = eval;", 9, "eval"),
            ("var x;\ntypeof eval;", 8, "eval"),
            ("var x;\nFunction(x);", 1, "Function"),
            ("var x;\nvar F = Function;", 9, "Function"),
            ("var x;\nconsole.log(Function);", 13, "Function"),
            ("var x;\neval = x;", 1, "eval"),
            ("var x;\neval++;", 1, "eval"),
            ("var x;\nfor (eval in x) {}", 6, "eval"),
            ("var x;\nFunction = x;", 1, "Function"),
            ("var x;\nFunction.prototype.constructor(x);", 1, "Function"),
            ("var x;\nFunction.prototype[x];", 1, "Function"),
        ] {
            let (line, actual_column, message) = only_error(source);

            assert_eq!((line, actual_column), (2, column), "{source}");
            assert_eq!(
                message,
                format!("`{name}` is not supported: all code must be known at build time")
            );
        }
    }

    #[test]
    fn instanceof_function_and_function_prototype_are_not_supported_yet() {
        for source in ["var f;\nf instanceof Function;", "Function.prototype;"] {
            assert_eq!(
                only_error(source).2,
                "`Function` is not supported yet: it is not declared in this file",
                "{source}"
            );
        }
    }

    #[test]
    fn an_own_eval_or_function_and_properties_with_their_names_still_lower() {
        for source in [
            "function Function() {}\nFunction();",
            "function f(eval) { return eval; }",
            "var o = { eval: 1, Function: 2 };\no.eval; o.Function;",
        ] {
            assert!(lower(source).is_ok(), "{source}");
        }
    }
}

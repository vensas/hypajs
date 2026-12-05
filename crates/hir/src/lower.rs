use std::collections::HashMap;

use hypajs_parser::SourceError;
use oxc_ast::ast::{
    Argument, AssignmentExpression, AssignmentOperator, AssignmentTarget, BinaryExpression,
    BinaryOperator, BindingPattern, CallExpression, Expression, IdentifierReference, Program,
    SimpleAssignmentTarget, Statement, TemplateLiteral, UnaryExpression, UnaryOperator,
    UpdateExpression, UpdateOperator, VariableDeclaration, VariableDeclarationKind,
};
use oxc_span::GetSpan;

use crate::hir::{self, BinaryOp, Expr, Slot, SlotId, SlotKind, Stmt, UnaryOp};

// Non-writable properties of the global object: a script cannot rebind them.
const GLOBAL_CONSTANTS: [&str; 3] = ["undefined", "NaN", "Infinity"];

pub(crate) fn lower_program(program: &Program<'_>) -> Result<hir::Program, Vec<SourceError>> {
    let mut lowerer = Lowerer::default();
    lowerer.declare(&program.body);
    let body = lowerer.statements(&program.body);
    if lowerer.errors.is_empty() {
        Ok(hir::Program {
            slots: lowerer.slots,
            body,
        })
    } else {
        Err(lowerer.errors)
    }
}

#[derive(Default)]
struct Lowerer {
    slots: Vec<Slot>,
    initialized: Vec<bool>,
    names: HashMap<String, SlotId>,
    errors: Vec<SourceError>,
}

impl Lowerer {
    fn declare(&mut self, statements: &[Statement<'_>]) {
        for statement in statements {
            let Statement::VariableDeclaration(declaration) = statement else {
                continue;
            };
            let Some(kind) = slot_kind(declaration.kind) else {
                continue;
            };
            for declarator in &declaration.declarations {
                if let BindingPattern::BindingIdentifier(id) = &declarator.id {
                    self.declare_name(id.name.as_str(), kind, id.span.start);
                }
            }
        }
    }

    fn declare_name(&mut self, name: &str, kind: SlotKind, offset: u32) {
        if GLOBAL_CONSTANTS.contains(&name) {
            self.unsupported(offset, &format!("declaring the global constant `{name}`"));
        }
        match self.names.get(name) {
            Some(&existing) => {
                if kind != SlotKind::Var || self.slots[existing.index()].kind != SlotKind::Var {
                    self.error(offset, format!("`{name}` has already been declared"));
                }
            }
            None => {
                let slot = self.new_slot(kind, Some(name.to_owned()));
                self.names.insert(name.to_owned(), slot);
            }
        }
    }

    fn new_slot(&mut self, kind: SlotKind, name: Option<String>) -> SlotId {
        let id = SlotId(u32::try_from(self.slots.len()).expect("fewer than 2^32 slots"));
        self.slots.push(Slot { kind, name });
        self.initialized.push(false);
        id
    }

    fn error(&mut self, offset: u32, message: String) {
        self.errors.push(SourceError { offset, message });
    }

    fn unsupported(&mut self, offset: u32, construct: &str) -> Expr {
        self.error(offset, format!("{construct} is not supported yet"));
        Expr::Undefined
    }

    fn statements(&mut self, statements: &[Statement<'_>]) -> Vec<Stmt> {
        let mut body = Vec::new();
        for statement in statements {
            match statement {
                Statement::ExpressionStatement(statement) => {
                    body.push(Stmt::Expr(self.expression(&statement.expression)));
                }
                Statement::EmptyStatement(_) => {}
                Statement::VariableDeclaration(declaration) => {
                    self.variable_declaration(declaration, &mut body);
                }
                _ => {
                    self.unsupported(statement.span().start, statement_name(statement));
                }
            }
        }
        body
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
            let Some(&slot) = self.names.get(id.name.as_str()) else {
                continue;
            };
            let value = declarator.init.as_ref().map(|init| self.expression(init));
            if kind == SlotKind::Var {
                if let Some(value) = value {
                    body.push(Stmt::Expr(Expr::Store {
                        slot,
                        value: Box::new(value),
                        tdz_check: false,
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
            Expression::StaticMemberExpression(member)
                if !member.optional && member.property.name == "length" =>
            {
                Expr::Get {
                    object: Box::new(self.expression(&member.object)),
                    key: Box::new(Expr::String("length".encode_utf16().collect())),
                }
            }
            Expression::ComputedMemberExpression(member) if !member.optional => Expr::Get {
                object: Box::new(self.expression(&member.object)),
                key: Box::new(self.expression(&member.expression)),
            },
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
            Expression::LogicalExpression(logical) => {
                let operator = format!("the `{}` operator", logical.operator.as_str());
                self.unsupported(logical.span.start, &operator)
            }
            _ => self.unsupported(expression.span().start, expression_name(expression)),
        }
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
        if let Some(&slot) = self.names.get(name) {
            return Expr::Load {
                slot,
                tdz_check: self.in_tdz(slot),
            };
        }
        match name {
            "undefined" => Expr::Undefined,
            "NaN" => Expr::Number(f64::NAN),
            "Infinity" => Expr::Number(f64::INFINITY),
            _ => self.undeclared(identifier),
        }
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

    fn in_tdz(&self, slot: SlotId) -> bool {
        matches!(
            self.slots[slot.index()].kind,
            SlotKind::Let | SlotKind::Const
        ) && !self.initialized[slot.index()]
    }

    fn unary(&mut self, unary: &UnaryExpression<'_>) -> Expr {
        let op = match unary.operator {
            UnaryOperator::UnaryNegation => UnaryOp::Neg,
            UnaryOperator::UnaryPlus => UnaryOp::ToNumber,
            UnaryOperator::LogicalNot => UnaryOp::Not,
            UnaryOperator::Typeof => UnaryOp::TypeOf,
            UnaryOperator::Void => UnaryOp::Void,
            UnaryOperator::BitwiseNot | UnaryOperator::Delete => {
                let operator = format!("the `{}` operator", unary.operator.as_str());
                return self.unsupported(unary.span.start, &operator);
            }
        };
        Expr::Unary {
            op,
            operand: Box::new(self.expression(&unary.argument)),
        }
    }

    fn binary(&mut self, binary: &BinaryExpression<'_>) -> Expr {
        let (op, negate) = match binary.operator {
            BinaryOperator::Addition => (BinaryOp::Add, false),
            BinaryOperator::Subtraction => (BinaryOp::Sub, false),
            BinaryOperator::Multiplication => (BinaryOp::Mul, false),
            BinaryOperator::Division => (BinaryOp::Div, false),
            BinaryOperator::Remainder => (BinaryOp::Rem, false),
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
            _ => {
                let operator = format!("the `{}` operator", assignment.operator.as_str());
                return self.unsupported(assignment.span.start, &operator);
            }
        };
        let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
            return self.unsupported(
                assignment.left.span().start,
                assignment_target_name(&assignment.left),
            );
        };
        let Some(slot) = self.writable_slot(target) else {
            self.expression(&assignment.right);
            return Expr::Undefined;
        };
        let value = match op {
            None => self.expression(&assignment.right),
            Some(op) => Expr::Binary {
                op,
                left: Box::new(Expr::Load {
                    slot,
                    tdz_check: self.in_tdz(slot),
                }),
                right: Box::new(self.expression(&assignment.right)),
            },
        };
        Expr::Store {
            slot,
            value: Box::new(value),
            tdz_check: self.in_tdz(slot),
        }
    }

    fn update(&mut self, update: &UpdateExpression<'_>) -> Expr {
        let SimpleAssignmentTarget::AssignmentTargetIdentifier(target) = &update.argument else {
            return self.unsupported(update.argument.span().start, "property access");
        };
        let Some(slot) = self.writable_slot(target) else {
            return Expr::Undefined;
        };
        let op = match update.operator {
            UpdateOperator::Increment => BinaryOp::Add,
            UpdateOperator::Decrement => BinaryOp::Sub,
        };
        let tdz_check = self.in_tdz(slot);
        let old_value = Expr::Unary {
            op: UnaryOp::ToNumber,
            operand: Box::new(Expr::Load { slot, tdz_check }),
        };
        let store = |value: Expr| Expr::Store {
            slot,
            value: Box::new(Expr::Binary {
                op,
                left: Box::new(value),
                right: Box::new(Expr::Number(1.0)),
            }),
            tdz_check,
        };
        if update.prefix {
            return store(old_value);
        }
        let temp = self.new_slot(SlotKind::Temp, None);
        let load_temp = || Expr::Load {
            slot: temp,
            tdz_check: false,
        };
        Expr::Sequence(vec![
            Expr::Store {
                slot: temp,
                value: Box::new(old_value),
                tdz_check: false,
            },
            store(load_temp()),
            load_temp(),
        ])
    }

    fn writable_slot(&mut self, target: &IdentifierReference<'_>) -> Option<SlotId> {
        let name = target.name.as_str();
        let Some(&slot) = self.names.get(name) else {
            self.undeclared(target);
            return None;
        };
        if self.slots[slot.index()].kind == SlotKind::Const {
            self.error(
                target.span.start,
                format!("cannot assign to `{name}` because it is a constant"),
            );
            return None;
        }
        Some(slot)
    }

    fn call(&mut self, call: &CallExpression<'_>) -> Expr {
        if !call.optional && self.is_console_log(&call.callee) {
            let mut args = Vec::with_capacity(call.arguments.len());
            for argument in &call.arguments {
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
            return Expr::ConsoleLog(args);
        }
        self.unsupported(call.span.start, "a call other than `console.log(...)`")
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
            && !self.names.contains_key("console")
    }
}

fn slot_kind(kind: VariableDeclarationKind) -> Option<SlotKind> {
    match kind {
        VariableDeclarationKind::Var => Some(SlotKind::Var),
        VariableDeclarationKind::Let => Some(SlotKind::Let),
        VariableDeclarationKind::Const => Some(SlotKind::Const),
        VariableDeclarationKind::Using | VariableDeclarationKind::AwaitUsing => None,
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
        Statement::FunctionDeclaration(_) => "a function declaration",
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
        Expression::ArrowFunctionExpression(_) => "an arrow function",
        Expression::AwaitExpression(_) => "`await`",
        Expression::ChainExpression(_) => "optional chaining",
        Expression::ClassExpression(_) => "a class expression",
        Expression::ConditionalExpression(_) => "the conditional operator `?:`",
        Expression::FunctionExpression(_) => "a function expression",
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
    use crate::{Diagnostic, Expr, Stmt, lower};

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
            ("if (1) {}", "an `if` statement"),
            ("{ 1; }", "a block statement"),
            ("while (0) {}", "a `while` loop"),
            ("for (;;) {}", "a `for` loop"),
            ("function f() {}", "a function declaration"),
            ("class A {}", "a class declaration"),
            ("throw 1;", "`throw`"),
            ("var t; t`a`;", "a tagged template"),
            ("var o; o.slice;", "property access"),
            ("var o; o?.length;", "optional chaining"),
            ("var o; o.length = 1;", "property access"),
            ("var o; o[0] = 1;", "property access"),
            ("1n;", "a BigInt literal"),
            ("/a/;", "a regular expression literal"),
            ("[1];", "an array literal"),
            ("({});", "an object literal"),
            ("() => 1;", "an arrow function"),
            ("1 ? 2 : 3;", "the conditional operator `?:`"),
            ("1 && 2;", "the `&&` operator"),
            ("1 ?? 2;", "the `??` operator"),
            ("2 ** 3;", "the `**` operator"),
            ("1 | 2;", "the `|` operator"),
            ("1 << 2;", "the `<<` operator"),
            ("~1;", "the `~` operator"),
            ("var o; delete o;", "the `delete` operator"),
            ("var x; x **= 2;", "the `**=` operator"),
            ("var x; x ||= 2;", "the `||=` operator"),
            ("console.error(1);", "a call other than `console.log(...)`"),
            ("console?.log(1);", "optional chaining"),
            ("console.log?.(1);", "optional chaining"),
            (
                "var console; console.log(1);",
                "a call other than `console.log(...)`",
            ),
            ("var a; console.log(...a);", "a spread argument"),
            ("var o; o.x;", "property access"),
            ("var o; o.x = 1;", "property access"),
            ("var o; o.x++;", "property access"),
            ("var a, b; [a] = b;", "destructuring"),
            ("let [a] = 1;", "destructuring"),
            ("this;", "`this`"),
            ("new Object();", "`new`"),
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
    fn undeclared_names_are_errors_that_name_them() {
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
        let errors = errors("if (1) {}\nconst c = 1;\nc = [1];\n");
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
        let errors = errors("const c = 1;\nc = q;\nr = [1];\n");
        let messages: Vec<&str> = errors.iter().map(|error| error.message.as_str()).collect();

        assert_eq!(
            messages,
            [
                "cannot assign to `c` because it is a constant",
                "`q` is not supported yet: it is not declared in this file",
                "`r` is not supported yet: it is not declared in this file",
                "an array literal is not supported yet"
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
}

//! Translates HIR to textual LLVM IR. Every JavaScript value is an `i64` holding the bits of a runtime `Value`, and
//! every operation is a call into the runtime.

use std::collections::HashMap;
use std::fmt::{self, Write};

use hypajs_hir::{BinaryOp, Expr, LogicalOp, Program, SlotId, SlotKind, Stmt, TargetId, UnaryOp};
use hypajs_runtime::{Encoding, HEADER_SIZE, Value};

/// A HIR construct that the code generator cannot translate yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodegenError {
    pub message: String,
}

impl fmt::Display for CodegenError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CodegenError {}

const DECLARATIONS: &str = "\
declare i64 @hypajs_add(i64, i64)
declare i64 @hypajs_sub(i64, i64)
declare i64 @hypajs_mul(i64, i64)
declare i64 @hypajs_div(i64, i64)
declare i64 @hypajs_rem(i64, i64)
declare i64 @hypajs_neg(i64)
declare i64 @hypajs_to_number_value(i64)
declare i64 @hypajs_to_string(i64)
declare i64 @hypajs_typeof_value(i64)
declare i64 @hypajs_get_property(i64, i64)
declare zeroext i1 @hypajs_to_boolean(i64)
declare zeroext i1 @hypajs_loose_equals(i64, i64)
declare zeroext i1 @hypajs_strict_equals(i64, i64)
declare zeroext i1 @hypajs_less_than(i64, i64)
declare zeroext i1 @hypajs_less_equal(i64, i64)
declare zeroext i1 @hypajs_greater_than(i64, i64)
declare zeroext i1 @hypajs_greater_equal(i64, i64)
declare void @hypajs_console_log(ptr, i64)
declare void @hypajs_throw_tdz(ptr, i64) noreturn
";

/// Returns an LLVM module whose `main` function runs the program and returns 0.
pub fn emit_ir(program: &Program) -> Result<String, CodegenError> {
    let mut emitter = Emitter::new(program);
    emitter.statements(&program.body)?;
    Ok(emitter.finish())
}

/// The bits of the runtime value for a number literal: an int32 where the number is one, otherwise a double.
pub fn number_bits(number: f64) -> u64 {
    let is_int32 = number.fract() == 0.0
        && number >= f64::from(i32::MIN)
        && number <= f64::from(i32::MAX)
        && !(number == 0.0 && number.is_sign_negative());
    if is_int32 {
        Value::from_i32(number as i32).to_bits()
    } else {
        Value::from_f64(number).to_bits()
    }
}

struct Emitter<'a> {
    program: &'a Program,
    globals: String,
    entry: String,
    body: String,
    next_register: usize,
    next_block: usize,
    next_global: usize,
    /// The basic block that instructions are appended to, for the incoming edges of `phi` instructions.
    current_block: String,
    targets: HashMap<TargetId, JumpTarget>,
}

/// Where `break` and `continue` to a target jump.
struct JumpTarget {
    break_block: String,
    continue_block: Option<String>,
}

impl<'a> Emitter<'a> {
    fn new(program: &'a Program) -> Self {
        let mut entry = String::new();
        let undefined = Value::UNDEFINED.to_bits() as i64;
        for index in 0..program.slots.len() {
            let _ = writeln!(entry, "  %slot.{index} = alloca i64");
            let _ = writeln!(entry, "  store i64 {undefined}, ptr %slot.{index}");
        }
        Emitter {
            program,
            globals: String::new(),
            entry,
            body: String::new(),
            next_register: 0,
            next_block: 0,
            next_global: 0,
            current_block: "entry".to_owned(),
            targets: HashMap::new(),
        }
    }

    fn finish(self) -> String {
        format!(
            "{DECLARATIONS}{globals}\ndefine i32 @main() {{\nentry:\n{entry}{body}  ret i32 0\n}}\n",
            globals = self.globals,
            entry = self.entry,
            body = self.body,
        )
    }

    fn register(&mut self) -> String {
        let register = format!("%r{}", self.next_register);
        self.next_register += 1;
        register
    }

    fn line(&mut self, line: fmt::Arguments<'_>) {
        let _ = writeln!(self.body, "  {line}");
    }

    fn block_name(&mut self, prefix: &str) -> String {
        let name = format!("{prefix}.{}", self.next_block);
        self.next_block += 1;
        name
    }

    fn start_block(&mut self, name: &str) {
        let _ = writeln!(self.body, "{name}:");
        self.current_block = name.to_owned();
    }

    fn branch(&mut self, to: &str) {
        self.line(format_args!("br label %{to}"));
    }

    fn branch_if(&mut self, condition: &str, if_true: &str, if_false: &str) {
        self.line(format_args!(
            "br i1 {condition}, label %{if_true}, label %{if_false}"
        ));
    }

    /// Code after a jump never runs, but stays valid IR in a block without predecessors.
    fn jump(&mut self, to: &str) {
        self.branch(to);
        let dead = self.block_name("dead");
        self.start_block(&dead);
    }

    fn statements(&mut self, statements: &[Stmt]) -> Result<(), CodegenError> {
        for statement in statements {
            self.statement(statement)?;
        }
        Ok(())
    }

    fn statement(&mut self, statement: &Stmt) -> Result<(), CodegenError> {
        match statement {
            Stmt::Init { slot, value } => {
                let value = self.expression(value)?;
                self.store(*slot, &value);
            }
            Stmt::Expr(expression) => {
                self.expression(expression)?;
            }
            Stmt::Block { target, body } => {
                let Some(target) = target else {
                    return self.statements(body);
                };
                let end = self.block_name("block.end");
                self.targets.insert(
                    *target,
                    JumpTarget {
                        break_block: end.clone(),
                        continue_block: None,
                    },
                );
                self.statements(body)?;
                self.branch(&end);
                self.start_block(&end);
            }
            Stmt::If {
                test,
                consequent,
                alternate,
            } => self.if_statement(test, consequent, alternate)?,
            Stmt::Loop {
                target,
                test,
                update,
                body,
                test_first,
            } => self.loop_statement(*target, test.as_ref(), update.as_ref(), body, *test_first)?,
            Stmt::Break(target) => {
                let to = self.jump_target(*target)?.break_block.clone();
                self.jump(&to);
            }
            Stmt::Continue(target) => {
                let to = self
                    .jump_target(*target)?
                    .continue_block
                    .clone()
                    .ok_or_else(|| CodegenError {
                        message: format!("`continue` to target #{} that is no loop", target.0),
                    })?;
                self.jump(&to);
            }
        }
        Ok(())
    }

    fn jump_target(&self, target: TargetId) -> Result<&JumpTarget, CodegenError> {
        self.targets.get(&target).ok_or_else(|| CodegenError {
            message: format!("a jump to target #{} outside of it", target.0),
        })
    }

    /// Converts `value` to an `i1` with ToBoolean.
    fn truthy(&mut self, value: &Expr) -> Result<String, CodegenError> {
        let value = self.expression(value)?;
        Ok(self.call_bool("hypajs_to_boolean", &[&value]))
    }

    fn if_statement(
        &mut self,
        test: &Expr,
        consequent: &[Stmt],
        alternate: &[Stmt],
    ) -> Result<(), CodegenError> {
        let condition = self.truthy(test)?;
        let then = self.block_name("if.then");
        let otherwise = (!alternate.is_empty()).then(|| self.block_name("if.else"));
        let end = self.block_name("if.end");
        self.branch_if(&condition, &then, otherwise.as_deref().unwrap_or(&end));
        self.start_block(&then);
        self.statements(consequent)?;
        self.branch(&end);
        if let Some(otherwise) = otherwise {
            self.start_block(&otherwise);
            self.statements(alternate)?;
            self.branch(&end);
        }
        self.start_block(&end);
        Ok(())
    }

    /// `continue` jumps to the `loop.continue` block, which runs the update and then the test.
    fn loop_statement(
        &mut self,
        target: TargetId,
        test: Option<&Expr>,
        update: Option<&Expr>,
        body: &[Stmt],
        test_first: bool,
    ) -> Result<(), CodegenError> {
        let head = self.block_name("loop.head");
        let body_block = self.block_name("loop.body");
        let next = self.block_name("loop.continue");
        let end = self.block_name("loop.end");
        self.targets.insert(
            target,
            JumpTarget {
                break_block: end.clone(),
                continue_block: Some(next.clone()),
            },
        );
        self.branch(if test_first { &head } else { &body_block });
        self.start_block(&head);
        match test {
            Some(test) => {
                let condition = self.truthy(test)?;
                self.branch_if(&condition, &body_block, &end);
            }
            None => self.branch(&body_block),
        }
        self.start_block(&body_block);
        self.statements(body)?;
        self.branch(&next);
        self.start_block(&next);
        if let Some(update) = update {
            self.expression(update)?;
        }
        self.branch(&head);
        self.start_block(&end);
        Ok(())
    }

    /// Returns the operand that holds the expression's value: a register or an `i64` constant.
    fn expression(&mut self, expression: &Expr) -> Result<String, CodegenError> {
        Ok(match expression {
            Expr::Number(number) => constant(number_bits(*number)),
            Expr::Boolean(value) => constant(Value::from_bool(*value).to_bits()),
            Expr::Null => constant(Value::NULL.to_bits()),
            Expr::Undefined => constant(Value::UNDEFINED.to_bits()),
            Expr::String(units) => self.string(units),
            Expr::Load { slot, tdz_check } => {
                if *tdz_check {
                    self.throw_tdz(*slot);
                    return Ok(constant(Value::UNDEFINED.to_bits()));
                }
                let register = self.register();
                self.line(format_args!("{register} = load i64, ptr %slot.{}", slot.0));
                register
            }
            Expr::Store {
                slot,
                value,
                tdz_check,
            } => {
                let value = self.expression(value)?;
                if *tdz_check {
                    self.throw_tdz(*slot);
                } else {
                    self.store(*slot, &value);
                }
                value
            }
            Expr::Unary { op, operand } => self.unary(*op, operand)?,
            Expr::Binary { op, left, right } => {
                let left = self.expression(left)?;
                let right = self.expression(right)?;
                self.binary(*op, &left, &right)
            }
            Expr::Get { object, key } => {
                let object = self.expression(object)?;
                let key = self.expression(key)?;
                self.call_value("hypajs_get_property", &[&object, &key])
            }
            Expr::Conditional {
                test,
                consequent,
                alternate,
            } => self.conditional(test, consequent, alternate)?,
            Expr::Logical { op, left, right } => self.logical(*op, left, right)?,
            Expr::Sequence(expressions) => {
                let mut value = constant(Value::UNDEFINED.to_bits());
                for expression in expressions {
                    value = self.expression(expression)?;
                }
                value
            }
            Expr::ConsoleLog(arguments) => {
                self.console_log(arguments)?;
                constant(Value::UNDEFINED.to_bits())
            }
        })
    }

    fn conditional(
        &mut self,
        test: &Expr,
        consequent: &Expr,
        alternate: &Expr,
    ) -> Result<String, CodegenError> {
        let condition = self.truthy(test)?;
        let then = self.block_name("cond.then");
        let otherwise = self.block_name("cond.else");
        let end = self.block_name("cond.end");
        self.branch_if(&condition, &then, &otherwise);
        self.start_block(&then);
        let then_value = self.expression(consequent)?;
        let then_end = self.current_block.clone();
        self.branch(&end);
        self.start_block(&otherwise);
        let otherwise_value = self.expression(alternate)?;
        let otherwise_end = self.current_block.clone();
        self.branch(&end);
        self.start_block(&end);
        Ok(self.phi(&[(&then_value, &then_end), (&otherwise_value, &otherwise_end)]))
    }

    /// The right operand runs in its own block; the value is a `phi` of the left operand, when it decided the
    /// result, and the right one.
    fn logical(
        &mut self,
        op: LogicalOp,
        left: &Expr,
        right: &Expr,
    ) -> Result<String, CodegenError> {
        let left_value = self.expression(left)?;
        let right_block = self.block_name("logical.right");
        let end = self.block_name("logical.end");
        match op {
            LogicalOp::And => {
                let truthy = self.call_bool("hypajs_to_boolean", &[&left_value]);
                self.branch_if(&truthy, &right_block, &end);
            }
            LogicalOp::Or => {
                let truthy = self.call_bool("hypajs_to_boolean", &[&left_value]);
                self.branch_if(&truthy, &end, &right_block);
            }
            LogicalOp::Nullish => {
                let is_undefined = self.register();
                self.line(format_args!(
                    "{is_undefined} = icmp eq i64 {left_value}, {}",
                    constant(Value::UNDEFINED.to_bits())
                ));
                let is_null = self.register();
                self.line(format_args!(
                    "{is_null} = icmp eq i64 {left_value}, {}",
                    constant(Value::NULL.to_bits())
                ));
                let nullish = self.register();
                self.line(format_args!("{nullish} = or i1 {is_undefined}, {is_null}"));
                self.branch_if(&nullish, &right_block, &end);
            }
        }
        let left_end = self.current_block.clone();
        self.start_block(&right_block);
        let right_value = self.expression(right)?;
        let right_end = self.current_block.clone();
        self.branch(&end);
        self.start_block(&end);
        Ok(self.phi(&[(&left_value, &left_end), (&right_value, &right_end)]))
    }

    fn phi(&mut self, incoming: &[(&str, &str)]) -> String {
        let register = self.register();
        let incoming = incoming
            .iter()
            .map(|(value, block)| format!("[ {value}, %{block} ]"))
            .collect::<Vec<_>>()
            .join(", ");
        self.line(format_args!("{register} = phi i64 {incoming}"));
        register
    }

    fn store(&mut self, slot: SlotId, value: &str) {
        self.line(format_args!("store i64 {value}, ptr %slot.{}", slot.0));
    }

    /// A string literal is a constant global with the runtime's string layout; its value is the global's address
    /// with the string tag.
    fn string(&mut self, units: &[u16]) -> String {
        let global = format!("@string.{}", self.next_global);
        self.next_global += 1;
        let length = units.len();
        let reserved = HEADER_SIZE - 5;
        let (encoding, data_type, data) = if units.iter().all(|&unit| unit <= 0xFF) {
            let bytes: Vec<u8> = units.iter().map(|&unit| unit as u8).collect();
            (
                Encoding::Latin1,
                format!("[{length} x i8]"),
                format!("c\"{}\"", escape(&bytes)),
            )
        } else {
            let units = units
                .iter()
                .map(|unit| format!("i16 {unit}"))
                .collect::<Vec<_>>()
                .join(", ");
            (
                Encoding::Utf16,
                format!("[{length} x i16]"),
                format!("[{units}]"),
            )
        };
        let _ = writeln!(
            self.globals,
            "{global} = private unnamed_addr constant {{ i32, i8, [{reserved} x i8], {data_type} }} \
             {{ i32 {length}, i8 {}, [{reserved} x i8] zeroinitializer, {data_type} {data} }}, align 8",
            encoding as u8
        );
        let address = self.register();
        self.line(format_args!("{address} = ptrtoint ptr {global} to i64"));
        let value = self.register();
        self.line(format_args!(
            "{value} = or i64 {address}, {}",
            Value::STRING_TAG as i64
        ));
        value
    }

    fn unary(&mut self, op: UnaryOp, operand: &Expr) -> Result<String, CodegenError> {
        let operand = self.expression(operand)?;
        Ok(match op {
            UnaryOp::Neg => self.call_value("hypajs_neg", &[&operand]),
            UnaryOp::ToNumber => self.call_value("hypajs_to_number_value", &[&operand]),
            UnaryOp::ToString => self.call_value("hypajs_to_string", &[&operand]),
            UnaryOp::TypeOf => self.call_value("hypajs_typeof_value", &[&operand]),
            UnaryOp::Not => {
                let truthy = self.call_bool("hypajs_to_boolean", &[&operand]);
                self.boolean(&truthy, false)
            }
            UnaryOp::Void => constant(Value::UNDEFINED.to_bits()),
        })
    }

    fn binary(&mut self, op: BinaryOp, left: &str, right: &str) -> String {
        let arguments = [left, right];
        let comparison = match op {
            BinaryOp::Add => return self.call_value("hypajs_add", &arguments),
            BinaryOp::Sub => return self.call_value("hypajs_sub", &arguments),
            BinaryOp::Mul => return self.call_value("hypajs_mul", &arguments),
            BinaryOp::Div => return self.call_value("hypajs_div", &arguments),
            BinaryOp::Rem => return self.call_value("hypajs_rem", &arguments),
            BinaryOp::LooseEq => "hypajs_loose_equals",
            BinaryOp::StrictEq => "hypajs_strict_equals",
            BinaryOp::Lt => "hypajs_less_than",
            BinaryOp::Le => "hypajs_less_equal",
            BinaryOp::Gt => "hypajs_greater_than",
            BinaryOp::Ge => "hypajs_greater_equal",
        };
        let result = self.call_bool(comparison, &arguments);
        self.boolean(&result, true)
    }

    fn call_value(&mut self, function: &str, arguments: &[&str]) -> String {
        let register = self.register();
        let arguments = typed_arguments(arguments);
        self.line(format_args!(
            "{register} = call i64 @{function}({arguments})"
        ));
        register
    }

    fn call_bool(&mut self, function: &str, arguments: &[&str]) -> String {
        let register = self.register();
        let arguments = typed_arguments(arguments);
        self.line(format_args!(
            "{register} = call zeroext i1 @{function}({arguments})"
        ));
        register
    }

    /// Boxes an `i1` as a boolean value; with `when_true` false, the boolean is negated.
    fn boolean(&mut self, condition: &str, when_true: bool) -> String {
        let register = self.register();
        let if_true = Value::from_bool(when_true).to_bits() as i64;
        let if_false = Value::from_bool(!when_true).to_bits() as i64;
        self.line(format_args!(
            "{register} = select i1 {condition}, i64 {if_true}, i64 {if_false}"
        ));
        register
    }

    fn console_log(&mut self, arguments: &[Expr]) -> Result<(), CodegenError> {
        let mut values = Vec::with_capacity(arguments.len());
        for argument in arguments {
            values.push(self.expression(argument)?);
        }
        if values.is_empty() {
            self.line(format_args!(
                "call void @hypajs_console_log(ptr null, i64 0)"
            ));
            return Ok(());
        }
        let array = format!("%args{}", self.next_register);
        self.next_register += 1;
        let count = values.len();
        let _ = writeln!(self.entry, "  {array} = alloca [{count} x i64]");
        for (index, value) in values.iter().enumerate() {
            let element = self.register();
            self.line(format_args!(
                "{element} = getelementptr inbounds [{count} x i64], ptr {array}, i64 0, i64 {index}"
            ));
            self.line(format_args!("store i64 {value}, ptr {element}"));
        }
        self.line(format_args!(
            "call void @hypajs_console_log(ptr {array}, i64 {count})"
        ));
        Ok(())
    }

    /// Code after the throw never runs, like code after a jump.
    fn throw_tdz(&mut self, slot: SlotId) {
        let slot = self.program.slot(slot);
        debug_assert!(matches!(slot.kind, SlotKind::Let | SlotKind::Const));
        let name = slot.name.as_deref().unwrap_or_default();
        let global = format!("@name.{}", self.next_global);
        self.next_global += 1;
        let _ = writeln!(
            self.globals,
            "{global} = private unnamed_addr constant [{} x i8] c\"{}\"",
            name.len(),
            escape(name.as_bytes())
        );
        self.line(format_args!(
            "call void @hypajs_throw_tdz(ptr {global}, i64 {})",
            name.len()
        ));
        self.line(format_args!("unreachable"));
        let dead = self.block_name("dead");
        self.start_block(&dead);
    }
}

fn constant(bits: u64) -> String {
    (bits as i64).to_string()
}

fn typed_arguments(arguments: &[&str]) -> String {
    arguments
        .iter()
        .map(|argument| format!("i64 {argument}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn escape(bytes: &[u8]) -> String {
    let mut escaped = String::with_capacity(bytes.len());
    for &byte in bytes {
        if byte.is_ascii_graphic() && byte != b'"' && byte != b'\\' || byte == b' ' {
            escaped.push(char::from(byte));
        } else {
            let _ = write!(escaped, "\\{byte:02X}");
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ir(source: &str) -> String {
        let program = hypajs_hir::lower(source).expect("the test program lowers to HIR");
        emit_ir(&program).expect("the test program compiles")
    }

    #[test]
    fn integral_literals_are_int32_values() {
        assert_eq!(number_bits(3.0), Value::from_i32(3).to_bits());
        assert_eq!(
            number_bits(-2_147_483_648.0),
            Value::from_i32(i32::MIN).to_bits()
        );
        assert_eq!(number_bits(0.0), Value::from_i32(0).to_bits());
    }

    #[test]
    fn other_literals_are_double_values() {
        assert_eq!(number_bits(1.5), Value::from_f64(1.5).to_bits());
        assert_eq!(number_bits(-0.0), Value::from_f64(-0.0).to_bits());
        assert_eq!(
            number_bits(2_147_483_648.0),
            Value::from_f64(2_147_483_648.0).to_bits()
        );
        assert_eq!(number_bits(f64::NAN), Value::from_f64(f64::NAN).to_bits());
        assert_eq!(
            number_bits(f64::INFINITY),
            Value::from_f64(f64::INFINITY).to_bits()
        );
    }

    #[test]
    fn main_returns_zero_after_the_body() {
        let ir = ir("");

        assert!(
            ir.contains("define i32 @main() {\nentry:\n  ret i32 0\n}\n"),
            "{ir}"
        );
    }

    #[test]
    fn console_log_of_an_addition_calls_the_runtime() {
        let ir = ir("console.log(1 + 2);");
        let one = Value::from_i32(1).to_bits() as i64;
        let two = Value::from_i32(2).to_bits() as i64;

        assert!(
            ir.contains(&format!("%r0 = call i64 @hypajs_add(i64 {one}, i64 {two})")),
            "{ir}"
        );
        assert!(ir.contains("%args1 = alloca [1 x i64]"), "{ir}");
        assert!(ir.contains("store i64 %r0, ptr %r2"), "{ir}");
        assert!(
            ir.contains("call void @hypajs_console_log(ptr %args1, i64 1)"),
            "{ir}"
        );
    }

    #[test]
    fn console_log_without_arguments_passes_a_null_pointer() {
        assert!(ir("console.log();").contains("call void @hypajs_console_log(ptr null, i64 0)"));
    }

    #[test]
    fn every_slot_starts_as_undefined() {
        let ir = ir("var a; let b = 1;");
        let undefined = Value::UNDEFINED.to_bits() as i64;

        assert!(
            ir.contains(&format!(
                "  %slot.0 = alloca i64\n  store i64 {undefined}, ptr %slot.0\n"
            )),
            "{ir}"
        );
        assert!(
            ir.contains(&format!(
                "  %slot.1 = alloca i64\n  store i64 {undefined}, ptr %slot.1\n"
            )),
            "{ir}"
        );
    }

    #[test]
    fn comparisons_box_their_result() {
        let ir = ir("let a = 1; a < 2;");
        let truth = Value::TRUE.to_bits() as i64;
        let falsehood = Value::FALSE.to_bits() as i64;

        assert!(
            ir.contains("%r1 = call zeroext i1 @hypajs_less_than(i64 %r0, i64"),
            "{ir}"
        );
        assert!(
            ir.contains(&format!(
                "%r2 = select i1 %r1, i64 {truth}, i64 {falsehood}"
            )),
            "{ir}"
        );
    }

    #[test]
    fn not_negates_to_boolean() {
        let ir = ir("let a = 1; !a;");
        let truth = Value::TRUE.to_bits() as i64;
        let falsehood = Value::FALSE.to_bits() as i64;

        assert!(
            ir.contains("%r1 = call zeroext i1 @hypajs_to_boolean(i64 %r0)"),
            "{ir}"
        );
        assert!(
            ir.contains(&format!(
                "%r2 = select i1 %r1, i64 {falsehood}, i64 {truth}"
            )),
            "{ir}"
        );
    }

    #[test]
    fn a_tdz_access_throws_with_the_variable_name() {
        let ir = ir("x; let x = 1;");

        assert!(
            ir.contains("@name.0 = private unnamed_addr constant [1 x i8] c\"x\""),
            "{ir}"
        );
        assert!(
            ir.contains(
                "call void @hypajs_throw_tdz(ptr @name.0, i64 1)\n  unreachable\ndead.0:\n"
            ),
            "{ir}"
        );
    }

    #[test]
    fn a_tdz_store_evaluates_the_value_before_it_throws() {
        let ir = ir("x = 1 + 2; let x;");
        let add = ir
            .find("call i64 @hypajs_add")
            .expect("the addition is emitted");
        let throw = ir
            .find("call void @hypajs_throw_tdz")
            .expect("the throw is emitted");

        assert!(add < throw, "{ir}");
        assert!(!ir.contains("store i64 %r0, ptr %slot.0"), "{ir}");
    }

    #[test]
    fn a_latin1_literal_is_a_one_byte_per_unit_global_tagged_as_a_string() {
        let ir = ir("0; 'h\\u00e9';");

        assert!(
            ir.contains(
                "@string.0 = private unnamed_addr constant { i32, i8, [3 x i8], [2 x i8] } \
                 { i32 2, i8 0, [3 x i8] zeroinitializer, [2 x i8] c\"h\\E9\" }, align 8"
            ),
            "{ir}"
        );
        assert!(ir.contains("%r0 = ptrtoint ptr @string.0 to i64"), "{ir}");
        assert!(
            ir.contains(&format!("%r1 = or i64 %r0, {}", Value::STRING_TAG as i64)),
            "{ir}"
        );
    }

    #[test]
    fn a_literal_beyond_latin1_is_a_utf16_global() {
        let ir = ir("0; 'a\\u0100\\ud800';");

        assert!(
            ir.contains(
                "@string.0 = private unnamed_addr constant { i32, i8, [3 x i8], [3 x i16] } \
                 { i32 3, i8 1, [3 x i8] zeroinitializer, [3 x i16] [i16 97, i16 256, i16 55296] }, align 8"
            ),
            "{ir}"
        );
    }

    #[test]
    fn the_empty_string_is_a_global_without_units() {
        assert!(
            ir("0; '';")
                .contains("{ i32 0, i8 0, [3 x i8] zeroinitializer, [0 x i8] c\"\" }, align 8")
        );
    }

    #[test]
    fn typeof_to_string_and_property_reads_call_the_runtime() {
        let ir = ir("var s; typeof s; `${s}`; s.length;");

        assert!(
            ir.contains("call i64 @hypajs_typeof_value(i64 %r0)"),
            "{ir}"
        );
        assert!(ir.contains("call i64 @hypajs_to_string(i64 %r2)"), "{ir}");
        assert!(
            ir.contains("= call i64 @hypajs_get_property(i64 %r4, i64 %r6)"),
            "{ir}"
        );
    }

    #[test]
    fn names_outside_printable_ascii_are_escaped() {
        assert_eq!(escape("a b".as_bytes()), "a b");
        assert_eq!(escape("\"\\".as_bytes()), "\\22\\5C");
        assert_eq!(escape("é".as_bytes()), "\\C3\\A9");
    }

    #[test]
    fn logical_and_evaluates_the_right_operand_in_its_own_block() {
        let ir = ir("var a; a && console.log(1);");

        assert!(
            ir.contains(
                "%r1 = call zeroext i1 @hypajs_to_boolean(i64 %r0)\n  \
                 br i1 %r1, label %logical.right.0, label %logical.end.1\nlogical.right.0:\n"
            ),
            "{ir}"
        );
        assert!(
            ir.contains(&format!(
                "br label %logical.end.1\nlogical.end.1:\n  %r4 = phi i64 [ %r0, %entry ], [ {}, %logical.right.0 ]\n",
                Value::UNDEFINED.to_bits() as i64
            )),
            "{ir}"
        );
    }

    #[test]
    fn logical_or_skips_the_right_operand_when_the_left_is_truthy() {
        let ir = ir("var a; a || 2;");

        assert!(
            ir.contains("br i1 %r1, label %logical.end.1, label %logical.right.0\n"),
            "{ir}"
        );
    }

    #[test]
    fn nullish_coalescing_compares_with_undefined_and_null() {
        let ir = ir("var a; a ?? 2;");

        assert!(
            ir.contains(&format!(
                "%r1 = icmp eq i64 %r0, {}\n  %r2 = icmp eq i64 %r0, {}\n  %r3 = or i1 %r1, %r2\n  \
                 br i1 %r3, label %logical.right.0, label %logical.end.1\n",
                Value::UNDEFINED.to_bits() as i64,
                Value::NULL.to_bits() as i64
            )),
            "{ir}"
        );
        assert!(!ir.contains("call zeroext i1 @hypajs_to_boolean"), "{ir}");
    }

    #[test]
    fn a_phi_names_the_block_where_a_nested_branch_ended() {
        let ir = ir("var a; a ? (a && 1) : 2;");

        assert!(
            ir.contains("%r4 = phi i64 [ %r2, %cond.then.0 ], ["),
            "{ir}"
        );
        assert!(
            ir.contains("%r5 = phi i64 [ %r4, %logical.end.4 ], ["),
            "{ir}"
        );
    }

    #[test]
    fn if_without_else_branches_to_its_end() {
        let ir = ir("var a; if (a) a = 1;");

        assert!(
            ir.contains("br i1 %r1, label %if.then.0, label %if.end.1\nif.then.0:\n"),
            "{ir}"
        );
        assert!(
            ir.contains("br label %if.end.1\nif.end.1:\n  ret i32 0"),
            "{ir}"
        );
    }

    #[test]
    fn a_loop_tests_runs_the_body_and_jumps_back() {
        let ir = ir("var i; while (i) { if (i) break; if (i) continue; }");

        assert!(ir.contains("br label %loop.head.0\nloop.head.0:\n"), "{ir}");
        assert!(
            ir.contains("br i1 %r1, label %loop.body.1, label %loop.end.3\nloop.body.1:\n"),
            "{ir}"
        );
        assert!(ir.contains("br label %loop.end.3\ndead."), "{ir}");
        assert!(ir.contains("br label %loop.continue.2\ndead."), "{ir}");
        assert!(
            ir.contains("loop.continue.2:\n  br label %loop.head.0\nloop.end.3:\n"),
            "{ir}"
        );
    }

    #[test]
    fn a_do_while_loop_enters_the_body_first() {
        let ir = ir("var i; do i; while (i);");

        assert!(ir.contains("br label %loop.body.1\nloop.head.0:\n"), "{ir}");
        assert!(
            ir.contains("loop.continue.2:\n  br label %loop.head.0\n"),
            "{ir}"
        );
    }

    #[test]
    fn break_from_a_labeled_block_jumps_to_its_end() {
        let ir = ir("var a; L: { if (a) break L; a; }");

        assert!(ir.contains("br label %block.end.0\ndead."), "{ir}");
        assert!(ir.contains("br label %block.end.0\nblock.end.0:\n"), "{ir}");
    }
}

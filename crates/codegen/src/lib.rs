//! Translates HIR to textual LLVM IR. Every JavaScript value is an `i64` holding the bits of a runtime `Value`, and
//! every operation is a call into the runtime.

use std::fmt::{self, Write};

use hypajs_hir::{BinaryOp, Expr, Program, SlotId, SlotKind, Stmt, UnaryOp};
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
    for statement in &program.body {
        emitter.statement(statement)?;
    }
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

    fn statement(&mut self, statement: &Stmt) -> Result<(), CodegenError> {
        match statement {
            Stmt::Init { slot, value } => {
                let value = self.expression(value)?;
                self.store(*slot, &value);
            }
            Stmt::Expr(expression) => {
                self.expression(expression)?;
            }
        }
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

    /// Code after the throw never runs, but stays valid IR in a block without predecessors.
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
        let _ = writeln!(self.body, "dead.{}:", self.next_block);
        self.next_block += 1;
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
}

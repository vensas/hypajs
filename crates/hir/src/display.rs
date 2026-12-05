use std::fmt::{self, Display, Formatter};

use crate::hir::{BinaryOp, Expr, Program, SlotId, SlotKind, Stmt, UnaryOp};

impl Display for Program {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        writeln!(f, "slots")?;
        for (index, slot) in self.slots.iter().enumerate() {
            let kind = match slot.kind {
                SlotKind::Var => "var",
                SlotKind::Let => "let",
                SlotKind::Const => "const",
                SlotKind::Temp => "temp",
            };
            write!(f, "  ${index} {kind}")?;
            if let Some(name) = &slot.name {
                write!(f, " {name}")?;
            }
            writeln!(f)?;
        }
        writeln!(f, "body")?;
        for stmt in &self.body {
            match stmt {
                Stmt::Init { slot, value } => {
                    writeln!(f, "  init {} {}", self.slot_ref(*slot), self.expr(value))?
                }
                Stmt::Expr(value) => writeln!(f, "  expr {}", self.expr(value))?,
            }
        }
        Ok(())
    }
}

impl Program {
    fn slot_ref(&self, id: SlotId) -> SlotRef<'_> {
        SlotRef { program: self, id }
    }

    fn expr<'p>(&'p self, expr: &'p Expr) -> ExprText<'p> {
        ExprText {
            program: self,
            expr,
        }
    }
}

struct SlotRef<'p> {
    program: &'p Program,
    id: SlotId,
}

impl Display for SlotRef<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "${}", self.id.0)?;
        match self
            .program
            .slots
            .get(self.id.index())
            .and_then(|slot| slot.name.as_deref())
        {
            Some(name) => write!(f, ":{name}"),
            None => Ok(()),
        }
    }
}

struct ExprText<'p> {
    program: &'p Program,
    expr: &'p Expr,
}

impl Display for ExprText<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let program = self.program;
        match self.expr {
            Expr::Number(value) => write_number(f, *value),
            Expr::Boolean(value) => write!(f, "{value}"),
            Expr::Null => f.write_str("null"),
            Expr::Undefined => f.write_str("undefined"),
            Expr::String(units) => write_string(f, units),
            Expr::Load { slot, tdz_check } => {
                let op = if *tdz_check { "load-tdz" } else { "load" };
                write!(f, "({op} {})", program.slot_ref(*slot))
            }
            Expr::Store {
                slot,
                value,
                tdz_check,
            } => {
                let op = if *tdz_check { "store-tdz" } else { "store" };
                write!(
                    f,
                    "({op} {} {})",
                    program.slot_ref(*slot),
                    program.expr(value)
                )
            }
            Expr::Unary { op, operand } => {
                write!(f, "({} {})", unary_name(*op), program.expr(operand))
            }
            Expr::Binary { op, left, right } => write!(
                f,
                "({} {} {})",
                binary_name(*op),
                program.expr(left),
                program.expr(right)
            ),
            Expr::Get { object, key } => {
                write!(f, "(get {} {})", program.expr(object), program.expr(key))
            }
            Expr::Sequence(exprs) => write_list(f, program, "sequence", exprs),
            Expr::ConsoleLog(args) => write_list(f, program, "console.log", args),
        }
    }
}

fn write_list(f: &mut Formatter<'_>, program: &Program, head: &str, exprs: &[Expr]) -> fmt::Result {
    write!(f, "({head}")?;
    for expr in exprs {
        write!(f, " {}", program.expr(expr))?;
    }
    f.write_str(")")
}

/// Quotes a string; `"`, `\`, control characters and lone surrogates are written as escapes.
fn write_string(f: &mut Formatter<'_>, units: &[u16]) -> fmt::Result {
    f.write_str("\"")?;
    for decoded in char::decode_utf16(units.iter().copied()) {
        match decoded {
            Ok(c @ ('"' | '\\')) => write!(f, "\\{c}")?,
            Ok(c) if c.is_control() => write!(f, "\\u{{{:X}}}", u32::from(c))?,
            Ok(c) => write!(f, "{c}")?,
            Err(error) => write!(f, "\\u{{{:X}}}", error.unpaired_surrogate())?,
        }
    }
    f.write_str("\"")
}

fn write_number(f: &mut Formatter<'_>, value: f64) -> fmt::Result {
    if value.is_nan() {
        f.write_str("NaN")
    } else if value.is_infinite() {
        f.write_str(if value > 0.0 { "Infinity" } else { "-Infinity" })
    } else {
        write!(f, "{value}")
    }
}

fn unary_name(op: UnaryOp) -> &'static str {
    match op {
        UnaryOp::Neg => "neg",
        UnaryOp::ToNumber => "to-number",
        UnaryOp::ToString => "to-string",
        UnaryOp::Not => "not",
        UnaryOp::TypeOf => "typeof",
        UnaryOp::Void => "void",
    }
}

fn binary_name(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::Add => "add",
        BinaryOp::Sub => "sub",
        BinaryOp::Mul => "mul",
        BinaryOp::Div => "div",
        BinaryOp::Rem => "rem",
        BinaryOp::LooseEq => "loose-eq",
        BinaryOp::StrictEq => "strict-eq",
        BinaryOp::Lt => "lt",
        BinaryOp::Le => "le",
        BinaryOp::Gt => "gt",
        BinaryOp::Ge => "ge",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hir::Slot;

    fn program(slots: Vec<Slot>, body: Vec<Stmt>) -> Program {
        Program { slots, body }
    }

    #[test]
    fn empty_program_prints_both_headers() {
        assert_eq!(program(vec![], vec![]).to_string(), "slots\nbody\n");
    }

    #[test]
    fn named_slots_print_their_name_and_temporaries_do_not() {
        let text = program(
            vec![
                Slot {
                    kind: SlotKind::Let,
                    name: Some("a".to_owned()),
                },
                Slot {
                    kind: SlotKind::Temp,
                    name: None,
                },
            ],
            vec![
                Stmt::Init {
                    slot: SlotId(0),
                    value: Expr::Number(1.0),
                },
                Stmt::Expr(Expr::Store {
                    slot: SlotId(1),
                    value: Box::new(Expr::Load {
                        slot: SlotId(0),
                        tdz_check: true,
                    }),
                    tdz_check: false,
                }),
            ],
        )
        .to_string();

        assert_eq!(
            text,
            "slots\n  $0 let a\n  $1 temp\nbody\n  init $0:a 1\n  expr (store $1 (load-tdz $0:a))\n"
        );
    }

    #[test]
    fn numbers_print_without_exponent_and_name_special_values() {
        let numbers = [0.5, 1e21, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 123.0];
        let text = program(
            vec![],
            vec![Stmt::Expr(Expr::Sequence(
                numbers.into_iter().map(Expr::Number).collect(),
            ))],
        )
        .to_string();

        assert_eq!(
            text,
            "slots\nbody\n  expr (sequence 0.5 1000000000000000000000 NaN Infinity -Infinity 123)\n"
        );
    }

    #[test]
    fn strings_print_quoted_with_escapes() {
        let units: Vec<u16> = "a\"\\\n\u{e9}\u{1F600}"
            .encode_utf16()
            .chain([0xD800])
            .collect();
        let text = program(vec![], vec![Stmt::Expr(Expr::String(units))]).to_string();

        assert_eq!(
            text,
            "slots\nbody\n  expr \"a\\\"\\\\\\u{A}\u{e9}\u{1F600}\\u{D800}\"\n"
        );
    }
}

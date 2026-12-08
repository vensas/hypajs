use std::fmt::{self, Display, Formatter};

use crate::hir::{
    BinaryOp, Expr, FunctionKind, LogicalOp, Program, Property, SlotId, SlotKind, Stmt, Tdz,
    UnaryOp,
};

impl Display for Program {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        writeln!(f, "slots")?;
        for (index, slot) in self.slots.iter().enumerate() {
            let kind = match slot.kind {
                SlotKind::Var => "var",
                SlotKind::Let => "let",
                SlotKind::Const => "const",
                SlotKind::Param => "param",
                SlotKind::Temp => "temp",
            };
            write!(f, "  ${index} {kind}")?;
            if let Some(name) = &slot.name {
                write!(f, " {name}")?;
            }
            if slot.shared {
                write!(f, " shared")?;
            }
            if slot.captured {
                write!(f, " captured")?;
            }
            writeln!(f)?;
        }
        writeln!(f, "body")?;
        self.write_statements(f, &self.body, 1)?;
        for (index, function) in self.functions.iter().enumerate() {
            write!(f, "function #{index}")?;
            if !function.name.is_empty() {
                write!(f, " {}", function.name)?;
            }
            match function.kind {
                FunctionKind::Normal => {}
                FunctionKind::Arrow => write!(f, " arrow")?,
                FunctionKind::Method => write!(f, " method")?,
            }
            if function.strict {
                write!(f, " strict")?;
            }
            writeln!(f)?;
            if !function.params.is_empty() {
                write!(f, "  params")?;
                for param in &function.params {
                    write!(f, " {}", self.slot_ref(*param))?;
                }
                writeln!(f)?;
            }
            if let Some(slot) = function.self_slot {
                writeln!(f, "  self {}", self.slot_ref(slot))?;
            }
            if !function.captures.is_empty() {
                write!(f, "  captures")?;
                for slot in &function.captures {
                    write!(f, " {}", self.slot_ref(*slot))?;
                }
                writeln!(f)?;
            }
            writeln!(f, "  body")?;
            self.write_statements(f, &function.body, 2)?;
        }
        Ok(())
    }
}

impl Program {
    fn write_statements(&self, f: &mut Formatter<'_>, body: &[Stmt], depth: usize) -> fmt::Result {
        for stmt in body {
            self.write_statement(f, stmt, depth)?;
        }
        Ok(())
    }

    fn write_statement(&self, f: &mut Formatter<'_>, stmt: &Stmt, depth: usize) -> fmt::Result {
        let indent = "  ".repeat(depth);
        match stmt {
            Stmt::Init { slot, value } => {
                writeln!(
                    f,
                    "{indent}init {} {}",
                    self.slot_ref(*slot),
                    self.expr(value)
                )
            }
            Stmt::Expr(value) => writeln!(f, "{indent}expr {}", self.expr(value)),
            Stmt::NewCell(slot) => writeln!(f, "{indent}cell {}", self.slot_ref(*slot)),
            Stmt::Block { target, body } => {
                write!(f, "{indent}block")?;
                if let Some(target) = target {
                    write!(f, " #{}", target.0)?;
                }
                writeln!(f)?;
                self.write_statements(f, body, depth + 1)
            }
            Stmt::If {
                test,
                consequent,
                alternate,
            } => {
                writeln!(f, "{indent}if {}", self.expr(test))?;
                self.write_statements(f, consequent, depth + 1)?;
                if !alternate.is_empty() {
                    writeln!(f, "{indent}else")?;
                    self.write_statements(f, alternate, depth + 1)?;
                }
                Ok(())
            }
            Stmt::Loop {
                target,
                test,
                update,
                body,
                test_first,
                fresh,
            } => {
                write!(f, "{indent}loop #{}", target.0)?;
                if let Some(test) = test {
                    let keyword = if *test_first { "while" } else { "do-while" };
                    write!(f, " {keyword} {}", self.expr(test))?;
                }
                if let Some(update) = update {
                    write!(f, " update {}", self.expr(update))?;
                }
                if !fresh.is_empty() {
                    write!(f, " fresh")?;
                    for slot in fresh {
                        write!(f, " {}", self.slot_ref(*slot))?;
                    }
                }
                writeln!(f)?;
                self.write_statements(f, body, depth + 1)
            }
            Stmt::Break(target) => writeln!(f, "{indent}break #{}", target.0),
            Stmt::Continue(target) => writeln!(f, "{indent}continue #{}", target.0),
            Stmt::Return(value) => writeln!(f, "{indent}return {}", self.expr(value)),
            Stmt::Throw(value) => writeln!(f, "{indent}throw {}", self.expr(value)),
            Stmt::Try {
                body,
                catch,
                finally,
            } => {
                writeln!(f, "{indent}try")?;
                self.write_statements(f, body, depth + 1)?;
                if let Some(catch) = catch {
                    writeln!(f, "{indent}catch")?;
                    self.write_statements(f, catch, depth + 1)?;
                }
                if let Some(finally) = finally {
                    writeln!(f, "{indent}finally")?;
                    self.write_statements(f, finally, depth + 1)?;
                }
                Ok(())
            }
        }
    }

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
            Expr::Load { slot, tdz } => {
                write!(f, "(load{} {})", tdz_suffix(*tdz), program.slot_ref(*slot))
            }
            Expr::Store { slot, value, tdz } => {
                let op = format!("store{}", tdz_suffix(*tdz));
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
            Expr::Set { object, key, value } => write!(
                f,
                "(set {} {} {})",
                program.expr(object),
                program.expr(key),
                program.expr(value)
            ),
            Expr::Delete { object, key } => {
                write!(f, "(delete {} {})", program.expr(object), program.expr(key))
            }
            Expr::Has { key, object } => {
                write!(f, "(in {} {})", program.expr(key), program.expr(object))
            }
            Expr::Object(properties) => {
                f.write_str("(object")?;
                for property in properties {
                    match property {
                        Property::Init { key, value } => {
                            write!(f, " ({} {})", program.expr(key), program.expr(value))?;
                        }
                        Property::NamedInit { key, value } => {
                            write!(f, " (named {} {})", program.expr(key), program.expr(value))?;
                        }
                        Property::Proto(value) => {
                            write!(f, " (__proto__ {})", program.expr(value))?
                        }
                    }
                }
                f.write_str(")")
            }
            Expr::ObjectPrototype => f.write_str("object-prototype"),
            Expr::Conditional {
                test,
                consequent,
                alternate,
            } => write!(
                f,
                "(cond {} {} {})",
                program.expr(test),
                program.expr(consequent),
                program.expr(alternate)
            ),
            Expr::Logical { op, left, right } => write!(
                f,
                "({} {} {})",
                logical_name(*op),
                program.expr(left),
                program.expr(right)
            ),
            Expr::Sequence(exprs) => write_list(f, program, "sequence", exprs),
            Expr::ConsoleLog(args) => write_list(f, program, "console.log", args),
            Expr::Function(id) => write!(f, "(function #{})", id.0),
            Expr::Call {
                callee, arguments, ..
            } => {
                write!(f, "(call {}", program.expr(callee))?;
                for argument in arguments {
                    write!(f, " {}", program.expr(argument))?;
                }
                f.write_str(")")
            }
            Expr::CallMethod {
                object,
                key,
                arguments,
                ..
            } => {
                write!(
                    f,
                    "(call-method {} {}",
                    program.expr(object),
                    program.expr(key)
                )?;
                for argument in arguments {
                    write!(f, " {}", program.expr(argument))?;
                }
                f.write_str(")")
            }
            Expr::Array(elements) => {
                f.write_str("(array")?;
                for element in elements {
                    match element {
                        Some(element) => write!(f, " {}", program.expr(element))?,
                        None => f.write_str(" hole")?,
                    }
                }
                f.write_str(")")
            }
            Expr::Iterate { value, .. } => write!(f, "(iterate {})", program.expr(value)),
            Expr::EnumerateKeys(value) => write!(f, "(enumerate-keys {})", program.expr(value)),
            Expr::IteratorStep(iterator) => write!(f, "(iterator-step {})", program.expr(iterator)),
            Expr::IteratorValue(iterator) => {
                write!(f, "(iterator-value {})", program.expr(iterator))
            }
            Expr::Caught => f.write_str("caught"),
            Expr::Undeclared(name) => write!(f, "(undeclared {name})"),
            Expr::ErrorConstructor(constructor) => f.write_str(constructor.name()),
            Expr::New {
                callee, arguments, ..
            } => {
                write!(f, "(new {}", program.expr(callee))?;
                for argument in arguments {
                    write!(f, " {}", program.expr(argument))?;
                }
                f.write_str(")")
            }
            Expr::This => f.write_str("this"),
            Expr::ModuleThis => f.write_str("module-this"),
            Expr::InstanceOf { value, target } => write!(
                f,
                "(instanceof {} {})",
                program.expr(value),
                program.expr(target)
            ),
        }
    }
}

fn tdz_suffix(tdz: Tdz) -> &'static str {
    match tdz {
        Tdz::Never => "",
        Tdz::Always => "-tdz",
        Tdz::Check => "-checked",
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
        UnaryOp::BitNot => "bit-not",
    }
}

fn binary_name(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::Add => "add",
        BinaryOp::Sub => "sub",
        BinaryOp::Mul => "mul",
        BinaryOp::Div => "div",
        BinaryOp::Rem => "rem",
        BinaryOp::Exp => "exp",
        BinaryOp::BitAnd => "bit-and",
        BinaryOp::BitOr => "bit-or",
        BinaryOp::BitXor => "bit-xor",
        BinaryOp::Shl => "shl",
        BinaryOp::Shr => "shr",
        BinaryOp::UShr => "ushr",
        BinaryOp::LooseEq => "loose-eq",
        BinaryOp::StrictEq => "strict-eq",
        BinaryOp::Lt => "lt",
        BinaryOp::Le => "le",
        BinaryOp::Gt => "gt",
        BinaryOp::Ge => "ge",
    }
}

fn logical_name(op: LogicalOp) -> &'static str {
    match op {
        LogicalOp::And => "and",
        LogicalOp::Or => "or",
        LogicalOp::Nullish => "nullish",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hir::Slot;
    use crate::hir::TargetId;

    fn program(slots: Vec<Slot>, body: Vec<Stmt>) -> Program {
        Program {
            slots,
            body,
            functions: Vec::new(),
        }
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
                    shared: false,
                    captured: false,
                },
                Slot {
                    kind: SlotKind::Temp,
                    name: None,
                    shared: false,
                    captured: false,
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
                        tdz: Tdz::Always,
                    }),
                    tdz: Tdz::Never,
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
    fn captured_slots_print_their_flag_cells_and_per_iteration_copies() {
        let text = program(
            vec![Slot {
                kind: SlotKind::Let,
                name: Some("i".to_owned()),
                shared: false,
                captured: true,
            }],
            vec![
                Stmt::NewCell(SlotId(0)),
                Stmt::Loop {
                    target: TargetId(0),
                    test: None,
                    update: None,
                    body: vec![],
                    test_first: true,
                    fresh: vec![SlotId(0)],
                },
            ],
        )
        .to_string();

        assert_eq!(
            text,
            "slots\n  $0 let i captured\nbody\n  cell $0:i\n  loop #0 fresh $0:i\n"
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

    #[test]
    fn nested_statements_print_indented_under_their_head() {
        let text = program(
            vec![],
            vec![
                Stmt::Block {
                    target: Some(TargetId(0)),
                    body: vec![
                        Stmt::If {
                            test: Expr::Boolean(true),
                            consequent: vec![Stmt::Break(TargetId(0))],
                            alternate: vec![Stmt::Expr(Expr::Null)],
                        },
                        Stmt::If {
                            test: Expr::Boolean(false),
                            consequent: vec![],
                            alternate: vec![],
                        },
                    ],
                },
                Stmt::Loop {
                    target: TargetId(1),
                    test: Some(Expr::Boolean(true)),
                    update: Some(Expr::Number(1.0)),
                    body: vec![Stmt::Continue(TargetId(1))],
                    test_first: true,
                    fresh: vec![],
                },
                Stmt::Loop {
                    target: TargetId(2),
                    test: Some(Expr::Boolean(false)),
                    update: None,
                    body: vec![Stmt::Block {
                        target: None,
                        body: vec![],
                    }],
                    test_first: false,
                    fresh: vec![],
                },
                Stmt::Loop {
                    target: TargetId(3),
                    test: None,
                    update: None,
                    body: vec![Stmt::Break(TargetId(3))],
                    test_first: true,
                    fresh: vec![],
                },
            ],
        )
        .to_string();

        assert_eq!(
            text,
            "slots\nbody\n  block #0\n    if true\n      break #0\n    else\n      expr null\n    if false\n  \
             loop #1 while true update 1\n    continue #1\n  loop #2 do-while false\n    block\n  \
             loop #3\n    break #3\n"
        );
    }

    #[test]
    fn conditional_and_logical_expressions_print_their_operator() {
        let logical = |op| Expr::Logical {
            op,
            left: Box::new(Expr::Number(0.0)),
            right: Box::new(Expr::Number(1.0)),
        };
        let text = program(
            vec![],
            vec![Stmt::Expr(Expr::Sequence(vec![
                Expr::Conditional {
                    test: Box::new(Expr::Boolean(true)),
                    consequent: Box::new(Expr::Number(1.0)),
                    alternate: Box::new(Expr::Number(2.0)),
                },
                logical(LogicalOp::And),
                logical(LogicalOp::Or),
                logical(LogicalOp::Nullish),
            ]))],
        )
        .to_string();

        assert_eq!(
            text,
            "slots\nbody\n  expr (sequence (cond true 1 2) (and 0 1) (or 0 1) (nullish 0 1))\n"
        );
    }

    #[test]
    fn exponent_bitwise_and_shift_operators_print_their_name() {
        let binary = |op| Expr::Binary {
            op,
            left: Box::new(Expr::Number(1.0)),
            right: Box::new(Expr::Number(2.0)),
        };
        let text = program(
            vec![],
            vec![Stmt::Expr(Expr::Sequence(vec![
                binary(BinaryOp::Exp),
                binary(BinaryOp::BitAnd),
                binary(BinaryOp::BitOr),
                binary(BinaryOp::BitXor),
                binary(BinaryOp::Shl),
                binary(BinaryOp::Shr),
                binary(BinaryOp::UShr),
                Expr::Unary {
                    op: UnaryOp::BitNot,
                    operand: Box::new(Expr::Number(1.0)),
                },
            ]))],
        )
        .to_string();

        assert_eq!(
            text,
            "slots\nbody\n  expr (sequence (exp 1 2) (bit-and 1 2) (bit-or 1 2) (bit-xor 1 2) (shl 1 2) (shr 1 2) \
             (ushr 1 2) (bit-not 1))\n"
        );
    }
}

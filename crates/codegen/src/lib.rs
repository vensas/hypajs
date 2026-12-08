//! Translates HIR to textual LLVM IR. Every JavaScript value is an `i64` holding the bits of a runtime `Value`, and
//! every operation is a call into the runtime.
//!
//! A slot is an `i64` in the frame, a global when it is shared, or, when it is captured, a pointer in the frame to the
//! runtime cell that holds its value.
//!
//! Exceptions use the runtime's error flag: a call that can throw returns the exception marker, and the code after it
//! branches to the current handler. The handler is the `catch` block of the enclosing `try`, the block that runs its
//! `finally`, or the function's `unwind` block, which returns the marker to the caller; in `main` it reports the
//! exception as uncaught.

use std::collections::HashMap;
use std::fmt::{self, Write};

use hypajs_hir::{
    BinaryOp, ErrorConstructor, Expr, Function, FunctionId, LogicalOp, Program, Property, SlotId,
    SlotKind, Stmt, TargetId, Tdz, UnaryOp,
};
use hypajs_runtime::{Encoding, ErrorKind, HEADER_SIZE, Value};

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
declare i64 @hypajs_exponentiate(i64, i64)
declare i64 @hypajs_bit_and(i64, i64)
declare i64 @hypajs_bit_or(i64, i64)
declare i64 @hypajs_bit_xor(i64, i64)
declare i64 @hypajs_shift_left(i64, i64)
declare i64 @hypajs_shift_right(i64, i64)
declare i64 @hypajs_shift_right_unsigned(i64, i64)
declare i64 @hypajs_bit_not(i64)
declare i64 @hypajs_to_number_value(i64)
declare i64 @hypajs_to_string(i64)
declare i64 @hypajs_typeof_value(i64)
declare i64 @hypajs_get_property(i64, i64)
declare i64 @hypajs_set_property(i64, i64, i64)
declare i64 @hypajs_delete_property(i64, i64)
declare i64 @hypajs_has_property(i64, i64)
declare i64 @hypajs_new_object()
declare void @hypajs_define_property(i64, i64, i64)
declare void @hypajs_define_named_property(i64, i64, i64)
declare void @hypajs_init_prototype(i64, i64)
declare i64 @hypajs_object_prototype()
declare zeroext i1 @hypajs_to_boolean(i64)
declare zeroext i1 @hypajs_loose_equals(i64, i64)
declare zeroext i1 @hypajs_strict_equals(i64, i64)
declare zeroext i1 @hypajs_less_than(i64, i64)
declare zeroext i1 @hypajs_less_equal(i64, i64)
declare zeroext i1 @hypajs_greater_than(i64, i64)
declare zeroext i1 @hypajs_greater_equal(i64, i64)
declare void @hypajs_console_log(ptr, i64)
declare void @hypajs_throw_tdz(ptr, i64)
declare void @hypajs_throw_not_defined(ptr, i64)
declare void @hypajs_throw(i64)
declare i64 @hypajs_catch()
declare void @hypajs_report_uncaught() noreturn
declare i64 @hypajs_error_constructor(i64)
declare i64 @hypajs_new_function(ptr, i64, i64, i64, ptr, i64, i1 zeroext)
declare ptr @hypajs_new_cell(i64)
declare ptr @hypajs_capture(i64, i64)
declare i64 @hypajs_call(i64, ptr, i64, ptr, i64)
declare i64 @hypajs_call_method(i64, i64, ptr, i64, ptr, i64)
declare i64 @hypajs_construct(i64, ptr, i64, ptr, i64)
declare i64 @hypajs_instance_of(i64, i64)
declare i64 @hypajs_module_this()
declare i64 @hypajs_sloppy_this(i64)
declare i64 @hypajs_argument(ptr, i64, i64)
declare i64 @hypajs_new_array(ptr, i64)
declare i64 @hypajs_iterate(i64, ptr, i64)
declare i64 @hypajs_enumerate_keys(i64)
declare zeroext i1 @hypajs_iterator_step(i64)
declare i64 @hypajs_iterator_value(i64)
";

/// Returns an LLVM module whose `main` function runs the program and returns 0. Each HIR function becomes an
/// internal function `@function.<n>` that takes the function object, the `this` value of the call, a pointer to the
/// arguments and their count. A function reads the cells of its captured slots from the function object, and returns
/// the exception marker when it throws.
pub fn emit_ir(program: &Program) -> Result<String, CodegenError> {
    let mut owned = vec![false; program.slots.len()];
    for function in &program.functions {
        for slot in &function.locals {
            owned[slot.index()] = true;
        }
    }
    let main_slots: Vec<SlotId> = (0..program.slots.len())
        .filter(|&index| !owned[index] && !program.slots[index].shared)
        .map(|index| SlotId(index as u32))
        .collect();
    let mut main = Emitter::new(program, &main_slots, String::new(), 0);
    for (index, slot) in program.slots.iter().enumerate() {
        if slot.shared {
            let initial = match slot.kind {
                SlotKind::Let | SlotKind::Const => Value::UNINITIALIZED,
                _ => Value::UNDEFINED,
            };
            let _ = writeln!(
                main.globals,
                "@slot.{index} = internal global i64 {}",
                constant(initial.to_bits())
            );
        }
    }
    main.statements(&program.body)?;
    let mut definitions = String::new();
    for (index, function) in program.functions.iter().enumerate() {
        let globals = std::mem::take(&mut main.globals);
        let slots: Vec<SlotId> = function
            .locals
            .iter()
            .chain(&function.captures)
            .copied()
            .collect();
        let mut emitter = Emitter::new(program, &slots, globals, main.next_global);
        emitter.this = Some(function.strict);
        emitter.prologue(function);
        emitter.statements(&function.body)?;
        definitions.push_str(&emitter.finish_function(FunctionId(index as u32)));
        main.globals = emitter.globals;
        main.next_global = emitter.next_global;
    }
    Ok(main.finish() + &definitions)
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
    /// The block that a pending exception branches to.
    handler: String,
    /// Whether a branch goes to the function's `unwind` block, which is then emitted.
    unwinds: bool,
    next_check: usize,
    /// The `finally` blocks of the enclosing `try` statements, outermost first.
    finally: Vec<Finally>,
    /// The registers holding the exception of each enclosing `catch` block, innermost last.
    caught: Vec<String>,
    /// In a function, whether it is strict, which keeps its `this` as the caller passed it; `None` in `main`.
    this: Option<bool>,
}

/// The handler that leaves the function with the pending exception.
const UNWIND: &str = "unwind";

/// Where `break` and `continue` to a target jump.
struct JumpTarget {
    break_block: String,
    continue_block: Option<String>,
    /// How many `finally` blocks enclose the target: a jump from inside more of them runs the others first.
    finally_depth: usize,
}

/// The `finally` block of a `try` statement. Every way out of the `try` stores a completion kind in
/// `%finally.kind.<id>` and branches to `finally.<id>`: 0 for the normal end, 1 for a throw, whose exception waits in
/// `%finally.value.<id>`, and 2 onwards for each jump in `exits`. After the block the kind decides where to go on.
struct Finally {
    id: usize,
    exits: Vec<Exit>,
}

/// A jump out of a `try` statement; a `return` carries its value in `%finally.value.<id>`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Exit {
    Break(TargetId),
    Continue(TargetId),
    Return,
}

impl<'a> Emitter<'a> {
    /// An emitter for one LLVM function whose frame holds `slots`; `globals` and `next_global` carry the module's
    /// globals from one function to the next.
    fn new(program: &'a Program, slots: &[SlotId], globals: String, next_global: usize) -> Self {
        let mut entry = String::new();
        let undefined = Value::UNDEFINED.to_bits() as i64;
        for slot in slots {
            let index = slot.0;
            if program.slot(*slot).captured {
                let _ = writeln!(entry, "  %slot.{index} = alloca ptr");
            } else {
                let _ = writeln!(entry, "  %slot.{index} = alloca i64");
                let _ = writeln!(entry, "  store i64 {undefined}, ptr %slot.{index}");
            }
        }
        Emitter {
            program,
            globals,
            entry,
            body: String::new(),
            next_register: 0,
            next_block: 0,
            next_global,
            current_block: "entry".to_owned(),
            targets: HashMap::new(),
            handler: UNWIND.to_owned(),
            unwinds: false,
            next_check: 0,
            finally: Vec::new(),
            caught: Vec::new(),
            this: None,
        }
    }

    /// An exception that reaches the end of `main` is reported as uncaught.
    fn finish(self) -> String {
        let unwind = if self.unwinds {
            format!("{UNWIND}:\n  call void @hypajs_report_uncaught()\n  unreachable\n")
        } else {
            String::new()
        };
        format!(
            "{DECLARATIONS}{globals}\ndefine i32 @main() {{\nentry:\n{entry}{body}  ret i32 0\n{unwind}}}\n",
            globals = self.globals,
            entry = self.entry,
            body = self.body,
        )
    }

    /// Takes the cells of the captured slots from the function object, gives captured parameters and the slot of the
    /// function's own name their cells, and stores the arguments in the parameter slots and the function object in
    /// the slot of its own name.
    fn prologue(&mut self, function: &Function) {
        for (index, slot) in function.captures.iter().enumerate() {
            let cell = self.register();
            self.line(format_args!(
                "{cell} = call ptr @hypajs_capture(i64 %callee, i64 {index})"
            ));
            self.line(format_args!("store ptr {cell}, ptr %slot.{}", slot.0));
        }
        let mut own: Vec<SlotId> = function
            .params
            .iter()
            .copied()
            .chain(function.self_slot)
            .filter(|slot| self.program.slot(*slot).captured)
            .collect();
        own.sort();
        own.dedup();
        for slot in own {
            self.new_cell(slot, Value::UNDEFINED);
        }
        for (index, param) in function.params.iter().enumerate() {
            let value = self.register();
            self.line(format_args!(
                "{value} = call i64 @hypajs_argument(ptr %arguments, i64 %count, i64 {index})"
            ));
            self.store(*param, &value);
        }
        if let Some(slot) = function.self_slot {
            self.store(slot, "%callee");
        }
    }

    /// A function without a `return` on its last path returns `undefined`; an exception it does not catch leaves it as
    /// the exception marker.
    fn finish_function(&mut self, id: FunctionId) -> String {
        let unwind = if self.unwinds {
            format!(
                "{UNWIND}:\n  ret i64 {}\n",
                constant(Value::EXCEPTION.to_bits())
            )
        } else {
            String::new()
        };
        format!(
            "\ndefine internal i64 @function.{}(i64 %callee, i64 %this, ptr %arguments, i64 %count) {{\nentry:\n{entry}{body}  \
             ret i64 {}\n{unwind}}}\n",
            id.0,
            constant(Value::UNDEFINED.to_bits()),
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
            Stmt::NewCell(slot) => {
                let initial = match self.program.slot(*slot).kind {
                    SlotKind::Let | SlotKind::Const => Value::UNINITIALIZED,
                    _ => Value::UNDEFINED,
                };
                self.new_cell(*slot, initial);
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
                        finally_depth: self.finally.len(),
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
                fresh,
            } => self.loop_statement(
                *target,
                test.as_ref(),
                update.as_ref(),
                body,
                *test_first,
                fresh,
            )?,
            Stmt::Break(target) => self.exit(Exit::Break(*target), None)?,
            Stmt::Continue(target) => self.exit(Exit::Continue(*target), None)?,
            Stmt::Return(value) => {
                let value = self.expression(value)?;
                self.exit(Exit::Return, Some(&value))?;
            }
            Stmt::Throw(value) => {
                let value = self.expression(value)?;
                self.line(format_args!("call void @hypajs_throw(i64 {value})"));
                self.raise();
            }
            Stmt::Try {
                body,
                catch,
                finally,
            } => self.try_statement(body, catch.as_deref(), finally.as_deref())?,
        }
        Ok(())
    }

    /// Leaves for the target of a `break` or `continue`, or returns. A jump out of a `try` with `finally` goes to the
    /// `finally` block first, which records it as one of its exits.
    fn exit(&mut self, exit: Exit, value: Option<&str>) -> Result<(), CodegenError> {
        let (to, depth) = match exit {
            Exit::Return => (None, 0),
            Exit::Break(target) => {
                let target = self.jump_target(target)?;
                (Some(target.break_block.clone()), target.finally_depth)
            }
            Exit::Continue(id) => {
                let target = self.jump_target(id)?;
                let to = target.continue_block.clone().ok_or_else(|| CodegenError {
                    message: format!("`continue` to target #{} that is no loop", id.0),
                })?;
                (Some(to), target.finally_depth)
            }
        };
        if self.finally.len() > depth {
            let finally = self
                .finally
                .last_mut()
                .expect("a finally encloses the jump");
            let id = finally.id;
            let index = match finally.exits.iter().position(|&known| known == exit) {
                Some(index) => index,
                None => {
                    finally.exits.push(exit);
                    finally.exits.len() - 1
                }
            };
            self.line(format_args!(
                "store i32 {}, ptr %finally.kind.{id}",
                index + 2
            ));
            if let Some(value) = value {
                self.line(format_args!("store i64 {value}, ptr %finally.value.{id}"));
            }
            self.jump(&format!("finally.{id}"));
            return Ok(());
        }
        match to {
            Some(to) => self.jump(&to),
            None => {
                let value = value.expect("a return carries its value");
                self.line(format_args!("ret i64 {value}"));
                let dead = self.block_name("dead");
                self.start_block(&dead);
            }
        }
        Ok(())
    }

    /// The body runs with the `catch` block as its handler, or with the `finally` block's throw path when there is no
    /// `catch`; the `catch` block runs with the throw path of `finally`. Each part that ends normally records kind 0
    /// and runs `finally`, which then dispatches on the kind.
    fn try_statement(
        &mut self,
        body: &[Stmt],
        catch: Option<&[Stmt]>,
        finally: Option<&[Stmt]>,
    ) -> Result<(), CodegenError> {
        let id = self.next_block;
        self.next_block += 1;
        let end = format!("try.end.{id}");
        let catch_block = format!("catch.{id}");
        let throw_to_finally = format!("finally.throw.{id}");
        let outer = self.handler.clone();
        let after_catch = if finally.is_some() {
            let _ = writeln!(self.entry, "  %finally.kind.{id} = alloca i32");
            let _ = writeln!(self.entry, "  %finally.value.{id} = alloca i64");
            self.finally.push(Finally {
                id,
                exits: Vec::new(),
            });
            throw_to_finally.clone()
        } else {
            outer.clone()
        };
        self.handler = if catch.is_some() {
            catch_block.clone()
        } else {
            after_catch.clone()
        };
        self.statements(body)?;
        self.complete_try(id, finally.is_some(), &end);
        if let Some(catch) = catch {
            self.handler = after_catch;
            self.start_block(&catch_block);
            let caught = format!("%caught.{id}");
            self.line(format_args!("{caught} = call i64 @hypajs_catch()"));
            self.caught.push(caught);
            self.statements(catch)?;
            self.caught.pop();
            self.complete_try(id, finally.is_some(), &end);
        }
        self.handler = outer;
        if let Some(statements) = finally {
            let finally = self.finally.pop().expect("the finally was pushed above");
            self.start_block(&throw_to_finally);
            let exception = self.register();
            self.line(format_args!("{exception} = call i64 @hypajs_catch()"));
            self.line(format_args!(
                "store i64 {exception}, ptr %finally.value.{id}"
            ));
            self.line(format_args!("store i32 1, ptr %finally.kind.{id}"));
            self.branch(&format!("finally.{id}"));
            self.start_block(&format!("finally.{id}"));
            self.statements(statements)?;
            self.dispatch_finally(&finally, &end)?;
        }
        self.start_block(&end);
        Ok(())
    }

    /// The normal end of the body or the `catch` block of a `try` statement.
    fn complete_try(&mut self, id: usize, has_finally: bool, end: &str) {
        if has_finally {
            self.line(format_args!("store i32 0, ptr %finally.kind.{id}"));
            self.branch(&format!("finally.{id}"));
        } else {
            self.branch(end);
        }
    }

    /// After a `finally` block that ended normally: kind 0 goes on after the `try`, kind 1 throws the exception again
    /// and every other kind takes its jump, through the next enclosing `finally` if there is one.
    fn dispatch_finally(&mut self, finally: &Finally, end: &str) -> Result<(), CodegenError> {
        let id = finally.id;
        let kind = self.register();
        self.line(format_args!("{kind} = load i32, ptr %finally.kind.{id}"));
        let rethrow = format!("finally.rethrow.{id}");
        let mut cases = format!("i32 1, label %{rethrow}");
        for index in 0..finally.exits.len() {
            let _ = write!(
                cases,
                " i32 {}, label %finally.exit.{id}.{index}",
                index + 2
            );
        }
        self.line(format_args!("switch i32 {kind}, label %{end} [ {cases} ]"));
        self.start_block(&rethrow);
        let exception = self.register();
        self.line(format_args!(
            "{exception} = load i64, ptr %finally.value.{id}"
        ));
        self.line(format_args!("call void @hypajs_throw(i64 {exception})"));
        self.raise();
        self.line(format_args!("unreachable"));
        for (index, &exit) in finally.exits.iter().enumerate() {
            self.start_block(&format!("finally.exit.{id}.{index}"));
            if exit == Exit::Return {
                let value = self.register();
                self.line(format_args!("{value} = load i64, ptr %finally.value.{id}"));
                self.exit(exit, Some(&value))?;
            } else {
                self.exit(exit, None)?;
            }
            self.line(format_args!("unreachable"));
        }
        Ok(())
    }

    /// Branches to the handler when `result` is the exception marker.
    fn check(&mut self, result: &str) {
        let index = self.next_check;
        self.next_check += 1;
        let thrown = format!("%thrown.{index}");
        self.line(format_args!(
            "{thrown} = icmp eq i64 {result}, {}",
            constant(Value::EXCEPTION.to_bits())
        ));
        let handler = self.handler_block();
        let next = format!("nothrow.{index}");
        self.branch_if(&thrown, &handler, &next);
        self.start_block(&next);
    }

    fn handler_block(&mut self) -> String {
        if self.handler == UNWIND {
            self.unwinds = true;
        }
        self.handler.clone()
    }

    /// Branches to the handler with the exception that the runtime holds; code after it never runs.
    fn raise(&mut self) {
        let handler = self.handler_block();
        self.jump(&handler);
    }

    /// Calls a runtime function that can throw and checks its result.
    fn call_checked(&mut self, function: &str, arguments: &[&str]) -> String {
        let result = self.call_value(function, arguments);
        self.check(&result);
        result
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

    /// `continue` jumps to the `loop.continue` block, which runs the update and then the test. The `fresh` slots move
    /// to new cells before the loop and in `loop.continue` before the update.
    fn loop_statement(
        &mut self,
        target: TargetId,
        test: Option<&Expr>,
        update: Option<&Expr>,
        body: &[Stmt],
        test_first: bool,
        fresh: &[SlotId],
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
                finally_depth: self.finally.len(),
            },
        );
        self.copy_to_new_cells(fresh);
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
        self.copy_to_new_cells(fresh);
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
            Expr::Load { slot, tdz } => match tdz {
                Tdz::Always => {
                    self.throw_tdz(*slot);
                    constant(Value::UNDEFINED.to_bits())
                }
                Tdz::Check => {
                    let value = self.load(*slot);
                    self.check_initialized(*slot, &value);
                    value
                }
                Tdz::Never => self.load(*slot),
            },
            Expr::Store { slot, value, tdz } => {
                let value = self.expression(value)?;
                match tdz {
                    Tdz::Always => self.throw_tdz(*slot),
                    Tdz::Check => {
                        let current = self.load(*slot);
                        self.check_initialized(*slot, &current);
                        self.store(*slot, &value);
                    }
                    Tdz::Never => self.store(*slot, &value),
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
                self.call_checked("hypajs_get_property", &[&object, &key])
            }
            Expr::Set { object, key, value } => {
                let object = self.expression(object)?;
                let key = self.expression(key)?;
                let value = self.expression(value)?;
                self.call_checked("hypajs_set_property", &[&object, &key, &value]);
                value
            }
            Expr::Delete { object, key } => {
                let object = self.expression(object)?;
                let key = self.expression(key)?;
                self.call_checked("hypajs_delete_property", &[&object, &key])
            }
            Expr::Has { key, object } => {
                let key = self.expression(key)?;
                let object = self.expression(object)?;
                self.call_checked("hypajs_has_property", &[&key, &object])
            }
            Expr::Object(properties) => self.object(properties)?,
            Expr::ObjectPrototype => self.call_value("hypajs_object_prototype", &[]),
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
            Expr::Function(id) => self.function_value(*id),
            Expr::Call {
                callee,
                arguments,
                text,
            } => self.call(callee, arguments, text)?,
            Expr::CallMethod {
                object,
                key,
                arguments,
                text,
            } => self.call_method(object, key, arguments, text)?,
            Expr::Array(elements) => self.array(elements)?,
            Expr::Iterate { value, text } => {
                let value = self.expression(value)?;
                let text_global = self.bytes(text.as_bytes());
                let register = self.register();
                self.line(format_args!(
                    "{register} = call i64 @hypajs_iterate(i64 {value}, ptr {text_global}, i64 {})",
                    text.len()
                ));
                self.check(&register);
                register
            }
            Expr::EnumerateKeys(value) => {
                let value = self.expression(value)?;
                self.call_value("hypajs_enumerate_keys", &[&value])
            }
            Expr::IteratorStep(iterator) => {
                let iterator = self.expression(iterator)?;
                let more = self.call_bool("hypajs_iterator_step", &[&iterator]);
                self.boolean(&more, true)
            }
            Expr::IteratorValue(iterator) => {
                let iterator = self.expression(iterator)?;
                self.call_value("hypajs_iterator_value", &[&iterator])
            }
            Expr::Caught => self.caught.last().cloned().ok_or_else(|| CodegenError {
                message: "the caught exception outside of a `catch` block".to_owned(),
            })?,
            Expr::Undeclared(name) => {
                let global = self.bytes(name.as_bytes());
                self.line(format_args!(
                    "call void @hypajs_throw_not_defined(ptr {global}, i64 {})",
                    name.len()
                ));
                self.raise();
                constant(Value::UNDEFINED.to_bits())
            }
            Expr::ErrorConstructor(constructor) => {
                let kind = error_kind(*constructor);
                self.call_value("hypajs_error_constructor", &[&(kind as u8).to_string()])
            }
            Expr::New {
                callee,
                arguments,
                text,
            } => self.construct(callee, arguments, text)?,
            Expr::This => match self.this {
                Some(true) => "%this".to_owned(),
                Some(false) => self.call_value("hypajs_sloppy_this", &["%this"]),
                None => {
                    return Err(CodegenError {
                        message: "the `this` of a call outside of a function".to_owned(),
                    });
                }
            },
            Expr::ModuleThis => self.call_value("hypajs_module_this", &[]),
            Expr::InstanceOf { value, target } => {
                let value = self.expression(value)?;
                let target = self.expression(target)?;
                self.call_checked("hypajs_instance_of", &[&value, &target])
            }
        })
    }

    /// The callee is evaluated before the arguments; the runtime checks that it is a constructor.
    fn construct(
        &mut self,
        callee: &Expr,
        arguments: &[Expr],
        text: &str,
    ) -> Result<String, CodegenError> {
        let callee = self.expression(callee)?;
        let array = self.arguments(arguments)?;
        let text_global = self.bytes(text.as_bytes());
        let register = self.register();
        self.line(format_args!(
            "{register} = call i64 @hypajs_construct(i64 {callee}, ptr {array}, i64 {}, ptr {text_global}, i64 {})",
            arguments.len(),
            text.len()
        ));
        self.check(&register);
        Ok(register)
    }

    /// The elements are evaluated in order into an array in the frame, a hole as the runtime's hole marker.
    fn array(&mut self, elements: &[Option<Expr>]) -> Result<String, CodegenError> {
        let mut values = Vec::with_capacity(elements.len());
        for element in elements {
            values.push(match element {
                Some(element) => self.expression(element)?,
                None => constant(Value::HOLE.to_bits()),
            });
        }
        let array = self.frame_array(&values);
        Ok(self.call_value_with_pointer("hypajs_new_array", &array, values.len()))
    }

    /// The object, the key, the property read and the arguments are evaluated in order; the runtime checks that the
    /// property is a function and calls it with the object as `this`.
    fn call_method(
        &mut self,
        object: &Expr,
        key: &Expr,
        arguments: &[Expr],
        text: &str,
    ) -> Result<String, CodegenError> {
        let object = self.expression(object)?;
        let key = self.expression(key)?;
        let callee = self.call_checked("hypajs_get_property", &[&object, &key]);
        let array = self.arguments(arguments)?;
        let text_global = self.bytes(text.as_bytes());
        let register = self.register();
        self.line(format_args!(
            "{register} = call i64 @hypajs_call_method(i64 {callee}, i64 {object}, ptr {array}, i64 {}, \
             ptr {text_global}, i64 {})",
            arguments.len(),
            text.len()
        ));
        self.check(&register);
        Ok(register)
    }

    fn call_value_with_pointer(&mut self, function: &str, pointer: &str, count: usize) -> String {
        let register = self.register();
        self.line(format_args!(
            "{register} = call i64 @{function}(ptr {pointer}, i64 {count})"
        ));
        register
    }

    /// A new object gets its properties in source order; each key is evaluated before its value.
    fn object(&mut self, properties: &[Property]) -> Result<String, CodegenError> {
        let object = self.call_value("hypajs_new_object", &[]);
        for property in properties {
            match property {
                Property::Init { key, value } => {
                    let key = self.expression(key)?;
                    let value = self.expression(value)?;
                    self.call_void("hypajs_define_property", &[&object, &key, &value]);
                }
                Property::NamedInit { key, value } => {
                    let key = self.expression(key)?;
                    let value = self.expression(value)?;
                    self.call_void("hypajs_define_named_property", &[&object, &key, &value]);
                }
                Property::Proto(value) => {
                    let value = self.expression(value)?;
                    self.call_void("hypajs_init_prototype", &[&object, &value]);
                }
            }
        }
        Ok(object)
    }

    /// A new function object holds the cell of each slot it captures, which this frame owns or captured itself.
    fn function_value(&mut self, id: FunctionId) -> String {
        let function = self.program.function(id);
        let name: Vec<u16> = function.name.encode_utf16().collect();
        let source: Vec<u16> = function.source.encode_utf16().collect();
        let name = self.string(&name);
        let source = self.string(&source);
        let count = function.captures.len();
        let cells = if count == 0 {
            "null".to_owned()
        } else {
            let array = format!("%cells{}", self.next_register);
            self.next_register += 1;
            let _ = writeln!(self.entry, "  {array} = alloca [{count} x ptr]");
            for (index, slot) in function.captures.iter().enumerate() {
                let cell = self.register();
                self.line(format_args!("{cell} = load ptr, ptr %slot.{}", slot.0));
                let element = self.register();
                self.line(format_args!(
                    "{element} = getelementptr inbounds [{count} x ptr], ptr {array}, i64 0, i64 {index}"
                ));
                self.line(format_args!("store ptr {cell}, ptr {element}"));
            }
            array
        };
        let register = self.register();
        self.line(format_args!(
            "{register} = call i64 @hypajs_new_function(ptr @function.{}, i64 {name}, i64 {}, i64 {source}, \
             ptr {cells}, i64 {count}, i1 {})",
            id.0,
            function.params.len(),
            function.kind.is_constructor()
        ));
        register
    }

    /// The callee is evaluated before the arguments; the runtime checks that it is a function.
    fn call(
        &mut self,
        callee: &Expr,
        arguments: &[Expr],
        text: &str,
    ) -> Result<String, CodegenError> {
        let callee = self.expression(callee)?;
        let array = self.arguments(arguments)?;
        let text_global = self.bytes(text.as_bytes());
        let register = self.register();
        self.line(format_args!(
            "{register} = call i64 @hypajs_call(i64 {callee}, ptr {array}, i64 {}, ptr {text_global}, i64 {})",
            arguments.len(),
            text.len()
        ));
        self.check(&register);
        Ok(register)
    }

    /// Evaluates the arguments in order into an array in the frame; returns its pointer, `null` without arguments.
    fn arguments(&mut self, arguments: &[Expr]) -> Result<String, CodegenError> {
        let mut values = Vec::with_capacity(arguments.len());
        for argument in arguments {
            values.push(self.expression(argument)?);
        }
        Ok(self.frame_array(&values))
    }

    /// Stores the operands in an array in the frame; returns its pointer, `null` for no operands.
    fn frame_array(&mut self, values: &[String]) -> String {
        if values.is_empty() {
            return "null".to_owned();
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
        array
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

    /// A shared slot is a global and a captured slot is a cell that the frame points to; any other slot is in the
    /// frame.
    fn slot_pointer(&mut self, slot: SlotId) -> String {
        let info = self.program.slot(slot);
        if info.shared {
            format!("@slot.{}", slot.0)
        } else if info.captured {
            let cell = self.register();
            self.line(format_args!("{cell} = load ptr, ptr %slot.{}", slot.0));
            cell
        } else {
            format!("%slot.{}", slot.0)
        }
    }

    /// Points the frame slot of a captured slot at a new cell holding `initial`.
    fn new_cell(&mut self, slot: SlotId, initial: Value) {
        let cell = self.register();
        self.line(format_args!(
            "{cell} = call ptr @hypajs_new_cell(i64 {})",
            constant(initial.to_bits())
        ));
        self.line(format_args!("store ptr {cell}, ptr %slot.{}", slot.0));
    }

    /// Moves each slot to a new cell that holds its current value; closures made before keep the old cell.
    fn copy_to_new_cells(&mut self, slots: &[SlotId]) {
        for &slot in slots {
            let value = self.load(slot);
            let cell = self.register();
            self.line(format_args!(
                "{cell} = call ptr @hypajs_new_cell(i64 {value})"
            ));
            self.line(format_args!("store ptr {cell}, ptr %slot.{}", slot.0));
        }
    }

    fn load(&mut self, slot: SlotId) -> String {
        let pointer = self.slot_pointer(slot);
        let register = self.register();
        self.line(format_args!("{register} = load i64, ptr {pointer}"));
        register
    }

    fn store(&mut self, slot: SlotId, value: &str) {
        let pointer = self.slot_pointer(slot);
        self.line(format_args!("store i64 {value}, ptr {pointer}"));
    }

    /// Throws the ReferenceError of the slot when `value`, its content, is the uninitialized marker.
    fn check_initialized(&mut self, slot: SlotId, value: &str) {
        let uninitialized = self.register();
        self.line(format_args!(
            "{uninitialized} = icmp eq i64 {value}, {}",
            constant(Value::UNINITIALIZED.to_bits())
        ));
        let throw = self.block_name("tdz.throw");
        let ok = self.block_name("tdz.ok");
        self.branch_if(&uninitialized, &throw, &ok);
        self.start_block(&throw);
        self.call_throw_tdz(slot);
        self.start_block(&ok);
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
            UnaryOp::BitNot => self.call_value("hypajs_bit_not", &[&operand]),
        })
    }

    fn binary(&mut self, op: BinaryOp, left: &str, right: &str) -> String {
        let arguments = [left, right];
        let comparison = match op {
            BinaryOp::Add => return self.call_checked("hypajs_add", &arguments),
            BinaryOp::Sub => return self.call_value("hypajs_sub", &arguments),
            BinaryOp::Mul => return self.call_value("hypajs_mul", &arguments),
            BinaryOp::Div => return self.call_value("hypajs_div", &arguments),
            BinaryOp::Rem => return self.call_value("hypajs_rem", &arguments),
            BinaryOp::Exp => return self.call_value("hypajs_exponentiate", &arguments),
            BinaryOp::BitAnd => return self.call_value("hypajs_bit_and", &arguments),
            BinaryOp::BitOr => return self.call_value("hypajs_bit_or", &arguments),
            BinaryOp::BitXor => return self.call_value("hypajs_bit_xor", &arguments),
            BinaryOp::Shl => return self.call_value("hypajs_shift_left", &arguments),
            BinaryOp::Shr => return self.call_value("hypajs_shift_right", &arguments),
            BinaryOp::UShr => return self.call_value("hypajs_shift_right_unsigned", &arguments),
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

    fn call_void(&mut self, function: &str, arguments: &[&str]) {
        let arguments = typed_arguments(arguments);
        self.line(format_args!("call void @{function}({arguments})"));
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
        let array = self.arguments(arguments)?;
        self.line(format_args!(
            "call void @hypajs_console_log(ptr {array}, i64 {})",
            arguments.len()
        ));
        Ok(())
    }

    /// A constant global with the bytes; returns its name.
    fn bytes(&mut self, bytes: &[u8]) -> String {
        let global = format!("@name.{}", self.next_global);
        self.next_global += 1;
        let _ = writeln!(
            self.globals,
            "{global} = private unnamed_addr constant [{} x i8] c\"{}\"",
            bytes.len(),
            escape(bytes)
        );
        global
    }

    /// Code after the throw never runs, like code after a jump.
    fn throw_tdz(&mut self, slot: SlotId) {
        self.call_throw_tdz(slot);
        let dead = self.block_name("dead");
        self.start_block(&dead);
    }

    /// Throws the ReferenceError and branches to the handler.
    fn call_throw_tdz(&mut self, slot: SlotId) {
        let slot = self.program.slot(slot);
        debug_assert!(matches!(slot.kind, SlotKind::Let | SlotKind::Const));
        let name = slot.name.as_deref().unwrap_or_default();
        let global = self.bytes(name.as_bytes());
        self.line(format_args!(
            "call void @hypajs_throw_tdz(ptr {global}, i64 {})",
            name.len()
        ));
        let handler = self.handler_block();
        self.branch(&handler);
    }
}

/// The runtime's number of the error constructor, which `hypajs_error_constructor` takes.
fn error_kind(constructor: ErrorConstructor) -> ErrorKind {
    ErrorKind::ALL
        .into_iter()
        .find(|kind| kind.name() == constructor.name())
        .expect("every error constructor of the HIR exists in the runtime")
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
                "call void @hypajs_throw_tdz(ptr @name.0, i64 1)\n  br label %unwind\ndead.0:\n"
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

    fn function_ir(ir: &str, index: usize) -> &str {
        let start = ir
            .find(&format!("define internal i64 @function.{index}("))
            .expect("the function is defined");
        let end = ir[start..].find("\n}\n").expect("the function ends") + start;
        &ir[start..end]
    }

    #[test]
    fn a_function_reads_its_parameters_from_the_arguments() {
        let ir = ir("function f(a, b) { return b; }");
        let function = function_ir(&ir, 0);

        assert!(
            function.starts_with(
                "define internal i64 @function.0(i64 %callee, i64 %this, ptr %arguments, i64 %count) {\nentry:\n  \
                 %slot.1 = alloca i64\n"
            ),
            "{ir}"
        );
        assert!(
            function.contains(
                "%r0 = call i64 @hypajs_argument(ptr %arguments, i64 %count, i64 0)\n  \
                 store i64 %r0, ptr %slot.1\n  \
                 %r1 = call i64 @hypajs_argument(ptr %arguments, i64 %count, i64 1)\n  \
                 store i64 %r1, ptr %slot.2\n"
            ),
            "{ir}"
        );
        assert!(
            function.contains("%r2 = load i64, ptr %slot.2\n  ret i64 %r2\ndead.0:\n"),
            "{ir}"
        );
        assert!(
            function.ends_with(&format!("ret i64 {}", Value::UNDEFINED.to_bits() as i64)),
            "{ir}"
        );
    }

    #[test]
    fn main_allocates_only_its_own_slots() {
        let ir = ir("var g; function f(a) { let b; }");
        let main = &ir[..ir.find("define internal").expect("the function is defined")];

        assert!(main.contains("%slot.0 = alloca i64"), "{ir}");
        assert!(main.contains("%slot.1 = alloca i64"), "{ir}");
        assert!(!main.contains("%slot.2"), "{ir}");
        assert!(!main.contains("%slot.3"), "{ir}");
    }

    #[test]
    fn a_function_value_is_made_by_the_runtime_with_its_name_and_source() {
        let ir = ir("const f = (a) => a;");

        assert!(
            ir.contains(
                "@string.0 = private unnamed_addr constant { i32, i8, [3 x i8], [1 x i8] } \
                 { i32 1, i8 0, [3 x i8] zeroinitializer, [1 x i8] c\"f\" }"
            ),
            "{ir}"
        );
        assert!(ir.contains("[8 x i8] c\"(a) => a\""), "{ir}");
        assert!(
            ir.contains(
                "%r4 = call i64 @hypajs_new_function(ptr @function.0, i64 %r1, i64 1, i64 %r3, \
                 ptr null, i64 0, i1 false)"
            ),
            "{ir}"
        );
    }

    #[test]
    fn a_call_passes_the_callee_the_arguments_and_the_callee_text() {
        let ir = ir("var f; f(1, 2); f();");
        let one = Value::from_i32(1).to_bits() as i64;

        assert!(ir.contains("%args1 = alloca [2 x i64]"), "{ir}");
        assert!(ir.contains(&format!("store i64 {one}, ptr %r2")), "{ir}");
        assert!(
            ir.contains("@name.0 = private unnamed_addr constant [1 x i8] c\"f\""),
            "{ir}"
        );
        assert!(
            ir.contains(
                "%r4 = call i64 @hypajs_call(i64 %r0, ptr %args1, i64 2, ptr @name.0, i64 1)"
            ),
            "{ir}"
        );
        assert!(
            ir.contains("= call i64 @hypajs_call(i64 %r5, ptr null, i64 0, ptr @name.1, i64 1)"),
            "{ir}"
        );
    }

    #[test]
    fn a_shared_let_is_a_global_that_a_function_checks() {
        let ir = ir("function f() { return x; }\nlet x = 1;");
        let uninitialized = Value::UNINITIALIZED.to_bits() as i64;
        let function = function_ir(&ir, 0);

        assert!(
            ir.contains(&format!("@slot.1 = internal global i64 {uninitialized}")),
            "{ir}"
        );
        assert!(
            ir.contains(&format!(
                "store i64 {}, ptr @slot.1",
                Value::from_i32(1).to_bits() as i64
            )),
            "{ir}"
        );
        assert!(
            function.contains(&format!(
                "%r0 = load i64, ptr @slot.1\n  %r1 = icmp eq i64 %r0, {uninitialized}\n  \
                 br i1 %r1, label %tdz.throw.0, label %tdz.ok.1\ntdz.throw.0:\n  \
                 call void @hypajs_throw_tdz(ptr @name.2, i64 1)\n  br label %unwind\ntdz.ok.1:\n  ret i64 %r0\n"
            )),
            "{ir}"
        );
    }

    #[test]
    fn a_shared_var_starts_as_undefined_and_is_not_checked() {
        let ir = ir("var v; function f() { v = 2; }");

        assert!(
            ir.contains(&format!(
                "@slot.0 = internal global i64 {}",
                Value::UNDEFINED.to_bits() as i64
            )),
            "{ir}"
        );
        assert!(
            function_ir(&ir, 0).contains(&format!(
                "store i64 {}, ptr @slot.0",
                Value::from_i32(2).to_bits() as i64
            )),
            "{ir}"
        );
        assert!(!ir.contains("icmp eq"), "{ir}");
    }

    #[test]
    fn a_named_function_expression_stores_its_callee_in_its_name() {
        let ir = ir("(function g() { return g; });");

        assert!(
            function_ir(&ir, 0)
                .contains("store i64 %callee, ptr %slot.0\n  %r0 = load i64, ptr %slot.0"),
            "{ir}"
        );
    }

    #[test]
    fn a_captured_slot_lives_in_a_cell_and_an_uncaptured_one_in_the_frame() {
        let ir = ir("function f() { let a = 1; let b = 2; return () => a; }");
        let outer = function_ir(&ir, 1);

        assert!(
            outer.contains(&format!(
                "entry:\n  %slot.1 = alloca ptr\n  %slot.2 = alloca i64\n  store i64 {}, ptr %slot.2\n",
                Value::UNDEFINED.to_bits() as i64
            )),
            "{ir}"
        );
        assert!(
            outer.contains(&format!(
                "%r0 = call ptr @hypajs_new_cell(i64 {})\n  store ptr %r0, ptr %slot.1\n  \
                 %r1 = load ptr, ptr %slot.1\n  store i64 {}, ptr %r1\n  store i64 {}, ptr %slot.2\n",
                Value::UNINITIALIZED.to_bits() as i64,
                Value::from_i32(1).to_bits() as i64,
                Value::from_i32(2).to_bits() as i64,
            )),
            "{ir}"
        );
        assert_eq!(outer.matches("@hypajs_new_cell").count(), 1, "{ir}");
        assert!(
            outer.contains(
                "%r7 = load ptr, ptr %slot.1\n  \
                 %r8 = getelementptr inbounds [1 x ptr], ptr %cells6, i64 0, i64 0\n  store ptr %r7, ptr %r8\n  \
                 %r9 = call i64 @hypajs_new_function(ptr @function.0, i64 %r3, i64 0, i64 %r5, ptr %cells6, i64 1, i1 false)\n"
            ),
            "{ir}"
        );
    }

    #[test]
    fn a_closure_takes_its_cells_from_the_function_object() {
        let ir = ir("function f(p) { return () => p; }");
        let inner = function_ir(&ir, 0);
        let outer = function_ir(&ir, 1);

        assert!(
            inner.contains(
                "%r0 = call ptr @hypajs_capture(i64 %callee, i64 0)\n  store ptr %r0, ptr %slot.1\n  \
                 %r1 = load ptr, ptr %slot.1\n  %r2 = load i64, ptr %r1\n  ret i64 %r2\n"
            ),
            "{ir}"
        );
        assert!(
            outer.contains(&format!(
                "%r0 = call ptr @hypajs_new_cell(i64 {})\n  store ptr %r0, ptr %slot.1\n  \
                 %r1 = call i64 @hypajs_argument(ptr %arguments, i64 %count, i64 0)\n  \
                 %r2 = load ptr, ptr %slot.1\n  store i64 %r1, ptr %r2\n",
                Value::UNDEFINED.to_bits() as i64
            )),
            "{ir}"
        );
    }

    #[test]
    fn a_for_loop_moves_its_captured_header_variable_to_a_new_cell_per_iteration() {
        let ir = ir("for (let i = 0; ; i = 1) (() => i);");

        assert!(
            ir.contains(
                "%r2 = load ptr, ptr %slot.0\n  %r3 = load i64, ptr %r2\n  \
                 %r4 = call ptr @hypajs_new_cell(i64 %r3)\n  store ptr %r4, ptr %slot.0\n  \
                 br label %loop.head.0\n"
            ),
            "{ir}"
        );
        assert!(
            ir.contains(
                "loop.continue.2:\n  %r13 = load ptr, ptr %slot.0\n  %r14 = load i64, ptr %r13\n  \
                 %r15 = call ptr @hypajs_new_cell(i64 %r14)\n  store ptr %r15, ptr %slot.0\n  \
                 %r16 = load ptr, ptr %slot.0\n"
            ),
            "{ir}"
        );
    }

    #[test]
    fn an_object_literal_defines_its_properties_in_order() {
        let ir = ir("var p; ({ a: 1, __proto__: p });");
        let one = Value::from_i32(1).to_bits() as i64;

        assert!(ir.contains("%r0 = call i64 @hypajs_new_object()"), "{ir}");
        assert!(
            ir.contains(&format!(
                "call void @hypajs_define_property(i64 %r0, i64 %r2, i64 {one})"
            )),
            "{ir}"
        );
        let define = ir.find("@hypajs_define_property(i64").expect("defines a");
        let prototype = ir
            .find("call void @hypajs_init_prototype(i64 %r0, i64 %r3)")
            .expect("sets the prototype");
        assert!(define < prototype, "{ir}");
    }

    #[test]
    fn property_writes_deletes_and_in_call_the_runtime() {
        let ir = ir("var o, k; o[k] = 2; delete o[k]; k in o; Object.prototype;");
        let two = Value::from_i32(2).to_bits() as i64;

        assert!(
            ir.contains(&format!(
                "%r2 = call i64 @hypajs_set_property(i64 %r0, i64 %r1, i64 {two})"
            )),
            "{ir}"
        );
        assert!(
            ir.contains("%r5 = call i64 @hypajs_delete_property(i64 %r3, i64 %r4)"),
            "{ir}"
        );
        assert!(
            ir.contains("%r8 = call i64 @hypajs_has_property(i64 %r6, i64 %r7)"),
            "{ir}"
        );
        assert!(ir.contains("call i64 @hypajs_object_prototype()"), "{ir}");
    }

    #[test]
    fn an_array_literal_passes_its_elements_with_holes_to_the_runtime() {
        let ir = ir("var a; [1, , a]; [];");
        let one = Value::from_i32(1).to_bits() as i64;
        let hole = Value::HOLE.to_bits() as i64;

        assert!(ir.contains("%args1 = alloca [3 x i64]"), "{ir}");
        assert!(ir.contains(&format!("store i64 {one}, ptr %r2")), "{ir}");
        assert!(ir.contains(&format!("store i64 {hole}, ptr %r3")), "{ir}");
        assert!(ir.contains("store i64 %r0, ptr %r4"), "{ir}");
        assert!(
            ir.contains("%r5 = call i64 @hypajs_new_array(ptr %args1, i64 3)"),
            "{ir}"
        );
        assert!(
            ir.contains("%r6 = call i64 @hypajs_new_array(ptr null, i64 0)"),
            "{ir}"
        );
    }

    #[test]
    fn a_method_call_reads_the_property_and_passes_the_object_as_this() {
        let ir = ir("var o; o.f(1);");

        let read = ir
            .find("%r3 = call i64 @hypajs_get_property(i64 %r0, i64 %r2)")
            .unwrap_or_else(|| panic!("{ir}"));
        let call = ir
            .find(
                "%r6 = call i64 @hypajs_call_method(i64 %r3, i64 %r0, ptr %args4, i64 1, ptr @name.1, \
                 i64 3)",
            )
            .unwrap_or_else(|| panic!("{ir}"));
        assert!(read < call, "{ir}");
        assert!(
            ir.contains("@name.1 = private unnamed_addr constant [3 x i8] c\"o.f\""),
            "{ir}"
        );
    }

    #[test]
    fn a_for_of_loop_steps_its_iterator_and_reads_the_element() {
        let ir = ir("var a, x; for (x of a);");

        assert!(
            ir.contains("%r1 = call i64 @hypajs_iterate(i64 %r0, ptr @name.0, i64 1)"),
            "{ir}"
        );
        assert!(
            ir.contains("%r3 = call zeroext i1 @hypajs_iterator_step(i64 %r2)"),
            "{ir}"
        );
        assert!(
            ir.contains("call i64 @hypajs_iterator_value(i64 %r6)"),
            "{ir}"
        );
    }

    fn exception_marker() -> i64 {
        Value::EXCEPTION.to_bits() as i64
    }

    #[test]
    fn a_call_that_can_throw_branches_to_the_handler_on_the_exception_marker() {
        let ir = ir("var f; f();");
        let marker = exception_marker();

        assert!(
            ir.contains(&format!(
                "%r1 = call i64 @hypajs_call(i64 %r0, ptr null, i64 0, ptr @name.0, i64 1)\n  \
                 %thrown.0 = icmp eq i64 %r1, {marker}\n  br i1 %thrown.0, label %unwind, label %nothrow.0\n\
                 nothrow.0:\n"
            )),
            "{ir}"
        );
        assert!(
            ir.ends_with(
                "  ret i32 0\nunwind:\n  call void @hypajs_report_uncaught()\n  unreachable\n}\n"
            ),
            "{ir}"
        );
    }

    #[test]
    fn a_function_returns_the_exception_marker_when_it_throws() {
        let ir = ir("(function () { throw 1; });");
        let function = function_ir(&ir, 0);

        assert!(
            function.contains(&format!(
                "call void @hypajs_throw(i64 {})\n  br label %unwind\ndead.0:\n",
                Value::from_i32(1).to_bits() as i64
            )),
            "{ir}"
        );
        assert!(
            function.ends_with(&format!("unwind:\n  ret i64 {}", exception_marker())),
            "{ir}"
        );
        assert!(!ir.contains("@hypajs_report_uncaught()\n"), "{ir}");
    }

    #[test]
    fn a_try_body_throws_to_its_catch_block_which_takes_the_exception() {
        let ir = ir("var f; try { f(); } catch (e) { e; }");

        assert!(
            ir.contains("br i1 %thrown.0, label %catch.0, label %nothrow.0\n"),
            "{ir}"
        );
        assert!(
            ir.contains(
                "br label %try.end.0\ncatch.0:\n  %caught.0 = call i64 @hypajs_catch()\n  \
                 store i64 %caught.0, ptr %slot.1\n"
            ),
            "{ir}"
        );
        assert!(!ir.contains("unwind"), "{ir}");
    }

    #[test]
    fn a_throw_inside_catch_goes_to_the_enclosing_handler() {
        let ir = ir("var f; try {} catch { f(); }");

        assert!(
            ir.contains("br i1 %thrown.0, label %unwind, label %nothrow.0\n"),
            "{ir}"
        );
    }

    #[test]
    fn finally_records_how_the_try_ended_and_dispatches_on_it() {
        let ir = ir("var f; try { f(); } finally { f; }");

        assert!(ir.contains("%finally.kind.0 = alloca i32"), "{ir}");
        assert!(ir.contains("%finally.value.0 = alloca i64"), "{ir}");
        assert!(
            ir.contains("br i1 %thrown.0, label %finally.throw.0, label %nothrow.0\n"),
            "{ir}"
        );
        assert!(
            ir.contains("store i32 0, ptr %finally.kind.0\n  br label %finally.0\n"),
            "{ir}"
        );
        assert!(
            ir.contains(
                "finally.throw.0:\n  %r2 = call i64 @hypajs_catch()\n  store i64 %r2, ptr %finally.value.0\n  \
                 store i32 1, ptr %finally.kind.0\n  br label %finally.0\n"
            ),
            "{ir}"
        );
        assert!(
            ir.contains(
                "%r4 = load i32, ptr %finally.kind.0\n  \
                 switch i32 %r4, label %try.end.0 [ i32 1, label %finally.rethrow.0 ]\n\
                 finally.rethrow.0:\n  %r5 = load i64, ptr %finally.value.0\n  call void @hypajs_throw(i64 %r5)\n  \
                 br label %unwind\n"
            ),
            "{ir}"
        );
    }

    #[test]
    fn a_jump_out_of_try_runs_finally_and_then_takes_the_jump() {
        let ir = ir("(function () { while (1) { try { break; } finally {} } return 1; });");
        let function = function_ir(&ir, 0);

        assert!(
            function.contains("store i32 2, ptr %finally.kind.4\n  br label %finally.4\n"),
            "{ir}"
        );
        assert!(
            function.contains(
                "switch i32 %r2, label %try.end.4 [ i32 1, label %finally.rethrow.4 \
                 i32 2, label %finally.exit.4.0 ]"
            ),
            "{ir}"
        );
        assert!(
            function.contains("finally.exit.4.0:\n  br label %loop.end.3\n"),
            "{ir}"
        );
    }

    #[test]
    fn a_return_through_two_finally_blocks_carries_its_value() {
        let ir = ir("(function () { try { try { return 7; } finally {} } finally {} });");
        let function = function_ir(&ir, 0);
        let seven = Value::from_i32(7).to_bits() as i64;

        assert!(
            function.contains(&format!(
                "store i32 2, ptr %finally.kind.1\n  store i64 {seven}, ptr %finally.value.1\n  \
                 br label %finally.1\n"
            )),
            "{ir}"
        );
        assert!(
            function.contains(
                "finally.exit.1.0:\n  %r3 = load i64, ptr %finally.value.1\n  \
                 store i32 2, ptr %finally.kind.0\n  store i64 %r3, ptr %finally.value.0\n  br label %finally.0\n"
            ),
            "{ir}"
        );
        assert!(
            function.contains(
                "finally.exit.0.0:\n  %r7 = load i64, ptr %finally.value.0\n  ret i64 %r7\n"
            ),
            "{ir}"
        );
    }

    #[test]
    fn an_undeclared_read_throws_a_reference_error_and_error_constructors_are_numbered() {
        let ir = ir("missing; TypeError; ReferenceError;");

        assert!(
            ir.contains("@name.0 = private unnamed_addr constant [7 x i8] c\"missing\""),
            "{ir}"
        );
        assert!(
            ir.contains(
                "call void @hypajs_throw_not_defined(ptr @name.0, i64 7)\n  br label %unwind\ndead.0:\n"
            ),
            "{ir}"
        );
        assert!(
            ir.contains("call i64 @hypajs_error_constructor(i64 1)"),
            "{ir}"
        );
        assert!(
            ir.contains("call i64 @hypajs_error_constructor(i64 3)"),
            "{ir}"
        );
        for constructor in [
            ErrorConstructor::Error,
            ErrorConstructor::TypeError,
            ErrorConstructor::RangeError,
            ErrorConstructor::ReferenceError,
        ] {
            assert_eq!(error_kind(constructor).name(), constructor.name());
        }
    }

    #[test]
    fn a_function_takes_this_before_its_arguments() {
        let ir = ir("(function () {});");

        assert!(
            ir.contains("define internal i64 @function.0(i64 %callee, i64 %this, ptr %arguments, i64 %count)"),
            "{ir}"
        );
    }

    #[test]
    fn a_strict_function_reads_this_as_passed_and_a_sloppy_one_through_the_runtime() {
        let strict = ir("(function () { 'use strict'; return this; });");
        let sloppy = ir("(function () { return this; });");

        assert!(
            function_ir(&strict, 0).contains("ret i64 %this"),
            "{strict}"
        );
        assert!(
            function_ir(&sloppy, 0).contains("%r0 = call i64 @hypajs_sloppy_this(i64 %this)"),
            "{sloppy}"
        );
    }

    #[test]
    fn an_arrow_reads_this_from_the_cell_its_enclosing_function_fills() {
        let ir = ir("(function () { 'use strict'; return () => this; });");

        let outer = function_ir(&ir, 1);
        assert!(
            outer.contains("%r0 = call ptr @hypajs_new_cell(i64 ")
                && outer.contains("store i64 %this, ptr %r"),
            "{ir}"
        );
        assert!(
            function_ir(&ir, 0).contains("call ptr @hypajs_capture(i64 %callee, i64 0)"),
            "{ir}"
        );
    }

    #[test]
    fn top_level_this_is_the_module_this_of_the_runtime() {
        let ir = ir("this; (() => this)();");

        assert!(ir.contains("%r0 = call i64 @hypajs_module_this()"), "{ir}");
        assert!(
            function_ir(&ir, 0).contains("call i64 @hypajs_module_this()"),
            "{ir}"
        );
    }

    #[test]
    fn new_and_instanceof_call_the_runtime_and_check_for_an_exception() {
        let ir = ir("function F() {} new F(1) instanceof F;");

        assert!(
            ir.contains(
                "%r8 = call i64 @hypajs_construct(i64 %r5, ptr %args6, i64 1, ptr @name.2, i64 1)"
            ),
            "{ir}"
        );
        assert!(
            ir.contains("%r10 = call i64 @hypajs_instance_of(i64 %r8, i64 %r9)"),
            "{ir}"
        );
        assert_eq!(ir.matches("icmp eq i64 %r").count(), 2, "{ir}");
        assert!(ir.contains("ptr null, i64 0, i1 true)"), "{ir}");
    }
}

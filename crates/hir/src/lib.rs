mod display;
mod hir;
mod lower;

pub use hir::{
    BinaryOp, ErrorConstructor, Expr, Function, FunctionId, FunctionKind, LogicalOp, Program,
    Property, Slot, SlotId, SlotKind, Stmt, TargetId, Tdz, UnaryOp,
};
pub use hypajs_parser::{Diagnostic, Position};

pub fn lower(source: &str) -> Result<Program, Vec<Diagnostic>> {
    hypajs_parser::parse(source, lower::lower_program)
}

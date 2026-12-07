mod display;
mod hir;
mod lower;

pub use hir::{
    BinaryOp, Expr, LogicalOp, Program, Slot, SlotId, SlotKind, Stmt, TargetId, UnaryOp,
};
pub use hypajs_parser::{Diagnostic, Position};

pub fn lower(source: &str) -> Result<Program, Vec<Diagnostic>> {
    hypajs_parser::parse(source, lower::lower_program)
}

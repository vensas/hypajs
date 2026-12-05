use oxc_ast::ast::{CallExpression, NewExpression, Program, WithStatement};
use oxc_ast_visit::{Visit, walk};

use crate::Finding;

const EVAL: &str = "`eval` is not supported: all code must be known at build time";
const NEW_FUNCTION: &str = "`new Function` is not supported: all code must be known at build time";
const WITH: &str = "`with` statements are not supported";

pub(crate) fn find(program: &Program<'_>) -> Vec<Finding> {
    let mut finder = Finder::default();
    finder.visit_program(program);
    finder.findings
}

#[derive(Default)]
struct Finder {
    findings: Vec<Finding>,
}

impl Finder {
    fn report(&mut self, start: u32, message: &str) {
        self.findings.push(Finding {
            offset: Some(start),
            message: message.to_owned(),
        });
    }
}

impl<'a> Visit<'a> for Finder {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if !call.optional && call.callee.without_parentheses().is_specific_id("eval") {
            self.report(call.span.start, EVAL);
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_new_expression(&mut self, new: &NewExpression<'a>) {
        if new.callee.without_parentheses().is_specific_id("Function") {
            self.report(new.span.start, NEW_FUNCTION);
        }
        walk::walk_new_expression(self, new);
    }

    fn visit_with_statement(&mut self, with: &WithStatement<'a>) {
        self.report(with.span.start, WITH);
        walk::walk_with_statement(self, with);
    }
}

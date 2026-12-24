//! Jump-style control-flow statement execution (`return` and `switch`).
//!
//! Adds `impl Interpreter` methods for statements that transfer control
//! non-linearly within a function. Loop-based control flow (`while`, `for`,
//! `do-while`, `break`, `continue`) lives in [`crate::interpreter::loops`].

use crate::interpreter::engine::{ControlFlow, Interpreter};
use crate::interpreter::errors::RuntimeError;
use crate::memory::value::Value;
use crate::parser::ast::{AstNode, BaseType, CaseNode, SourceLocation, Type};

impl Interpreter {
    /// Executes a `return` statement, capturing a snapshot at the return site.
    ///
    /// If an expression is provided its value is stored in `self.return_value`;
    /// otherwise `return_value` is cleared (void return). Sets `control_flow` to
    /// [`ControlFlow::Return`] so callers unwind the statement loop.
    pub(crate) fn execute_return(
        &mut self,
        expr: Option<&AstNode>,
        location: SourceLocation,
    ) -> Result<(), RuntimeError> {
        if let Some(ret_expr) = expr {
            let return_type = self.current_return_type();
            if let Some(ty) = &return_type {
                self.check_conversion(ret_expr, ty)?;
            }
            let value = self.evaluate_expr(ret_expr)?;
            self.return_value = match return_type {
                Some(ty) if ty.is_pointer() || ty.base != BaseType::Void => {
                    self.note_pointer_type(&value, &ty);
                    Some(self.coerce_value_to_type(value, &ty, location)?)
                }
                _ => None,
            };
        } else {
            self.return_value = None;
        }

        self.snapshot_at(location)?;
        self.control_flow = ControlFlow::Return;
        Ok(())
    }

    /// Return type of the function that is currently executing.
    fn current_return_type(&self) -> Option<Type> {
        let name = &self.stack.current_frame()?.function_name;
        Some(self.function_defs.get(name)?.return_type.clone())
    }

    /// Executes a `switch` statement.
    ///
    /// Evaluates the switch expression, then scans the case list for a matching
    /// value. Falls through to the `default` case
    /// if present and no value matched. Executes cases sequentially with
    /// fall-through semantics until a `break` (or end of case list) is reached.
    pub(crate) fn execute_switch(
        &mut self,
        expr: &AstNode,
        cases: &[CaseNode],
        location: SourceLocation,
    ) -> Result<(), RuntimeError> {
        let start = if self.is_seeking_label() {
            self.goto_case(cases)
        } else {
            self.snapshot_at(location)?;
            self.matching_case(expr, cases)?
        };
        let Some(start) = start else {
            return Ok(());
        };

        self.enter_scope();
        if self.is_seeking_label() {
            for case in &cases[..start] {
                self.declare_skipped(case.statements())?;
            }
        }

        let mut next = start;
        while let Some(case) = cases.get(next) {
            next += 1;
            if !self.is_seeking_label() {
                self.snapshot_at(case.location())?;
            }
            self.execute_statements(case.statements())?;

            if self.is_seeking_label() {
                // The label may be under another case
                match self.goto_case(cases) {
                    Some(index) => next = index,
                    None => break,
                }
            } else if self.should_exit_block() {
                // `break` ends the switch; everything else propagates
                if matches!(self.control_flow, ControlFlow::Break) {
                    self.control_flow = ControlFlow::Normal;
                }
                break;
            }
        }
        self.exit_scope();
        Ok(())
    }

    /// Index of the case that holds the label of the active `goto`.
    fn goto_case(&self, cases: &[CaseNode]) -> Option<usize> {
        cases
            .iter()
            .position(|case| self.has_goto_target(case.statements()))
    }

    /// Index of the case to run for the value of `expr`, or of `default`.
    fn matching_case(
        &mut self,
        expr: &AstNode,
        cases: &[CaseNode],
    ) -> Result<Option<usize>, RuntimeError> {
        let switch_val = self.evaluate_expr(expr)?;
        let mut default_index = None;
        for (i, case) in cases.iter().enumerate() {
            match case {
                CaseNode::Case { value, .. } => {
                    let case_val = self.evaluate_expr(value)?;
                    if self.values_equal(&switch_val, &case_val) {
                        return Ok(Some(i));
                    }
                }
                CaseNode::Default { .. } => default_index = Some(i),
            }
        }
        Ok(default_index)
    }

    /// Returns `true` if a `case` value matches the switch value.
    fn values_equal(&self, a: &Value, b: &Value) -> bool {
        match (self.coerce_to_int(a), self.coerce_to_int(b)) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        }
    }
}

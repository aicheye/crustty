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
            let value = self.evaluate_expr(ret_expr)?;
            self.return_value = match self.current_return_type() {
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
        self.snapshot_at(location)?;

        let switch_val = self.evaluate_expr(expr)?;

        let mut match_index: Option<usize> = None;
        let mut default_index: Option<usize> = None;

        for (i, case) in cases.iter().enumerate() {
            match case {
                CaseNode::Case { value, .. } => {
                    let case_val = self.evaluate_expr(value)?;
                    if self.values_equal(&switch_val, &case_val) {
                        match_index = Some(i);
                        break;
                    }
                }
                CaseNode::Default { .. } => {
                    default_index = Some(i);
                }
            }
        }

        let start_index = match_index.or(default_index);

        if let Some(start) = start_index {
            self.enter_scope();
            for case in &cases[start..] {
                let case_location = match case {
                    CaseNode::Case { location, .. } => *location,
                    CaseNode::Default { location, .. } => *location,
                };
                self.current_location = case_location;
                self.take_snapshot()?;

                let statements = match case {
                    CaseNode::Case { statements, .. } => statements,
                    CaseNode::Default { statements, .. } => statements,
                };

                self.execute_statements(statements)?;
                if self.should_exit_block() {
                    // `break` ends the switch; everything else propagates
                    if matches!(self.control_flow, ControlFlow::Break) {
                        self.control_flow = ControlFlow::Normal;
                    }
                    self.exit_scope();
                    return Ok(());
                }
            }
            self.exit_scope();
        }

        Ok(())
    }

    /// Returns `true` if a `case` value matches the switch value.
    fn values_equal(&self, a: &Value, b: &Value) -> bool {
        match (self.coerce_to_int(a), self.coerce_to_int(b)) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        }
    }
}

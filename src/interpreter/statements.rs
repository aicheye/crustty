//! Statement execution implementation
//!
//! This module handles the execution of all C statement types, including:
//!
//! - Variable declarations and initializations
//! - Control flow (if/else, while, for, do-while, switch/case)
//! - Function calls and returns
//! - Blocks and compound statements
//! - Continue and break statements
//!
//! # Implementation
//!
//! All statement execution methods are implemented as `pub(crate)` methods
//! on the [`Interpreter`] struct, allowing them to access and modify the
//! interpreter's state (stack, heap, terminal, etc.).
//!
//! # Control Flow
//!
//! - `break`, `continue`, `return`, and `goto` set `control_flow`, and each
//!   enclosing construct either handles it or lets it propagate
//! - `goto` can target any label in the function, including one in a nested
//!   block; see `Interpreter::execute_statements`
//! - Switch statements support fallthrough behavior matching C semantics

use crate::interpreter::encoding::default_value;
use crate::interpreter::engine::{ControlFlow, FunctionDef, Interpreter};
use crate::interpreter::errors::RuntimeError;
use crate::memory::{sizeof_type, stack::InitState, value::Value};
use crate::parser::ast::*;
use std::sync::Arc;

impl Interpreter {
    /// Verify that `ty` is a *complete* type — every struct it names (directly
    /// or as a by-value field) is defined, and it does not contain itself by
    /// value. Pointer types are always complete regardless of their pointee
    /// (a pointer to an incomplete type is valid C), so recursion through
    /// pointer fields is intentionally skipped.
    ///
    /// Returns [`RuntimeError::StructNotDefined`] for an unknown struct and
    /// [`RuntimeError::UnsupportedOperation`] for an infinitely-sized
    /// (self-referential by value) struct. This is the gate that keeps
    /// malformed types from reaching [`crate::memory::sizeof_type`], which
    /// treats unknown types as zero-sized rather than erroring.
    pub(crate) fn ensure_type_complete(
        &self,
        ty: &Type,
        location: SourceLocation,
    ) -> Result<(), RuntimeError> {
        self.ensure_type_complete_inner(ty, location, &mut Vec::new())
    }

    fn ensure_type_complete_inner(
        &self,
        ty: &Type,
        location: SourceLocation,
        visiting: &mut Vec<String>,
    ) -> Result<(), RuntimeError> {
        // Pointers are complete regardless of the pointee's completeness.
        if ty.pointer_depth > 0 {
            return Ok(());
        }

        if let BaseType::Struct(name) = &ty.base {
            let def = self.struct_defs.get(name).ok_or_else(|| {
                RuntimeError::StructNotDefined {
                    name: name.clone(),
                    location,
                }
            })?;

            if visiting.iter().any(|n| n == name) {
                return Err(RuntimeError::UnsupportedOperation {
                    message: format!(
                        "struct '{}' contains itself by value (infinite size)",
                        name
                    ),
                    location,
                });
            }

            visiting.push(name.clone());
            for field in &def.fields {
                self.ensure_type_complete_inner(
                    &field.field_type,
                    location,
                    visiting,
                )?;
            }
            visiting.pop();
        }

        Ok(())
    }

    /// Execute a statement list, resolving any `goto` whose label is in it.
    /// Other control flow is left in `self.control_flow` for the caller.
    ///
    /// A label inside a nested block is reached by executing the statement that
    /// contains it while `control_flow` is still `Goto`. That statement skips
    /// its condition and enters the block with the label.
    pub(crate) fn execute_statements(
        &mut self,
        stmts: &[AstNode],
    ) -> Result<(), RuntimeError> {
        let mut next = 0;
        if !self.seek_label(stmts, &mut next)? {
            return Ok(());
        }
        while let Some(stmt) = stmts.get(next) {
            let needs_snapshot = self.execute_statement(stmt)?;
            next += 1;

            if !self.seek_label(stmts, &mut next)? {
                return Ok(());
            }
            if self.should_exit_block() && !self.is_seeking_label() {
                return Ok(());
            }
            if needs_snapshot {
                self.take_snapshot()?;
            }
        }
        Ok(())
    }

    /// If a `goto` is active, move `next` to the statement with its label.
    /// Returns false if the label is not in `stmts`.
    fn seek_label(
        &mut self,
        stmts: &[AstNode],
        next: &mut usize,
    ) -> Result<bool, RuntimeError> {
        let ControlFlow::Goto(target) = &self.control_flow else {
            return Ok(true);
        };
        let Some(index) = stmts.iter().position(|s| contains_label(s, target))
        else {
            return Ok(false);
        };
        if matches!(stmts[index], AstNode::Label { .. }) {
            self.control_flow = ControlFlow::Normal;
        }
        if index > *next {
            self.declare_skipped(&stmts[*next..index])?;
        }
        *next = index;
        Ok(true)
    }

    /// Declare the variables a `goto` jumped over. As in C, they exist but have
    /// no value, unless they got one before a backward `goto`.
    pub(crate) fn declare_skipped(
        &mut self,
        stmts: &[AstNode],
    ) -> Result<(), RuntimeError> {
        for stmt in stmts {
            match stmt {
                AstNode::VarDecl {
                    name,
                    var_type,
                    sizes,
                    location,
                    ..
                } if var_type.array_dims != [None] => {
                    let frame = self.stack.current_frame();
                    if !frame.is_some_and(|f| f.is_declared_in_scope(name)) {
                        self.execute_var_decl(
                            name, var_type, sizes, None, *location,
                        )?;
                    }
                }
                AstNode::Declarations { decls, .. } => {
                    self.declare_skipped(decls)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// True while a `goto` is looking for its label in the current statement.
    pub(crate) fn is_seeking_label(&self) -> bool {
        matches!(self.control_flow, ControlFlow::Goto(_))
    }

    /// True if the active `goto` has its label in `stmts`, at any depth.
    pub(crate) fn has_goto_target(&self, stmts: &[AstNode]) -> bool {
        match &self.control_flow {
            ControlFlow::Goto(target) => {
                stmts.iter().any(|stmt| contains_label(stmt, target))
            }
            _ => false,
        }
    }

    pub(crate) fn execute_var_decl(
        &mut self,
        name: &str,
        var_type: &Type,
        sizes: &[AstNode],
        init: Option<&AstNode>,
        location: SourceLocation,
    ) -> Result<(), RuntimeError> {
        let var_type = &self.evaluate_sizes(var_type, sizes)?;

        // Reject declarations of incomplete types (unknown or self-referential
        // structs) before we try to size them.
        self.ensure_type_complete(var_type, location)?;

        self.check_variable_size(var_type, location)?;

        let is_list = matches!(init, Some(AstNode::InitList { .. }));
        let is_unsized = match &var_type.array_dims[..] {
            [None] => true,
            // Without a list, `int (*p)[3]`
            [None, ..] => is_list,
            _ => false,
        };
        if is_unsized {
            // `int a[] = {1, 2}`: the initializer decides the size
            let Some(init) = init else {
                return Err(RuntimeError::UnsupportedOperation {
                    message: format!(
                        "Array '{}' needs a size or an initializer",
                        name
                    ),
                    location,
                });
            };
            let (value, ty) =
                self.evaluate_initializer(init, var_type, location)?;
            return self.declare_local(name, &ty, value, location);
        }

        // Globals start zeroed, locals start uninitialized
        let default =
            default_value(var_type, self.in_globals(), &self.struct_defs);
        self.declare_local(name, var_type, default, location)?;

        // The name is already in scope in its own initializer, which allows
        // `T *p = malloc(sizeof *p)`
        if let Some(init) = init {
            let (value, _) =
                self.evaluate_initializer(init, var_type, location)?;
            self.note_pointer_type(&value, var_type);
            let frame = self.stack.current_frame_mut();
            if let Some(var) = frame.and_then(|f| f.get_var_mut(name)) {
                var.init_state = InitState::of(&value);
                var.value = value;
            }
        }
        Ok(())
    }

    /// Fill in the array sizes that are only known when the program runs. There
    /// is one expression for each dimension of size 0.
    fn evaluate_sizes(
        &mut self,
        ty: &Type,
        sizes: &[AstNode],
    ) -> Result<Type, RuntimeError> {
        let mut ty = ty.clone();
        let unknown = ty.array_dims.iter_mut().filter(|d| **d == Some(0));
        for (dim, size) in unknown.zip(sizes) {
            let location = *size.location();
            let value = self.evaluate_expr(size)?;
            let n = value.as_integer().unwrap_or(0);
            if n <= 0 {
                return Err(RuntimeError::UnsupportedOperation {
                    message: format!("Array size must be positive, got {}", n),
                    location,
                });
            }
            *dim = Some(usize::try_from(n).unwrap_or(usize::MAX));
        }
        Ok(ty)
    }

    pub(crate) fn check_variable_size(
        &self,
        ty: &Type,
        location: SourceLocation,
    ) -> Result<(), RuntimeError> {
        let limit = crate::interpreter::constants::MAX_VARIABLE_SIZE;
        if sizeof_type(ty, &self.struct_defs) <= limit {
            return Ok(());
        }
        Err(RuntimeError::UnsupportedOperation {
            message: format!("Variable is larger than {} bytes", limit),
            location,
        })
    }

    /// Give a variable an address and add it to the current frame.
    pub(crate) fn declare_local(
        &mut self,
        name: &str,
        var_type: &Type,
        value: Value,
        location: SourceLocation,
    ) -> Result<(), RuntimeError> {
        use crate::interpreter::constants::STACK_VAR_GAP;

        let address = self.next_stack_address;
        let size = sizeof_type(var_type, &self.struct_defs) as u64;
        self.next_stack_address =
            (address + size).next_multiple_of(STACK_VAR_GAP) + STACK_VAR_GAP;

        self.note_pointer_type(&value, var_type);

        let depth = self.stack.depth();
        let frame = self
            .stack
            .current_frame_mut()
            .ok_or(RuntimeError::NoStackFrame { location })?;
        let init_state = InitState::of(&value);
        frame.declare_var(
            name.to_string(),
            var_type.clone(),
            init_state,
            address,
        );
        if let Some(var) = frame.get_var_mut(name) {
            var.value = value;
        }

        Arc::make_mut(&mut self.stack_address_map)
            .insert(address, (depth - 1, name.to_string()));
        Ok(())
    }

    fn execute_branch(
        &mut self,
        stmts: &[AstNode],
    ) -> Result<(), RuntimeError> {
        self.enter_scope();
        self.execute_statements(stmts)?;
        self.exit_scope();
        Ok(())
    }

    pub(crate) fn execute_if(
        &mut self,
        condition: &AstNode,
        then_branch: &[AstNode],
        else_branch: Option<&[AstNode]>,
        location: SourceLocation,
    ) -> Result<(), RuntimeError> {
        let takes_then = if self.is_seeking_label() {
            self.has_goto_target(then_branch)
        } else {
            self.snapshot_at(location)?;
            let cond_val = self.evaluate_expr(condition)?;
            Self::value_to_bool(&cond_val, location)?
        };

        if takes_then {
            self.execute_branch(then_branch)?;
        } else if let Some(else_stmts) = else_branch {
            self.execute_branch(else_stmts)?;
        }

        Ok(())
    }

    pub(crate) fn execute_function_call(
        &mut self,
        name: &str,
        args: &[AstNode],
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        if self.find_var(name).is_some() {
            let pointer = AstNode::Variable(name.to_string(), location);
            return self.execute_indirect_call(&pointer, args, location);
        }
        self.call_function(name, args, location)
    }

    /// Call through a function pointer.
    pub(crate) fn execute_indirect_call(
        &mut self,
        function: &AstNode,
        args: &[AstNode],
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        let ty = self.infer_expr_type(function)?.decay();
        if ty.pointed_function().is_none() {
            return Err(RuntimeError::TypeError {
                expected: "function".to_string(),
                got: ty.to_string(),
                location,
            });
        }
        let value = self.evaluate_expr(function)?;
        let name = self.pointed_function_name(&value, location)?;
        self.call_function(&name, args, location)
    }

    fn call_function(
        &mut self,
        name: &str,
        args: &[AstNode],
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        // A program's own function takes priority over a built-in
        if !self.function_defs.contains_key(name) {
            if let Some(result) = self.call_builtin(name, args, location) {
                return result;
            }
        }
        self.call_user_function(name, args, location)
    }

    /// Definition of a function, checked for the number of arguments.
    fn function_to_call(
        &self,
        name: &str,
        arg_count: usize,
        location: SourceLocation,
    ) -> Result<Arc<FunctionDef>, RuntimeError> {
        let function =
            self.function_defs.get(name).cloned().ok_or_else(|| {
                RuntimeError::UndefinedFunction {
                    name: display_name(name).to_string(),
                    location,
                }
            })?;
        if arg_count != function.params.len() {
            return Err(RuntimeError::ArgumentCountMismatch {
                function: display_name(name).to_string(),
                expected: function.params.len(),
                got: arg_count,
                location,
            });
        }
        Ok(function)
    }

    fn call_user_function(
        &mut self,
        name: &str,
        args: &[AstNode],
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        self.snapshot_at(location)?;
        let function = self.function_to_call(name, args.len(), location)?;

        let mut values = Vec::new();
        for (arg, param) in args.iter().zip(&function.params) {
            self.check_conversion(arg, &param.param_type)?;
            values.push(self.evaluate_expr(arg)?);
        }
        self.run_function(name, values, location)
    }

    /// Run one of the program's functions with arguments that are already
    /// evaluated.
    pub(crate) fn run_function(
        &mut self,
        name: &str,
        args: Vec<Value>,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        let func_def = self.function_to_call(name, args.len(), location)?;

        // Guard against unbounded recursion: cap the number of active call
        // frames so runaway recursion fails with a clean diagnostic instead of
        // hanging or overflowing the host's native stack.
        if self.stack.depth() >= crate::interpreter::constants::MAX_CALL_DEPTH {
            return Err(RuntimeError::StackOverflow {
                limit: crate::interpreter::constants::MAX_CALL_DEPTH,
                location,
            });
        }

        self.execution_depth += 1;
        self.stack.push_frame(name.to_string(), Some(location));

        let frame_start = self.next_stack_address;
        for (param, value) in func_def.params.iter().zip(args) {
            // A size such as the `n` in `int a[][n]` is an earlier parameter
            let ty = self.evaluate_sizes(&param.param_type, &param.sizes)?;
            let value = self.coerce_value_to_type(value, &ty, location)?;
            self.declare_local(&param.name, &ty, value, location)?;
        }

        let saved_control_flow = self.control_flow.clone();
        let saved_return_value = self.return_value.clone();
        self.control_flow = ControlFlow::Normal;
        self.return_value = None;

        self.snapshot_at(func_def.location)?;

        self.execute_statements(&func_def.body)?;

        self.check_goto_resolved()?;

        let return_type = &func_def.return_type;
        let return_val = match self.return_value.take() {
            Some(value) => value,
            None if return_type.is_void() => Value::Uninitialized,
            // Falling off the end of a non-void function
            None => default_value(return_type, true, &self.struct_defs),
        };
        self.stack.pop_frame();
        self.forget_addresses_from(frame_start);
        self.execution_depth -= 1;
        self.control_flow = saved_control_flow;
        self.return_value = saved_return_value;
        self.current_location = location;

        Ok(return_val)
    }

    /// Fail if a `goto` left the function body without finding its label.
    pub(crate) fn check_goto_resolved(&mut self) -> Result<(), RuntimeError> {
        if let ControlFlow::Goto(label) = &self.control_flow {
            let err = RuntimeError::UndefinedVariable {
                name: format!("label '{}'", label),
                location: self.current_location,
            };
            self.control_flow = ControlFlow::Normal;
            return Err(err);
        }
        Ok(())
    }
}

/// True if `stmt` is the label `target` or has it in a nested block.
fn contains_label(stmt: &AstNode, target: &str) -> bool {
    let any = |stmts: &[AstNode]| {
        stmts.iter().any(|stmt| contains_label(stmt, target))
    };
    match stmt {
        AstNode::Label { name, .. } => name == target,
        AstNode::Block { statements, .. } => any(statements),
        AstNode::If {
            then_branch,
            else_branch,
            ..
        } => any(then_branch) || else_branch.as_deref().is_some_and(any),
        AstNode::While { body, .. }
        | AstNode::DoWhile { body, .. }
        | AstNode::For { body, .. } => any(body),
        AstNode::Switch { cases, .. } => {
            cases.iter().any(|case| any(case.statements()))
        }
        _ => false,
    }
}

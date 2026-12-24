//! Type inference and type compatibility
//!
//! This module provides type inference for expressions, which is necessary for:
//!
//! - `sizeof(expr)`: Computing the size of an expression's result type
//! - Type checking: Ensuring operations are performed on compatible types
//! - Pointer arithmetic: Computing correct offsets based on pointed-to type
//!
//! # Type Inference Rules
//!
//! - Literals have their C type (int for numbers and characters, char[] for strings)
//! - Variables are looked up in the current stack frame
//! - Binary operations follow C's type promotion rules
//! - Pointer dereference yields the pointed-to type
//! - Struct member access yields the field's type

use crate::interpreter::engine::Interpreter;
use crate::interpreter::errors::RuntimeError;
use crate::memory::value::Value;
use crate::parser::ast::*;
use crate::parser::const_eval;

impl Interpreter {
    /// Infer the type of an expression
    /// This is needed for sizeof(expr) to work properly
    pub(crate) fn infer_expr_type(
        &self,
        expr: &AstNode,
    ) -> Result<Type, RuntimeError> {
        match expr {
            AstNode::IntLiteral(_, _) => Ok(Type::new(BaseType::Int)),

            // Character constants have type int in C
            AstNode::CharLiteral(_, _) => Ok(Type::new(BaseType::Int)),

            AstNode::StringLiteral(s, _) => {
                Ok(Type::new(BaseType::Char).with_array(Some(s.len() + 1)))
            }

            AstNode::Null { .. } => {
                // NULL has type void*
                Ok(Type::new(BaseType::Void).with_pointer())
            }

            AstNode::Variable(name, location) => {
                // Look up variable type in current frame
                let var = self.lookup_var(name, *location)?;

                Ok(var.var_type.clone())
            }

            AstNode::BinaryOp {
                op,
                left,
                right,
                location: _,
            } => {
                // Most binary ops return int, but pointer arithmetic returns pointer
                match op {
                    BinOp::Add | BinOp::Sub => {
                        let left_type = self.infer_expr_type(left)?.decay();
                        let right_type = self.infer_expr_type(right)?.decay();

                        match (left_type.is_pointer(), right_type.is_pointer())
                        {
                            // Pointer difference
                            (true, true) => Ok(Type::new(BaseType::Int)),
                            (true, false) => Ok(left_type),
                            (false, true) => Ok(right_type),
                            (false, false) => Ok(Type::new(BaseType::Int)),
                        }
                    }
                    BinOp::Comma => Ok(self.infer_expr_type(right)?.decay()),
                    _ => Ok(Type::new(BaseType::Int)),
                }
            }

            AstNode::UnaryOp {
                op,
                operand,
                location,
            } => {
                match op {
                    UnOp::Deref => {
                        // *ptr: if operand is T*, result is T
                        let operand_type = self.infer_expr_type(operand)?;
                        operand_type.pointee().ok_or_else(|| {
                            RuntimeError::TypeError {
                                expected: "pointer".to_string(),
                                got: operand_type.to_string(),
                                location: *location,
                            }
                        })
                    }
                    UnOp::AddrOf => {
                        Ok(self.infer_expr_type(operand)?.address_of())
                    }
                    UnOp::Neg | UnOp::BitNot => Ok(Type::new(BaseType::Int)),
                    UnOp::Not => Ok(Type::new(BaseType::Int)), // logical not returns int (0 or 1)
                    UnOp::PreInc
                    | UnOp::PreDec
                    | UnOp::PostInc
                    | UnOp::PostDec => {
                        // ++/-- returns the type of the operand
                        self.infer_expr_type(operand)
                    }
                }
            }

            AstNode::TernaryOp {
                true_expr,
                false_expr,
                ..
            } => {
                // `c ? NULL : p` has the type of p
                let true_type = self.infer_expr_type(true_expr)?.decay();
                let is_void_pointer =
                    true_type == Type::new(BaseType::Void).with_pointer();
                if true_type.is_pointer() && !is_void_pointer {
                    return Ok(true_type);
                }
                let false_type = self.infer_expr_type(false_expr)?.decay();
                Ok(if false_type.is_pointer() {
                    false_type
                } else {
                    true_type
                })
            }

            AstNode::Assignment { lhs, .. }
            | AstNode::CompoundAssignment { lhs, .. } => {
                self.infer_expr_type(lhs)
            }

            AstNode::FunctionCall { name, location, .. } => {
                if let Some(func_def) = self.function_defs.get(name) {
                    return Ok(func_def.return_type.clone());
                }
                Self::builtin_return_type(name).ok_or_else(|| {
                    RuntimeError::UndefinedFunction {
                        name: name.clone(),
                        location: *location,
                    }
                })
            }

            AstNode::ArrayAccess {
                array, location, ..
            } => {
                let array_type = self.infer_expr_type(array)?;
                array_type.pointee().ok_or_else(|| RuntimeError::TypeError {
                    expected: "array or pointer".to_string(),
                    got: array_type.to_string(),
                    location: *location,
                })
            }

            AstNode::MemberAccess {
                object,
                member,
                location,
            } => {
                let object_type = self.infer_expr_type(object)?;
                Ok(self.field_info(&object_type, member, *location)?.1)
            }

            AstNode::PointerMemberAccess {
                object,
                member,
                location,
            } => {
                let pointer_type = self.infer_expr_type(object)?;
                let struct_type = pointer_type.pointee().ok_or_else(|| {
                    RuntimeError::TypeError {
                        expected: "struct pointer".to_string(),
                        got: pointer_type.to_string(),
                        location: *location,
                    }
                })?;
                Ok(self.field_info(&struct_type, member, *location)?.1)
            }

            AstNode::Cast { target_type, .. } => {
                // Cast returns the target type
                Ok(target_type.clone())
            }

            AstNode::SizeofType { .. } | AstNode::SizeofExpr { .. } => {
                // sizeof returns int
                Ok(Type::new(BaseType::Int))
            }

            _ => Err(RuntimeError::UnsupportedOperation {
                message: format!("Cannot infer type of expression: {:?}", expr),
                location: *expr.location(),
            }),
        }
    }

    /// Check that C allows converting `expr` to `target` without a cast.
    ///
    /// Reports a pointer of another type, an `int` other than a constant 0 used
    /// as a pointer, and a struct of another type. Dropping `const` is allowed,
    /// as gcc only warns about it. Numbers are checked by
    /// [`Interpreter::coerce_value_to_type`].
    pub(crate) fn check_conversion(
        &self,
        expr: &AstNode,
        target: &Type,
    ) -> Result<(), RuntimeError> {
        if !target.is_pointer() && !target.is_struct() {
            return Ok(());
        }
        // A function that is not defined is reported when it is called
        if let AstNode::FunctionCall { name, .. } = expr {
            if !self.function_defs.contains_key(name)
                && Self::builtin_return_type(name).is_none()
            {
                return Ok(());
            }
        }

        let source = self.infer_expr_type(expr)?.decay();
        let is_allowed = if target.is_pointer() {
            const_eval(expr) == Some(0)
                || match (target.pointee(), source.pointee()) {
                    (Some(a), Some(b)) => {
                        a.is_void() || b.is_void() || a.same_as(&b)
                    }
                    _ => false,
                }
        } else {
            target.same_as(&source)
        };
        if is_allowed {
            return Ok(());
        }
        Err(RuntimeError::TypeError {
            expected: target.to_string(),
            got: source.to_string(),
            location: *expr.location(),
        })
    }

    /// Implicit conversion of `value` to `target_type`, as in an assignment,
    /// argument, initializer, or return.
    pub(crate) fn coerce_value_to_type(
        &self,
        value: Value,
        target_type: &Type,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        if target_type.is_pointer() {
            match value {
                Value::Pointer(0) | Value::Int(0) | Value::Char(0) => {
                    return Ok(Value::Null);
                }
                Value::Pointer(_) | Value::Null => return Ok(value),
                _ => {}
            }
        } else if target_type.is_array() || target_type.is_struct() {
            if matches!(value, Value::Array(_) | Value::Struct(_)) {
                return Ok(value);
            }
        } else {
            match (&target_type.base, &value) {
                (BaseType::Int, Value::Char(c)) => {
                    return Ok(Value::Int(*c as i32));
                }
                (BaseType::Char, Value::Int(n)) => {
                    return Ok(Value::Char(*n as i8));
                }
                (BaseType::Int, Value::Int(_))
                | (BaseType::Char, Value::Char(_)) => return Ok(value),
                _ => {}
            }
        }

        Err(RuntimeError::TypeError {
            expected: target_type.to_string(),
            got: match value {
                Value::Uninitialized => "void".to_string(),
                _ => format!("{:?}", value),
            },
            location,
        })
    }

    /// Explicit conversion `(type)value`, which also allows int <-> pointer.
    pub(crate) fn cast_value(
        &self,
        value: Value,
        target_type: &Type,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        match value {
            _ if target_type.base == BaseType::Void
                && !target_type.is_pointer() =>
            {
                Ok(Value::Uninitialized)
            }
            Value::Int(n) if target_type.is_pointer() && n != 0 => {
                Ok(Value::Pointer(n as i64 as u64))
            }
            Value::Pointer(_) | Value::Null if !target_type.is_pointer() => {
                let addr = value.as_pointer().unwrap_or(0);
                self.coerce_value_to_type(
                    Value::Int(addr as i32),
                    target_type,
                    location,
                )
            }
            _ => self.coerce_value_to_type(value, target_type, location),
        }
    }

    /// Convert a value to a boolean (for conditionals)
    #[inline]
    pub(crate) fn value_to_bool(
        val: &Value,
        location: SourceLocation,
    ) -> Result<bool, RuntimeError> {
        match val {
            Value::Int(n) => Ok(*n != 0),
            Value::Char(c) => Ok(*c != 0),
            Value::Pointer(addr) => Ok(*addr != 0),
            Value::Null => Ok(false),
            _ => Err(RuntimeError::TypeError {
                expected: "int or pointer".to_string(),
                got: format!("{:?}", val),
                location,
            }),
        }
    }
}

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

            AstNode::NumberLiteral(_, ty, _) => Ok(Type::new(ty.clone())),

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
                if let Some(var) = self.find_var(name) {
                    return Ok(var.var_type.clone());
                }
                self.function_type(name).ok_or_else(|| {
                    RuntimeError::UndefinedVariable {
                        name: display_name(name).to_string(),
                        location: *location,
                    }
                })
            }

            AstNode::CompoundLiteral {
                target_type, init, ..
            } => {
                let mut ty = target_type.clone();
                if let (Some(dim @ None), AstNode::InitList { items, .. }) =
                    (ty.array_dims.first_mut(), init.as_ref())
                {
                    *dim = Some(items.len());
                }
                Ok(ty)
            }

            AstNode::BinaryOp {
                op,
                left,
                right,
                location: _,
            } => {
                match op {
                    BinOp::BitShl | BinOp::BitShr => {
                        Ok(promoted(self.infer_expr_type(left)?))
                    }
                    BinOp::Add
                    | BinOp::Sub
                    | BinOp::Mul
                    | BinOp::Div
                    | BinOp::Mod
                    | BinOp::BitAnd
                    | BinOp::BitOr
                    | BinOp::BitXor => {
                        let left_type = self.infer_expr_type(left)?.decay();
                        let right_type = self.infer_expr_type(right)?.decay();

                        match (left_type.is_pointer(), right_type.is_pointer())
                        {
                            // Pointer difference
                            (true, true) => Ok(Type::new(BaseType::Long)),
                            (true, false) => Ok(left_type),
                            (false, true) => Ok(right_type),
                            (false, false) => Ok(Type::new(
                                left_type.base.common(&right_type.base),
                            )),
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
                        let operand_type =
                            self.infer_expr_type(operand)?.decay();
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
                    UnOp::Neg | UnOp::BitNot => {
                        Ok(promoted(self.infer_expr_type(operand)?))
                    }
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
                if let (Some(a), Some(b)) =
                    (true_type.number(), false_type.number())
                {
                    return Ok(Type::new(a.common(b)));
                }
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

            AstNode::FunctionCall { name, location, .. }
            | AstNode::SourceCall { name, location, .. } => {
                let pointer = self
                    .find_var(name)
                    .and_then(|var| var.var_type.pointed_function());
                if let Some(function) = pointer {
                    return Ok(function.return_type.clone());
                }
                match self.function_type(name).map(|ty| ty.base) {
                    Some(BaseType::Function(function)) => {
                        Ok(function.return_type.clone())
                    }
                    _ => Err(RuntimeError::UndefinedFunction {
                        name: display_name(name).to_string(),
                        location: *location,
                    }),
                }
            }

            AstNode::IndirectCall {
                function, location, ..
            } => {
                let ty = self.infer_expr_type(function)?.decay();
                match ty.pointed_function() {
                    Some(function) => Ok(function.return_type.clone()),
                    None => Err(RuntimeError::TypeError {
                        expected: "function".to_string(),
                        got: ty.to_string(),
                        location: *location,
                    }),
                }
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
                Ok(Type::size_t())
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
            if self.find_var(name).is_none()
                && self.function_type(name).is_none()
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
            if value.is_null() || value.as_integer() == Some(0) {
                return Ok(Value::Null);
            }
            if value.is_pointer() {
                return Ok(value);
            }
        } else if target_type.is_array() || target_type.is_struct() {
            if matches!(value, Value::Array(_) | Value::Struct(_)) {
                return Ok(value);
            }
        } else {
            if let Some(base) = target_type.number() {
                if value.number_type().is_some() {
                    return Self::convert_number(&value, base, location);
                }
                // `bool found = pointer;`
                if let (BaseType::Bool, Some(addr)) = (base, value.as_pointer())
                {
                    return Ok(Value::Bool(addr != 0));
                }
            }
        }

        Err(RuntimeError::TypeError {
            expected: target_type.to_string(),
            got: Self::value_type_name(&value),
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
            _ if target_type.is_pointer() => match value.as_integer() {
                Some(0) => Ok(Value::Null),
                Some(n) => Ok(Value::Pointer(n as u64)),
                None => self.coerce_value_to_type(value, target_type, location),
            },
            Value::Pointer(_) | Value::Null => {
                let addr = i128::from(value.as_pointer().unwrap_or(0));
                let value = Value::from_integer(addr, &BaseType::ULong);
                self.coerce_value_to_type(
                    value.unwrap_or_default(),
                    target_type,
                    location,
                )
            }
            _ => self.coerce_value_to_type(value, target_type, location),
        }
    }

    /// Convert a number to another number type. Integers drop the high bits
    /// that do not fit. A float that does not fit in an integer is an error,
    /// because C does not define the result.
    pub(crate) fn convert_number(
        value: &Value,
        ty: &BaseType,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        let converted = match (value, value.as_integer(), value.as_double()) {
            (_, Some(n), _) => Value::from_integer(n, ty),
            (Value::Float(x), _, _) if *ty == BaseType::Float => {
                Some(Value::Float(*x))
            }
            (_, _, Some(x)) => match ty {
                BaseType::Double => Some(Value::Double(x)),
                BaseType::Float => Some(Value::Float(x as f32)),
                BaseType::Bool => Some(Value::Bool(x != 0.0)),
                _ => {
                    let n = x.trunc() as i128;
                    let value = Value::from_integer(n, ty)
                        .filter(|v| x.is_finite() && v.as_integer() == Some(n));
                    if value.is_none() && ty.is_integer() {
                        return Err(RuntimeError::IntegerOverflow {
                            operation: format!(
                                "({}){:?}",
                                Type::new(ty.clone()),
                                x
                            ),
                            location,
                        });
                    }
                    value
                }
            },
            _ => None,
        };
        converted.ok_or_else(|| RuntimeError::TypeError {
            expected: Type::new(ty.clone()).to_string(),
            got: Self::value_type_name(value),
            location,
        })
    }

    /// The type of a value, for error messages.
    pub(crate) fn value_type_name(value: &Value) -> String {
        if let Some(ty) = value.number_type() {
            return Type::new(ty).to_string();
        }
        match value {
            Value::Struct(_) => "struct",
            Value::Array(_) => "array",
            Value::Uninitialized => "void",
            _ => "pointer",
        }
        .to_string()
    }

    /// Convert a value to a boolean (for conditionals)
    #[inline]
    pub(crate) fn value_to_bool(
        val: &Value,
        location: SourceLocation,
    ) -> Result<bool, RuntimeError> {
        match (val.as_integer(), val.as_double(), val.as_pointer()) {
            (Some(n), ..) => Ok(n != 0),
            (_, Some(x), _) => Ok(x != 0.0),
            (.., Some(addr)) => Ok(addr != 0),
            _ => Err(RuntimeError::TypeError {
                expected: "number or pointer".to_string(),
                got: Self::value_type_name(val),
                location,
            }),
        }
    }
}

fn promoted(ty: Type) -> Type {
    match ty.number() {
        Some(base) => Type::new(base.promoted()),
        None => ty,
    }
}

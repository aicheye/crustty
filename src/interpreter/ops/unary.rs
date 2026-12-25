//! Unary operator evaluation

use crate::interpreter::engine::Interpreter;
use crate::interpreter::errors::RuntimeError;
use crate::interpreter::ops::place::is_lvalue;
use crate::memory::value::Value;
use crate::parser::ast::*;

impl Interpreter {
    pub(crate) fn evaluate_unary_op(
        &mut self,
        expr: &AstNode,
        op: &UnOp,
        operand: &AstNode,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        match op {
            UnOp::Neg => {
                let value = self.evaluate_expr(operand)?;
                match value {
                    Value::Float(x) => return Ok(Value::Float(-x)),
                    Value::Double(x) => return Ok(Value::Double(-x)),
                    _ => {}
                }
                let (n, ty) = Self::promoted_integer(&value, location)?;
                let result = Value::from_integer(-n, &ty);
                match result {
                    Some(result)
                        if ty.is_unsigned()
                            || result.as_integer() == Some(-n) =>
                    {
                        Ok(result)
                    }
                    _ => Err(RuntimeError::IntegerOverflow {
                        operation: format!("-({})", n),
                        location,
                    }),
                }
            }
            UnOp::BitNot => {
                let value = self.evaluate_expr(operand)?;
                let (n, ty) = Self::promoted_integer(&value, location)?;
                Ok(Value::from_integer(!n, &ty).unwrap_or_default())
            }
            UnOp::Not => {
                let val = self.evaluate_expr(operand)?;
                let b = Self::value_to_bool(&val, location)?;
                Ok(Value::Int(i32::from(!b)))
            }
            UnOp::PreInc | UnOp::PreDec | UnOp::PostInc | UnOp::PostDec => {
                self.evaluate_inc_dec_op(op, operand, location)
            }
            UnOp::Deref => self.read_lvalue(expr, location),
            UnOp::AddrOf => self.evaluate_addr_of_op(operand, location),
        }
    }

    /// An integer after promotion to at least `int`, and its type.
    fn promoted_integer(
        value: &Value,
        location: SourceLocation,
    ) -> Result<(i128, BaseType), RuntimeError> {
        value
            .as_integer()
            .zip(value.number_type().map(|ty| ty.promoted()))
            .ok_or_else(|| RuntimeError::TypeError {
                expected: "int".to_string(),
                got: Self::value_type_name(value),
                location,
            })
    }

    fn evaluate_inc_dec_op(
        &mut self,
        op: &UnOp,
        operand: &AstNode,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        // Resolve once so side effects in the operand run once
        let place = self.resolve_place(operand)?;
        let old = self.read_place(&place, operand, location)?;

        let base_op = match op {
            UnOp::PreInc | UnOp::PostInc => BinOp::Add,
            _ => BinOp::Sub,
        };
        let int = Type::new(BaseType::Int);
        let new = self.apply_binary_op(
            &base_op,
            (&old, &place.ty),
            (&Value::Int(1), &int),
            location,
        )?;
        let new = self.assign(&place, operand, new, location)?;

        Ok(match op {
            UnOp::PreInc | UnOp::PreDec => new,
            _ => old,
        })
    }

    fn evaluate_addr_of_op(
        &mut self,
        operand: &AstNode,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        let place = match operand {
            AstNode::ArrayAccess {
                array,
                index,
                location,
            } => self.resolve_index(array, index, true, *location)?,
            AstNode::CompoundLiteral { .. } => self.resolve_place(operand)?,
            _ if is_lvalue(operand) => self.resolve_place(operand)?,
            _ => {
                return Err(RuntimeError::UnsupportedOperation {
                    message: "Cannot take the address of a temporary value"
                        .to_string(),
                    location,
                });
            }
        };
        Ok(Value::Pointer(place.addr))
    }
}

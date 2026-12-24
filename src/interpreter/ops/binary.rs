//! Binary operator evaluation for the interpreter.
//!
//! Integer arithmetic is checked for overflow. Pointer arithmetic is scaled by
//! the declared pointee size.

use crate::interpreter::engine::Interpreter;
use crate::interpreter::errors::RuntimeError;
use crate::memory::{sizeof_type, value::Value};
use crate::parser::ast::{AstNode, BaseType, BinOp, SourceLocation, Type};

impl Interpreter {
    /// Helper to coerce numeric types (Char, Int) to i32
    #[inline]
    pub(crate) fn coerce_to_int(&self, value: &Value) -> Option<i32> {
        match value {
            Value::Int(n) => Some(*n),
            // Explicit cast to i32 handles sign extension for i8 (Char)
            Value::Char(c) => Some(*c as i32),
            _ => None,
        }
    }

    /// Applies a non-assigning, non-short-circuiting binary operator.
    ///
    /// Operand types are only used to scale pointer arithmetic.
    pub(crate) fn apply_binary_op(
        &self,
        op: &BinOp,
        (left, left_type): (&Value, &Type),
        (right, right_type): (&Value, &Type),
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        if let (Some(a), Some(b)) =
            (self.coerce_to_int(left), self.coerce_to_int(right))
        {
            return Self::int_op(op, a, b, location);
        }

        match op {
            BinOp::Add if left.is_pointer() => {
                self.offset_pointer(left, left_type, right, 1, location)
            }
            BinOp::Add if right.is_pointer() => {
                self.offset_pointer(right, right_type, left, 1, location)
            }
            BinOp::Sub => match (left.as_pointer(), right.as_pointer()) {
                (Some(a), Some(b)) => {
                    let size = self.pointee_size(left_type);
                    Ok(Value::Int(((a as i64 - b as i64) / size) as i32))
                }
                _ => self.offset_pointer(left, left_type, right, -1, location),
            },
            BinOp::Eq => {
                self.compare_values(left, right, |a, b| a == b, location)
            }
            BinOp::Ne => {
                self.compare_values(left, right, |a, b| a != b, location)
            }
            BinOp::Lt => {
                self.compare_values(left, right, |a, b| a < b, location)
            }
            BinOp::Le => {
                self.compare_values(left, right, |a, b| a <= b, location)
            }
            BinOp::Gt => {
                self.compare_values(left, right, |a, b| a > b, location)
            }
            BinOp::Ge => {
                self.compare_values(left, right, |a, b| a >= b, location)
            }
            _ => Err(Self::operand_error(op, left, right, location)),
        }
    }

    fn operand_error(
        op: &BinOp,
        left: &Value,
        right: &Value,
        location: SourceLocation,
    ) -> RuntimeError {
        RuntimeError::TypeError {
            expected: format!("operands valid for {:?}", op),
            got: format!("{:?} and {:?}", left, right),
            location,
        }
    }

    /// Integer operators, with overflow, division, and shift-range checks.
    fn int_op(
        op: &BinOp,
        a: i32,
        b: i32,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        let overflow = |symbol: &str| RuntimeError::IntegerOverflow {
            operation: format!("{} {} {}", a, symbol, b),
            location,
        };
        let by_zero = |name: &str| RuntimeError::DivisionError {
            operation: format!("{} by zero", name),
            location,
        };

        let result = match op {
            BinOp::Add => a.checked_add(b).ok_or_else(|| overflow("+"))?,
            BinOp::Sub => a.checked_sub(b).ok_or_else(|| overflow("-"))?,
            BinOp::Mul => a.checked_mul(b).ok_or_else(|| overflow("*"))?,
            BinOp::Div if b == 0 => return Err(by_zero("Division")),
            BinOp::Div => a.checked_div(b).ok_or_else(|| overflow("/"))?,
            BinOp::Mod if b == 0 => return Err(by_zero("Modulo")),
            BinOp::Mod => a.checked_rem(b).ok_or_else(|| overflow("%"))?,
            BinOp::BitAnd => a & b,
            BinOp::BitOr => a | b,
            BinOp::BitXor => a ^ b,
            // Shifting by a negative amount or by 32 or more is undefined in C
            BinOp::BitShl if !(0..32).contains(&b) => {
                return Err(overflow("<<"));
            }
            BinOp::BitShr if !(0..32).contains(&b) => {
                return Err(overflow(">>"));
            }
            BinOp::BitShl => a << b,
            BinOp::BitShr => a >> b,
            BinOp::Eq => i32::from(a == b),
            BinOp::Ne => i32::from(a != b),
            BinOp::Lt => i32::from(a < b),
            BinOp::Le => i32::from(a <= b),
            BinOp::Gt => i32::from(a > b),
            BinOp::Ge => i32::from(a >= b),
            _ => {
                return Err(Self::operand_error(
                    op,
                    &Value::Int(a),
                    &Value::Int(b),
                    location,
                ));
            }
        };
        Ok(Value::Int(result))
    }

    /// Size used to scale arithmetic on `pointer_type`. `void *` scales by 1.
    fn pointee_size(&self, pointer_type: &Type) -> i64 {
        pointer_type
            .clone()
            .decay()
            .pointee()
            .map_or(1, |t| sizeof_type(&t, &self.struct_defs))
            .max(1) as i64
    }

    /// Computes `pointer + sign * offset * sizeof(*pointer)`.
    fn offset_pointer(
        &self,
        pointer: &Value,
        pointer_type: &Type,
        offset: &Value,
        sign: i64,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        let (Some(addr), Some(offset)) =
            (pointer.as_pointer(), self.coerce_to_int(offset))
        else {
            return Err(RuntimeError::TypeError {
                expected: "pointer and int".to_string(),
                got: format!("{:?} and {:?}", pointer, offset),
                location,
            });
        };

        let bytes = sign * offset as i64 * self.pointee_size(pointer_type);
        if addr == 0 && bytes != 0 {
            return Err(RuntimeError::InvalidPointer {
                message: "arithmetic on a NULL pointer".to_string(),
                address: None,
                location,
            });
        }
        Ok(match addr.wrapping_add_signed(bytes) {
            0 => Value::Null,
            addr => Value::Pointer(addr),
        })
    }

    /// Compares two pointers, or a pointer with the integer constant 0.
    fn compare_values<F>(
        &self,
        left: &Value,
        right: &Value,
        cmp: F,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError>
    where
        F: Fn(u64, u64) -> bool,
    {
        let address = |value: &Value| match value {
            Value::Int(0) | Value::Char(0) => Some(0),
            _ => value.as_pointer(),
        };
        match (address(left), address(right)) {
            (Some(a), Some(b)) => Ok(Value::Int(i32::from(cmp(a, b)))),
            _ => Err(RuntimeError::TypeError {
                expected: "comparable types".to_string(),
                got: format!("{:?} vs {:?}", left, right),
                location,
            }),
        }
    }

    /// Evaluates both operands left to right and applies `op`.
    ///
    /// `&&` and `||` are handled in `evaluate_expr` because they short-circuit.
    pub(crate) fn evaluate_binary_op(
        &mut self,
        op: &BinOp,
        left: &AstNode,
        right: &AstNode,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        let left_val = self.evaluate_expr(left)?;
        let right_val = self.evaluate_expr(right)?;
        if *op == BinOp::Comma {
            return Ok(right_val);
        }

        // Types are only needed to scale pointer arithmetic
        if !left_val.is_pointer() && !right_val.is_pointer() {
            let int = Type::new(BaseType::Int);
            return self.apply_binary_op(
                op,
                (&left_val, &int),
                (&right_val, &int),
                location,
            );
        }
        let left_type = self.infer_expr_type(left)?;
        let right_type = self.infer_expr_type(right)?;
        self.apply_binary_op(
            op,
            (&left_val, &left_type),
            (&right_val, &right_type),
            location,
        )
    }

    /// Evaluates `lhs op= rhs`. The left operand is resolved once.
    pub(crate) fn evaluate_compound_assignment(
        &mut self,
        lhs: &AstNode,
        op: &BinOp,
        rhs: &AstNode,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        let base_op = op.compound_base().ok_or_else(|| {
            RuntimeError::UnsupportedOperation {
                message: format!(
                    "Unsupported compound assignment operator: {:?}",
                    op
                ),
                location,
            }
        })?;
        let rhs_val = self.evaluate_expr(rhs)?;
        let rhs_type = self.infer_expr_type(rhs)?;
        let place = self.resolve_place(lhs)?;
        let old = self.read_place(&place, lhs, location)?;
        let new = self.apply_binary_op(
            &base_op,
            (&old, &place.ty),
            (&rhs_val, &rhs_type),
            location,
        )?;
        self.assign(&place, lhs, new, location)
    }
}

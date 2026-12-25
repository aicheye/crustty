//! Binary operator evaluation for the interpreter.
//!
//! Both operands are first converted to a common type, as in C. Signed integer
//! arithmetic is checked for overflow, and unsigned arithmetic wraps. Pointer
//! arithmetic is scaled by the declared pointee size.

use crate::interpreter::engine::Interpreter;
use crate::interpreter::errors::RuntimeError;
use crate::memory::{sizeof_type, value::Value};
use crate::parser::ast::{AstNode, BaseType, BinOp, SourceLocation, Type};

impl Interpreter {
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
        if let (Some(a), Some(b)) = (left.number_type(), right.number_type()) {
            let is_shift = matches!(op, BinOp::BitShl | BinOp::BitShr);
            let ty = if is_shift { a.promoted() } else { a.common(&b) };
            if ty.is_float() {
                return Self::float_op(op, left, right, &ty, location);
            }
            let (Some(a), Some(b)) = (left.as_integer(), right.as_integer())
            else {
                return Err(Self::operand_error(op, left, right, location));
            };
            return Self::int_op(op, a, b, &ty, location);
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
                    Ok(Value::Long((a as i64 - b as i64) / size))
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

    /// Operators on two numbers whose common type is `ty`, a float type.
    fn float_op(
        op: &BinOp,
        left: &Value,
        right: &Value,
        ty: &BaseType,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        let left = Self::convert_number(left, ty, location)?;
        let right = Self::convert_number(right, ty, location)?;
        let (Some(a), Some(b)) = (left.as_double(), right.as_double()) else {
            return Err(Self::operand_error(op, &left, &right, location));
        };
        let is_true = match op {
            BinOp::Eq => a == b,
            BinOp::Ne => a != b,
            BinOp::Lt => a < b,
            BinOp::Le => a <= b,
            BinOp::Gt => a > b,
            BinOp::Ge => a >= b,
            _ => {
                // A `float` result rounded from `double` is the same as one
                // computed in `float`
                let result = match op {
                    BinOp::Add => a + b,
                    BinOp::Sub => a - b,
                    BinOp::Mul => a * b,
                    BinOp::Div => a / b,
                    _ => {
                        return Err(Self::operand_error(
                            op, &left, &right, location,
                        ));
                    }
                };
                return Self::convert_number(
                    &Value::Double(result),
                    ty,
                    location,
                );
            }
        };
        Ok(Value::Int(i32::from(is_true)))
    }

    /// Operators on two integers whose common type is `ty`, with overflow,
    /// division, and shift-range checks.
    fn int_op(
        op: &BinOp,
        a: i128,
        b: i128,
        ty: &BaseType,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        let convert = |n| {
            Value::from_integer(n, ty)
                .ok_or(RuntimeError::NoStackFrame { location })
        };
        let is_shift = matches!(op, BinOp::BitShl | BinOp::BitShr);
        // `-1 < 1u` is false, because -1 is converted to unsigned
        let a = convert(a)?.as_integer().unwrap_or(a);
        let b = match is_shift {
            true => b,
            false => convert(b)?.as_integer().unwrap_or(b),
        };

        let overflow = |symbol: &str| RuntimeError::IntegerOverflow {
            operation: format!("{} {} {}", a, symbol, b),
            location,
        };
        let by_zero = |name: &str| RuntimeError::DivisionError {
            operation: format!("{} by zero", name),
            location,
        };
        let checked = |n: i128, symbol: &str| {
            let result = convert(n)?;
            if !ty.is_unsigned() && result.as_integer() != Some(n) {
                return Err(overflow(symbol));
            }
            Ok(result)
        };
        let bits = ty.number_size().unwrap_or(0) as i128 * 8;

        let is_true = match op {
            BinOp::Add => return checked(a + b, "+"),
            BinOp::Sub => return checked(a - b, "-"),
            BinOp::Mul => return checked(a.wrapping_mul(b), "*"),
            BinOp::Div if b == 0 => return Err(by_zero("Division")),
            BinOp::Div => return checked(a / b, "/"),
            BinOp::Mod if b == 0 => return Err(by_zero("Modulo")),
            // INT_MIN % -1 overflows, because INT_MIN / -1 does
            BinOp::Mod => {
                checked(a / b, "%")?;
                return convert(a % b);
            }
            BinOp::BitAnd => return convert(a & b),
            BinOp::BitOr => return convert(a | b),
            BinOp::BitXor => return convert(a ^ b),
            // Shifting by a negative amount, or by all bits, is undefined in C
            BinOp::BitShl if !(0..bits).contains(&b) => {
                return Err(overflow("<<"));
            }
            BinOp::BitShr if !(0..bits).contains(&b) => {
                return Err(overflow(">>"));
            }
            BinOp::BitShl => return convert(a << b),
            BinOp::BitShr => return convert(a >> b),
            BinOp::Eq => a == b,
            BinOp::Ne => a != b,
            BinOp::Lt => a < b,
            BinOp::Le => a <= b,
            BinOp::Gt => a > b,
            BinOp::Ge => a >= b,
            _ => {
                let (a, b) = (convert(a)?, convert(b)?);
                return Err(Self::operand_error(op, &a, &b, location));
            }
        };
        Ok(Value::Int(i32::from(is_true)))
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
            (pointer.as_pointer(), offset.as_integer())
        else {
            return Err(RuntimeError::TypeError {
                expected: "pointer and int".to_string(),
                got: format!("{:?} and {:?}", pointer, offset),
                location,
            });
        };

        let bytes = (offset as i64)
            .wrapping_mul(sign)
            .wrapping_mul(self.pointee_size(pointer_type));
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
            _ if value.as_integer() == Some(0) => Some(0),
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

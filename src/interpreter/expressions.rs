//! Expression evaluation implementation
//!
//! This module handles evaluation of all C expression types, including:
//!
//! - Literals (integers, characters, strings)
//! - Variables and identifiers
//! - Binary operators (arithmetic, comparison, logical, bitwise)
//! - Unary operators (negation, not, address-of, dereference, pre/post increment/decrement)
//! - Array subscripting and struct member access
//! - Function calls (including built-ins)
//! - Type casts and sizeof operator
//!
//! # Safety
//!
//! All arithmetic operations use checked math to detect overflows and emit
//! appropriate runtime errors rather than panicking or producing undefined behavior.

use crate::interpreter::engine::Interpreter;
use crate::interpreter::errors::RuntimeError;
use crate::interpreter::ops::place::is_lvalue;
use crate::memory::{sizeof_type, value::Value};
use crate::parser::ast::*;

impl Interpreter {
    /// Evaluate an expression and return its value
    pub(crate) fn evaluate_expr(
        &mut self,
        expr: &AstNode,
    ) -> Result<Value, RuntimeError> {
        let location = *expr.location();

        match expr {
            AstNode::IntLiteral(n, _) => Ok(Value::Int(*n)),

            AstNode::NumberLiteral(value, ..) => Ok(value.clone()),

            AstNode::CharLiteral(c, _) => Ok(Value::Char(*c)),

            AstNode::StringLiteral(s, loc) => {
                self.string_literal_address(s, *loc).map(Value::Pointer)
            }

            AstNode::Null { .. } => Ok(Value::Null),

            AstNode::Variable(..)
            | AstNode::ArrayAccess { .. }
            | AstNode::PointerMemberAccess { .. } => {
                self.read_lvalue(expr, location)
            }

            AstNode::MemberAccess { .. } | AstNode::CompoundLiteral { .. }
                if is_lvalue(expr) =>
            {
                self.read_lvalue(expr, location)
            }

            AstNode::CompoundLiteral {
                target_type,
                init,
                location,
            } => {
                let (value, _) =
                    self.evaluate_initializer(init, target_type, *location)?;
                Ok(value)
            }

            // Member of a temporary struct, e.g. `make_point().x`
            AstNode::MemberAccess {
                object,
                member,
                location,
            } => {
                let object_type = self.infer_expr_type(object)?;
                self.field_info(&object_type, member, *location)?;
                match self.evaluate_expr(object)? {
                    Value::Struct(mut fields) => fields
                        .remove(member)
                        .ok_or_else(|| RuntimeError::MissingStructField {
                            struct_name: object_type.to_string(),
                            field_name: member.clone(),
                            location: *location,
                        }),
                    other => Err(RuntimeError::TypeError {
                        expected: "struct".to_string(),
                        got: Self::value_type_name(&other),
                        location: *location,
                    }),
                }
            }

            AstNode::BinaryOp {
                op: BinOp::And,
                left,
                right,
                location,
            } => {
                let left_val = self.evaluate_expr(left)?;
                if !Self::value_to_bool(&left_val, *location)? {
                    Ok(Value::Int(0))
                } else {
                    let right_val = self.evaluate_expr(right)?;
                    let right_bool =
                        Self::value_to_bool(&right_val, *location)?;
                    Ok(Value::Int(if right_bool { 1 } else { 0 }))
                }
            }

            AstNode::BinaryOp {
                op: BinOp::Or,
                left,
                right,
                location,
            } => {
                let left_val = self.evaluate_expr(left)?;
                if Self::value_to_bool(&left_val, *location)? {
                    Ok(Value::Int(1))
                } else {
                    let right_val = self.evaluate_expr(right)?;
                    let right_bool =
                        Self::value_to_bool(&right_val, *location)?;
                    Ok(Value::Int(if right_bool { 1 } else { 0 }))
                }
            }

            AstNode::BinaryOp {
                op,
                left,
                right,
                location,
            } => self.evaluate_binary_op(op, left, right, *location),

            AstNode::UnaryOp {
                op,
                operand,
                location,
            } => self.evaluate_unary_op(expr, op, operand, *location),

            AstNode::TernaryOp {
                condition,
                true_expr,
                false_expr,
                location,
            } => {
                let cond_val = self.evaluate_expr(condition)?;
                let cond_int = Self::value_to_bool(&cond_val, *location)?;

                let value = if cond_int {
                    self.evaluate_expr(true_expr)?
                } else {
                    self.evaluate_expr(false_expr)?
                };
                // `c ? 1 : 2.5` is a double either way
                match self.infer_expr_type(expr)?.number() {
                    Some(ty) => Self::convert_number(&value, ty, *location),
                    None => Ok(value),
                }
            }

            AstNode::FunctionCall {
                name,
                args,
                location,
            } => self.execute_function_call(name, args, *location),

            AstNode::IndirectCall {
                function,
                args,
                location,
            } => self.execute_indirect_call(function, args, *location),

            AstNode::SourceCall {
                name,
                args,
                text,
                location,
            } => self.execute_source_call(name, args, text, *location),

            AstNode::Cast {
                target_type,
                expr,
                location,
            } => {
                let val = self.evaluate_expr(expr)?;
                let val = self.cast_value(val, target_type, *location)?;
                self.note_pointer_type(&val, target_type);
                Ok(val)
            }

            AstNode::Assignment { lhs, rhs, location } => {
                let target = self.infer_expr_type(lhs)?;
                self.check_conversion(rhs, &target)?;
                let value = self.evaluate_expr(rhs)?;
                let place = self.resolve_place(lhs)?;
                self.assign(&place, lhs, value, *location)
            }

            AstNode::SizeofType {
                target_type,
                location,
            } => {
                self.ensure_type_complete(target_type, *location)?;
                let size = sizeof_type(target_type, &self.struct_defs);
                Ok(Value::ULong(size as u64))
            }

            AstNode::SizeofExpr { expr, location } => {
                let expr_type = self.infer_expr_type(expr)?;
                self.ensure_type_complete(&expr_type, *location)?;
                let size = sizeof_type(&expr_type, &self.struct_defs);
                Ok(Value::ULong(size as u64))
            }

            AstNode::CompoundAssignment {
                lhs,
                op,
                rhs,
                location,
            } => self.evaluate_compound_assignment(lhs, op, rhs, *location),

            _ => Err(RuntimeError::UnsupportedOperation {
                message: format!("Cannot evaluate expression: {:?}", expr),
                location,
            }),
        }
    }

    /// Address of a string literal. Equal literals share one heap block, so a
    /// literal inside a loop is allocated once.
    pub(crate) fn string_literal_address(
        &mut self,
        text: &[u8],
        location: SourceLocation,
    ) -> Result<u64, RuntimeError> {
        if let Some(&addr) = self.string_literals.get(text) {
            return Ok(addr);
        }

        let bytes: Vec<_> = text.iter().copied().chain([0]).map(Some).collect();
        let addr = self.allocate_heap(bytes.len())?;
        self.write_bytes(addr, &bytes, location)?;
        self.string_literals.insert(text.to_vec(), addr);
        self.literal_addresses.insert(addr);

        let char_pointer = Type::new(BaseType::Char).with_pointer();
        self.note_pointer_type(&Value::Pointer(addr), &char_pointer);
        Ok(addr)
    }
}

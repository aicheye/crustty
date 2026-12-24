//! Variable initializers: plain expressions, strings, and brace lists.

use crate::interpreter::encoding::default_value;
use crate::interpreter::engine::Interpreter;
use crate::interpreter::errors::RuntimeError;
use crate::memory::value::Value;
use crate::parser::ast::{AstNode, BaseType, SourceLocation, Type};

impl Interpreter {
    /// Evaluate the initializer of a variable declared with type `ty`.
    ///
    /// Also returns the variable's final type, because `int a[] = {1, 2}` gets
    /// its size from the initializer.
    pub(crate) fn evaluate_initializer(
        &mut self,
        init: &AstNode,
        ty: &Type,
        location: SourceLocation,
    ) -> Result<(Value, Type), RuntimeError> {
        let mut ty = ty.clone();
        let is_unsized = ty.array_dims.first() == Some(&None);

        if let (AstNode::StringLiteral(text, _), Some(dim)) =
            (init, char_array_dim(&ty))
        {
            let len = dim.unwrap_or(text.len() + 1);
            ty.array_dims[0] = Some(len);
            return Ok((char_array(text, len, location)?, ty));
        }

        let AstNode::InitList { items, location } = init else {
            if is_unsized || ty.is_array() {
                return Err(RuntimeError::TypeError {
                    expected: "initializer list or string literal".to_string(),
                    got: "expression".to_string(),
                    location,
                });
            }
            self.check_conversion(init, &ty)?;
            let value = self.evaluate_expr(init)?;
            let value = self.coerce_value_to_type(value, &ty, location)?;
            return Ok((value, ty));
        };

        let mut next = 0;
        let value = if is_unsized {
            let element_type = ty.element_type();
            let mut elements = Vec::new();
            while next < items.len() {
                elements.push(self.init_element(
                    &element_type,
                    items,
                    &mut next,
                )?);
            }
            ty.array_dims[0] = Some(elements.len());
            Value::Array(elements)
        } else {
            self.init_members(&ty, items, &mut next)?
        };
        check_all_used(items, next, *location)?;
        Ok((value, ty))
    }

    /// Initialize an object of type `ty` from the items starting at `next`.
    /// Members without an item are zeroed.
    fn init_members(
        &mut self,
        ty: &Type,
        items: &[AstNode],
        next: &mut usize,
    ) -> Result<Value, RuntimeError> {
        let mut value = default_value(ty, true, &self.struct_defs);
        match &mut value {
            Value::Array(elements) => {
                let element_type = ty.element_type();
                for element in elements {
                    if *next == items.len() {
                        break;
                    }
                    *element = self.init_element(&element_type, items, next)?;
                }
            }
            Value::Struct(fields) => {
                let BaseType::Struct(name) = &ty.base else {
                    return Ok(value);
                };
                let def = self.struct_defs.get(name).cloned();
                for field in def.iter().flat_map(|def| &def.fields) {
                    if *next == items.len() {
                        break;
                    }
                    let member =
                        self.init_element(&field.field_type, items, next)?;
                    fields.insert(field.name.clone(), member);
                }
            }
            _ if *next < items.len() => {
                value = self.init_element(ty, items, next)?;
            }
            _ => {}
        }
        Ok(value)
    }

    /// Initialize one element or field, which may take several items when the
    /// inner braces are omitted.
    fn init_element(
        &mut self,
        ty: &Type,
        items: &[AstNode],
        next: &mut usize,
    ) -> Result<Value, RuntimeError> {
        let item = &items[*next];
        match item {
            AstNode::InitList { items, location } => {
                *next += 1;
                let mut inner = 0;
                let value = self.init_members(ty, items, &mut inner)?;
                check_all_used(items, inner, *location)?;
                return Ok(value);
            }
            AstNode::StringLiteral(text, location) => {
                if let Some(Some(len)) = char_array_dim(ty) {
                    *next += 1;
                    return char_array(text, len, *location);
                }
            }
            _ => {}
        }

        let omits_braces = ty.is_array()
            || (ty.is_struct() && !self.infer_expr_type(item)?.is_struct());
        if omits_braces {
            return self.init_members(ty, items, next);
        }

        *next += 1;
        self.check_conversion(item, ty)?;
        let value = self.evaluate_expr(item)?;
        self.note_pointer_type(&value, ty);
        self.coerce_value_to_type(value, ty, *item.location())
    }
}

/// For `char s[N]` or `char s[]`, the dimension; otherwise `None`.
fn char_array_dim(ty: &Type) -> Option<Option<usize>> {
    match ty.array_dims[..] {
        [dim] if ty.base == BaseType::Char && ty.pointer_depth == 0 => {
            Some(dim)
        }
        _ => None,
    }
}

fn char_array(
    text: &str,
    len: usize,
    location: SourceLocation,
) -> Result<Value, RuntimeError> {
    // C allows the terminator to be dropped: `char s[3] = "abc"`
    if text.len() > len {
        return Err(RuntimeError::BufferOverrun {
            index: text.len() - 1,
            size: len,
            memory: None,
            location,
        });
    }
    let bytes = text.bytes().chain(std::iter::repeat(0)).take(len);
    Ok(Value::Array(bytes.map(|b| Value::Char(b as i8)).collect()))
}

fn check_all_used(
    items: &[AstNode],
    used: usize,
    location: SourceLocation,
) -> Result<(), RuntimeError> {
    if used == items.len() {
        return Ok(());
    }
    Err(RuntimeError::UnsupportedOperation {
        message: format!(
            "Too many initializers: {} given, {} used",
            items.len(),
            used
        ),
        location,
    })
}

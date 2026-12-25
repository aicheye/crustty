//! Variable initializers: plain expressions, strings, and brace lists.

use crate::interpreter::encoding::default_value;
use crate::interpreter::engine::Interpreter;
use crate::interpreter::errors::RuntimeError;
use crate::memory::value::Value;
use crate::parser::ast::{AstNode, BaseType, Designator, SourceLocation, Type};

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

        // `char s[] = {"abc"}` is the same as without braces
        let text = match init {
            AstNode::InitList { items, .. } if items.len() == 1 => &items[0],
            _ => init,
        };
        if let (AstNode::StringLiteral(text, _), Some(dim)) =
            (text, char_array_dim(&ty))
        {
            let len = dim.unwrap_or(text.len() + 1);
            ty.array_dims[0] = Some(len);
            return Ok((char_array(text, len, &ty.base, location)?, ty));
        }

        let AstNode::InitList { items, location } = init else {
            // `int (*p)[3] = rows` has the same type as `int p[][3] = {...}`
            let is_array = ty.is_array() || ty.array_dims == [None];
            if is_array {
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
            let empty = default_value(&element_type, true, &self.struct_defs);
            let mut index = 0;
            while next < items.len() {
                if let AstNode::Designated {
                    designator: Designator::Index(i),
                    ..
                } = &items[next]
                {
                    index = *i;
                    self.check_array_length(&element_type, i + 1, *location)?;
                }
                if index >= elements.len() {
                    elements.resize(index + 1, empty.clone());
                }
                self.init_item(
                    &mut elements[index],
                    &element_type,
                    items,
                    &mut next,
                )?;
                index += 1;
            }
            ty.array_dims[0] = Some(elements.len());
            Value::Array(elements)
        } else {
            self.init_members(&ty, items, &mut next, true)?
        };
        check_all_used(items, next, *location)?;
        Ok((value, ty))
    }

    /// Initialize an object of type `ty` from the items starting at `next`.
    /// Members without an item are zeroed. Without braces of its own, it ends
    /// at the first item that says where it goes.
    fn init_members(
        &mut self,
        ty: &Type,
        items: &[AstNode],
        next: &mut usize,
        has_braces: bool,
    ) -> Result<Value, RuntimeError> {
        let mut value = default_value(ty, true, &self.struct_defs);
        let mut position = 0;
        while let Some(item) = items.get(*next) {
            if let AstNode::Designated {
                designator,
                location,
                ..
            } = item
            {
                if !has_braces {
                    break;
                }
                position = self.member_position(ty, designator, *location)?;
            }
            let Some((name, member_type)) = self.member_at(ty, position) else {
                break;
            };
            position += 1;
            let member = match &mut value {
                Value::Array(elements) => elements.get_mut(position - 1),
                Value::Struct(fields) => fields.get_mut(&name),
                scalar => Some(scalar),
            };
            if let Some(member) = member {
                self.init_item(member, &member_type, items, next)?;
            }
        }
        Ok(value)
    }

    /// Name and type of an element or field. A number has itself as its only
    /// member, because `int x = {1}` is allowed.
    fn member_at(&self, ty: &Type, position: usize) -> Option<(String, Type)> {
        if ty.is_array() {
            let is_inside = position < ty.array_dims[0].unwrap_or(0);
            return is_inside.then(|| (String::new(), ty.element_type()));
        }
        match &ty.base {
            BaseType::Struct(name) if ty.is_struct() => {
                let field = self.struct_defs.get(name)?.fields.get(position)?;
                Some((field.name.clone(), field.field_type.clone()))
            }
            _ => (position == 0).then(|| (String::new(), ty.clone())),
        }
    }

    /// Position of the member that `.name` or `[index]` is for.
    fn member_position(
        &self,
        ty: &Type,
        designator: &Designator,
        location: SourceLocation,
    ) -> Result<usize, RuntimeError> {
        match designator {
            Designator::Index(index) => match ty.array_dims.first() {
                Some(Some(len)) if index < len => Ok(*index),
                Some(Some(len)) => Err(RuntimeError::BufferOverrun {
                    index: *index,
                    size: *len,
                    memory: None,
                    location,
                }),
                _ => Err(RuntimeError::TypeError {
                    expected: "array".to_string(),
                    got: ty.to_string(),
                    location,
                }),
            },
            Designator::Field(field) => {
                self.field_info(ty, field, location)?;
                let BaseType::Struct(name) = &ty.base else {
                    return Ok(0);
                };
                let fields = self.struct_defs.get(name).map(|def| &def.fields);
                let position = fields
                    .and_then(|f| f.iter().position(|f| f.name == *field));
                Ok(position.unwrap_or(0))
            }
        }
    }

    /// Initialize `member` from the item at `next`.
    fn init_item(
        &mut self,
        member: &mut Value,
        ty: &Type,
        items: &[AstNode],
        next: &mut usize,
    ) -> Result<(), RuntimeError> {
        let AstNode::Designated { value, .. } = &items[*next] else {
            *member = self.init_element(ty, items, next)?;
            return Ok(());
        };
        *next += 1;
        // `.pos.x = 1` keeps the other fields of `pos`
        if let AstNode::Designated {
            designator,
            location,
            ..
        } = value.as_ref()
        {
            let position = self.member_position(ty, designator, *location)?;
            let inner = self.member_at(ty, position);
            let part = match member {
                Value::Array(elements) => elements.get_mut(position),
                Value::Struct(fields) => {
                    inner.as_ref().and_then(|(name, _)| fields.get_mut(name))
                }
                _ => None,
            };
            if let (Some(part), Some((_, ty))) = (part, &inner) {
                let item = std::slice::from_ref(value.as_ref());
                self.init_item(part, ty, item, &mut 0)?;
            }
            return Ok(());
        }
        let item = std::slice::from_ref(value.as_ref());
        *member = self.init_element(ty, item, &mut 0)?;
        Ok(())
    }

    fn check_array_length(
        &self,
        element: &Type,
        len: usize,
        location: SourceLocation,
    ) -> Result<(), RuntimeError> {
        let mut ty = element.clone();
        ty.array_dims.insert(0, Some(len));
        self.check_variable_size(&ty, location)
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
                if let ([AstNode::StringLiteral(text, _)], Some(Some(len))) =
                    (&items[..], char_array_dim(ty))
                {
                    return char_array(text, len, &ty.base, *location);
                }
                let value = self.init_members(ty, items, &mut inner, true)?;
                check_all_used(items, inner, *location)?;
                return Ok(value);
            }
            AstNode::StringLiteral(text, location) => {
                if let Some(Some(len)) = char_array_dim(ty) {
                    *next += 1;
                    return char_array(text, len, &ty.base, *location);
                }
            }
            _ => {}
        }

        let omits_braces = ty.is_array()
            || (ty.is_struct() && !self.infer_expr_type(item)?.is_struct());
        if omits_braces {
            return self.init_members(ty, items, next, false);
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
        [dim]
            if matches!(ty.base, BaseType::Char | BaseType::UChar)
                && ty.pointer_depth == 0 =>
        {
            Some(dim)
        }
        _ => None,
    }
}

fn char_array(
    text: &[u8],
    len: usize,
    base: &BaseType,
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
    let bytes = text.iter().copied().chain(std::iter::repeat(0)).take(len);
    let chars = bytes.filter_map(|b| Value::from_integer(b.into(), base));
    Ok(Value::Array(chars.collect()))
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

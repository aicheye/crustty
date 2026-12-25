//! Conversion between [`Value`]s and their in-memory bytes.
//!
//! Numbers and pointers are little-endian. An uninitialized byte is `None`, so
//! copying a partially initialized struct preserves which fields were never
//! written. The padding between struct fields is always uninitialized.

use crate::memory::{field_offsets, sizeof_type, value::Value};
use crate::parser::ast::{BaseType, StructDef, Type};
use rustc_hash::FxHashMap;
use std::collections::HashMap;
use std::hash::BuildHasher;

pub(crate) type StructDefs = FxHashMap<String, StructDef>;

/// Build a value of type `ty` with every scalar zeroed or uninitialized.
pub(crate) fn default_value(
    ty: &Type,
    zeroed: bool,
    defs: &StructDefs,
) -> Value {
    if ty.is_array() {
        let element = default_value(&ty.element_type(), zeroed, defs);
        let len = ty.array_dims[0].unwrap_or(0);
        return Value::Array(vec![element; len]);
    }

    match &ty.base {
        BaseType::Struct(name) if ty.is_struct() => Value::Struct(
            defs.get(name)
                .into_iter()
                .flat_map(|def| &def.fields)
                .map(|field| {
                    let value = default_value(&field.field_type, zeroed, defs);
                    (field.name.clone(), value)
                })
                .collect(),
        ),
        _ if !zeroed => Value::Uninitialized,
        _ if ty.is_pointer() => Value::Null,
        base => Value::from_integer(0, base).unwrap_or(Value::Int(0)),
    }
}

/// Append the bytes of `value`, stored as type `ty`, to `out`.
pub(crate) fn encode(
    value: &Value,
    ty: &Type,
    defs: &StructDefs,
    out: &mut Vec<Option<u8>>,
) {
    match value {
        Value::Bool(b) => out.push(Some(u8::from(*b))),
        Value::Char(c) => out.push(Some(*c as u8)),
        Value::UChar(c) => out.push(Some(*c)),
        Value::Short(n) => out.extend(n.to_le_bytes().map(Some)),
        Value::UShort(n) => out.extend(n.to_le_bytes().map(Some)),
        Value::Int(n) => out.extend(n.to_le_bytes().map(Some)),
        Value::UInt(n) => out.extend(n.to_le_bytes().map(Some)),
        Value::Long(n) => out.extend(n.to_le_bytes().map(Some)),
        Value::ULong(n) => out.extend(n.to_le_bytes().map(Some)),
        Value::Float(x) => out.extend(x.to_le_bytes().map(Some)),
        Value::Double(x) => out.extend(x.to_le_bytes().map(Some)),
        Value::Pointer(addr) => out.extend(addr.to_le_bytes().map(Some)),
        Value::Null => out.extend([Some(0); 8]),
        Value::Uninitialized => {
            out.resize(out.len() + sizeof_type(ty, defs), None)
        }
        Value::Array(elements) => {
            let element_type = ty.element_type();
            for element in elements {
                encode(element, &element_type, defs, out);
            }
        }
        Value::Struct(fields) => {
            let BaseType::Struct(name) = &ty.base else {
                return;
            };
            let Some(def) = defs.get(name) else {
                return;
            };
            let start = out.len();
            for (field, offset) in field_offsets(def, defs) {
                let value =
                    fields.get(&field.name).unwrap_or(&Value::Uninitialized);
                out.resize(start + offset, None);
                encode(value, &field.field_type, defs, out);
            }
            out.resize(start + sizeof_type(ty, defs), None);
        }
    }
}

/// Read a value of type `ty` from the start of `bytes`.
///
/// A scalar with any uninitialized byte decodes to [`Value::Uninitialized`].
pub(crate) fn decode<S: BuildHasher>(
    bytes: &[Option<u8>],
    ty: &Type,
    defs: &HashMap<String, StructDef, S>,
) -> Value {
    if ty.is_array() {
        let element_type = ty.element_type();
        let size = sizeof_type(&element_type, defs).max(1);
        return Value::Array(
            bytes
                .chunks_exact(size)
                .take(ty.array_dims[0].unwrap_or(0))
                .map(|chunk| decode(chunk, &element_type, defs))
                .collect(),
        );
    }

    if let (true, BaseType::Struct(name)) = (ty.is_struct(), &ty.base) {
        let fields = defs.get(name).into_iter();
        return Value::Struct(
            fields
                .flat_map(|def| field_offsets(def, defs))
                .map(|(field, offset)| {
                    let value =
                        decode(&bytes[offset..], &field.field_type, defs);
                    (field.name.clone(), value)
                })
                .collect(),
        );
    }

    fn scalar<const N: usize>(bytes: &[Option<u8>]) -> Option<[u8; N]> {
        let mut out = [0; N];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = (*bytes.get(i)?)?;
        }
        Some(out)
    }

    let value = if ty.is_pointer() {
        scalar(bytes).map(|b| match u64::from_le_bytes(b) {
            0 => Value::Null,
            addr => Value::Pointer(addr),
        })
    } else {
        match &ty.base {
            BaseType::Bool => scalar(bytes).map(|[b]| Value::Bool(b != 0)),
            BaseType::Char => scalar(bytes).map(|[b]| Value::Char(b as i8)),
            BaseType::UChar => scalar(bytes).map(|[b]| Value::UChar(b)),
            BaseType::Short => {
                scalar(bytes).map(|b| Value::Short(i16::from_le_bytes(b)))
            }
            BaseType::UShort => {
                scalar(bytes).map(|b| Value::UShort(u16::from_le_bytes(b)))
            }
            BaseType::Int => {
                scalar(bytes).map(|b| Value::Int(i32::from_le_bytes(b)))
            }
            BaseType::UInt => {
                scalar(bytes).map(|b| Value::UInt(u32::from_le_bytes(b)))
            }
            BaseType::Long | BaseType::LongLong => {
                scalar(bytes).map(|b| Value::Long(i64::from_le_bytes(b)))
            }
            BaseType::ULong | BaseType::ULongLong => {
                scalar(bytes).map(|b| Value::ULong(u64::from_le_bytes(b)))
            }
            BaseType::Float => {
                scalar(bytes).map(|b| Value::Float(f32::from_le_bytes(b)))
            }
            BaseType::Double => {
                scalar(bytes).map(|b| Value::Double(f64::from_le_bytes(b)))
            }
            BaseType::Void | BaseType::Struct(_) | BaseType::Function(_) => {
                None
            }
        }
    };
    value.unwrap_or(Value::Uninitialized)
}

/// Find the part of `value` that has type `want` and starts at byte `offset`.
///
/// Returns `None` when the access does not line up with one element or field,
/// such as reading an `int` through a `char *`.
pub(crate) fn locate<'v>(
    value: &'v Value,
    ty: &Type,
    offset: usize,
    want: &Type,
    defs: &StructDefs,
) -> Option<&'v Value> {
    let mut value = value;
    for step in path_to(ty, offset, want, defs)? {
        value = match (value, step) {
            (Value::Array(elements), Step::Element(i)) => elements.get(i)?,
            (Value::Struct(fields), Step::Field(name)) => fields.get(name)?,
            _ => return None,
        };
    }
    Some(value)
}

/// Mutable version of [`locate`].
pub(crate) fn locate_mut<'v>(
    value: &'v mut Value,
    ty: &Type,
    offset: usize,
    want: &Type,
    defs: &StructDefs,
) -> Option<&'v mut Value> {
    let mut value = value;
    for step in path_to(ty, offset, want, defs)? {
        value = match (value, step) {
            (Value::Array(elements), Step::Element(i)) => {
                elements.get_mut(i)?
            }
            (Value::Struct(fields), Step::Field(name)) => {
                fields.get_mut(name)?
            }
            _ => return None,
        };
    }
    Some(value)
}

enum Step<'d> {
    Element(usize),
    Field(&'d str),
}

/// The elements and fields to go through to reach `want` at byte `offset`.
fn path_to<'d>(
    ty: &Type,
    mut offset: usize,
    want: &Type,
    defs: &'d StructDefs,
) -> Option<Vec<Step<'d>>> {
    let mut ty = ty.clone();
    let mut path = Vec::new();
    while offset != 0 || !same_layout(&ty, want) {
        if ty.is_array() {
            ty = ty.element_type();
            let size = sizeof_type(&ty, defs).max(1);
            path.push(Step::Element(offset / size));
            offset %= size;
            continue;
        }
        let BaseType::Struct(name) = &ty.base else {
            return None;
        };
        if !ty.is_struct() {
            return None;
        }
        let (field, start) = field_offsets(defs.get(name)?, defs)
            .filter(|(_, start)| *start <= offset)
            .last()?;
        path.push(Step::Field(&field.name));
        offset -= start;
        ty = field.field_type.clone();
    }
    Some(path)
}

fn same_layout(a: &Type, b: &Type) -> bool {
    if a.is_pointer() || b.is_pointer() {
        return a.is_pointer() && b.is_pointer();
    }
    a.base == b.base
        && a.pointer_depth == b.pointer_depth
        && a.array_dims == b.array_dims
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::ast::Field;

    fn defs() -> StructDefs {
        let field = |name: &str, field_type| Field {
            name: name.to_string(),
            field_type,
        };
        let int = Type::new(BaseType::Int);
        let char = Type::new(BaseType::Char);
        let def = StructDef {
            name: "S".to_string(),
            fields: vec![
                field("tag", char),
                field("nums", int.clone().with_array(Some(2))),
                field("next", int.with_pointer()),
            ],
        };
        FxHashMap::from_iter([("S".to_string(), def)])
    }

    #[test]
    fn round_trip_keeps_uninitialized_fields() {
        let defs = defs();
        let ty = Type::new(BaseType::Struct("S".to_string()));
        let mut value = default_value(&ty, false, &defs);
        let int = Type::new(BaseType::Int);
        *locate_mut(&mut value, &ty, 8, &int, &defs).unwrap() = Value::Int(-7);
        assert_eq!(locate(&value, &ty, 8, &int, &defs), Some(&Value::Int(-7)));

        let mut bytes = Vec::new();
        encode(&value, &ty, &defs, &mut bytes);
        assert_eq!(bytes.len(), sizeof_type(&ty, &defs));
        assert_eq!(bytes.iter().flatten().count(), 4);
        assert_eq!(decode(&bytes, &ty, &defs), value);
    }

    #[test]
    fn locate_rejects_misaligned_access() {
        let defs = defs();
        let ty = Type::new(BaseType::Struct("S".to_string()));
        let value = default_value(&ty, true, &defs);
        let int = Type::new(BaseType::Int);
        assert!(locate(&value, &ty, 2, &int, &defs).is_none());
    }
}

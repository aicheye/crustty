//! Conversion between [`Value`]s and their in-memory bytes.
//!
//! Integers and pointers are little-endian and structs are packed. An
//! uninitialized byte is `None`, so copying a partially initialized struct
//! preserves which fields were never written.

use crate::memory::{sizeof_type, value::Value};
use crate::parser::ast::{BaseType, StructDef, Type};
use rustc_hash::FxHashMap;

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
        BaseType::Char => Value::Char(0),
        _ => Value::Int(0),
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
        Value::Int(n) => out.extend(n.to_le_bytes().map(Some)),
        Value::Char(c) => out.push(Some(*c as u8)),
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
            for field in defs.get(name).into_iter().flat_map(|d| &d.fields) {
                let value =
                    fields.get(&field.name).unwrap_or(&Value::Uninitialized);
                encode(value, &field.field_type, defs, out);
            }
        }
    }
}

/// Read a value of type `ty` from the start of `bytes`.
///
/// A scalar with any uninitialized byte decodes to [`Value::Uninitialized`].
pub(crate) fn decode(
    bytes: &[Option<u8>],
    ty: &Type,
    defs: &StructDefs,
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
        let mut offset = 0;
        let fields = defs.get(name).into_iter().flat_map(|d| &d.fields);
        return Value::Struct(
            fields
                .map(|field| {
                    let value =
                        decode(&bytes[offset..], &field.field_type, defs);
                    offset += sizeof_type(&field.field_type, defs);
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
    } else if ty.base == BaseType::Char {
        scalar(bytes).map(|[b]| Value::Char(b as i8))
    } else {
        scalar(bytes).map(|b| Value::Int(i32::from_le_bytes(b)))
    };
    value.unwrap_or(Value::Uninitialized)
}

/// Find the part of `value` that has type `want` and starts at byte `offset`.
///
/// Returns `None` when the access does not line up with one element or field,
/// such as reading an `int` through a `char *`.
pub(crate) fn locate<'v>(
    mut value: &'v mut Value,
    ty: &Type,
    mut offset: usize,
    want: &Type,
    defs: &StructDefs,
) -> Option<&'v mut Value> {
    let mut ty = ty.clone();
    loop {
        if offset == 0 && same_layout(&ty, want) {
            return Some(value);
        }
        match value {
            Value::Array(elements) => {
                ty = ty.element_type();
                let size = sizeof_type(&ty, defs).max(1);
                value = elements.get_mut(offset / size)?;
                offset %= size;
            }
            Value::Struct(fields) => {
                let BaseType::Struct(name) = &ty.base else {
                    return None;
                };
                let field = defs.get(name)?.fields.iter().find(|field| {
                    let size = sizeof_type(&field.field_type, defs);
                    let found = offset < size;
                    if !found {
                        offset -= size;
                    }
                    found
                })?;
                value = fields.get_mut(&field.name)?;
                ty = field.field_type.clone();
            }
            _ => return None,
        }
    }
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
        *locate(&mut value, &ty, 5, &int, &defs).unwrap() = Value::Int(-7);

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
        let mut value = default_value(&ty, true, &defs);
        let int = Type::new(BaseType::Int);
        assert!(locate(&mut value, &ty, 2, &int, &defs).is_none());
    }
}

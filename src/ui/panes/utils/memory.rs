use super::formatting::{format_value, SHOWN_ELEMENTS};
use crate::interpreter::encoding::decode;
use crate::memory::{
    field_offsets, sizeof_type, stack::InitState, value::Value,
};
use crate::parser::ast::{struct_label, BaseType, StructDef, Type};
use std::collections::HashMap;
use std::hash::BuildHasher;

/// Name, offset, size, and type of each field of a struct
pub(crate) fn calculate_field_offsets<S: BuildHasher>(
    def: &StructDef,
    struct_defs: &HashMap<String, StructDef, S>,
) -> Vec<(String, usize, usize, Type)> {
    field_offsets(def, struct_defs)
        .map(|(field, offset)| {
            let ty = &field.field_type;
            let size = sizeof_type(ty, struct_defs);
            (field.name.clone(), offset, size, ty.clone())
        })
        .collect()
}

/// Longest text [`read_typed_value`] returns for a type. A very long number,
/// such as `-1.2345678901234567e-300`, can be longer.
pub(crate) fn max_value_width(ty: &Type) -> usize {
    const PARTIAL: usize = "[partial]".len();
    let count: usize = ty.array_dims.iter().flatten().product();
    let width = match &ty.base {
        _ if ty.is_pointer() || ty.pointer_depth > 0 => "0x7fff0000".len(),
        // A string and its quotes
        BaseType::Char if ty.is_array() => return PARTIAL.max(count + 2),
        BaseType::Struct(name) => struct_label(name).len(),
        BaseType::Void | BaseType::Function(_) => 1,
        BaseType::Bool => "false".len(),
        BaseType::Char => "'\\x00'".len(),
        BaseType::UChar => "255".len(),
        BaseType::Short | BaseType::UShort => "-32768".len(),
        BaseType::Int | BaseType::UInt => "-2147483648".len(),
        BaseType::Float => "-3.4028235e38".len(),
        BaseType::Double => "-0.3333333333333333".len(),
        _ => "-9223372036854775808".len(),
    };
    if !ty.is_array() {
        return width.max(PARTIAL);
    }
    let shown = count.min(SHOWN_ELEMENTS + 1);
    (shown * (width + 2)).max(PARTIAL)
}

/// The value of type `ty` in the first bytes of `data`, on one line.
pub(crate) fn read_typed_value<S: BuildHasher>(
    data: &[u8],
    init_map: &[bool],
    ty: &Type,
    struct_defs: &HashMap<String, StructDef, S>,
    functions: &[String],
) -> Option<String> {
    let size = sizeof_type(ty, struct_defs);
    if data.len() < size || init_map.len() < size || ty.is_void() {
        return None;
    }

    let bytes: Vec<_> = data[..size]
        .iter()
        .zip(init_map)
        .map(|(byte, is_set)| is_set.then_some(*byte))
        .collect();
    let value = decode(&bytes, ty, struct_defs);
    let any_set = bytes.iter().any(Option::is_some);
    match InitState::of(&value) {
        InitState::Initialized => {}
        _ if any_set => return Some("[partial]".to_string()),
        _ => return Some("[uninit]".to_string()),
    }

    match (&value, &ty.base) {
        (Value::Struct(_), BaseType::Struct(name)) => Some(struct_label(name)),
        (Value::Array(_), BaseType::Char)
            if ty.pointer_depth == 0 && ty.array_dims.len() == 1 =>
        {
            let end = data[..size].iter().position(|b| *b == 0);
            let text = &data[..end.unwrap_or(size)];
            let is_printable =
                text.iter().all(|b| b.is_ascii_graphic() || *b == b' ');
            (is_printable && !text.is_empty())
                .then(|| format!("\"{}\"", String::from_utf8_lossy(text)))
        }
        _ => Some(format_value(&value, functions)),
    }
}

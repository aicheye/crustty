//! Memory model for the C interpreter
//!
//! This module provides the core memory abstractions:
//! - [`value`]: Runtime value representation (numbers, pointers, structs, arrays)
//! - [`stack`]: Call stack with frames and local variables
//! - [`heap`]: Heap allocation with malloc/free and tombstone tracking
//!
//! # Type Sizes
//!
//! Sizes are those of gcc on 64-bit Linux, on every platform:
//! - `bool`, `char`: 1 byte
//! - `short`: 2 bytes
//! - `int`, `float`: 4 bytes
//! - `long`, `long long`, `double`, pointers: 8 bytes
//! - `struct`: its fields, each aligned to its own size, with padding between
//!
//! # Pointer Arithmetic
//!
//! Pointer arithmetic is scaled by pointee size:
//! ```text
//! ptr + n  →  ptr + (n * sizeof(*ptr))
//! ```
//!
//! Helper functions [`pointer_add`], [`pointer_sub`], and [`pointer_diff`] handle
//! this scaling automatically.

pub mod heap;
pub mod stack;
pub mod value;

use crate::parser::ast::{BaseType, Field, StructDef, Type};
use std::collections::HashMap;
use std::hash::BuildHasher;
use value::Address;

/// Calculate the size of a type in bytes
pub fn sizeof_type<S: BuildHasher>(
    t: &Type,
    struct_defs: &HashMap<String, StructDef, S>,
) -> usize {
    size_and_align(t, struct_defs).0
}

/// The size of a type, and the number its address must be a multiple of. Both
/// come from one pass, so that nested structs take linear time.
fn size_and_align<S: BuildHasher>(
    t: &Type,
    struct_defs: &HashMap<String, StructDef, S>,
) -> (usize, usize) {
    if t.is_pointer() {
        return (8, 8);
    }

    let (base_size, align) = match &t.base {
        _ if t.pointer_depth > 0 => (8, 8), // array of pointers
        BaseType::Struct(name) => match struct_defs.get(name) {
            Some(def) => {
                let (end, align) = place_fields(def, struct_defs)
                    .last()
                    .map_or((0, 1), |(_, _, end, align)| (end, align));
                let size = end.checked_next_multiple_of(align);
                (size.unwrap_or(usize::MAX), align)
            }
            // Unknown struct: fall back to size 0 instead of panicking, so
            // rendering code can never crash on a malformed type. Execution
            // paths validate types up front (`Interpreter::ensure_type_complete`).
            None => (0, 1),
        },
        // sizeof(void) is undefined, but 0 here
        base => match base.number_size() {
            Some(size) => (size, size),
            None => (0, 1),
        },
    };

    let size = t
        .array_dims
        .iter()
        .fold(base_size, |size, dim| size.saturating_mul(dim.unwrap_or(0)));
    (size, align)
}

/// Each field with its offset, its end, and the largest alignment so far
fn place_fields<'a, S: BuildHasher>(
    def: &'a StructDef,
    struct_defs: &'a HashMap<String, StructDef, S>,
) -> impl Iterator<Item = (&'a Field, usize, usize, usize)> + 'a {
    let (mut end, mut largest) = (0usize, 1);
    def.fields.iter().map(move |field| {
        let (size, align) = size_and_align(&field.field_type, struct_defs);
        let offset = end.checked_next_multiple_of(align).unwrap_or(usize::MAX);
        end = offset.saturating_add(size);
        largest = align.max(largest);
        (field, offset, end, largest)
    })
}

/// Each field of a struct with its offset in bytes
pub fn field_offsets<'a, S: BuildHasher>(
    def: &'a StructDef,
    struct_defs: &'a HashMap<String, StructDef, S>,
) -> impl Iterator<Item = (&'a Field, usize)> + 'a {
    place_fields(def, struct_defs).map(|(field, offset, ..)| (field, offset))
}

/// Perform pointer arithmetic: addr + offset (scaled by pointee size)
pub fn pointer_add<S: BuildHasher>(
    addr: Address,
    offset: i32,
    pointee_type: &Type,
    struct_defs: &HashMap<String, StructDef, S>,
) -> Address {
    let pointee_size = sizeof_type(pointee_type, struct_defs);
    let byte_offset = offset as i64 * pointee_size as i64;
    (addr as i64 + byte_offset) as Address
}

/// Perform pointer subtraction: addr - offset (scaled by pointee size)
pub fn pointer_sub<S: BuildHasher>(
    addr: Address,
    offset: i32,
    pointee_type: &Type,
    struct_defs: &HashMap<String, StructDef, S>,
) -> Address {
    pointer_add(addr, -offset, pointee_type, struct_defs)
}

/// Calculate the difference between two pointers (in elements, not bytes)
pub fn pointer_diff<S: BuildHasher>(
    addr1: Address,
    addr2: Address,
    pointee_type: &Type,
    struct_defs: &HashMap<String, StructDef, S>,
) -> i32 {
    let pointee_size = sizeof_type(pointee_type, struct_defs);
    ((addr1 as i64 - addr2 as i64) / pointee_size as i64) as i32
}

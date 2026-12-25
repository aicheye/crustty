//! Runtime value representation
//!
//! This module defines the [`Value`] enum, which represents all possible runtime values
//! in the C interpreter. Unlike C's raw memory model, values are tagged and type-safe.
//!
//! There is one variant per size and sign of number, a pointer, a null pointer,
//! a struct with named fields, and an array. `long` and `long long` are the same
//! size, so they share a variant.
//!
//! # Initialization Tracking
//!
//! The `Uninitialized` variant enables detection of reads from uninitialized memory,
//! a common source of undefined behavior in C.

use crate::parser::ast::BaseType;
use rustc_hash::FxHashMap;
use std::mem::size_of;

/// Runtime values in the interpreter
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Value {
    Bool(bool),
    Char(i8),
    UChar(u8),
    Short(i16),
    UShort(u16),
    Int(i32),
    UInt(u32),
    Long(i64),
    ULong(u64),
    Float(f32),
    Double(f64),
    Pointer(Address),
    Null,
    Struct(FxHashMap<String, Value>), // Field name -> field value
    Array(Vec<Value>),
    #[default]
    Uninitialized, // Special marker for uninitialized memory
}

/// Memory address type (64-bit)
pub type Address = u64;

impl Value {
    /// Check if this value is initialized
    pub fn is_initialized(&self) -> bool {
        !matches!(self, Value::Uninitialized)
    }

    /// Get the integer value, returns None if not an Int
    pub fn as_int(&self) -> Option<i32> {
        match self {
            Value::Int(n) => Some(*n),
            _ => None,
        }
    }

    /// Get the char value, returns None if not a Char
    pub fn as_char(&self) -> Option<i8> {
        match self {
            Value::Char(c) => Some(*c),
            _ => None,
        }
    }

    /// The value of any integer type. `i128` holds all of them.
    pub fn as_integer(&self) -> Option<i128> {
        Some(match self {
            Value::Bool(b) => i128::from(*b),
            Value::Char(n) => i128::from(*n),
            Value::UChar(n) => i128::from(*n),
            Value::Short(n) => i128::from(*n),
            Value::UShort(n) => i128::from(*n),
            Value::Int(n) => i128::from(*n),
            Value::UInt(n) => i128::from(*n),
            Value::Long(n) => i128::from(*n),
            Value::ULong(n) => i128::from(*n),
            _ => return None,
        })
    }

    /// The value of any number type, rounded to a `double`.
    pub fn as_double(&self) -> Option<f64> {
        match self {
            Value::Float(x) => Some(f64::from(*x)),
            Value::Double(x) => Some(*x),
            _ => self.as_integer().map(|n| n as f64),
        }
    }

    /// The base type this variant stores, or `None` if it is not a number.
    pub fn number_type(&self) -> Option<BaseType> {
        Some(match self {
            Value::Bool(_) => BaseType::Bool,
            Value::Char(_) => BaseType::Char,
            Value::UChar(_) => BaseType::UChar,
            Value::Short(_) => BaseType::Short,
            Value::UShort(_) => BaseType::UShort,
            Value::Int(_) => BaseType::Int,
            Value::UInt(_) => BaseType::UInt,
            Value::Long(_) => BaseType::Long,
            Value::ULong(_) => BaseType::ULong,
            Value::Float(_) => BaseType::Float,
            Value::Double(_) => BaseType::Double,
            _ => return None,
        })
    }

    /// Convert an integer to `ty`, dropping the high bits that do not fit.
    /// Returns `None` if `ty` is not a number type.
    pub fn from_integer(n: i128, ty: &BaseType) -> Option<Value> {
        Some(match ty {
            BaseType::Bool => Value::Bool(n != 0),
            BaseType::Char => Value::Char(n as i8),
            BaseType::UChar => Value::UChar(n as u8),
            BaseType::Short => Value::Short(n as i16),
            BaseType::UShort => Value::UShort(n as u16),
            BaseType::Int => Value::Int(n as i32),
            BaseType::UInt => Value::UInt(n as u32),
            BaseType::Long | BaseType::LongLong => Value::Long(n as i64),
            BaseType::ULong | BaseType::ULongLong => Value::ULong(n as u64),
            BaseType::Float => Value::Float(n as f32),
            BaseType::Double => Value::Double(n as f64),
            BaseType::Void | BaseType::Struct(_) | BaseType::Function(_) => {
                return None;
            }
        })
    }

    /// Get the pointer value, returns None if not a Pointer or Null
    pub fn as_pointer(&self) -> Option<Address> {
        match self {
            Value::Pointer(addr) => Some(*addr),
            Value::Null => Some(0),
            _ => None,
        }
    }

    /// Check if this value is null
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null | Value::Pointer(0))
    }

    /// Approximate bytes this value allocates outside of `size_of::<Value>()`
    pub fn heap_size(&self) -> usize {
        // Field name string plus map entry overhead
        const FIELD_OVERHEAD: usize = size_of::<Value>() + 64;
        match self {
            Value::Struct(fields) => fields
                .values()
                .map(|v| FIELD_OVERHEAD + v.heap_size())
                .sum(),
            Value::Array(elements) => elements
                .iter()
                .map(|v| size_of::<Value>() + v.heap_size())
                .sum(),
            _ => 0,
        }
    }

    /// Check if this value is a pointer (including null)
    pub fn is_pointer(&self) -> bool {
        matches!(self, Value::Pointer(_) | Value::Null)
    }
}

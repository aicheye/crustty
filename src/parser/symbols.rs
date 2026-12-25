//! Names whose meaning changes how C is parsed: typedefs, constants, and
//! `static` variables.

use crate::memory::value::Value;
use crate::parser::ast::{BaseType, Type};
use rustc_hash::{FxHashMap, FxHashSet};

#[derive(Debug, Clone)]
pub(crate) enum Symbol {
    Typedef(Type),
    /// An enum value, or a constant of the C library such as `INT_MAX`
    Constant(Value, BaseType),
    /// `stdin`, `stdout`, or `stderr`, by file number
    Stream(i32),
    /// A `static` function or variable, with its unique name
    Static(String),
    /// A variable, which hides a typedef or constant of an outer scope
    Variable,
}

/// Symbols by scope, innermost last. The first scope is the C library, which
/// the program can redefine, and the second is the file.
pub(crate) struct SymbolTable {
    scopes: Vec<FxHashMap<String, Symbol>>,
    /// Every struct and enum tag defined so far, as `struct Name`
    tags: FxHashSet<String>,
}

impl SymbolTable {
    pub fn new() -> Self {
        SymbolTable {
            scopes: vec![library(), FxHashMap::default()],
            tags: FxHashSet::default(),
        }
    }

    pub fn enter_scope(&mut self) {
        self.scopes.push(FxHashMap::default());
    }

    pub fn exit_scope(&mut self) {
        self.scopes.pop();
    }

    /// Add a name to the innermost scope. Returns false if the scope already
    /// has a typedef or constant with this name.
    pub fn declare(&mut self, name: &str, symbol: Symbol) -> bool {
        let Some(scope) = self.scopes.last_mut() else {
            return true;
        };
        let is_repeat = match (scope.get(name), &symbol) {
            (None | Some(Symbol::Variable), Symbol::Variable) => false,
            // C allows the same typedef twice
            (Some(Symbol::Typedef(old)), Symbol::Typedef(new)) => old != new,
            // A prototype, and then the definition
            (Some(Symbol::Static(old)), Symbol::Static(new)) => old != new,
            (old, _) => old.is_some(),
        };
        if !is_repeat {
            scope.insert(name.to_string(), symbol);
        }
        !is_repeat
    }

    pub fn typedef(&self, name: &str) -> Option<&Type> {
        match self.get(name)? {
            Symbol::Typedef(ty) => Some(ty),
            _ => None,
        }
    }

    pub fn get(&self, name: &str) -> Option<&Symbol> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
    }

    /// Record a definition such as `struct Name`. Returns false if it exists.
    pub fn define_tag(&mut self, tag: String) -> bool {
        self.tags.insert(tag)
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.contains(tag)
    }
}

/// Types and constants of the C library, and of the CS 136 library.
fn library() -> FxHashMap<String, Symbol> {
    let types = [
        ("bool", BaseType::Bool),
        ("_Bool", BaseType::Bool),
        ("size_t", BaseType::ULong),
        ("ssize_t", BaseType::Long),
        ("ptrdiff_t", BaseType::Long),
        ("intptr_t", BaseType::Long),
        ("uintptr_t", BaseType::ULong),
        ("int8_t", BaseType::Char),
        ("uint8_t", BaseType::UChar),
        ("int16_t", BaseType::Short),
        ("uint16_t", BaseType::UShort),
        ("int32_t", BaseType::Int),
        ("uint32_t", BaseType::UInt),
        ("int64_t", BaseType::Long),
        ("uint64_t", BaseType::ULong),
        ("time_t", BaseType::Long),
        ("clock_t", BaseType::Long),
        ("FILE", BaseType::Struct("FILE".to_string())),
    ];
    let ints = [
        ("true", 1),
        ("false", 0),
        ("EOF", -1),
        ("EXIT_SUCCESS", 0),
        ("EXIT_FAILURE", 1),
        ("RAND_MAX", i32::MAX),
        ("CHAR_BIT", 8),
        ("CHAR_MIN", i32::from(i8::MIN)),
        ("CHAR_MAX", i32::from(i8::MAX)),
        ("SCHAR_MIN", i32::from(i8::MIN)),
        ("SCHAR_MAX", i32::from(i8::MAX)),
        ("UCHAR_MAX", i32::from(u8::MAX)),
        ("SHRT_MIN", i32::from(i16::MIN)),
        ("SHRT_MAX", i32::from(i16::MAX)),
        ("USHRT_MAX", i32::from(u16::MAX)),
        ("INT_MIN", i32::MIN),
        ("INT_MAX", i32::MAX),
        ("INT8_MIN", i32::from(i8::MIN)),
        ("INT8_MAX", i32::from(i8::MAX)),
        ("UINT8_MAX", i32::from(u8::MAX)),
        ("INT16_MIN", i32::from(i16::MIN)),
        ("INT16_MAX", i32::from(i16::MAX)),
        ("UINT16_MAX", i32::from(u16::MAX)),
        ("INT32_MIN", i32::MIN),
        ("INT32_MAX", i32::MAX),
        ("READ_INT_FAIL", i32::MIN),
        ("READ_CHAR_FAIL", i32::from(i8::MIN)),
        ("READ_WHITESPACE", 0),
        ("IGNORE_WHITESPACE", 1),
    ];
    let numbers = [
        ("UINT_MAX", Value::UInt(u32::MAX), BaseType::UInt),
        ("UINT32_MAX", Value::UInt(u32::MAX), BaseType::UInt),
        ("LONG_MIN", Value::Long(i64::MIN), BaseType::Long),
        ("LONG_MAX", Value::Long(i64::MAX), BaseType::Long),
        ("ULONG_MAX", Value::ULong(u64::MAX), BaseType::ULong),
        ("LLONG_MIN", Value::Long(i64::MIN), BaseType::LongLong),
        ("LLONG_MAX", Value::Long(i64::MAX), BaseType::LongLong),
        ("ULLONG_MAX", Value::ULong(u64::MAX), BaseType::ULongLong),
        ("INT64_MIN", Value::Long(i64::MIN), BaseType::Long),
        ("INT64_MAX", Value::Long(i64::MAX), BaseType::Long),
        ("UINT64_MAX", Value::ULong(u64::MAX), BaseType::ULong),
        ("SIZE_MAX", Value::ULong(u64::MAX), BaseType::ULong),
        ("CLOCKS_PER_SEC", Value::Long(1_000_000), BaseType::Long),
        ("FLT_MIN", Value::Float(f32::MIN_POSITIVE), BaseType::Float),
        ("FLT_MAX", Value::Float(f32::MAX), BaseType::Float),
        ("FLT_EPSILON", Value::Float(f32::EPSILON), BaseType::Float),
        (
            "DBL_MIN",
            Value::Double(f64::MIN_POSITIVE),
            BaseType::Double,
        ),
        ("DBL_MAX", Value::Double(f64::MAX), BaseType::Double),
        ("DBL_EPSILON", Value::Double(f64::EPSILON), BaseType::Double),
        ("HUGE_VAL", Value::Double(f64::INFINITY), BaseType::Double),
        ("INFINITY", Value::Float(f32::INFINITY), BaseType::Float),
        ("NAN", Value::Float(f32::NAN), BaseType::Float),
        (
            "M_PI",
            Value::Double(std::f64::consts::PI),
            BaseType::Double,
        ),
        ("M_E", Value::Double(std::f64::consts::E), BaseType::Double),
        (
            "M_SQRT2",
            Value::Double(std::f64::consts::SQRT_2),
            BaseType::Double,
        ),
    ];
    let streams = [("stdin", 0), ("stdout", 1), ("stderr", 2)];

    let types = types
        .into_iter()
        .map(|(name, base)| (name, Symbol::Typedef(Type::new(base))));
    let ints = ints.into_iter().map(|(name, n)| {
        (name, Symbol::Constant(Value::Int(n), BaseType::Int))
    });
    let numbers = numbers
        .into_iter()
        .map(|(name, value, ty)| (name, Symbol::Constant(value, ty)));
    let streams = streams
        .into_iter()
        .map(|(name, number)| (name, Symbol::Stream(number)));
    types
        .chain(ints)
        .chain(numbers)
        .chain(streams)
        .map(|(name, symbol)| (name.to_string(), symbol))
        .collect()
}

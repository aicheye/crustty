//! Runtime error types for the C interpreter
//!
//! This module defines [`RuntimeError`], which represents errors and internal execution
//! signals that can occur during program execution (as opposed to parse errors or system errors).
//!
//! # Fatal vs signal variants
//!
//! Most variants are fatal — they halt execution and surface a diagnostic to the user.
//! [`RuntimeError::ScanfNeedsInput`] and [`RuntimeError::Exit`] are **internal control-flow
//! signals** that propagate a wait for input, or the end of the program, up the call stack.
//! They are caught in [`crate::interpreter::engine::Interpreter::run`] and are never stored
//! as a persistent error or displayed to the user. Use [`RuntimeError::is_execution_signal`] to
//! distinguish signals from fatal errors.

use crate::parser::ast::SourceLocation;
use std::fmt;
use std::ops::Range;

/// Runtime errors that can occur during execution
#[derive(Debug, Clone)]
pub enum RuntimeError {
    /// Attempted to read an uninitialized variable
    UninitializedRead {
        var: String,
        address: Option<u64>,
        location: SourceLocation,
    },

    /// Null pointer dereference
    NullDereference {
        /// Where the null pointer is stored, if it is stored
        address: Option<u64>,
        location: SourceLocation,
    },

    /// Buffer overrun (array index out of bounds or invalid pointer offset)
    BufferOverrun {
        index: usize,
        size: usize,
        /// The array or block that is too small
        memory: Option<Range<u64>>,
        location: SourceLocation,
    },

    /// Attempted to modify a const variable
    ConstModification {
        var: String,
        location: SourceLocation,
    },

    /// Integer overflow in arithmetic operation
    IntegerOverflow {
        operation: String,
        location: SourceLocation,
    },

    /// Out of heap memory
    OutOfMemory { requested: usize, limit: usize },

    /// Snapshot history limit exceeded
    SnapshotLimitExceeded { current: usize, limit: usize },

    /// Call-stack depth limit exceeded (e.g. unbounded recursion)
    StackOverflow {
        limit: usize,
        location: SourceLocation,
    },

    /// Use-after-free (accessing freed memory)
    UseAfterFree {
        address: u64,
        location: SourceLocation,
    },

    /// Double free
    DoubleFree {
        address: u64,
        location: SourceLocation,
    },

    /// Invalid free (freeing non-allocated memory)
    InvalidFree {
        address: u64,
        location: SourceLocation,
    },

    /// Undefined function call
    UndefinedFunction {
        name: String,
        location: SourceLocation,
    },

    /// Undefined variable reference
    UndefinedVariable {
        name: String,
        location: SourceLocation,
    },

    /// Type error
    TypeError {
        expected: String,
        got: String,
        location: SourceLocation,
    },

    /// Invalid printf format string
    InvalidPrintfFormat {
        message: String,
        location: SourceLocation,
    },

    /// No stack frame available
    NoStackFrame { location: SourceLocation },

    /// Main function not found
    NoMainFunction,

    /// Division by zero or modulo by zero
    DivisionError {
        operation: String,
        location: SourceLocation,
    },

    /// Function argument count mismatch
    ArgumentCountMismatch {
        function: String,
        expected: usize,
        got: usize,
        location: SourceLocation,
    },

    /// Invalid pointer (invalid stack pointer, unknown pointer type, etc.)
    InvalidPointer {
        message: String,
        address: Option<u64>,
        location: SourceLocation,
    },

    /// Invalid stack frame depth
    InvalidFrameDepth { location: SourceLocation },

    /// Struct field not found
    MissingStructField {
        struct_name: String,
        field_name: String,
        location: SourceLocation,
    },

    /// Struct definition not found
    StructNotDefined {
        name: String,
        location: SourceLocation,
    },

    /// Unsupported operation or feature
    UnsupportedOperation {
        message: String,
        location: SourceLocation,
    },

    /// Invalid memory operation (heap read/write failure)
    InvalidMemoryOperation {
        message: String,
        location: SourceLocation,
    },

    /// Invalid string (too long, invalid UTF-8, etc.)
    InvalidString {
        message: String,
        location: SourceLocation,
    },

    /// Invalid malloc size
    InvalidMallocSize { size: i64, location: SourceLocation },

    /// The condition of an `assert` is false
    AssertionFailed {
        expression: String,
        location: SourceLocation,
    },

    /// History/snapshot operation failed
    HistoryOperationFailed {
        message: String,
        location: SourceLocation,
    },

    /// Internal execution signal: pauses the interpreter to request stdin input.
    ///
    /// **Not a real error.** This variant is returned by `builtin_scanf` when the
    /// stdin token queue is exhausted, then propagated up through the call stack and
    /// caught exclusively in [`crate::interpreter::engine::Interpreter::run`].
    /// It is never stored as `last_runtime_error` and never displayed to the user.
    ///
    /// Use [`RuntimeError::is_execution_signal`] to test for this at catch sites.
    #[doc(hidden)]
    ScanfNeedsInput { location: SourceLocation },

    /// Internal execution signal: `exit` ends the program from any depth.
    #[doc(hidden)]
    Exit { code: i32, location: SourceLocation },
}

impl RuntimeError {
    /// Returns `true` if this is an internal execution signal rather than a fatal error.
    ///
    /// Code that dispatches on `RuntimeError` should handle signals before handling
    /// fatal errors.
    #[inline]
    pub fn is_execution_signal(&self) -> bool {
        matches!(
            self,
            RuntimeError::ScanfNeedsInput { .. } | RuntimeError::Exit { .. }
        )
    }

    /// Returns the source location associated with this error, if any.
    ///
    /// Variants that describe program-wide conditions (e.g. `NoMainFunction`,
    /// `OutOfMemory`) have no associated location and return `None`.
    pub fn location(&self) -> Option<&SourceLocation> {
        match self {
            RuntimeError::UninitializedRead { location, .. } => Some(location),
            RuntimeError::NullDereference { location, .. } => Some(location),
            RuntimeError::BufferOverrun { location, .. } => Some(location),
            RuntimeError::ConstModification { location, .. } => Some(location),
            RuntimeError::IntegerOverflow { location, .. } => Some(location),
            RuntimeError::UseAfterFree { location, .. } => Some(location),
            RuntimeError::DoubleFree { location, .. } => Some(location),
            RuntimeError::InvalidFree { location, .. } => Some(location),
            RuntimeError::UndefinedFunction { location, .. } => Some(location),
            RuntimeError::UndefinedVariable { location, .. } => Some(location),
            RuntimeError::TypeError { location, .. } => Some(location),
            RuntimeError::InvalidPrintfFormat { location, .. } => {
                Some(location)
            }
            RuntimeError::NoStackFrame { location } => Some(location),
            RuntimeError::DivisionError { location, .. } => Some(location),
            RuntimeError::ArgumentCountMismatch { location, .. } => {
                Some(location)
            }
            RuntimeError::InvalidPointer { location, .. } => Some(location),
            RuntimeError::InvalidFrameDepth { location } => Some(location),
            RuntimeError::MissingStructField { location, .. } => Some(location),
            RuntimeError::StructNotDefined { location, .. } => Some(location),
            RuntimeError::UnsupportedOperation { location, .. } => {
                Some(location)
            }
            RuntimeError::InvalidMemoryOperation { location, .. } => {
                Some(location)
            }
            RuntimeError::InvalidString { location, .. } => Some(location),
            RuntimeError::InvalidMallocSize { location, .. } => Some(location),
            RuntimeError::HistoryOperationFailed { location, .. } => {
                Some(location)
            }
            RuntimeError::ScanfNeedsInput { location } => Some(location),
            RuntimeError::Exit { location, .. } => Some(location),
            RuntimeError::AssertionFailed { location, .. } => Some(location),
            RuntimeError::StackOverflow { location, .. } => Some(location),
            RuntimeError::OutOfMemory { .. } => None,
            RuntimeError::SnapshotLimitExceeded { .. } => None,
            RuntimeError::NoMainFunction => None,
        }
    }

    /// The addresses of the memory this error is about, if any.
    pub fn memory(&self) -> Option<Range<u64>> {
        let address = match self {
            RuntimeError::BufferOverrun { memory, .. } => {
                return memory.clone();
            }
            RuntimeError::UninitializedRead { address, .. }
            | RuntimeError::NullDereference { address, .. } => (*address)?,
            RuntimeError::UseAfterFree { address, .. }
            | RuntimeError::DoubleFree { address, .. }
            | RuntimeError::InvalidFree { address, .. } => *address,
            _ => return None,
        };
        Some(address..address + 1)
    }

    /// What went wrong, without the line. Kept short to fit the status bar.
    pub fn message(&self) -> String {
        match self {
            RuntimeError::UninitializedRead { var, .. } => {
                format!("Read from uninitialized variable '{}'", var)
            }
            RuntimeError::NullDereference { .. } => {
                "Null pointer dereference".to_string()
            }
            // Negative indexes are stored wrapped
            RuntimeError::BufferOverrun { index, size, .. } => format!(
                "Buffer overrun: index {}, size {}",
                *index as isize, size
            ),
            RuntimeError::ConstModification { var, .. } => {
                format!("Attempted to modify const variable '{}'", var)
            }
            RuntimeError::IntegerOverflow { operation, .. } => {
                format!("Integer overflow in operation: {}", operation)
            }
            RuntimeError::OutOfMemory { requested, limit } => format!(
                "Out of memory: requested {} bytes, limit is {}",
                requested, limit
            ),
            RuntimeError::SnapshotLimitExceeded { .. } => {
                "Snapshot memory limit exceeded (infinite loop?)".to_string()
            }
            RuntimeError::UseAfterFree { address, .. } => {
                format!("Use-after-free: address 0x{:x}", address)
            }
            RuntimeError::DoubleFree { address, .. } => {
                format!("Double free: address 0x{:x}", address)
            }
            RuntimeError::InvalidFree { address, .. } => {
                format!("Invalid free: address 0x{:x}", address)
            }
            RuntimeError::UndefinedFunction { name, .. } => {
                format!("Undefined function '{}'", name)
            }
            RuntimeError::UndefinedVariable { name, .. } => {
                format!("Undefined variable '{}'", name)
            }
            RuntimeError::TypeError { expected, got, .. } => {
                format!("Type error: expected {}, got {}", expected, got)
            }
            RuntimeError::InvalidPrintfFormat { message, .. } => {
                format!("Invalid printf format: {}", message)
            }
            RuntimeError::NoStackFrame { .. } => {
                "No stack frame available".to_string()
            }
            RuntimeError::NoMainFunction => {
                "No main() function found".to_string()
            }
            RuntimeError::DivisionError { operation, .. } => operation.clone(),
            RuntimeError::ArgumentCountMismatch {
                function,
                expected,
                got,
                ..
            } => format!(
                "Function '{}' expects {} argument{}, got {}",
                function,
                expected,
                if *expected == 1 { "" } else { "s" },
                got
            ),
            RuntimeError::InvalidPointer {
                message,
                address: Some(address),
                ..
            } => format!("Invalid pointer 0x{:x}: {}", address, message),
            RuntimeError::InvalidPointer { message, .. } => {
                format!("Invalid pointer: {}", message)
            }
            RuntimeError::InvalidFrameDepth { .. } => {
                "Invalid stack frame depth".to_string()
            }
            RuntimeError::MissingStructField {
                struct_name,
                field_name,
                ..
            } => {
                format!("'{}' has no field '{}'", struct_name, field_name)
            }
            RuntimeError::StructNotDefined { name, .. } => {
                format!("Struct '{}' is not defined", name)
            }
            RuntimeError::UnsupportedOperation { message, .. } => {
                format!("Unsupported operation: {}", message)
            }
            RuntimeError::InvalidMemoryOperation { message, .. }
            | RuntimeError::HistoryOperationFailed { message, .. } => {
                message.clone()
            }
            RuntimeError::InvalidString { message, .. } => {
                format!("Invalid string: {}", message)
            }
            RuntimeError::InvalidMallocSize { size, .. } => {
                format!("Invalid malloc size: {}", size)
            }
            RuntimeError::ScanfNeedsInput { .. } => {
                "scanf needs input".to_string()
            }
            RuntimeError::Exit { code, .. } => format!("exit({})", code),
            RuntimeError::AssertionFailed { expression, .. } => {
                format!("Assertion failed: {}", expression)
            }
            RuntimeError::StackOverflow { limit, .. } => format!(
                "Stack overflow: over {} calls deep (endless recursion?)",
                limit
            ),
        }
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message())?;
        match self.location() {
            Some(location) => write!(f, " at line {}", location.line),
            None => Ok(()),
        }
    }
}

impl std::error::Error for RuntimeError {}

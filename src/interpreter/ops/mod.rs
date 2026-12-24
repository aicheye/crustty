//! Operator implementations for the interpreter.
//!
//! Each submodule adds methods to [`crate::interpreter::engine::Interpreter`] via
//! `impl Interpreter` blocks, grouped by the class of operation:
//!
//! | Submodule    | Responsibility |
//! |-------------|----------------|
//! | [`binary`]  | Arithmetic, comparison, bitwise, and compound-assignment operators |
//! | [`unary`]   | Unary negation, logical NOT, bitwise NOT, pre/post increment/decrement |
//! | [`place`]   | Resolving, reading, and writing lvalues on the stack and heap |
//!
//! All methods are `pub(crate)` — they are implementation details of the interpreter
//! and are not part of the public library API.

pub mod binary;
pub mod place;
pub mod unary;

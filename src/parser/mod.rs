//! C source code parser
//!
//! This module transforms C source text into an Abstract Syntax Tree (AST):
//! - [`lexer`][]: Tokenization (source text → tokens)
//! - `macros`: Expansion of `#define` macros
//! - [`parse`][]: Main parser coordinator (tokens → AST)
//! - `declarations`: Declaration parsing (structs, functions, types)
//! - `statements`: Statement parsing (if, while, for, switch, etc.)
//! - `expressions`: Expression parsing (operators, precedence)
//! - [`ast`][]: AST node definitions
//!
//! # Supported C Subset
//!
//! The parser supports a pedagogical subset of C:
//! - Types: `int`, `char`, `void`, structs, enums, typedefs, pointers, arrays
//! - Statements: declarations, assignments, control flow (`if`, `while`, `for`, `switch`)
//! - Expressions: arithmetic, logical, bitwise, ternary, function calls
//! - Preprocessor: `#define` and `#undef`; other directives are skipped
//! - No unions or function pointers
//!
//! # Parser Implementation
//!
//! Hand-written recursive descent parser with precedence climbing for binary operators.
//! No external parser generator dependencies.

pub mod ast;
pub mod lexer;
mod macros;
pub mod parse;

// Parser implementation modules (not publicly exposed)
mod declarations;
mod expressions;
mod statements;
mod symbols;

pub(crate) use declarations::const_eval;

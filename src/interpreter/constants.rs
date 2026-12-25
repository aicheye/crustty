//! Address-space constants for the simulated C memory model.
//!
//! CRusTTY maps C stack and heap variables to distinct, non-overlapping address
//! ranges so that the TUI can distinguish them at a glance and pointer arithmetic
//! can be validated cheaply.
//!
//! | Region | Base address  | Direction |
//! |--------|---------------|-----------|
//! | Stack  | `0x0000_0004` | grows up (addresses are never reused) |
//! | Functions | `0x7000_0000` | grows up (one address per function) |
//! | Heap   | `0x7fff_0000` | grows up (gaps between blocks) |

/// Starting address for heap allocations.
///
/// Heap block addresses start here and grow upward. The large base value keeps
/// heap and stack address ranges visually distinct in the UI and prevents
/// accidental overlap for programs that don't allocate excessively.
pub const HEAP_ADDRESS_START: u64 = 0x7fff_0000;

/// Address of the first function that a pointer is made to. Each function has
/// an address, but nothing can be read there.
pub const FUNCTION_ADDRESS_START: u64 = 0x7000_0000;

/// Minimum unallocated space after each heap block, and the block alignment.
pub const HEAP_BLOCK_GAP: u64 = 16;

/// Unallocated space after each stack variable, and the variable alignment.
///
/// The gap means `&arr[n]` (one past the end) is never another variable's address.
pub const STACK_VAR_GAP: u64 = 4;

/// Largest single variable, in bytes. Matches a typical 8 MB C stack.
pub const MAX_VARIABLE_SIZE: usize = 8 * 1024 * 1024;

/// Name of the stack frame that holds global variables.
pub const GLOBALS_FRAME: &str = "<globals>";

/// Starting address for stack variable addresses.
///
/// Stack frame variables are assigned addresses beginning at this value, with
/// each new variable bumping the counter upward within its frame.
pub const STACK_ADDRESS_START: u64 = 0x0000_0004;

/// Maximum number of simultaneously active call frames.
///
/// Unbounded recursion in a user program would otherwise grow the interpreter's
/// snapshot history until it either exhausts the snapshot budget after a long
/// delay or overflows the host's native stack. Capping the logical call depth
/// lets us surface a clean [`crate::interpreter::errors::RuntimeError::StackOverflow`]
/// instead. The limit is far deeper than any pedagogical example needs while
/// staying well below the host stack's true capacity.
pub const MAX_CALL_DEPTH: usize = 1000;

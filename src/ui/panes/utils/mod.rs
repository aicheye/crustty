//! Shared rendering utilities used by the TUI panes.
//!
//! Re-exports everything from four focused submodules so that pane code can write
//! `use crate::ui::panes::utils::*` and access all helpers from a single namespace.
//!
//! | Submodule      | Contents |
//! |----------------|----------|
//! | [`formatting`] | Value/address formatting helpers (hex, decimal, type labels) |
//! | [`memory`]     | Helpers for reading and presenting stack/heap memory data |
//! | [`rendering`]  | Rows for typed values |
//! | [`rows`]       | Scrolling lists that build only the visible rows |

pub mod formatting;
pub mod memory;
pub mod rendering;
pub mod rows;

pub(crate) use formatting::*;
pub(crate) use memory::*;
pub(crate) use rendering::*;
pub use rows::ScrollState;
pub(crate) use rows::{render_rows, Rows};

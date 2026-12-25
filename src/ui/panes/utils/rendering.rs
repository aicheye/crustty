//! Rows that show a typed value, shared by the panes.

use super::formatting::format_value_styled;
use super::memory::calculate_field_offsets;
use super::rows::Rows;
use crate::memory::{sizeof_type, value::Value};
use crate::parser::ast::{display_name, BaseType, StructDef, Type};
use crate::ui::theme::DEFAULT_THEME;
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use std::collections::HashMap;
use std::fmt;
use std::hash::BuildHasher;
use std::ops::Range;

pub(crate) struct RenderCtx<'s, S: BuildHasher> {
    pub struct_defs: &'s HashMap<String, StructDef, S>,
    /// Functions that pointers point to
    pub functions: &'s [String],
    pub content_width: usize,
    pub error_memory: Option<Range<u64>>,
}

/// What a value is called in its row.
#[derive(Clone, Copy)]
pub(crate) enum Label<'s> {
    Variable(&'s str),
    Field(&'s str),
    /// First and last index, which are the same for a single element
    Index(usize, usize),
}

impl fmt::Display for Label<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Label::Variable(name) => write!(f, "{}", display_name(name)),
            Label::Field(name) => write!(f, ".{}", name),
            Label::Index(first, last) if first == last => {
                write!(f, "[{}]", first)
            }
            Label::Index(first, last) => write!(f, "[{}..{}]", first, last),
        }
    }
}

/// A line with `right` aligned to the right edge.
pub(crate) fn aligned_line(
    mut left: Vec<Span<'static>>,
    right: Span<'static>,
    width: usize,
) -> Line<'static> {
    let used: usize = left.iter().map(Span::width).sum();
    let padding = width.saturating_sub(used + right.width());
    left.push(Span::raw(" ".repeat(padding)));
    left.push(right);
    Line::from(left)
}

/// Whether an error is about the row of the value at `range`. `is_leaf` means
/// the value has no rows of its own for its parts.
pub(crate) fn is_error(
    range: Range<u64>,
    is_leaf: bool,
    error: Option<&Range<u64>>,
) -> bool {
    error.is_some_and(|error| {
        let holds = range.start <= error.start && error.end <= range.end;
        range == *error || (is_leaf && holds)
    })
}

/// The array element that holds the start of `error`, if it is after `start`.
pub(crate) fn error_index(
    start: u64,
    element_size: usize,
    error: Option<&Range<u64>>,
) -> Option<usize> {
    let offset = error?.start.checked_sub(start)?;
    offset.checked_div(element_size as u64).map(|i| i as usize)
}

/// Draw a line like the source line of an error if `is_error`.
pub(crate) fn error_line(
    mut line: Line<'static>,
    is_error: bool,
) -> Line<'static> {
    if is_error {
        for span in &mut line.spans {
            span.style = Style::default()
                .bg(DEFAULT_THEME.error)
                .fg(DEFAULT_THEME.inverse_fg)
                .add_modifier(Modifier::BOLD);
        }
    }
    line
}

/// Where a value is and how to present it.
#[derive(Clone, Copy)]
pub(crate) struct Entry<'s> {
    pub label: Label<'s>,
    pub address: u64,
    pub ty: &'s Type,
    /// Text after the value, such as ` [partial]`
    pub note: &'static str,
    pub indent: usize,
}

/// Add the rows of a value: one line, then a line for each element or field.
///
/// Pointers are shown as addresses and never followed, so a cyclic list is
/// drawn in finite space.
pub(crate) fn add_value<S: BuildHasher>(
    rows: &mut Rows,
    entry: Entry,
    value: &Value,
    ctx: &RenderCtx<S>,
) {
    let fg = Style::default().fg(DEFAULT_THEME.fg);
    let is_leaf = !matches!(value, Value::Array(_) | Value::Struct(_));
    let error = ctx.error_memory.as_ref();
    let is_error = error.is_some() && {
        let size = sizeof_type(entry.ty, ctx.struct_defs) as u64;
        is_error(entry.address..entry.address + size, is_leaf, error)
    };
    if is_error {
        rows.mark();
    }
    rows.push(|| {
        let mut spans = vec![
            Span::styled(
                format!("0x{:08x} ", entry.address),
                Style::default().fg(DEFAULT_THEME.comment),
            ),
            Span::raw("  ".repeat(entry.indent)),
            Span::styled(format!("{} ", entry.label), fg),
            Span::styled(": ", fg),
        ];
        if is_leaf {
            spans.extend(format_value_styled(value, ctx.functions));
        }
        spans.push(Span::styled(
            entry.note,
            Style::default().fg(DEFAULT_THEME.error),
        ));
        let type_name = Span::styled(
            entry.ty.to_string(),
            Style::default().fg(DEFAULT_THEME.type_name),
        );
        let line = aligned_line(spans, type_name, ctx.content_width);
        error_line(line, is_error)
    });

    match value {
        Value::Array(elements) if !entry.ty.array_dims.is_empty() => {
            let ty = entry.ty.element_type();
            let size = sizeof_type(&ty, ctx.struct_defs);
            let focus =
                error_index(entry.address, size, error).filter(|_| !is_error);
            let is_flat = !ty.is_array() && !ty.is_struct();
            let is_same = |i: usize| elements[i] == elements[i + 1];
            let add = |rows: &mut Rows, range: Range<usize>| {
                let element = Entry {
                    label: Label::Index(range.start, range.end - 1),
                    address: entry.address + (range.start * size) as u64,
                    ty: &ty,
                    note: "",
                    indent: entry.indent + 1,
                };
                add_value(rows, element, &elements[range.start], ctx);
            };
            rows.repeat_runs(elements.len(), focus, is_flat, is_same, add);
        }
        Value::Struct(fields) => {
            let BaseType::Struct(name) = &entry.ty.base else {
                return;
            };
            let Some(def) = ctx.struct_defs.get(name) else {
                return;
            };
            // Declaration order, which is also address order
            for (name, offset, _, ty) in
                calculate_field_offsets(def, ctx.struct_defs)
            {
                let Some(value) = fields.get(&name) else {
                    continue;
                };
                let field = Entry {
                    label: Label::Field(&name),
                    address: entry.address + offset as u64,
                    ty: &ty,
                    note: "",
                    indent: entry.indent + 1,
                };
                add_value(rows, field, value, ctx);
            }
        }
        _ => {}
    }
}

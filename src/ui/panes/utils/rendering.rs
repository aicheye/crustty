//! Rows that show a typed value, shared by the panes.

use super::formatting::format_value_styled;
use super::memory::calculate_field_offsets;
use super::rows::Rows;
use crate::memory::{sizeof_type, value::Value};
use crate::parser::ast::{BaseType, StructDef, Type};
use crate::ui::theme::DEFAULT_THEME;
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use std::collections::HashMap;
use std::fmt;
use std::hash::BuildHasher;

pub(crate) struct RenderCtx<'s, S: BuildHasher> {
    pub struct_defs: &'s HashMap<String, StructDef, S>,
    pub content_width: usize,
    pub error_address: Option<u64>,
}

/// What a value is called in its row.
#[derive(Clone, Copy)]
pub(crate) enum Label<'s> {
    Variable(&'s str),
    Field(&'s str),
    Index(usize),
}

impl fmt::Display for Label<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Label::Variable(name) => write!(f, "{}", name),
            Label::Field(name) => write!(f, ".{}", name),
            Label::Index(index) => write!(f, "[{}]", index),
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

/// Style of an address, which is red if it is the one an error is about.
pub(crate) fn address_style(address: u64, error: Option<u64>) -> Style {
    if error == Some(address) {
        Style::default()
            .fg(DEFAULT_THEME.error)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(DEFAULT_THEME.comment)
    }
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
    rows.push(|| {
        let mut spans = vec![
            Span::styled(
                format!("0x{:08x} ", entry.address),
                address_style(entry.address, ctx.error_address),
            ),
            Span::raw("  ".repeat(entry.indent)),
            Span::styled(format!("{} ", entry.label), fg),
            Span::styled(": ", fg),
        ];
        if !matches!(value, Value::Array(_) | Value::Struct(_)) {
            spans.extend(format_value_styled(value, ctx.struct_defs, 0));
        }
        spans.push(Span::styled(
            entry.note,
            Style::default().fg(DEFAULT_THEME.error),
        ));
        let type_name = Span::styled(
            entry.ty.to_string(),
            Style::default().fg(DEFAULT_THEME.type_name),
        );
        aligned_line(spans, type_name, ctx.content_width)
    });

    match value {
        Value::Array(elements) if !entry.ty.array_dims.is_empty() => {
            let ty = entry.ty.element_type();
            let size = sizeof_type(&ty, ctx.struct_defs) as u64;
            rows.repeat(elements.len(), |rows, index| {
                let element = Entry {
                    label: Label::Index(index),
                    address: entry.address + index as u64 * size,
                    ty: &ty,
                    note: "",
                    indent: entry.indent + 1,
                };
                add_value(rows, element, &elements[index], ctx);
            });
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
                calculate_field_offsets(&def.fields, ctx.struct_defs)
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

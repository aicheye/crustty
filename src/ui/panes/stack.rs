//! Stack pane rendering with local variables and call frames
//!
//! This module renders the stack pane, displaying the call stack with
//! function frames and their local variables.
//!
//! # Features
//!
//! - Call stack visualization with function names and parameters
//! - Local variable display with types, values, and memory addresses
//! - Nested structure and array rendering
//! - Scroll support for large stacks
//! - Type annotations for complex data types
//!
//! # Layout
//!
//! Each stack frame is displayed hierarchically:
//! - Function name and parameter list
//! - Local variables with addresses and values
//! - Nested structures and arrays with indentation

use super::utils::{
    add_value, aligned_line, format_value_styled, render_rows, Entry, Label,
    RenderCtx, Rows, ScrollState,
};
use crate::interpreter::constants::GLOBALS_FRAME;
use crate::interpreter::engine::FunctionDef;
use crate::memory::{
    stack::{InitState, LocalVar, Stack},
    value::Value,
};
use crate::parser::ast::{display_name, StructDef};
use crate::ui::theme::DEFAULT_THEME;
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::ListItem,
    Frame,
};
use std::collections::HashMap;
use std::hash::BuildHasher;
use std::ops::Range;
use std::sync::Arc;

/// Data needed to render the stack pane
pub struct StackRenderData<'a, S: BuildHasher, T: BuildHasher> {
    pub stack: &'a Stack,
    pub struct_defs: &'a HashMap<String, StructDef, S>,
    /// Functions that pointers point to
    pub functions: &'a [String],
    pub source_code: &'a str,
    pub return_value: Option<&'a Value>,
    pub function_defs: &'a HashMap<String, Arc<FunctionDef>, T>,
    pub error_memory: Option<Range<u64>>,
    pub is_focused: bool,
    pub scroll_state: &'a mut ScrollState,
}

/// Render the stack pane
pub fn render_stack_pane<S: BuildHasher, T: BuildHasher>(
    frame: &mut Frame,
    area: Rect,
    data: StackRenderData<S, T>,
) {
    let width = area.width.saturating_sub(2) as usize; // borders
    let ctx = RenderCtx {
        struct_defs: data.struct_defs,
        functions: data.functions,
        content_width: width,
        error_memory: data.error_memory,
    };
    let frames = data.stack.frames();

    // The call that created each frame, wrapped to the pane
    let source: Vec<&str> = data.source_code.lines().collect();
    let calls: Vec<Vec<Line>> = frames
        .iter()
        .enumerate()
        .map(|(depth, frame)| match (&frame.return_location, depth) {
            (Some(location), 1..) => {
                let line = location.line.saturating_sub(1);
                let text = source.get(line).map_or("???", |line| line.trim());
                let caller = &frames[depth - 1].function_name;
                call_lines(depth - 1, caller, text, width)
            }
            _ => Vec::new(),
        })
        .collect();

    render_rows(
        frame,
        area,
        "Call Stack",
        data.is_focused,
        data.scroll_state,
        |rows| {
            if frames.is_empty() {
                rows.push(|| {
                    ListItem::new("(empty)")
                        .style(Style::default().fg(DEFAULT_THEME.comment))
                });
            }
            for (depth, stack_frame) in frames.iter().enumerate() {
                let name = &stack_frame.function_name;
                if depth > 0 {
                    rows.push(|| "");
                }
                rows.push(|| frame_header(depth, name));

                // The complete call chain from main to this frame
                for line in calls[..=depth].iter().flatten() {
                    rows.push(|| line.clone());
                }

                if depth == frames.len() - 1 {
                    if let Some(value) = data.return_value {
                        let ty = data
                            .function_defs
                            .get(name)
                            .map_or("?".to_string(), |function| {
                                function.return_type.to_string()
                            });
                        rows.push(|| return_line(value, ty, &ctx));
                    }
                }

                // In declaration order
                for name in &stack_frame.insertion_order {
                    if let Some(var) = stack_frame.locals.get(name) {
                        add_variable(rows, name, var, &ctx);
                    }
                }
            }
        },
    );
}

fn add_variable<S: BuildHasher>(
    rows: &mut Rows,
    name: &str,
    var: &LocalVar,
    ctx: &RenderCtx<S>,
) {
    let note = match &var.init_state {
        // The value already says so
        _ if var.value == Value::Uninitialized => "",
        InitState::Initialized => "",
        InitState::Uninitialized => " [uninit]",
        InitState::PartiallyInitialized(_) => " [partial]",
    };
    let entry = Entry {
        label: Label::Variable(name),
        address: var.address,
        ty: &var.var_type,
        note,
        indent: 0,
    };
    add_value(rows, entry, &var.value, ctx);
}

fn frame_header(depth: usize, function: &str) -> Line<'static> {
    let comment = Style::default().fg(DEFAULT_THEME.comment);
    let name = if function == GLOBALS_FRAME {
        "globals".to_string()
    } else {
        format!("{}()", display_name(function))
    };
    Line::from(vec![
        Span::styled("▸ ", Style::default().fg(DEFAULT_THEME.secondary)),
        Span::styled(format!("Frame {} ", depth), comment),
        Span::styled("│ ", comment),
        Span::styled(
            name,
            Style::default()
                .fg(DEFAULT_THEME.function)
                .add_modifier(Modifier::BOLD),
        ),
    ])
}

/// `↪ [N] caller() → call`, wrapped to `width`.
fn call_lines(
    depth: usize,
    caller: &str,
    call: &str,
    width: usize,
) -> Vec<Line<'static>> {
    const INDENT: &str = "    ";
    let comment = Style::default().fg(DEFAULT_THEME.comment);
    let mut spans = vec![
        Span::styled(format!("  ↪ [{}] ", depth), comment),
        Span::styled(
            format!("{}()", display_name(caller)),
            Style::default().fg(DEFAULT_THEME.muted_function),
        ),
        Span::styled(" → ", comment),
    ];
    let used: usize = spans.iter().map(Span::width).sum();
    let (first, mut rest) =
        split_at_char_boundary(call, width.saturating_sub(used));
    spans.push(Span::styled(first.to_string(), comment));

    let mut lines = vec![Line::from(spans)];
    while !rest.is_empty() {
        let (part, next) =
            split_at_char_boundary(rest, width.saturating_sub(INDENT.len()));
        lines.push(Line::from(vec![
            Span::raw(INDENT),
            Span::styled(part.to_string(), comment),
        ]));
        rest = next;
    }
    lines
}

fn return_line<S: BuildHasher>(
    value: &Value,
    type_name: String,
    ctx: &RenderCtx<S>,
) -> Line<'static> {
    let style = Style::default().fg(DEFAULT_THEME.return_value);
    let mut spans = vec![
        Span::styled("     ↖ return ", style.add_modifier(Modifier::BOLD)),
        Span::styled(": ", style),
    ];
    spans.extend(format_value_styled(value, ctx.functions).into_iter().map(
        |span| {
            let style = span.style.fg(DEFAULT_THEME.return_value);
            Span::styled(span.content, style)
        },
    ));
    let type_name =
        Span::styled(type_name, Style::default().fg(DEFAULT_THEME.type_name));
    aligned_line(spans, type_name, ctx.content_width)
}

/// Split a string at a character boundary, ensuring we don't cut in the middle of a char
fn split_at_char_boundary(s: &str, max_chars: usize) -> (&str, &str) {
    if s.len() <= max_chars {
        return (s, "");
    }

    // Find the last valid char boundary at or before max_chars
    let mut end = max_chars.min(s.len());
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }

    if end == 0 {
        // Edge case: first char is wider than max_chars, just take it
        let first_char_end =
            s.char_indices().nth(1).map(|(i, _)| i).unwrap_or(s.len());
        (&s[..first_char_end], &s[first_char_end..])
    } else {
        (&s[..end], &s[end..])
    }
}

use crate::interpreter::engine::function_at;
use crate::memory::value::Value;
use crate::ui::theme::DEFAULT_THEME;
use ratatui::{
    style::{Modifier, Style},
    text::Span,
};

/// Elements of an array shown when it has only one row
pub(crate) const SHOWN_ELEMENTS: usize = 3;

/// Format a value with styled spans. `functions` gives the names of functions
/// that pointers point to.
pub(crate) fn format_value_styled(
    value: &Value,
    functions: &[String],
) -> Vec<Span<'static>> {
    let color = match value {
        Value::Char(_) => DEFAULT_THEME.string,
        Value::Pointer(addr) if *addr != 0 => DEFAULT_THEME.secondary,
        Value::Struct(_) => DEFAULT_THEME.comment,
        Value::Array(_) => DEFAULT_THEME.fg,
        Value::Uninitialized => DEFAULT_THEME.error,
        _ => DEFAULT_THEME.number,
    };
    let mut style = Style::default().fg(color);
    if *value == Value::Uninitialized {
        style = style.add_modifier(Modifier::DIM);
    }
    vec![Span::styled(format_value(value, functions), style)]
}

/// A value on one line.
pub(crate) fn format_value(value: &Value, functions: &[String]) -> String {
    match value {
        Value::Bool(b) => b.to_string(),
        Value::Char(c) => {
            let byte = *c as u8;
            if byte.is_ascii_graphic() || byte == b' ' {
                format!("'{}'", byte as char)
            } else {
                format!("'\\x{:02x}'", byte)
            }
        }
        Value::Float(x) => format!("{:?}", x),
        Value::Double(x) => format!("{:?}", x),
        Value::Pointer(0) | Value::Null => "NULL".to_string(),
        Value::Pointer(addr) => match function_at(functions, *addr) {
            Some(name) => {
                format!("{}()", crate::parser::ast::display_name(name))
            }
            None => format!("0x{:08x}", addr),
        },
        Value::Struct(_) => "{ struct }".to_string(),
        Value::Array(elements) => {
            let mut items: Vec<_> = elements
                .iter()
                .take(SHOWN_ELEMENTS)
                .map(|value| format_value(value, functions))
                .collect();
            if elements.len() > SHOWN_ELEMENTS {
                items.push("...".to_string());
            }
            format!("[{}]", items.join(", "))
        }
        Value::Uninitialized => "[uninit]".to_string(),
        value => value.as_integer().unwrap_or(0).to_string(),
    }
}

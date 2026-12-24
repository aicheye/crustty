//! Status bar rendering with keybindings and state indicators

use crate::ui::app::ErrorState;
use crate::ui::theme::DEFAULT_THEME;
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

/// Data needed to render the status bar
pub struct StatusRenderData<'a> {
    pub message: &'a str,
    pub current_step: usize,
    pub total_steps: Option<usize>,
    pub error_state: Option<&'a ErrorState>,
    pub is_playing: bool,
    pub is_scanf_input: bool,
}

/// Render the status bar at the bottom.
///
/// `total_steps` is `None` when execution is paused at a scanf (total unknown).
pub fn render_status_bar(
    frame: &mut Frame,
    area: Rect,
    data: StatusRenderData,
) {
    // Left side: Step info and status
    let step_text = if data.error_state.is_some() {
        format!(" Step {}/? ", data.current_step + 1)
    } else if let Some(total) = data.total_steps {
        format!(" Step {}/{} ", data.current_step + 1, total)
    } else {
        // paused at scanf — total is unknown
        format!(" Step {}/? ", data.current_step + 1)
    };

    let left_spans = vec![
        Span::styled(
            step_text,
            Style::default()
                .bg(if data.error_state.is_some() {
                    DEFAULT_THEME.error
                } else if data.is_scanf_input {
                    DEFAULT_THEME.secondary
                } else {
                    DEFAULT_THEME.primary
                })
                .fg(DEFAULT_THEME.inverse_fg)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            " | ",
            Style::default()
                .bg(DEFAULT_THEME.current_line_bg)
                .fg(DEFAULT_THEME.comment),
        ),
        Span::styled(
            format!(" {} ", data.message),
            Style::default().bg(DEFAULT_THEME.current_line_bg).fg(
                if data.error_state.is_some() {
                    DEFAULT_THEME.error
                } else {
                    DEFAULT_THEME.fg
                },
            ),
        ),
    ];

    let bar_style = Style::default().bg(DEFAULT_THEME.current_line_bg);
    let left = Line::from(left_spans);
    let hints = key_hints(data.error_state);
    let badge = state_badge(&data);

    // The hints do not depend on playing or the step, so they do not move
    let hints_width = (hints.width() as u16).min(area.width / 2);
    let [left_area, hints_area] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(hints_width),
    ])
    .areas(area);

    // The message also gives the state, so it wins when space is short
    let free = (left_area.width as usize).saturating_sub(left.width());
    let badge = badge.filter(|badge| badge.width() < free);
    frame.render_widget(Paragraph::new(left).style(bar_style), left_area);
    if let Some(badge) = badge {
        let width = badge.width() as u16;
        let badge_area = Rect {
            x: left_area.right() - width - 1,
            width,
            ..left_area
        };
        frame.render_widget(badge, badge_area);
    }
    frame.render_widget(Paragraph::new(hints).style(bar_style), hints_area);
}

/// The keys and what they do. After an error, only the ones that still work, to
/// leave room for the message.
fn key_hints(error: Option<&ErrorState>) -> Line<'static> {
    let key_style = Style::default()
        .bg(DEFAULT_THEME.fg)
        .fg(DEFAULT_THEME.inverse_fg)
        .add_modifier(Modifier::BOLD);
    let desc_style = Style::default().fg(DEFAULT_THEME.fg);
    let sep_style = Style::default().fg(DEFAULT_THEME.comment);

    let hints: &[(&str, &str)] = match error {
        None => &[
            (" ←/→ ", " step "),
            (" s ", " step over "),
            (" space ", " play "),
            (" ↵/⌫ ", " end/start "),
            (" q ", " quit "),
        ],
        Some(ErrorState::RuntimeError(_)) => {
            &[(" ← ", " back "), (" ⌫ ", " start "), (" q ", " quit ")]
        }
        Some(ErrorState::ParseError { .. }) => &[(" q ", " quit ")],
    };

    let mut spans = Vec::new();
    for &(key, action) in hints {
        if !spans.is_empty() {
            spans.push(Span::styled("│", sep_style));
        }
        spans.push(Span::styled(key, key_style));
        spans.push(Span::styled(action, desc_style));
    }
    Line::from(spans)
}

/// Whether the program is playing, waiting for input, or at either end.
fn state_badge(data: &StatusRenderData) -> Option<Span<'static>> {
    let is_at_end = data
        .total_steps
        .is_some_and(|total| data.current_step + 1 >= total);

    let (text, color) = if data.error_state.is_some() {
        return None;
    } else if data.is_scanf_input {
        (" ⌨ INPUT ", DEFAULT_THEME.secondary)
    } else if data.is_playing {
        (" ▶ PLAYING ", DEFAULT_THEME.secondary)
    } else if is_at_end {
        (" END ", DEFAULT_THEME.error)
    } else if data.current_step == 0 {
        (" START ", DEFAULT_THEME.success)
    } else {
        return None;
    };
    let style = Style::default()
        .bg(color)
        .fg(DEFAULT_THEME.inverse_fg)
        .add_modifier(Modifier::BOLD);
    Some(Span::styled(text, style))
}

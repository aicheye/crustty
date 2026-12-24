//! Scrolling lists that build only the rows on screen.
//!
//! A pane describes its content once as a function over [`Rows`]. The function
//! runs twice per frame: first to count the rows, then to build the visible
//! ones. [`Rows::repeat`] skips over array elements that are off screen, so a
//! frame costs the same for 10 elements and for 10 million.

use crate::ui::theme::DEFAULT_THEME;
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    widgets::{Block, Borders, List, ListItem},
    Frame,
};
use std::ops::Range;

/// Scroll position of a pane.
#[derive(Debug, Default)]
pub struct ScrollState {
    /// First visible row
    pub offset: usize,
    /// Rows in the last frame, to notice when the content grows
    pub prev_item_count: usize,
    /// Rows that fit in the pane
    pub page: usize,
    /// Marked row in the last frame, to scroll to a new one once
    marked: Option<usize>,
}

impl ScrollState {
    /// Fit the position to the content. New content scrolls into view at the
    /// bottom, and so does a newly marked row. Otherwise the position chosen by
    /// the user is kept.
    fn update(&mut self, total: usize, visible: usize, marked: Option<usize>) {
        let max_offset = total.saturating_sub(visible);
        if total > self.prev_item_count {
            self.offset = max_offset;
        }
        let is_visible =
            |row| (self.offset..self.offset + visible).contains(&row);
        if let Some(row) = marked.filter(|&row| !is_visible(row)) {
            if marked != self.marked {
                self.offset = row.saturating_sub(visible / 2);
            }
        }
        self.marked = marked;
        self.offset = self.offset.min(max_offset);
        self.prev_item_count = total;
        self.page = visible;
    }
}

/// Collects the rows of a pane that fall inside a window.
pub(crate) struct Rows<'a> {
    window: Range<usize>,
    next: usize,
    marked: Option<usize>,
    items: Vec<ListItem<'a>>,
}

impl<'a> Rows<'a> {
    fn new(window: Range<usize>) -> Self {
        Rows {
            window,
            next: 0,
            marked: None,
            items: Vec::new(),
        }
    }

    /// Add one row. `build` runs only if the row is visible.
    pub fn push<T: Into<ListItem<'a>>>(&mut self, build: impl FnOnce() -> T) {
        if self.window.contains(&self.next) {
            self.items.push(build().into());
        }
        self.next += 1;
    }

    /// Mark the next row as the one to scroll to. The first mark counts.
    pub fn mark(&mut self) {
        self.marked.get_or_insert(self.next);
    }

    /// Add `count` elements with `add(rows, index)`. Every element must have
    /// the same number of rows. `focus` is the element that may have a mark.
    pub fn repeat(
        &mut self,
        count: usize,
        focus: Option<usize>,
        mut add: impl FnMut(&mut Self, usize),
    ) {
        if count == 0 {
            return;
        }
        let mut counter = Rows::new(0..0);
        add(&mut counter, 0);
        let size = counter.next;
        let start = self.next;
        if let Some(index) = focus.filter(|&index| index < count) {
            if index > 0 {
                counter = Rows::new(0..0);
                add(&mut counter, index);
            }
            if let Some(row) = counter.marked {
                self.marked.get_or_insert(start + index * size + row);
            }
        }
        let hidden = self.window.start.saturating_sub(start);
        if let Some(first) = hidden.checked_div(size) {
            let end = self.window.end.saturating_sub(start).div_ceil(size);
            for index in first..end.min(count) {
                self.next = start + index * size;
                add(self, index);
            }
        }
        self.next = start + count * size;
    }
}

/// Draw a bordered, scrollable pane whose rows are added by `content`.
pub(crate) fn render_rows<'a>(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    is_focused: bool,
    scroll: &mut ScrollState,
    content: impl Fn(&mut Rows<'a>),
) {
    let visible = area.height.saturating_sub(2).max(1) as usize;
    let mut counter = Rows::new(0..0);
    content(&mut counter);
    let total = counter.next;
    scroll.update(total, visible, counter.marked);

    let end = scroll.offset + visible;
    let mut rows = Rows::new(scroll.offset..end);
    content(&mut rows);

    let title = if total > visible {
        format!(" {} {}-{} of {} ", title, scroll.offset + 1, end, total)
    } else {
        format!(" {} ", title)
    };
    let border_style = if is_focused {
        Style::default()
            .fg(DEFAULT_THEME.border_focused)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(DEFAULT_THEME.border_normal)
    };
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(border_style);
    frame.render_widget(List::new(rows.items).block(block), area);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows built for a window, and how often `build` ran.
    fn build(window: Range<usize>, count: usize) -> (Vec<String>, usize) {
        let mut names = Vec::new();
        let mut rows = Rows::new(window);
        rows.push(|| {
            names.push("header".to_string());
            ""
        });
        rows.repeat(count, None, |rows, i| {
            rows.push(|| {
                names.push(format!("{i}a"));
                ""
            });
            rows.push(|| {
                names.push(format!("{i}b"));
                ""
            });
        });
        let total = rows.next;
        (names, total)
    }

    #[test]
    fn only_visible_rows_are_built() {
        let huge = 1_000_000_000;
        assert_eq!(build(0..3, huge).0, ["header", "0a", "0b"]);
        assert_eq!(build(4..7, huge).0, ["1b", "2a", "2b"]);
        assert_eq!(build(4..7, 2).0, ["1b"]);
        assert_eq!(build(0..0, huge), (Vec::new(), 2 * huge + 1));
        assert_eq!(build(0..9, 0), (vec!["header".to_string()], 1));
    }

    #[test]
    fn scrolling_follows_new_rows_and_keeps_the_position() {
        let mut scroll = ScrollState::default();
        scroll.update(100, 10, None);
        assert_eq!(scroll.offset, 90);
        scroll.offset = 20;
        scroll.update(100, 10, None);
        assert_eq!(scroll.offset, 20);
        scroll.offset = 95;
        scroll.update(50, 10, None);
        assert_eq!(scroll.offset, 40);
        scroll.update(5, 10, None);
        assert_eq!(scroll.offset, 0);
    }

    #[test]
    fn scrolling_goes_to_a_new_mark_once() {
        let mut scroll = ScrollState::default();
        scroll.update(100, 10, Some(30));
        assert_eq!(scroll.offset, 25);
        scroll.offset = 0;
        scroll.update(100, 10, Some(30));
        assert_eq!(scroll.offset, 0);
        scroll.update(100, 10, None);
        scroll.update(100, 10, Some(30));
        assert_eq!(scroll.offset, 25);
    }

    #[test]
    fn a_mark_off_screen_is_found() {
        let mut rows = Rows::new(0..0);
        rows.push(|| "");
        rows.repeat(1_000_000, Some(500), |rows, i| {
            rows.push(|| "");
            if i == 500 {
                rows.mark();
            }
            rows.push(|| "");
        });
        assert_eq!((rows.marked, rows.next), (Some(1002), 2_000_001));
    }
}

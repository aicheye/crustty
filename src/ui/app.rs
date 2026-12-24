//! Main TUI application state and logic

use crate::interpreter::engine::Interpreter;
use crate::interpreter::errors::RuntimeError;
use crate::parser::ast::SourceLocation;
use crate::saved_run::SavedRun;
use crate::snapshot::{TerminalLine, TerminalLineKind};
use crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers,
};
use ratatui::{
    backend::Backend,
    layout::{Constraint, Direction, Layout},
    Frame, Terminal,
};
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Which pane is currently focused
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusedPane {
    Source,
    Stack,
    Heap,
    Terminal,
    Input,
}

impl FocusedPane {
    /// Move focus to the next pane (clockwise: source -> terminal -> input -> stack -> heap)
    /// When `has_input` is false the Input pane is skipped.
    pub fn next(self, has_input: bool) -> Self {
        match self {
            FocusedPane::Source => FocusedPane::Terminal,
            FocusedPane::Terminal => {
                if has_input {
                    FocusedPane::Input
                } else {
                    FocusedPane::Stack
                }
            }
            FocusedPane::Input => FocusedPane::Stack,
            FocusedPane::Stack => FocusedPane::Heap,
            FocusedPane::Heap => FocusedPane::Source,
        }
    }

    /// Move focus to the previous pane (counter-clockwise)
    /// When `has_input` is false the Input pane is skipped.
    pub fn prev(self, has_input: bool) -> Self {
        match self {
            FocusedPane::Source => FocusedPane::Heap,
            FocusedPane::Terminal => FocusedPane::Source,
            FocusedPane::Input => FocusedPane::Terminal,
            FocusedPane::Stack => {
                if has_input {
                    FocusedPane::Input
                } else {
                    FocusedPane::Terminal
                }
            }
            FocusedPane::Heap => FocusedPane::Stack,
        }
    }
}

/// Represents an error that occurred during parsing or execution
#[derive(Debug, Clone)]
pub enum ErrorState {
    /// Parsing error that occurred before execution
    ParseError {
        message: String,
        location: SourceLocation,
    },
    /// Runtime error that occurred during execution
    RuntimeError(RuntimeError),
}

impl ErrorState {
    /// Get the line number where the error occurred
    pub fn line(&self) -> usize {
        match self {
            ErrorState::ParseError { location, .. } => location.line,
            ErrorState::RuntimeError(err) => {
                err.location().map(|loc| loc.line).unwrap_or(0)
            }
        }
    }

    /// Get the memory address if applicable (for memory-related errors)
    pub fn memory_address(&self) -> Option<u64> {
        match self {
            ErrorState::RuntimeError(RuntimeError::UninitializedRead {
                address,
                ..
            }) => *address,
            ErrorState::RuntimeError(RuntimeError::UseAfterFree {
                address,
                ..
            })
            | ErrorState::RuntimeError(RuntimeError::DoubleFree {
                address,
                ..
            })
            | ErrorState::RuntimeError(RuntimeError::InvalidFree {
                address,
                ..
            }) => Some(*address),
            _ => None,
        }
    }

    /// Get a human-readable error message
    pub fn message(&self) -> String {
        match self {
            ErrorState::ParseError { message, .. } => {
                format!("Parse Error: {}", message)
            }
            ErrorState::RuntimeError(err) => format!("Runtime Error: {}", err),
        }
    }
}

/// The main application state
pub struct App {
    /// The interpreter instance
    pub interpreter: Interpreter,

    /// The source code being executed
    pub source_code: String,

    /// Currently focused pane
    pub focused_pane: FocusedPane,

    /// Source pane scroll state
    pub source_scroll: super::panes::SourceScrollState,
    /// Stack pane scroll state
    pub stack_scroll: super::panes::ScrollState,
    /// Heap pane scroll state
    pub heap_scroll: super::panes::ScrollState,
    /// Terminal scroll offset
    pub terminal_scroll: super::panes::ScrollState,
    /// Input pane scroll state
    pub input_scroll: super::panes::ScrollState,

    /// File name of the program, stored in saved runs
    pub program_name: String,

    /// Where `w` saves the run
    pub save_path: Option<PathBuf>,

    /// Whether the app should quit
    pub should_quit: bool,

    /// Status message to display
    pub status_message: String,

    /// Error state if an error occurred
    pub error_state: Option<ErrorState>,

    /// Whether auto-play mode is active
    pub is_playing: bool,

    /// Last time a step was taken in play mode
    pub last_play_time: Instant,

    /// Last time space was pressed (for debouncing)
    pub last_space_press: Instant,

    /// Typed text buffered while in scanf input mode
    pub scanf_input_buffer: String,

    /// The full original stdin input (all lines typed by user)
    pub original_stdin_input: String,

    /// All input terminal lines, preserved across snapshot navigation
    pub all_input_lines: Vec<TerminalLine>,
}

impl App {
    /// Create a new app with the given interpreter and source code
    pub fn new(interpreter: Interpreter, source_code: String) -> Self {
        App {
            interpreter,
            source_code,
            focused_pane: FocusedPane::Source,
            source_scroll: super::panes::SourceScrollState {
                offset: 0,
                target_line_row: None,
                page: 0,
            },
            stack_scroll: Default::default(),
            heap_scroll: Default::default(),
            terminal_scroll: Default::default(),
            input_scroll: Default::default(),
            program_name: String::new(),
            save_path: None,
            should_quit: false,
            status_message: String::from("Ready!"),
            error_state: None,
            is_playing: false,
            last_play_time: Instant::now(),
            last_space_press: Instant::now()
                .checked_sub(Duration::from_secs(1))
                .unwrap_or(Instant::now()),
            scanf_input_buffer: String::new(),
            original_stdin_input: String::new(),
            all_input_lines: Vec::new(),
        }
    }

    /// Create a new app with an error state (for parse or runtime errors)
    pub fn new_with_error(
        interpreter: Interpreter,
        source_code: String,
        error: ErrorState,
    ) -> Self {
        let mut app = Self::new(interpreter, source_code);
        app.status_message = error.message();
        app.error_state = Some(error);
        app
    }

    /// Returns true when the TUI should present a scanf input prompt.
    ///
    /// This is the case only when we are at the very last available snapshot AND
    /// the interpreter is paused waiting for user input.
    fn is_in_scanf_input_mode(&self) -> bool {
        let at_last = self.interpreter.history_position() + 1
            >= self.interpreter.total_snapshots();
        at_last && self.interpreter.is_paused_at_scanf()
    }

    /// Check if we just landed on the scanf snapshot.
    fn check_and_activate_scanf_mode(&mut self) {
        if self.is_in_scanf_input_mode() {
            self.is_playing = false;
            if self.status_message != "Waiting for scanf input…" {
                self.status_message = "Waiting for scanf input…".to_string();
            }
        }
    }

    /// Sync all input lines from the interpreter's current terminal into
    /// the persistent `all_input_lines` list so they survive stepping back.
    fn sync_input_lines(&mut self) {
        self.all_input_lines = self
            .interpreter
            .terminal()
            .lines
            .iter()
            .filter(|l| l.kind == TerminalLineKind::Input)
            .map(|l| l.as_ref().clone())
            .collect();
    }

    /// Whether the program uses scanf (has ever received input or is waiting for it).
    fn has_scanf_input(&self) -> bool {
        !self.all_input_lines.is_empty()
            || self.interpreter.is_paused_at_scanf()
    }

    /// The total number of snapshots, or `None` when execution is paused at scanf.
    fn total_steps_display(&self) -> Option<usize> {
        if self.interpreter.is_paused_at_scanf() {
            None
        } else {
            Some(self.interpreter.total_snapshots())
        }
    }

    /// Run the TUI application
    pub fn run<B: Backend>(
        &mut self,
        terminal: &mut Terminal<B>,
    ) -> io::Result<()> {
        // Activate scanf mode immediately if we start paused at one
        self.check_and_activate_scanf_mode();

        loop {
            terminal.draw(|f| self.render(f))?;

            if self.should_quit {
                break;
            }

            // Handle auto-play mode
            if self.is_playing {
                // Stop playing if we hit an error or need scanf input
                if self.error_state.is_some() || self.is_in_scanf_input_mode() {
                    self.is_playing = false;
                    if self.is_in_scanf_input_mode() {
                        self.check_and_activate_scanf_mode();
                    } else if let Some(error) = &self.error_state {
                        self.status_message =
                            format!("Stopped: {}", error.message());
                    }
                } else if self.last_play_time.elapsed()
                    >= Duration::from_secs(1)
                {
                    match self.interpreter.step_forward() {
                        Ok(()) => {
                            self.status_message = "Playing...".to_string();
                            self.terminal_scroll.offset = usize::MAX;
                            self.check_and_activate_scanf_mode();
                        }
                        Err(e) => {
                            if let RuntimeError::HistoryOperationFailed {
                                message,
                                ..
                            } = &e
                            {
                                if message == "Reached end of execution" {
                                    self.is_playing = false;
                                    self.status_message = message.clone();
                                    continue;
                                }
                            }
                            self.is_playing = false;
                            self.show_runtime_error(e);
                        }
                    }
                    self.last_play_time = Instant::now();
                }
            }

            // Use poll with timeout to allow auto-play to work
            if event::poll(Duration::from_millis(50))? {
                if let Event::Key(key) = event::read()? {
                    if key.kind == KeyEventKind::Press {
                        self.handle_key_event(key);
                    }
                }
            }
        }

        Ok(())
    }

    /// Render the UI
    fn render(&mut self, frame: &mut Frame) {
        let size = frame.area();

        let main_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(0), Constraint::Length(1)])
            .split(size);

        let pane_area = main_chunks[0];
        let status_area = main_chunks[1];

        let columns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(50),
                Constraint::Percentage(50),
            ])
            .split(pane_area);

        let left_rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Percentage(70),
                Constraint::Percentage(30),
            ])
            .split(columns[0]);

        let show_input_pane = self.has_scanf_input();

        let scanf_mode = self.is_in_scanf_input_mode();

        // If the input pane is visible, split the lower-left area; otherwise
        // the terminal gets the full width.
        let (terminal_area, input_area) = if show_input_pane {
            let lower_left_chunks = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([
                    Constraint::Percentage(60),
                    Constraint::Percentage(40),
                ])
                .split(left_rows[1]);
            (lower_left_chunks[0], Some(lower_left_chunks[1]))
        } else {
            (left_rows[1], None)
        };

        super::panes::render_source_pane(
            frame,
            left_rows[0],
            super::panes::SourceRenderData {
                source_code: &self.source_code,
                current_line: self.interpreter.current_location().line,
                is_error: self.error_state.as_ref().is_some(),
                is_scanf: self.is_in_scanf_input_mode(),
                is_focused: self.focused_pane == FocusedPane::Source,
                scroll_state: &mut self.source_scroll,
            },
        );

        // Terminal pane
        super::panes::render_terminal_pane(
            frame,
            terminal_area,
            super::panes::TerminalRenderData {
                terminal: self.interpreter.terminal(),
                is_focused: self.focused_pane == FocusedPane::Terminal,
                scroll_state: &mut self.terminal_scroll,
                is_scanf_input: scanf_mode,
                input_buffer: &self.scanf_input_buffer,
            },
        );
        // Input pane (only for programs that use scanf)
        if let Some(input_area) = input_area {
            let active_input_count = self
                .interpreter
                .terminal()
                .lines
                .iter()
                .filter(|l| l.kind == TerminalLineKind::Input)
                .count();
            super::panes::render_input_pane(
                frame,
                input_area,
                super::panes::InputRenderData {
                    all_input_lines: &self.all_input_lines,
                    active_count: active_input_count,
                    is_focused: self.focused_pane == FocusedPane::Input,
                    source_code: &self.source_code,
                    scroll_state: &mut self.input_scroll,
                },
            );
        }

        // Right column: split vertically for stack (top) and heap (bottom)
        let right_rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Percentage(50),
                Constraint::Percentage(50),
            ])
            .split(columns[1]);

        super::panes::render_stack_pane(
            frame,
            right_rows[0],
            super::panes::StackRenderData {
                stack: self.interpreter.stack(),
                struct_defs: self.interpreter.struct_defs(),
                source_code: &self.source_code,
                return_value: self.interpreter.return_value(),
                function_defs: self.interpreter.function_defs(),
                error_address: self
                    .error_state
                    .as_ref()
                    .and_then(|e| e.memory_address()),
                is_focused: self.focused_pane == FocusedPane::Stack,
                scroll_state: &mut self.stack_scroll,
            },
        );

        super::panes::render_heap_pane(
            frame,
            right_rows[1],
            super::panes::HeapRenderData {
                heap: self.interpreter.heap(),
                previous: self.interpreter.previous_heap(),
                pointer_types: self.interpreter.pointer_types(),
                struct_defs: self.interpreter.struct_defs(),
                error_address: self
                    .error_state
                    .as_ref()
                    .and_then(|e| e.memory_address()),
                is_focused: self.focused_pane == FocusedPane::Heap,
                scroll_state: &mut self.heap_scroll,
            },
        );

        super::panes::render_status_bar(
            frame,
            status_area,
            super::panes::StatusRenderData {
                message: &self.status_message,
                current_step: self.interpreter.history_position(),
                total_steps: self.total_steps_display(),
                error_state: self.error_state.as_ref(),
                is_playing: self.is_playing,
                is_scanf_input: scanf_mode,
            },
        );
    }

    /// Handle keyboard events
    fn handle_key_event(&mut self, key: KeyEvent) {
        // Raw mode delivers Ctrl-C as a key press
        if key.code == KeyCode::Char('c')
            && key.modifiers.contains(KeyModifiers::CONTROL)
        {
            self.should_quit = true;
            return;
        }

        // ── scanf input mode ──────────────────────────────────────────────────
        if self.is_in_scanf_input_mode() {
            match key.code {
                KeyCode::Enter => {
                    let input = std::mem::take(&mut self.scanf_input_buffer);
                    if !input.is_empty() {
                        if !self.original_stdin_input.is_empty() {
                            self.original_stdin_input.push('\n');
                        }
                        self.original_stdin_input.push_str(&input);
                    }
                    match self.interpreter.provide_scanf_input(input) {
                        Ok(()) => {
                            // Capture any new input lines from the terminal
                            self.sync_input_lines();
                            self.terminal_scroll.offset = usize::MAX;
                            // If another scanf is immediately reached, stay in input mode
                            self.check_and_activate_scanf_mode();
                            if !self.is_in_scanf_input_mode() {
                                self.status_message =
                                    "Input accepted".to_string();
                            }
                        }
                        Err(e) => self.show_runtime_error(e),
                    }
                    return;
                }
                KeyCode::Backspace => {
                    self.scanf_input_buffer.pop();
                    return;
                }
                // Allow Esc and Left to cancel input and step back
                KeyCode::Esc | KeyCode::Left => {
                    self.is_playing = false;
                    self.step_backward();
                    return;
                }
                // Printable character goes into the input buffer
                KeyCode::Char(c) => {
                    self.scanf_input_buffer.push(c);
                    return;
                }
                // Ignore all other keys in input mode
                _ => return,
            }
        }

        // ── normal mode ───────────────────────────────────────────────────────
        match key.code {
            KeyCode::Char('q') | KeyCode::Char('Q') => {
                self.should_quit = true;
            }
            // Number keys step forward N times directly
            KeyCode::Char(c @ '1'..='9') => {
                if let Some(error) = &self.error_state {
                    self.status_message = error.message();
                    return;
                }

                self.is_playing = false;
                let n = c.to_digit(10).unwrap_or(0);
                let start = self.interpreter.history_position();
                for _ in 0..n {
                    let before = self.interpreter.history_position();
                    self.step_forward();
                    if self.interpreter.history_position() == before {
                        // End of history, or a runtime error
                        return;
                    }
                }
                self.status_message = format!(
                    "Stepped forward {} step(s)",
                    self.interpreter.history_position() - start
                );
                self.check_and_activate_scanf_mode();
            }
            KeyCode::Char('s') | KeyCode::Char('S') => {
                self.is_playing = false;
                self.step_over();
            }
            KeyCode::Char('a') | KeyCode::Char('A') => {
                self.is_playing = false;
                self.step_back_over();
            }
            KeyCode::Tab => {
                let has_input = self.has_scanf_input();
                self.focused_pane = self.focused_pane.next(has_input);
            }
            KeyCode::BackTab => {
                let has_input = self.has_scanf_input();
                self.focused_pane = self.focused_pane.prev(has_input);
            }
            KeyCode::Left => {
                self.is_playing = false;
                self.step_backward();
            }
            KeyCode::Right => {
                self.is_playing = false;
                self.step_forward();
            }
            KeyCode::Up => self.scroll(|offset, _| offset.saturating_sub(1)),
            KeyCode::Down => self.scroll(|offset, _| offset.saturating_add(1)),
            KeyCode::PageUp => {
                self.scroll(|offset, page| offset.saturating_sub(page))
            }
            KeyCode::PageDown => {
                self.scroll(|offset, page| offset.saturating_add(page))
            }
            KeyCode::Home => self.scroll(|_, _| 0),
            KeyCode::End => self.scroll(|_, _| usize::MAX),
            KeyCode::Char('w') | KeyCode::Char('W') => self.save(),
            KeyCode::Char(' ') => {
                if self.last_space_press.elapsed() >= Duration::from_millis(200)
                {
                    self.last_space_press = Instant::now();
                    self.is_playing = !self.is_playing;
                    if self.is_playing {
                        self.last_play_time = Instant::now()
                            .checked_sub(Duration::from_secs(1))
                            .unwrap_or(Instant::now());
                        self.status_message = "Playing...".to_string();
                    } else {
                        self.status_message = "Paused".to_string();
                    }
                }
            }
            KeyCode::Enter => {
                if let Some(error) = &self.error_state {
                    self.status_message = error.message();
                    return;
                }

                self.is_playing = false;
                self.interpreter.jump_to_end();
                self.status_message = "Jumped to end".to_string();
                self.terminal_scroll.offset = usize::MAX;
                self.check_and_activate_scanf_mode();
            }
            KeyCode::Backspace => {
                if self.is_blocked_by_parse_error() {
                    return;
                }

                self.is_playing = false;
                let _ = self.interpreter.rewind_to_start();
                self.status_message = "Jumped to start".to_string();
                self.terminal_scroll.offset = usize::MAX;
            }
            _ => {}
        }
    }

    /// Move the focused pane. `target` maps the first visible row and the rows
    /// per page to the new first row, which is clamped when drawing.
    fn scroll(&mut self, target: impl Fn(usize, usize) -> usize) {
        let state = match self.focused_pane {
            FocusedPane::Source => {
                // The current line stays visible: it moves down as the text
                // before it scrolls into view
                if let Some(row) = self.source_scroll.target_line_row {
                    let page = self.source_scroll.page;
                    let first = page.saturating_sub(row);
                    self.source_scroll.target_line_row =
                        Some(page.saturating_sub(target(first, page)));
                }
                return;
            }
            FocusedPane::Stack => &mut self.stack_scroll,
            FocusedPane::Heap => &mut self.heap_scroll,
            FocusedPane::Terminal => &mut self.terminal_scroll,
            FocusedPane::Input => &mut self.input_scroll,
        };
        state.offset = target(state.offset, state.page);
    }

    /// Save the program, its input, and the current step to a file.
    fn save(&mut self) {
        let (None | Some(ErrorState::RuntimeError(_)), Some(path)) =
            (&self.error_state, &self.save_path)
        else {
            self.status_message = "There is no run to save".to_string();
            return;
        };
        let run = SavedRun {
            name: self.program_name.clone(),
            source: self.source_code.clone(),
            input: self.interpreter.input(),
            step: self.interpreter.history_position(),
        };
        self.status_message = match run.save(path) {
            Ok(()) => format!("Saved to {}", path.display()),
            Err(e) => format!("Cannot save to {}: {}", path.display(), e),
        };
    }

    /// Go to a step, such as the one in a saved run.
    pub fn open_at(&mut self, step: usize) {
        // Collect the input echoes from the whole run first
        self.interpreter.jump_to_end();
        self.sync_input_lines();
        self.interpreter.jump_to(step);
    }

    /// Step forward in execution
    fn step_forward(&mut self) {
        if let Some(error) = &self.error_state {
            self.status_message = error.message();
            return;
        }

        match self.interpreter.step_forward() {
            Ok(()) => {
                self.status_message = "Stepped forward".to_string();
                self.terminal_scroll.offset = usize::MAX;
                self.check_and_activate_scanf_mode();
            }
            Err(e) => {
                if let RuntimeError::HistoryOperationFailed {
                    message, ..
                } = &e
                {
                    if message == "Reached end of execution" {
                        self.status_message = message.clone();
                        self.check_and_activate_scanf_mode();
                        return;
                    }
                }
                self.show_runtime_error(e);
            }
        }
    }

    fn show_runtime_error(&mut self, error: RuntimeError) {
        self.status_message = format!("Error: {}", error);
        self.error_state = Some(ErrorState::RuntimeError(error));
    }

    /// Clear a runtime error before moving back in history. A parse error stays,
    /// because there is no history to move through.
    fn is_blocked_by_parse_error(&mut self) -> bool {
        if let Some(error @ ErrorState::ParseError { .. }) = &self.error_state {
            self.status_message = error.message();
            return true;
        }
        self.error_state = None;
        false
    }

    /// Step backward in execution
    fn step_backward(&mut self) {
        if self.is_blocked_by_parse_error() {
            return;
        }

        match self.interpreter.step_backward() {
            Ok(()) => {
                self.status_message = "Stepped backward".to_string();
                self.terminal_scroll.offset = usize::MAX;
            }
            Err(e) => {
                self.status_message = e.to_string();
            }
        }
    }

    /// Step over: skip entire loops and function calls
    fn step_over(&mut self) {
        if let Some(error) = &self.error_state {
            self.status_message = error.message();
            return;
        }

        match self.interpreter.step_over() {
            Ok(()) => {
                self.status_message = "Stepped over".to_string();
                self.terminal_scroll.offset = usize::MAX;
                self.check_and_activate_scanf_mode();
            }
            Err(e) => {
                if let RuntimeError::HistoryOperationFailed {
                    message, ..
                } = &e
                {
                    if message == "Reached end of execution" {
                        self.status_message = message.clone();
                        self.check_and_activate_scanf_mode();
                        return;
                    }
                }
                self.show_runtime_error(e);
            }
        }
    }

    /// Step back over: inverse of step over
    fn step_back_over(&mut self) {
        if self.is_blocked_by_parse_error() {
            return;
        }

        match self.interpreter.step_back_over() {
            Ok(()) => {
                self.status_message = "Stepped back over".to_string();
                self.terminal_scroll.offset = usize::MAX;
            }
            Err(e) => {
                if let RuntimeError::HistoryOperationFailed {
                    message, ..
                } = &e
                {
                    if message == "Reached start of execution"
                        || message == "Already at the beginning of execution"
                    {
                        self.status_message = message.clone();
                        return;
                    }
                }
                self.show_runtime_error(e);
            }
        }
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;

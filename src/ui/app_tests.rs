//! Tests that draw the whole screen into memory, so they need no terminal.

use super::*;
use crate::parser::parse::Parser;
use crate::ui::theme::DEFAULT_THEME;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::Color;

struct Screen {
    app: App,
    terminal: Terminal<TestBackend>,
}

impl Screen {
    fn new(source: &str) -> Self {
        let program = Parser::new(source).unwrap().parse_program().unwrap();
        let mut interpreter = Interpreter::new(program, 256 * 1024 * 1024);
        let _ = interpreter.run();
        interpreter.rewind_to_start().unwrap();
        let mut screen = Screen {
            app: App::new(interpreter, source.to_string()),
            terminal: Terminal::new(TestBackend::new(160, 40)).unwrap(),
        };
        screen.draw();
        screen
    }

    fn draw(&mut self) {
        self.terminal.draw(|frame| self.app.render(frame)).unwrap();
    }

    fn press(&mut self, code: KeyCode) {
        self.app
            .handle_key_event(KeyEvent::new(code, KeyModifiers::NONE));
        self.draw();
    }

    fn focus(&mut self, pane: FocusedPane) {
        while self.app.focused_pane != pane {
            self.press(KeyCode::Tab);
        }
    }

    fn buffer(&self) -> &Buffer {
        self.terminal.backend().buffer()
    }

    fn row(&self, y: u16) -> String {
        (0..160).map(|x| self.buffer()[(x, y)].symbol()).collect()
    }

    fn text(&self) -> String {
        (0..40).map(|y| self.row(y) + "\n").collect()
    }

    fn assert_shows(&self, text: &str) {
        assert!(self.text().contains(text), "{text}\n{}", self.text());
    }

    /// Line number of the highlighted line in the source pane.
    fn highlighted_line(&self) -> Option<usize> {
        let row = (1..28).find(|&y| {
            let bg = self.buffer()[(6, y)].bg;
            bg == DEFAULT_THEME.current_line_bg || bg == DEFAULT_THEME.error
        })?;
        self.row(row).get(3..8)?.trim().parse().ok()
    }

    /// Text drawn in `color` in the right half, where the heap is.
    fn text_in(&self, color: Color) -> String {
        let cells = (20..39).flat_map(|y| (80..160).map(move |x| (x, y)));
        cells
            .map(|cell| &self.buffer()[cell])
            .filter(|cell| cell.fg == color)
            .map(|cell| cell.symbol())
            .collect()
    }
}

#[test]
fn shows_every_pane() {
    let mut screen = Screen::new(
        "int main() {\n  int x = 42;\n  int *p = malloc(4);\n  *p = 7;\n  printf(\"hello\\n\");\n  return 0;\n}",
    );
    screen.assert_shows("Step 1/");
    screen.press(KeyCode::Enter);
    for text in ["int x = 42;", "x : 42", "4 bytes", "=> 7", "hello", "END"] {
        screen.assert_shows(text);
    }
    screen.press(KeyCode::Backspace);
    assert!(!screen.text().contains("x : 42"));
}

#[test]
fn source_pane_follows_the_current_line_both_ways() {
    // Jumps between the top and the bottom of a file longer than the pane
    let filler = "\n".repeat(80);
    let source = format!(
        "int twice(int n) {{\n  int r = n * 2;\n  return r;\n}}\n{filler}int main() {{\n  int a = twice(1);\n{filler}  a = twice(a);\n  return a;\n}}"
    );
    let mut screen = Screen::new(&source);
    let mut seen = Vec::new();
    let check = |screen: &Screen| {
        let line = screen.app.interpreter.current_location().line;
        // The highlight needs text after the indent, so skip `int` lines
        assert_eq!(screen.highlighted_line(), Some(line), "{}", screen.text());
        line
    };
    screen.press(KeyCode::Right);
    while screen.app.status_message != "Reached end of execution" {
        seen.push(check(&screen));
        screen.press(KeyCode::Right);
    }
    assert!(seen.contains(&2) && seen.contains(&86) && seen.contains(&167));

    seen.pop();
    for line in seen.into_iter().rev() {
        screen.press(KeyCode::Left);
        assert_eq!(check(&screen), line);
    }
}

#[test]
fn an_error_is_shown_and_cleared_when_stepping_back() {
    let mut screen =
        Screen::new("int main() {\n  int a[2];\n  a[0] = 1;\n  a[2] = 1;\n}");
    screen.press(KeyCode::Enter);
    screen.press(KeyCode::Right);
    screen.assert_shows("Buffer overrun at line 4");
    assert_eq!(screen.highlighted_line(), Some(4));
    screen.press(KeyCode::Left);
    assert_eq!(screen.highlighted_line(), Some(3));
    assert!(!screen.text().contains("Buffer overrun"));
}

#[test]
fn pages_reach_every_element() {
    let mut screen = Screen::new(
        "int main() {\n  int a[5000];\n  int *p = malloc(20000);\n  for (int i = 0; i < 1; i++) { a[4999] = 77; p[4999] = 88; }\n  return 0;\n}",
    );
    screen.press(KeyCode::Enter);

    for (pane, last) in
        [(FocusedPane::Stack, ": 77"), (FocusedPane::Heap, "=> 88")]
    {
        screen.focus(pane);
        screen.press(KeyCode::Home);
        assert!(!screen.text().contains(last));
        screen.press(KeyCode::End);
        screen.assert_shows(last);
        screen.press(KeyCode::PageUp);
        assert!(!screen.text().contains(last));
        screen.press(KeyCode::PageDown);
        screen.assert_shows(last);
    }
    screen.assert_shows("Heap Memory 4985-5001 of 5001");

    // Each page starts right after the one before it
    screen.press(KeyCode::Home);
    screen.assert_shows("Heap Memory 1-17 of 5001");
    screen.press(KeyCode::PageDown);
    screen.assert_shows("Heap Memory 18-34 of 5001");
}

#[test]
fn source_pages_keep_the_current_line_visible() {
    let source = format!("int main() {{\n{}  return 0;\n}}", "\n".repeat(200));
    let mut screen = Screen::new(&source);
    screen.press(KeyCode::Enter);
    for key in [
        KeyCode::PageUp,
        KeyCode::PageDown,
        KeyCode::Home,
        KeyCode::End,
        KeyCode::Up,
    ] {
        screen.press(key);
        assert_eq!(screen.highlighted_line(), Some(202), "{key:?}");
    }
}

#[test]
fn heap_pane_highlights_what_memset_and_memcpy_changed() {
    let mut screen = Screen::new(
        "int main() {\n  char *a = calloc(6, 1);\n  char *b = calloc(6, 1);\n  memset(a + 2, 171, 3);\n  memcpy(b, a, 4);\n  return 0;\n}",
    );
    let green = DEFAULT_THEME.success;
    let mut changes = Vec::new();
    for _ in 0..6 {
        screen.press(KeyCode::Right);
        changes.push(screen.text_in(green).replace(' ', ""));
    }
    changes.retain(|text| !text.is_empty());
    assert_eq!(changes, [",3changedababab", ",2changedabab"]);

    // Stepping back shows the changes of the earlier step again
    while screen.app.interpreter.current_location().line != 4 {
        screen.press(KeyCode::Left);
    }
    screen.assert_shows("6 bytes, 3 changed");
}

#[test]
fn deep_structs_are_drawn_in_full() {
    let mut source = "struct S0 { int leaf; };\n".to_string();
    for i in 1..=60 {
        let line = format!("struct S{i} {{ struct S{} in; }};\n", i - 1);
        source.push_str(&line);
    }
    let path = ".in".repeat(60);
    source.push_str(&format!(
        "int main() {{ struct S60 s; s{path}.leaf = 5; struct S60 *p = malloc(sizeof(struct S60)); *p = s; return 0; }}"
    ));
    let mut screen = Screen::new(&source);
    screen.press(KeyCode::Enter);
    screen.focus(FocusedPane::Stack);
    screen.press(KeyCode::Home);
    // Frame, return value, 61 structs, the leaf, and p
    screen.assert_shows("of 65 ");
    screen.assert_shows("struct S60");
}

#[test]
fn cyclic_structs_are_drawn_once() {
    let mut screen = Screen::new(
        "struct N { int v; struct N *next; struct N *self; };\nint main() {\n  struct N a = {1};\n  struct N b = {2, &a, &b};\n  a.next = &b;\n  a.self = &a;\n  return a.next->next->v;\n}",
    );
    screen.press(KeyCode::Enter);
    let text = screen.text();
    assert_eq!(text.matches(".v : ").count(), 2, "{text}");
    assert_eq!(text.matches(".self : ").count(), 2, "{text}");
}

#[test]
fn scanf_input_is_typed_into_the_terminal_pane() {
    let mut screen = Screen::new(
        "int main() {\n  int n;\n  scanf(\"%d\", &n);\n  printf(\"got %d\", n);\n  return 0;\n}",
    );
    screen.press(KeyCode::Enter);
    screen.assert_shows("waiting for input");
    // `q` is typed, not a command
    for key in ['q', '\u{8}', '4', '2'] {
        screen.press(match key {
            '\u{8}' => KeyCode::Backspace,
            key => KeyCode::Char(key),
        });
    }
    screen.assert_shows("> 42");
    screen.press(KeyCode::Enter);
    screen.press(KeyCode::Enter);
    screen.assert_shows("got 42");
    screen.press(KeyCode::Char('q'));
    assert!(screen.app.should_quit);
}

#[test]
fn a_saved_run_opens_where_it_was_saved() {
    let source = "int main() {\n  int a;\n  int b;\n  scanf(\"%d %d\", &a, &b);\n  printf(\"%d\\n\", a * b);\n  return 0;\n}";
    let name = format!("crustty-app-test-{}.crustty", std::process::id());
    let path = std::env::temp_dir().join(name);

    let mut screen = Screen::new(source);
    screen.app.program_name = "area.c".to_string();
    screen.app.save_path = Some(path.clone());
    screen.press(KeyCode::Enter);
    for key in "6 7\n".chars() {
        screen.press(match key {
            '\n' => KeyCode::Enter,
            key => KeyCode::Char(key),
        });
    }
    screen.press(KeyCode::Right);
    screen.press(KeyCode::Char('w'));
    assert!(screen.app.status_message.starts_with("Saved to"));

    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let run = SavedRun::parse(&text).unwrap();
    assert_eq!((run.name.as_str(), run.input.as_str()), ("area.c", "6 7"));

    let mut opened = Screen::new(&run.source);
    let _ = opened.app.interpreter.rerun_with_input(run.input);
    opened.app.open_at(run.step);
    opened.draw();
    screen.app.status_message = opened.app.status_message.clone();
    screen.draw();
    assert_eq!(opened.text(), screen.text());
    opened.press(KeyCode::Enter);
    opened.assert_shows("42");
}

#[test]
fn tiny_screens_do_not_panic() {
    let mut screen = Screen::new(
        "struct P { int x; char name[40]; };\nint main() {\n  struct P *p = malloc(100);\n  int a[3] = {1};\n  p->x = 1;\n  return 0;\n}",
    );
    screen.press(KeyCode::Enter);
    for (width, height) in [(1, 1), (5, 3), (20, 5), (40, 12), (300, 100)] {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| screen.app.render(frame)).unwrap();
    }
}

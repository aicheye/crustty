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
    screen.assert_shows("Buffer overrun: index 2, size 2 ");
    assert_eq!(screen.highlighted_line(), Some(4));
    screen.press(KeyCode::Left);
    assert_eq!(screen.highlighted_line(), Some(3));
    assert!(!screen.text().contains("Buffer overrun"));
}

/// The marked rows of the stack and heap panes after running into the error.
fn marked_memory(source: &str) -> Vec<String> {
    let mut screen = Screen::new(source);
    screen.press(KeyCode::Enter);
    assert!(screen.app.error_state.is_none());
    screen.press(KeyCode::Right);
    assert!(screen.app.error_state.is_some(), "{}", screen.text());
    let is_marked =
        |y: &u16| screen.buffer()[(84, *y)].bg == DEFAULT_THEME.error;
    let row = |y| {
        (81..159)
            .map(|x| screen.buffer()[(x, y)].symbol())
            .collect()
    };
    let words =
        |row: String| row.split_whitespace().collect::<Vec<_>>().join(" ");
    (0..39).filter(is_marked).map(row).map(words).collect()
}

#[test]
fn errors_mark_their_memory() {
    for (source, expected) in [
        (
            "int main() { int a[3] = {1, 2, 3}; a[3] = 1; }",
            &["0x00000004 a : int[3]"][..],
        ),
        (
            "int main() { int a[2][2] = {{1, 2}, {3, 4}}; a[1][2] = 1; }",
            &["0x0000000c [1] : int[2]"],
        ),
        (
            "int main() { int a[3]; a[0] = 1; return a[1]; }",
            &["0x00000008 [1] : [uninit] int"],
        ),
        (
            "struct N { int v; struct N *next; };
             int main() { struct N n = {1, NULL}; return n.next->v; }",
            &["0x0000000c .next : NULL struct N*"],
        ),
        (
            "int main() { int *p = malloc(8); p[2] = 5; }",
            &["0x7fff0000 | 8 bytes int"],
        ),
        (
            "int main() { int *p = malloc(8); p[0] = 1; return p[1]; }",
            &["0x7fff0004: ?? ?? ?? ?? => [uninit]"],
        ),
        (
            "int main() { int *p = malloc(8); p[1] = 1; free(p); return p[1]; }",
            &["0x7fff0000 | 8 bytes, freed int", "0x7fff0004: 01 00 00 00 => 1"],
        ),
        (
            "int main() { int *p = malloc(0); free(p); free(p); }",
            &["0x7fff0000 | 0 bytes, freed int"],
        ),
        (
            "int main() { int x = 1; free(&x); }",
            &["0x00000004 x : 1 int"],
        ),
        ("int main() { int x = 1; return x / 0; }", &[]),
    ] {
        assert_eq!(marked_memory(source), expected, "{source}");
    }
}

#[test]
fn an_error_scrolls_to_its_memory() {
    let rows = marked_memory(
        "int main() { int a[500]; int b[500]; int *p = malloc(4000); return a[250] + p[700]; }",
    );
    assert_eq!(rows, ["0x000003ec [250] : [uninit] int"]);
    let rows =
        marked_memory("int main() { int *p = malloc(4000); return p[700]; }");
    assert_eq!(rows, ["0x7fff0af0: ?? ?? ?? ?? => [uninit]"]);
}

#[test]
fn pages_reach_every_element() {
    let mut screen = Screen::new(
        "int main() {\n  int a[500];\n  int *p = malloc(2000);\n  for (int i = 0; i < 500; i++) { a[i] = p[i] = 1000 + i; }\n  a[499] = 77;\n  p[499] = 88;\n  return 0;\n}",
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
    screen.assert_shows("Heap Memory 485-501 of 501");

    // Each page starts right after the one before it
    screen.press(KeyCode::Home);
    screen.assert_shows("Heap Memory 1-17 of 501");
    screen.press(KeyCode::PageDown);
    screen.assert_shows("Heap Memory 18-34 of 501");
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
fn key_hints_stay_in_place() {
    let mut screen =
        Screen::new("int main() {\n  int x = 1;\n  x = 2;\n  return 0;\n}");
    let hints = |screen: &Screen| {
        let row = screen.row(39);
        row[row.find("←/→").unwrap()..].to_string()
    };
    let column = |screen: &Screen| {
        (0..160).find(|&x| screen.buffer()[(x, 39)].symbol() == "←")
    };
    let start = (column(&screen), hints(&screen));
    screen.assert_shows("START");

    // Play, pause, the middle, and the end
    screen.press(KeyCode::Char(' '));
    screen.assert_shows("PLAYING");
    assert_eq!((column(&screen), hints(&screen)), start);
    screen.app.last_space_press -= Duration::from_secs(1);
    screen.press(KeyCode::Char(' '));
    assert!(!screen.text().contains("PLAYING"));
    for key in [KeyCode::Right, KeyCode::Enter] {
        screen.press(key);
        assert_eq!((column(&screen), hints(&screen)), start);
    }
    screen.assert_shows("END");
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

#[test]
fn ctrl_d_ends_the_input() {
    let mut screen = Screen::new(
        "int main() {\n  int n;\n  int sum = 0;\n  while (scanf(\"%d\", &n) == 1) sum += n;\n  printf(\"sum %d\", sum);\n  return 0;\n}",
    );
    screen.press(KeyCode::Enter);
    screen.press(KeyCode::Char('4'));
    screen.press(KeyCode::Enter);
    screen.press(KeyCode::Enter);
    screen.press(KeyCode::Char('5'));
    let key = KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL);
    screen.app.handle_key_event(key);
    screen.press(KeyCode::Enter);
    screen.assert_shows("sum 9");
}

#[test]
fn new_types_are_shown_with_their_values() {
    let mut screen = Screen::new(
        "struct V { int n; double data[]; };\nint twice(int x) { return 2 * x; }\nint next() { static int count = 6; return ++count; }\nint main() {\n  int (*f)(int) = twice;\n  double d = 0.5;\n  unsigned long big = 18446744073709551615UL;\n  struct V *v = malloc(sizeof(struct V) + 16);\n  v->n = 2;\n  v->data[1] = 2.25;\n  next();\n  return 0;\n}",
    );
    screen.press(KeyCode::Enter);
    screen.assert_shows("f : twice()");
    screen.assert_shows("d : 0.5");
    screen.assert_shows("big : 18446744073709551615");
    screen.assert_shows("count : 7");
    screen.assert_shows("=> .n : 2");
    screen.assert_shows("=> 2.25");
}

#[test]
fn the_source_pane_shows_the_current_file() {
    let main = "\nint main() {\n  return f();\n}\n";
    let other = "int f() {\n  int inner = 1;\n  return inner;\n}\n";
    let file = |name: &str, lines_before| SourceFile {
        name: name.to_string(),
        lines_before,
        lines: 4,
    };
    let source = main.to_string() + other;
    let mut screen = Screen::new(&source);
    screen.app.files = vec![file("a.c", 0), file("b.c", 4)];
    screen.draw();
    screen.assert_shows("Source Code: a.c");
    screen.press(KeyCode::Char('3'));
    screen.assert_shows("Source Code: b.c");
    screen.assert_shows("   2   int inner = 1;");
    assert!(screen.row(1).contains("   1 int f() {"));
}

#[test]
fn equal_elements_share_a_row() {
    let mut screen = Screen::new(
        "struct S { int len; int data[1024]; };\nint f(struct S s) { return s.len; }\nint main() {\n  struct S s;\n  s.len = 2;\n  s.data[0] = 4;\n  s.data[1] = 5;\n  int *p = calloc(100, 4);\n  p[1] = 7;\n  f(s);\n  return s.data[600];\n}",
    );
    screen.press(KeyCode::Enter);
    screen.assert_shows(".len : 2");
    screen.assert_shows("[1] : 5");
    screen.assert_shows("[2..1023] : [uninit]");
    screen.assert_shows("0x7fff0008: 00 00 00 00   => 0  × 98");

    // The element an error is about keeps its own row
    screen.press(KeyCode::Right);
    screen.assert_shows("[2..599] : [uninit]");
    screen.assert_shows("[600] : [uninit]");
    screen.assert_shows("[601..1023] : [uninit]");
}

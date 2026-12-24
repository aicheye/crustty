//! Runs whole C programs and compares their output with a reference.
//!
//! Each `tests/programs/NAME.out` is the output of `NAME.c` compiled by gcc:
//! `gcc -w -fsigned-char NAME.c && ./a.out > NAME.out`

use crustty::interpreter::engine::Interpreter;
use crustty::interpreter::errors::RuntimeError;
use crustty::parser::parse::Parser;
use crustty::snapshot::TerminalLineKind;
use std::fs;
use std::path::Path;

const SNAPSHOT_LIMIT: usize = 64 * 1024 * 1024;

fn load(source: &str) -> Interpreter {
    let program = Parser::new(source)
        .and_then(|mut parser| parser.parse_program())
        .unwrap_or_else(|e| panic!("{e}\n{source}"));
    Interpreter::new(program, SNAPSHOT_LIMIT)
}

fn output(interpreter: &Interpreter) -> String {
    interpreter
        .terminal()
        .lines
        .iter()
        .filter(|line| line.kind == TerminalLineKind::Output)
        .map(|line| line.text.as_str())
        .collect()
}

fn run_error(source: &str) -> RuntimeError {
    load(source)
        .run()
        .expect_err(&format!("expected an error from: {source}"))
}

#[test]
fn programs_match_gcc() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs");
    let mut count = 0;
    let mut failures = Vec::new();

    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "c") {
            continue;
        }
        count += 1;
        let normalize = |text: String| text.replace("\r\n", "\n");
        let source = normalize(fs::read_to_string(&path).unwrap());
        let expected =
            normalize(fs::read_to_string(path.with_extension("out")).unwrap());

        let mut interpreter = load(&source);
        let result = interpreter.run();
        let actual = output(&interpreter);
        if result.is_err() || actual != expected {
            failures.push(format!(
                "{}: {:?}\n--- expected\n{}--- actual\n{}",
                path.display(),
                result,
                expected,
                actual
            ));
        }
    }

    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(count >= 31, "only {count} programs found");
}

macro_rules! error_tests {
    ($($name:ident: $source:literal => $pattern:pat,)*) => {$(
        #[test]
        fn $name() {
            let error = run_error($source);
            assert!(matches!(error, $pattern), "got {error:?}");
        }
    )*};
}

error_tests! {
    stack_overrun: "int main() { int a[3]; int b = 9; a[3] = 1; return 0; }"
        => RuntimeError::BufferOverrun { index: 3, size: 3, .. },
    heap_overrun_does_not_reach_next_block:
        "int main() { int *a = malloc(8); int *b = malloc(8); a[2] = 5; }"
        => RuntimeError::BufferOverrun { index: 2, size: 2, .. },
    read_one_past_end: "int main() { int a[2] = {1, 2}; int b = 7; int *p = a + 2; return *p; }"
        => RuntimeError::InvalidPointer { .. },
    uninitialized_field: "struct P { int x; int y; }; int main() { struct P p; p.x = 1; return p.y; }"
        => RuntimeError::UninitializedRead { .. },
    uninitialized_element: "int main() { int a[3]; a[0] = 1; return a[1]; }"
        => RuntimeError::UninitializedRead { .. },
    pointer_to_returned_frame: "int *f() { int x = 3; return &x; } int main() { int *p = f(); return *p; }"
        => RuntimeError::InvalidPointer { .. },
    pointer_to_closed_scope: "int main() { int *p; { int x = 3; p = &x; } return *p; }"
        => RuntimeError::InvalidPointer { .. },
    write_through_const_pointer: "int main() { int x = 1; const int *p = &x; *p = 2; }"
        => RuntimeError::ConstModification { .. },
    write_to_string_literal: "int main() { char *s = \"abc\"; s[0] = 'x'; }"
        => RuntimeError::ConstModification { .. },
    shift_out_of_range: "int main() { int n = 40; return 1 << n; }"
        => RuntimeError::IntegerOverflow { .. },
    strcpy_overflow: "int main() { char b[3]; strcpy(b, \"abc\"); }"
        => RuntimeError::BufferOverrun { index: 3, size: 3, .. },
    free_interior_pointer: "int main() { int *p = malloc(8); free(p + 1); }"
        => RuntimeError::InvalidFree { .. },
    huge_array: "int main() { int a[2000000000]; }"
        => RuntimeError::UnsupportedOperation { .. },
    infinite_loop_stops: "int main() { while (1) { } }"
        => RuntimeError::SnapshotLimitExceeded { .. },
}

#[test]
fn freed_memory_can_be_allocated_again() {
    // 11 MB in total, against a 10 MB heap limit
    let source = "int main() {
        for (int i = 0; i < 11; i++) { char *p = malloc(1000000); free(p); }
        return 0;
    }";
    load(source).run().unwrap();
}

#[test]
fn invalid_programs_are_parse_errors() {
    for source in [
        "int main() { int a[-1]; }",
        "int main() { int x = 1.5; }",
        "#define SQ(x) ((x) * (x))\nint main() { }",
        "#define A A\nint main() { return A; }",
        "int main() { if (1",
        "struct P { int x",
    ] {
        let result = Parser::new(source).and_then(|mut p| p.parse_program());
        assert!(result.is_err(), "parsed: {source}");
    }
}

#[test]
fn error_after_scanf_is_reported_when_reached() {
    let mut interpreter = load(
        "int main() { int a; scanf(\"%d\", &a); printf(\"x\"); return 1 / a; }",
    );
    interpreter.run().unwrap();
    interpreter.jump_to_end();
    interpreter.provide_scanf_input("0".to_string()).unwrap();

    let error = loop {
        if let Err(error) = interpreter.step_over() {
            break error;
        }
    };
    assert!(matches!(error, RuntimeError::DivisionError { .. }));
    assert_eq!(output(&interpreter), "x");
    interpreter.step_backward().unwrap();
}

#[test]
fn scanf_reads_strings_with_a_width_limit() {
    let mut interpreter = load(
        "int main() { char s[4]; int n; scanf(\"%3s %*d %d\", s, &n);
         printf(\"%s %d\", s, n); return 0; }",
    );
    interpreter.run().unwrap();
    interpreter
        .provide_scanf_input("abcdef 1 2".to_string())
        .unwrap();
    interpreter.jump_to_end();
    assert_eq!(output(&interpreter), "abc 2");
}

#[test]
fn consecutive_output_is_joined_into_lines() {
    let mut interpreter =
        load("int main() {\nprintf(\"a\");\nprintf(\"b\\nc\");\n}");
    interpreter.run().unwrap();
    let lines: Vec<String> = interpreter
        .terminal()
        .get_output()
        .into_iter()
        .map(|(text, _)| text)
        .collect();
    assert_eq!(lines, ["ab", "c"]);
}

#[test]
fn stepping_back_restores_shared_memory() {
    let mut interpreter = load(
        "int main() { int *p = malloc(4); *p = 1; *p = 2; free(p); return 0; }",
    );
    interpreter.run().unwrap();
    interpreter.rewind_to_start().unwrap();

    let mut seen = Vec::new();
    let byte = |interpreter: &Interpreter| {
        interpreter
            .heap()
            .allocations()
            .values()
            .next()
            .map(|block| (block.init_map[0], block.data[0]))
    };
    while interpreter.step_forward().is_ok() {
        seen.push(byte(&interpreter));
    }
    for state in seen.iter().rev().skip(1) {
        interpreter.step_backward().unwrap();
        assert_eq!(byte(&interpreter), *state);
    }
    assert!(seen.contains(&Some((true, 1))) && seen.contains(&Some((true, 2))));
}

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
    assert!(count >= 49, "only {count} programs found");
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
    pointer_type_mismatch: "int main() { char c = 'a'; int *p = &c; return *p; }"
        => RuntimeError::TypeError { .. },
    int_as_pointer: "int main() { int zero = 0; int *p; p = zero; return 0; }"
        => RuntimeError::TypeError { .. },
    pointer_depth_mismatch: "int main() { int x = 1; int **p; p = &x; return 0; }"
        => RuntimeError::TypeError { .. },
    argument_type_mismatch: "int f(int *p) { return 0; } int main() { char c; return f(&c); }"
        => RuntimeError::TypeError { .. },
    builtin_argument_type_mismatch: "int main() { int a[2] = {1, 0}; return strlen(a); }"
        => RuntimeError::TypeError { .. },
    returned_type_mismatch: "char c; int *f() { return &c; } int main() { f(); }"
        => RuntimeError::TypeError { .. },
    struct_type_mismatch: "struct A { int x; }; struct B { int x; };
        int main() { struct A a = {1}; struct B b; b = a; return 0; }"
        => RuntimeError::TypeError { .. },
    struct_argument_mismatch: "struct A { int x; }; struct B { int x; };
        int f(struct A a) { return a.x; } int main() { struct B b = {1}; return f(b); }"
        => RuntimeError::TypeError { .. },
    goto_skips_an_initializer: "int main() { goto end; int x = 1; end: return x; }"
        => RuntimeError::UninitializedRead { .. },
    goto_without_a_label: "int main() { while (1) { goto nowhere; } }"
        => RuntimeError::UndefinedVariable { .. },
    macro_named_like_itself: "#define A A\nint main() { return A; }"
        => RuntimeError::UndefinedVariable { .. },
    zero_size_block_has_no_bytes: "int main() { char *p = malloc(0); *p = 1; }"
        => RuntimeError::InvalidMemoryOperation { .. },
    zero_size_block_has_no_elements: "int main() { int *p = calloc(0, 4); return p[0]; }"
        => RuntimeError::InvalidMemoryOperation { .. },
    zero_size_block_double_free: "int main() { int *p = malloc(0); free(p); free(p); }"
        => RuntimeError::DoubleFree { .. },
    negative_malloc: "int main() { int *p = malloc(-1); }"
        => RuntimeError::InvalidMallocSize { size: -1, .. },
    failed_assertion: "int main() { int x = 0; assert(x > 0 && \"message\"); }"
        => RuntimeError::AssertionFailed { .. },
    write_to_const_pointer: "int main() { int a; int *const p = &a; p = NULL; }"
        => RuntimeError::ConstModification { .. },
    write_to_const_field: "struct P { int x; }; int main() { const struct P p = {1}; p.x = 2; }"
        => RuntimeError::ConstModification { .. },
    long_overflow: "int main() { long n = LONG_MAX; n++; }"
        => RuntimeError::IntegerOverflow { .. },
    double_too_large_for_int: "int main() { int n = 1e10; }"
        => RuntimeError::IntegerOverflow { .. },
    null_function_pointer: "int main() { int (*f)(void) = NULL; return f(); }"
        => RuntimeError::NullDereference { .. },
    function_pointer_type_mismatch: "int g(int x) { return x; }
        int main() { int (*f)(double) = g; return 0; }"
        => RuntimeError::TypeError { .. },
    function_pointer_argument_count: "int g(int x) { return x; }
        int main() { int (*f)(int) = g; return f(1, 2); }"
        => RuntimeError::ArgumentCountMismatch { expected: 1, got: 2, .. },
    call_of_a_number: "int main() { int f = 1; return f(); }"
        => RuntimeError::TypeError { .. },
    printf_double_as_int: "int main() { printf(\"%d\", 1.5); }"
        => RuntimeError::InvalidPrintfFormat { .. },
    printf_int_as_double: "int main() { printf(\"%f\", 1); }"
        => RuntimeError::InvalidPrintfFormat { .. },
    printf_cuts_a_long: "int main() { printf(\"%d\", 5000000000); }"
        => RuntimeError::InvalidPrintfFormat { .. },
    sscanf_float_into_double: "int main() { double d; sscanf(\"1.5\", \"%f\", &d); }"
        => RuntimeError::TypeError { .. },
    sscanf_without_address: "int main() { int n = 0; sscanf(\"1\", \"%d\", n); }"
        => RuntimeError::TypeError { .. },
    old_pointer_after_realloc:
        "int main() { int *a = malloc(4); int *b = realloc(a, 40); a[0] = 1; }"
        => RuntimeError::UseAfterFree { .. },
    negative_array_size: "int main() { int n = -1; int a[n]; }"
        => RuntimeError::UnsupportedOperation { .. },
    variable_array_overrun: "int main() { int n = 3; int a[n]; a[n] = 1; }"
        => RuntimeError::BufferOverrun { index: 3, size: 3, .. },
    flexible_array_overrun: "struct V { int n; int data[]; };
        int main() { struct V *v = malloc(sizeof(struct V) + 8); v->data[2] = 1; }"
        => RuntimeError::BufferOverrun { index: 2, size: 2, .. },
    strncpy_without_terminator: "int main() { char s[3]; strncpy(s, \"abcdef\", 3); puts(s); }"
        => RuntimeError::InvalidString { .. },
    qsort_past_the_end: "int c(const void *a, const void *b) { return 0; }
        int main() { int a[2] = {1, 2}; qsort(a, 3, sizeof(int), c); }"
        => RuntimeError::BufferOverrun { .. },
    infinite_goto_stops: "int main() { again: if (1) { goto again; } }"
        => RuntimeError::SnapshotLimitExceeded { .. },
    infinite_loop_stops: "int main() { while (1) { } }"
        => RuntimeError::SnapshotLimitExceeded { .. },
}

#[test]
fn failed_assertions_show_their_source() {
    let error = run_error("int main() { int x = 0; assert(x > 0 && x < 9); }");
    assert_eq!(error.message(), "Assertion failed: x > 0 && x < 9");
}

#[test]
fn input_is_read_one_character_at_a_time() {
    let mut interpreter = load(
        "int main() { int n; char a; char b; char line[9];
         scanf(\"%d\", &n); scanf(\"%c\", &a); scanf(\" %c\", &b);
         getchar(); fgets(line, sizeof(line), stdin);
         printf(\"%d %d %c %s\", n, a, b, line); return 0; }",
    );
    interpreter.run().unwrap();
    for line in ["5", "  x", "a line"] {
        assert!(interpreter.is_paused_at_scanf());
        interpreter.provide_scanf_input(line.to_string()).unwrap();
    }
    interpreter.jump_to_end();
    assert!(interpreter.is_execution_complete());
    assert_eq!(output(&interpreter), "5 10 x a line\n");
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
        "int main() { long double x = 1.5; }",
        "int main() { short long x; }",
        "int main() { int n = 2; sizeof(int[n]); }",
        "int sum(int n, ...) { return n; } int main() { }",
        "int f(void) { return 1; } int f(void) { return 2; } int main() { }",
        "struct P { int data[]; int n; }; int main() { }",
        "#define SQ(x) ((x) * (x))\nint main() { return SQ(1, 2); }",
        "enum E { A, B = A / 0 }; int main() { }",
        "enum E { A, A }; int main() { }",
        "int main() { enum E e; }",
        "struct P { int x; }; struct P { int y; }; int main() { }",
        "struct P { int x; } int main() { }",
        "typedef int T; int main() { return T; }",
        "int main() { { typedef int T; } T x; }",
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
        .provide_scanf_input("abc 1 2".to_string())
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

#[test]
fn default_example_runs_to_the_end_without_leaks() {
    let source = include_str!("../examples/default.c");
    let mut interpreter = load(source);
    interpreter.run().unwrap();
    assert_eq!(interpreter.unfreed_blocks(), []);
    assert_eq!(
        output(&interpreter),
        "a is 10\na is 10\nshould run\nTest complete!\nFactorial of 5: 120\n\
         List sum: 6\nDistance squared: 25\n"
    );

    // Every step can be reached again backward
    let steps = interpreter.total_snapshots();
    interpreter.jump_to_end();
    for _ in 1..steps {
        interpreter.step_backward().unwrap();
    }
    assert!(interpreter.step_backward().is_err());
}

#[test]
fn unfreed_blocks_are_counted_without_string_literals() {
    let mut interpreter = load(
        "int main() { char *s = \"text\"; int *a = malloc(8); int *b = malloc(4);
         free(a); return 0; }",
    );
    interpreter.run().unwrap();
    let sizes = interpreter
        .unfreed_blocks()
        .into_iter()
        .map(|(_, size)| size);
    assert_eq!(sizes.collect::<Vec<_>>(), [4]);
}

#[test]
fn scanf_returns_eof_when_the_input_is_closed() {
    let mut interpreter = load(
        "int main() { int n; int sum = 0;
         while (scanf(\"%d\", &n) == 1) { sum += n; }
         printf(\"%d %d\", sum, scanf(\"%d\", &n)); return 0; }",
    );
    interpreter.close_input();
    interpreter
        .rerun_with_input("1 2\n3\n".to_string())
        .unwrap();
    assert!(!interpreter.is_paused_at_scanf());
    assert_eq!(output(&interpreter), "6 -1");
}

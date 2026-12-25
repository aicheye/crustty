//! Tests of the `crustty` command with `--no-ui`.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

fn crustty(args: &[&str], input: &str) -> Run {
    let mut child = Command::new(env!("CARGO_BIN_EXE_crustty"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The program may exit without reading its input
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    let output = child.wait_with_output().unwrap();
    Run {
        code: output.status.code().unwrap(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

/// Run `source` from a temporary file.
fn run(name: &str, source: &str, input: &str) -> Run {
    let file = format!("crustty-cli-{}-{name}", std::process::id());
    let path: PathBuf = std::env::temp_dir().join(file);
    fs::write(&path, source).unwrap();
    let run = crustty(&["--no-ui", path.to_str().unwrap()], input);
    fs::remove_file(&path).unwrap();
    run
}

#[test]
fn prints_output_and_returns_the_exit_code() {
    let source = "int main() { printf(\"hi\\n\"); return 3; }";
    let run = run("ok.c", source, "");
    assert_eq!((run.code, run.stdout.as_str()), (3, "hi\n"));
    assert_eq!(run.stderr, "");
}

#[test]
fn reports_runtime_errors_after_the_output() {
    let source = "int main() {\n  int a[2];\n  printf(\"before\\n\");\n  a[2] = 1;\n  return 0;\n}";
    let run = run("bug.c", source, "");
    assert_eq!((run.code, run.stdout.as_str()), (1, "before\n"));
    assert!(run
        .stderr
        .contains("Buffer overrun: index 2, size 2 at line 4"));
}

#[test]
fn reports_parse_errors() {
    let run = run("typo.c", "int main() {\n  int x = ;\n}", "");
    assert_eq!((run.code, run.stdout.as_str()), (1, ""));
    assert!(run.stderr.contains("typo.c:2:11: error:"), "{}", run.stderr);
}

#[test]
fn reports_unfreed_memory() {
    let source = "int main() { int *p = malloc(8); return 0; }";
    let run = run("leak.c", source, "");
    assert_eq!(run.code, 0);
    assert!(run
        .stderr
        .contains("8 bytes in 1 heap block was never freed"));
}

#[test]
fn reads_standard_input() {
    let source = "int main() { int a; int b; printf(\"? \"); scanf(\"%d\", &a);
        scanf(\"%d\", &b); printf(\"%d\\n\", a * b); return 0; }";
    let run = run("input.c", source, "6\n7\n");
    assert_eq!((run.code, run.stdout.as_str()), (0, "? 42\n"));
}

/// Write files to a new folder and run `args` in it.
fn run_files(name: &str, files: &[(&str, &str)], args: &[&str]) -> Run {
    let folder = format!("crustty-cli-{}-{name}", std::process::id());
    let folder = std::env::temp_dir().join(folder);
    fs::create_dir_all(&folder).unwrap();
    for (file, source) in files {
        fs::write(folder.join(file), source).unwrap();
    }
    let paths: Vec<_> = args.iter().map(|arg| folder.join(arg)).collect();
    let mut args = vec!["--no-ui"];
    args.extend(paths.iter().map(|path| path.to_str().unwrap()));
    let run = crustty(&args, "");
    fs::remove_dir_all(&folder).unwrap();
    run
}

const LIST_H: &str = "#ifndef LIST_H\n#define LIST_H\nstruct list;
struct list *create(int n);\nint length(const struct list *l);\n#endif\n";
const LIST_C: &str = "#include \"list.h\"\n#include <stdlib.h>
struct node { int v; };\nstruct list { int length; struct node first; };
static int helper(int n) { return n + 1; }
struct list *create(int n) {
  assert(n > 0);
  struct list *l = malloc(sizeof(struct list)); l->length = helper(n);
  return l;\n}\nint length(const struct list *l) { return l->length; }\n";

#[test]
fn a_header_adds_its_source_file() {
    let main = "#include <stdio.h>\n#include \"list.h\"\n#include \"list.h\"
struct node { char name[4]; };\nstatic int helper(int n) { return n * 10; }
int main(void) {\n  struct node n = {\"abc\"};
  struct list *l = create(helper(2));
  printf(\"%d %s %zu\\n\", length(l), n.name, sizeof n);
  free(l);\n  return 0;\n}\n";
    let files = [("list.h", LIST_H), ("list.c", LIST_C), ("main.c", main)];
    let run = run_files("project", &files, &["main.c"]);
    assert_eq!((run.code, run.stdout.as_str()), (0, "21 abc 4\n"));
    assert_eq!(run.stderr, "");
}

#[test]
fn errors_name_their_file_and_line() {
    let main = "#include \"list.h\"\n\nint main(void) { create(0); }\n";
    let files = [("list.h", LIST_H), ("list.c", LIST_C), ("main.c", main)];
    let run = run_files("assert", &files, &["main.c"]);
    assert_eq!(run.code, 1);
    let expected = "list.c: error: Assertion failed: n > 0 at line 7";
    assert!(run.stderr.contains(expected), "{}", run.stderr);

    let files = [("a.h", "int x = ;\n"), ("a.c", "\n#include \"a.h\"\n")];
    let run = run_files("parse", &files, &["a.c"]);
    assert!(run.stderr.contains("a.h:1:9: error:"), "{}", run.stderr);
}

#[test]
fn several_files_can_be_named() {
    let files = [
        ("a.c", "int f(void);\nint main(void) { return f(); }\n"),
        ("b.c", "int f(void) { return 7; }\n"),
        ("c.c", "int f(void) { return 8; }\n"),
    ];
    assert_eq!(run_files("two", &files, &["a.c", "b.c"]).code, 7);
    let run = run_files("twice", &files, &["a.c", "b.c", "c.c"]);
    assert!(run.stderr.contains("'f' is already defined"));
}

#[test]
fn exit_and_stderr_work() {
    let source = "void stop(void) { fprintf(stderr, \"oops\\n\"); exit(4); }
        int main(void) { printf(\"out\\n\"); stop(); return 0; }";
    let run = run("exit.c", source, "");
    assert_eq!((run.code, run.stdout.as_str()), (4, "out\n"));
    assert_eq!(run.stderr, "oops\n");
}

#[test]
fn the_cs136_library_works() {
    let source = "#include \"cs136.h\"\nint main(void) {
  int sum = 0;\n  while (true) {\n    int n = read_int();
    if (n == READ_INT_FAIL) { break; }\n    sum += n;\n  }
  trace_int(sum * 2);\n  printf(\"%d\\n\", sum);\n}";
    let run = run("trace.c", source, "1 2\n3\n");
    assert_eq!((run.code, run.stdout.as_str()), (0, "6\n"));
    assert!(run.stderr.contains("|main|9] >> sum * 2 => 12"));
}

#[test]
fn bad_arguments_are_errors() {
    for args in [&[][..], &["--nope"], &["a.c", "b.c"], &["missing.c"]] {
        let run = crustty(args, "");
        assert_eq!(run.code, 1, "{args:?}");
        assert!(run.stderr.starts_with("Error:"), "{}", run.stderr);
    }
}

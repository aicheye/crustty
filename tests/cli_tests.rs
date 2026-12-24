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
        .contains("bug.c: error: Buffer overrun at line 4"));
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

#[test]
fn opens_a_saved_run() {
    let source = "int main() { int a; scanf(\"%d\", &a); return a; }";
    let saved = format!(
        "crustty-run 1\nname a.c\nstep 0\nsource {}\n{source}\ninput 1\n9\n",
        source.len()
    );
    assert_eq!(run("a.crustty", &saved, "").code, 9);

    let run = run("cut.crustty", &saved[..60], "");
    assert_eq!(run.code, 1);
    assert!(run.stderr.contains("Cannot open"), "{}", run.stderr);
}

#[test]
fn bad_arguments_are_errors() {
    for args in [&[][..], &["--nope"], &["a.c", "b.c"], &["missing.c"]] {
        let run = crustty(args, "");
        assert_eq!(run.code, 1, "{args:?}");
        assert!(run.stderr.starts_with("Error:"), "{}", run.stderr);
    }
}

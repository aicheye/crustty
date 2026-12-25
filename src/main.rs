//! CRusTTY: Time-Travel C Interpreter with Memory Visualization
//!
//! Binary entry point. Reads a C program, executes it to build the full
//! snapshot history, then either opens the TUI at the first step or, with
//! `--no-ui`, prints the output and any error.

use crustty::interpreter::engine::Interpreter;
use crustty::parser::ast::{find_line, Program, SourceFile};
use crustty::parser::parse::Parser;
use crustty::parser::project::{load_project, Project};
use crustty::snapshot::TerminalLineKind;
use crustty::ui::app::ErrorState;
use crustty::ui::App;

use std::error::Error;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use crossterm::{
    execute,
    terminal::{
        disable_raw_mode, enable_raw_mode, EnterAlternateScreen,
        LeaveAlternateScreen,
    },
};
use ratatui::{backend::CrosstermBackend, Terminal};

/// Reserved native stack for the interpreter thread.
///
/// The tree-walking interpreter recurses through the host stack in proportion
/// to the C program's call depth, so a deeply recursive program can consume far
/// more stack than the default main-thread allowance. Running the whole program
/// on a thread with a generous stack guarantees the interpreter's call-depth cap
/// (`MAX_CALL_DEPTH`) surfaces as a clean `RuntimeError` instead of ever
/// overflowing the native stack.
const INTERPRETER_STACK_SIZE: usize = 256 * 1024 * 1024;

/// Memory limit of the snapshot history (1 GB)
const SNAPSHOT_LIMIT: usize = 1024 * 1024 * 1024;

const USAGE: &str = "\
Usage: crustty <file.c>...      Run your own C program
       crustty default          Run the bundled example

Options:
      --no-ui      Print the output and any error, without opening the screen
  -h, --help       Show this help
  -V, --version    Show the version";

type AppResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

fn main() -> Result<ExitCode, Box<dyn Error>> {
    // Run everything on a worker thread with a large stack (see
    // INTERPRETER_STACK_SIZE). `join` propagates a panic; a returned error is
    // forwarded to the process exit.
    let worker = std::thread::Builder::new()
        .name("crustty".to_string())
        .stack_size(INTERPRETER_STACK_SIZE)
        .spawn(run_app)?;

    match worker.join() {
        Ok(result) => result.map_err(|e| -> Box<dyn Error> { e }),
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

fn run_app() -> AppResult<ExitCode> {
    let mut no_ui = false;
    let mut files = Vec::new();
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "-V" | "--version" => {
                println!("crustty {}", env!("CARGO_PKG_VERSION"));
                return Ok(ExitCode::SUCCESS);
            }
            "-h" | "--help" => {
                println!("{}", USAGE);
                return Ok(ExitCode::SUCCESS);
            }
            "--no-ui" => no_ui = true,
            _ if arg.starts_with('-') => {
                eprintln!("Error: Unexpected argument '{}'\n\n{}", arg, USAGE);
                return Ok(ExitCode::FAILURE);
            }
            _ => files.push(arg),
        }
    }
    if files.is_empty() {
        eprintln!("Error: No input file provided\n\n{}", USAGE);
        return Ok(ExitCode::FAILURE);
    }

    let project = match load(&files) {
        Ok(project) => project,
        Err(message) => {
            eprintln!("Error: {}", message);
            return Ok(ExitCode::FAILURE);
        }
    };

    if no_ui {
        return run_without_ui(project);
    }
    run_ui(project)?;
    Ok(ExitCode::SUCCESS)
}

/// Read a C program.
fn load(names: &[String]) -> Result<Project, String> {
    if names == ["default"] {
        let source = include_str!("../examples/default.c").to_string();
        let files = vec![SourceFile {
            name: "default.c".to_string(),
            lines_before: 0,
            lines: source.lines().count(),
        }];
        let program = Parser::new(&source).and_then(|mut p| p.parse_program());
        return Ok(Project {
            program: program.map(|program| Program {
                files: files.clone(),
                ..program
            }),
            source,
            files,
        });
    }

    let paths: Vec<&Path> = names.iter().map(Path::new).collect();
    for (name, path) in names.iter().zip(&paths) {
        if !path.exists() {
            return Err(format!("File '{}' not found", name));
        }
    }
    load_project(&paths)
        .map_err(|e| format!("Cannot read '{}': {}", names.join("', '"), e))
}

/// Run the program and print what it prints. The exit code is the program's
/// own, or 1 after an error.
fn run_without_ui(project: Project) -> AppResult<ExitCode> {
    let files = project.files;
    let program = match project.program {
        Ok(program) => program,
        Err(error) => {
            let (name, line) = find_line(&files, error.location.line);
            let column = error.location.column;
            eprintln!("{}:{}:{}: error: {}", name, line, column, error.message);
            return Ok(ExitCode::FAILURE);
        }
    };

    let mut interpreter = Interpreter::new(program, SNAPSHOT_LIMIT);
    let mut result = interpreter.run();
    let mut printed = 0;
    if interpreter.is_paused_at_scanf() {
        // Show the prompt before waiting for input
        printed = print_output(&interpreter, printed)?;
        let mut input = Vec::new();
        io::stdin().read_to_end(&mut input)?;
        interpreter.close_input();
        let input = String::from_utf8_lossy(&input).into_owned();
        result = interpreter.rerun_with_input(input);
    }
    print_output(&interpreter, printed)?;

    if let Err(error) = result {
        match error.location() {
            Some(location) => {
                let (name, line) = find_line(&files, location.line);
                let message = error.message();
                eprintln!("{}: error: {} at line {}", name, message, line);
            }
            None => eprintln!("{}: error: {}", files[0].name, error),
        }
        return Ok(ExitCode::FAILURE);
    }
    let unfreed = interpreter.unfreed_blocks();
    if !unfreed.is_empty() {
        let bytes: usize = unfreed.iter().map(|(_, size)| size).sum();
        eprintln!(
            "{}: note: {} bytes in {} heap block{} never freed",
            files[0].name,
            bytes,
            unfreed.len(),
            if unfreed.len() == 1 { " was" } else { "s were" }
        );
    }
    let code = interpreter.return_value().and_then(|v| v.as_int());
    Ok(ExitCode::from(code.unwrap_or(0) as u8))
}

/// Print the output after the first `skip` entries. Returns the new count.
fn print_output(interpreter: &Interpreter, skip: usize) -> io::Result<usize> {
    let lines = &interpreter.terminal().lines;
    let mut stdout = io::stdout().lock();
    for line in lines.iter().skip(skip) {
        match line.kind {
            TerminalLineKind::Output => {
                stdout.write_all(line.text.as_bytes())?;
            }
            TerminalLineKind::Error => {
                stdout.flush()?;
                eprint!("{}", line.text);
            }
            TerminalLineKind::Input => {}
        }
    }
    stdout.flush()?;
    Ok(lines.len())
}

fn run_ui(project: Project) -> AppResult<()> {
    let Project {
        source,
        files,
        program,
    } = project;
    let (program, parse_error) = match program {
        Ok(program) => (program, None),
        Err(e) => {
            let error = ErrorState::ParseError {
                message: e.message,
                location: e.location,
            };
            let program = Program {
                files: files.clone(),
                ..Program::new()
            };
            (program, Some(error))
        }
    };

    // Run to the end to build the history. A runtime error is kept in the
    // interpreter and shown when the user steps to it.
    eprintln!("Running {}...", files[0].name);
    let mut interpreter = Interpreter::new(program, SNAPSHOT_LIMIT);
    if parse_error.is_none() {
        let _ = interpreter.run();
        let _ = interpreter.rewind_to_start();
    }

    // On a panic, restore the terminal before printing the message
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
        default_hook(info);
    }));

    // Set up terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = match parse_error {
        Some(error) => App::new_with_error(interpreter, source, error),
        None => App::new(interpreter, source),
    };
    let res = app.run(&mut terminal);

    // Restore terminal
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    if let Err(err) = res {
        eprintln!("Error: {:?}", err);
    }

    Ok(())
}

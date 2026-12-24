//! CRusTTY: Time-Travel C Interpreter with Memory Visualization
//!
//! Binary entry point. Reads a C program or a saved run, executes it to build
//! the full snapshot history, then either opens the TUI at the first step or,
//! with `--no-ui`, prints the output and any error.

use crustty::interpreter::engine::Interpreter;
use crustty::parser::ast::Program;
use crustty::parser::parse::{ParseError, Parser};
use crustty::saved_run::SavedRun;
use crustty::snapshot::TerminalLineKind;
use crustty::ui::app::ErrorState;
use crustty::ui::App;

use std::error::Error;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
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
Usage: crustty <file.c>         Run your own C program
       crustty default          Run the bundled example
       crustty <file.crustty>   Open a run you saved with 'w'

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
    let mut file = None;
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
            _ if arg.starts_with('-') || file.is_some() => {
                eprintln!("Error: Unexpected argument '{}'\n\n{}", arg, USAGE);
                return Ok(ExitCode::FAILURE);
            }
            _ => file = Some(arg),
        }
    }
    let Some(file) = file else {
        eprintln!("Error: No input file provided\n\n{}", USAGE);
        return Ok(ExitCode::FAILURE);
    };

    let (run, save_path) = match load(&file) {
        Ok(loaded) => loaded,
        Err(message) => {
            eprintln!("Error: {}", message);
            return Ok(ExitCode::FAILURE);
        }
    };
    let program = Parser::new(&run.source).and_then(|mut p| p.parse_program());

    if no_ui {
        return run_without_ui(&run, program);
    }
    run_ui(run, save_path, program)?;
    Ok(ExitCode::SUCCESS)
}

/// Read a C program or a saved run. Also returns where `w` saves to.
fn load(file: &str) -> Result<(SavedRun, PathBuf), String> {
    let new_run = |name: String, source: String| SavedRun {
        name,
        source,
        input: String::new(),
        step: 0,
    };
    if file == "default" {
        let source = include_str!("../examples/default.c").to_string();
        let path = SavedRun::path_for(Path::new("default.c"));
        return Ok((new_run("default.c".to_string(), source), path));
    }

    let path = Path::new(file);
    if !path.exists() {
        return Err(format!("File '{}' not found", file));
    }
    let text = fs::read_to_string(path)
        .map_err(|e| format!("Cannot read '{}': {}", file, e))?;
    if SavedRun::is_saved_run(&text) {
        let run = SavedRun::parse(&text)
            .map_err(|e| format!("Cannot open '{}': {}", file, e))?;
        return Ok((run, path.to_path_buf()));
    }
    let name = path.file_name().unwrap_or(path.as_os_str());
    let name = name.to_string_lossy().into_owned();
    Ok((new_run(name, text), SavedRun::path_for(path)))
}

/// Run the program and print what it prints. The exit code is the program's
/// own, or 1 after an error.
fn run_without_ui(
    run: &SavedRun,
    program: Result<Program, ParseError>,
) -> AppResult<ExitCode> {
    let program = match program {
        Ok(program) => program,
        Err(error) => {
            eprintln!(
                "{}:{}:{}: error: {}",
                run.name,
                error.location.line,
                error.location.column,
                error.message
            );
            return Ok(ExitCode::FAILURE);
        }
    };

    let mut interpreter = Interpreter::new(program, SNAPSHOT_LIMIT);
    let mut result = interpreter.run();
    let mut printed = 0;
    if interpreter.is_paused_at_scanf() {
        // Show the prompt before waiting for input
        printed = print_output(&interpreter, printed)?;
        let mut input = run.input.clone();
        if input.is_empty() {
            io::stdin().read_to_string(&mut input)?;
        }
        interpreter.close_input();
        result = interpreter.rerun_with_input(input);
    }
    print_output(&interpreter, printed)?;

    if let Err(error) = result {
        eprintln!("{}: error: {}", run.name, error);
        return Ok(ExitCode::FAILURE);
    }
    let unfreed = interpreter.unfreed_blocks();
    if !unfreed.is_empty() {
        let bytes: usize = unfreed.iter().map(|(_, size)| size).sum();
        eprintln!(
            "{}: note: {} bytes in {} heap block{} never freed",
            run.name,
            bytes,
            unfreed.len(),
            if unfreed.len() == 1 { " was" } else { "s were" }
        );
    }
    let code = interpreter.return_value().and_then(|v| v.as_int());
    Ok(ExitCode::from(code.unwrap_or(0) as u8))
}

/// Print the output after the first `skip` bytes. Returns the total length.
fn print_output(interpreter: &Interpreter, skip: usize) -> io::Result<usize> {
    let lines = &interpreter.terminal().lines;
    let output: String = lines
        .iter()
        .filter(|line| line.kind == TerminalLineKind::Output)
        .map(|line| line.text.as_str())
        .collect();
    let mut stdout = io::stdout().lock();
    stdout.write_all(&output.as_bytes()[skip.min(output.len())..])?;
    stdout.flush()?;
    Ok(output.len())
}

fn run_ui(
    run: SavedRun,
    save_path: PathBuf,
    program: Result<Program, ParseError>,
) -> AppResult<()> {
    let (program, parse_error) = match program {
        Ok(program) => (program, None),
        Err(e) => {
            let error = ErrorState::ParseError {
                message: e.message,
                location: e.location,
            };
            (Program::new(), Some(error))
        }
    };

    // Run to the end to build the history. A runtime error is kept in the
    // interpreter and shown when the user steps to it.
    eprintln!("Running {}...", run.name);
    let mut interpreter = Interpreter::new(program, SNAPSHOT_LIMIT);
    if parse_error.is_none() {
        let _ = if run.input.is_empty() {
            interpreter.run()
        } else {
            interpreter.rerun_with_input(run.input.clone())
        };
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
        Some(error) => App::new_with_error(interpreter, run.source, error),
        None => App::new(interpreter, run.source),
    };
    app.program_name = run.name;
    app.save_path = Some(save_path);
    app.open_at(run.step);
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

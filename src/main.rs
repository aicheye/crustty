//! CRusTTY: Time-Travel C Interpreter with Memory Visualization
//!
//! Binary entry point. Parses CLI arguments, reads the source file (or the
//! bundled `default` example), runs the interpreter to build the full snapshot
//! history, then hands control to the ratatui-based TUI loop.
//!
//! # Execution sequence
//!
//! 1. Parse CLI arguments → source path or `"default"` keyword
//! 2. Lex + parse source → `Program` AST (parse errors are surfaced in the TUI)
//! 3. `Interpreter::run()` → executes fully, building snapshot history
//! 4. `interpreter.rewind_to_start()` → reset cursor to snapshot 0
//! 5. `App::run()` → ratatui event loop until the user quits

use crustty::interpreter;
use crustty::parser;
use crustty::ui;

use std::fs;
use std::io;
use std::path::Path;

use crossterm::{
    execute,
    terminal::{
        disable_raw_mode, enable_raw_mode, EnterAlternateScreen,
        LeaveAlternateScreen,
    },
};
use ratatui::{backend::CrosstermBackend, Terminal};

use interpreter::engine::Interpreter;
use parser::ast::Program;
use parser::parse::Parser;
use ui::app::ErrorState;
use ui::App;

/// Reserved native stack for the interpreter thread.
///
/// The tree-walking interpreter recurses through the host stack in proportion
/// to the C program's call depth, so a deeply recursive program can consume far
/// more stack than the default main-thread allowance. Running the whole program
/// on a thread with a generous stack guarantees the interpreter's call-depth cap
/// (`MAX_CALL_DEPTH`) surfaces as a clean `RuntimeError` instead of ever
/// overflowing the native stack.
const INTERPRETER_STACK_SIZE: usize = 256 * 1024 * 1024;

const USAGE: &str = "\
Usage: crustty <file.c>    Run your own C program
       crustty default     Run the bundled example

Options:
  -h, --help       Show this help
  -V, --version    Show the version";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Run everything on a worker thread with a large stack (see
    // INTERPRETER_STACK_SIZE). `join` propagates a panic; a returned error is
    // forwarded to the process exit.
    let worker = std::thread::Builder::new()
        .name("crustty".to_string())
        .stack_size(INTERPRETER_STACK_SIZE)
        .spawn(run_app)?;

    match worker.join() {
        Ok(result) => result.map_err(|e| -> Box<dyn std::error::Error> { e }),
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

fn run_app() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Parse command-line arguments
    let args: Vec<String> = std::env::args().collect();

    // Get the first argument
    let arg = if args.len() < 2 {
        eprintln!("Error: No input file provided\n\n{}", USAGE);
        std::process::exit(1);
    } else {
        &args[1]
    };

    match arg.as_str() {
        "-V" | "--version" => {
            println!("crustty {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        "-h" | "--help" => {
            println!("{}", USAGE);
            return Ok(());
        }
        _ => {}
    }

    // Determine source code and filename for display
    let (source, filename) = match arg.as_str() {
        "default" => (
            include_str!("../examples/default.c").to_string(),
            "examples/default.c",
        ),
        _ => {
            let path = Path::new(arg);
            if !path.exists() {
                eprintln!("Error: File '{}' not found", arg);
                std::process::exit(1);
            }
            (fs::read_to_string(path)?, arg.as_str())
        }
    };

    // Parse the source code
    eprintln!("Parsing {}...", filename);
    let (program, parse_error) = match Parser::new(&source) {
        Ok(mut parser) => match parser.parse_program() {
            Ok(prog) => {
                eprintln!(
                    "Parsed successfully. Found {} top-level declarations.",
                    prog.nodes.len()
                );
                (prog, None)
            }
            Err(e) => {
                eprintln!("Parser error: {}", e);
                eprintln!("Entering TUI to show error...");
                // Create empty program and store error
                let error = ErrorState::ParseError {
                    message: e.message.clone(),
                    location: e.location,
                };
                (Program { nodes: Vec::new() }, Some(error))
            }
        },
        Err(e) => {
            eprintln!("Parser initialization error: {}", e);
            eprintln!("Entering TUI to show error...");
            // Create empty program and store error
            let error = ErrorState::ParseError {
                message: e.message.clone(),
                location: e.location,
            };
            (Program { nodes: Vec::new() }, Some(error))
        }
    };

    // Create interpreter with snapshot memory limit (1 GB)
    let snapshot_limit = 1024 * 1024 * 1024;
    let mut interpreter = Interpreter::new(program, snapshot_limit);

    // Run execution to build history
    // Note: We intentionally don't pass runtime errors to the App initially.
    // The error will be shown when the user steps forward to the line where it occurred.
    if parse_error.is_none() {
        eprintln!("Executing program...");
        match interpreter.run() {
            Ok(()) => {
                if interpreter.is_paused_at_scanf() {
                    eprintln!(
                        "Execution paused at scanf (waiting for input in TUI). Snapshots so far: {}",
                        interpreter.total_snapshots()
                    );
                } else {
                    eprintln!("Execution completed successfully.");
                    eprintln!(
                        "Total snapshots: {}",
                        interpreter.total_snapshots()
                    );
                }
            }
            Err(e) => {
                eprintln!("Runtime error: {:?}", e);
                eprintln!("Error will be shown when stepping to the error line in TUI...");
            }
        }
    }

    // Rewind to the beginning for TUI
    if let Err(e) = interpreter.rewind_to_start() {
        eprintln!("Warning: Failed to rewind to start: {:?}", e);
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

    // Create and run app
    // Only show parse errors initially; runtime errors will appear when stepping to them
    let mut app = if let Some(error) = parse_error {
        App::new_with_error(interpreter, source, error)
    } else {
        App::new(interpreter, source)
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

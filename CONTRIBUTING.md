# Contributing to CRusTTY

Fixes, new C features and clearer error messages are all welcome.

| I want to | Go to |
|---|---|
| run my own version | [Set up](#set-up) |
| send a change | [Pull requests](#pull-requests) |
| find the code for something | [Where things are](#where-things-are) |
| add a C feature or a built-in function | [Add to C](#add-to-c) |
| test a change | [Tests](#tests) |
| publish a version | [Release](#release) |

For an idea of what to work on, see the
[C that does not work yet](docs/guide.md#supported-c) or the
[open issues](https://github.com/aicheye/crustty/issues).

## Set up

1. Install [Rust](https://rustup.rs) 1.88 or newer, and
   [pre-commit](https://pre-commit.com/#install).

2. Get the code and turn on the checks:

   ```sh
   git clone https://github.com/aicheye/crustty
   cd crustty
   pre-commit install
   ```

3. Run your version:

   ```sh
   cargo run -- default
   cargo run -- path/to/file.c
   ```

## Pull requests

1. Branch from `main`, with one change per commit.

2. Add a [test](#tests).

3. Run the checks:

   ```sh
   pre-commit run --all-files
   ```

4. Open the pull request. Say what it changes, why, and how you tested it.

Commit titles follow [Conventional Commits](https://www.conventionalcommits.org),
such as `fix(parser): accept a trailing comma`.

| In the code | Do this |
|---|---|
| hash maps | use `FxHashMap` from `rustc-hash`, not the standard `HashMap` |
| errors | return a `RuntimeError` instead of calling `unwrap()` |
| Clippy warnings | fix them instead of silencing them |
| public types and functions | give them a `///` comment |
| interpreter internals | keep them `pub(crate)` |

## Where things are

CRusTTY runs the program to the end first and saves a snapshot at each step. The
screen moves through the snapshots, so stepping back does not run anything again.

```text
source → lexer → parser → interpreter → snapshots → screen
```

| To change | Look in |
|---|---|
| which C is accepted | `src/parser/` |
| macros | `src/parser/macros.rs` |
| programs of several files | `src/parser/project.rs` |
| constants and types of the library, such as `INT_MAX` | `src/parser/symbols.rs` |
| what a statement or expression does | `src/interpreter/statements.rs`, `src/interpreter/expressions.rs` |
| operators, and reading or writing variables | `src/interpreter/ops/` |
| type checks | `src/interpreter/type_system.rs` |
| built-in functions | `src/interpreter/builtins.rs` |
| `printf` and `scanf` formats | `src/interpreter/format.rs`, `src/interpreter/input.rs` |
| error messages | `src/interpreter/errors.rs` |
| the stack and heap | `src/memory/` |
| stepping and history | `src/interpreter/engine.rs`, `src/snapshot/mod.rs` |
| keys | `src/ui/app.rs` |
| a pane, or the colours | `src/ui/panes/`, `src/ui/theme.rs` |
| command-line options | `src/main.rs` |

## Add to C

### A built-in function

1. Add its prototype to `src/interpreter/prototypes.rs`. Arguments are checked
   and converted to these types.
2. Add it to `run_builtin` in `src/interpreter/builtins.rs`.
3. Add it to the [guide](docs/guide.md#supported-c).

### A language feature

1. Add its tokens in `src/parser/lexer.rs`.
2. Add its node in `src/parser/ast.rs`, and parse it in `declarations.rs`,
   `statements.rs` or `expressions.rs`.
3. Run it in `src/interpreter/`.
4. Add it to the [guide](docs/guide.md#supported-c).

## Tests

| To test | Add |
|---|---|
| a C feature | `tests/programs/name.c`, and gcc's output for it in `name.out` |
| an error | a test in `tests/program_tests.rs` |
| the screen or keys | a test in `src/ui/app_tests.rs`, which needs no terminal |
| a command-line option | a test in `tests/cli_tests.rs` |
| arithmetic | a test in `tests/arithmetic_tests.rs` |
| stepping, input, or anything else | a test in `tests/integration_test.rs` |

| To run | Run |
|---|---|
| all tests | `cargo test` |
| one file | `cargo test --test program_tests` |
| all, and show what they print | `cargo test -- --nocapture` |

## Release

1. Set the version in `Cargo.toml`, and run `cargo check` to update `Cargo.lock`.

2. In `CHANGELOG.md`, change `Unreleased` to the version, such as `1.2.0`.

3. Commit and push to `main`, then push a signed tag that matches:

   ```sh
   git tag -s v1.2.0 -m v1.2.0
   git push origin v1.2.0
   ```

4. Wait for GitHub to build the binaries into a
   [draft release](https://github.com/aicheye/crustty/releases), with the
   changelog as its text. Read it, then publish it.

Publishing the draft also publishes the crate to crates.io. The README there
leaves out the Develop section.

| Good to know | |
|---|---|
| pre-releases | a version such as `1.2.0-alpha.1` does not go to crates.io |
| no token | crates.io trusts `publish.yml` by its name, so do not rename it |

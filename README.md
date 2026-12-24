# CRusTTY

Human readable time-travel C debugger

![CRusTTY paused inside a function, with the source, output, call stack and heap](docs/step.png)

## Install

CRusTTY runs on Linux, macOS and Windows.

1. Install [Rust](https://rustup.rs) 1.88 or newer.

2. Install CRusTTY:

   ```sh
   cargo install --locked crustty
   ```

3. Try the bundled example, then your own file:

   ```sh
   crustty default
   crustty path/to/file.c
   ```

Press `→` to run a line, `←` to go back, and `q` to quit.

| Later | Run |
|---|---|
| update | the command in step 2 again |
| uninstall | `cargo uninstall crustty` |

Without Rust, download a binary from the
[latest release](https://github.com/aicheye/crustty/releases/latest), unpack it,
and move it to a folder on your `PATH`.

## Go back in time

`←` undoes a line, with every variable and heap block as it was. `s` steps over
a function call or loop, `Enter` goes to the end, and `Backspace` to the start.

## Find memory bugs

CRusTTY stops at the line that breaks a rule, even when a compiled program would
keep running. Step back from there to see how it happened.

![The program stopped at a use-after-free, with the line in red](docs/error.png)

It finds out-of-bounds access, uninitialized reads, use-after-free, double free
and [more](docs/guide.md#errors).

## Type input

At a `scanf`, type the input and press `Enter`. Then keep stepping with `→`.

![A program waiting for a number at a scanf](docs/input.png)

## Save a run

Press `w` to save the program, its input and the current step to a file. Open it
later, or send it to someone, with `crustty file.crustty`.

To only see the output and any error, run `crustty --no-ui file.c`.

## Supported C

CRusTTY covers the C of a first course: `int`, `char`, structs, enums, pointers,
arrays, control flow, macros, `malloc` and `printf`. It has no `float`.
See [the full list](docs/guide.md#supported-c).

## Develop

```sh
git clone https://github.com/aicheye/crustty
cd crustty
cargo run -- default
```

[Contributing](CONTRIBUTING.md) says where things are and what to run before a
pull request. It also says how to [make a release](CONTRIBUTING.md#release).

## More

- [Guide](docs/guide.md): all keys, errors and supported C
- [Changelog](CHANGELOG.md)

## License

[MIT](LICENSE.md)

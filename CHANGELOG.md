# Changelog

## Unreleased

### Added

- All of the C in CS 137 and CS 136:
  - Types: `short`, `long`, `long long`, `unsigned`, `float`, `double`, `bool`,
    `size_t`, and function pointers
  - Arrays with a size known only at run time, and at the end of a struct
  - `static`, `extern`, `{.x = 1}`, `{[3] = 1}`, and `(struct point){1, 2}`
  - `#if`, `#ifdef`, and the like
  - `assert`, `realloc`, `qsort`, `rand`, `math.h`, `ctype.h`, and more of
    `stdio.h`, `stdlib.h`, and `string.h`
- Programs of several files: `crustty a.c b.c`, or `crustty main.c` if it
  includes the headers of the others
- `Ctrl+D` ends the input

### Changed

- Long runs of equal array elements share one line in the call stack and heap
- `scanf` reads one character at a time, as in C: `%c` after a number reads the
  end of the line, and `" %c"` skips it
- Structs have the same padding as with gcc, so `sizeof` gives the same result
- `sizeof` and `strlen` give a `size_t`, and `'a' + 1L` is a `long`
- `printf` stops with an error if a value does not match its `%`
- `int *const p` cannot be changed
- For users of the Rust library: `Value`, `BaseType`, and `AstNode` have new
  variants, and `Program` and `Type` have new fields

### Fixed

- `putchar` and `%c` print characters such as `é` byte by byte, as in C
- The line of a parse error is highlighted

## 2.0.1

### Changed

- The README on crates.io leaves out the section about developing CRusTTY

## 2.0.0

### Removed

- Saving a run with `w`, and opening `.crustty` files

### Added

- An error marks the memory it is about, and scrolls to it. After a
  use-after-free or double free, the freed block is shown again

### Changed

- Error messages are shorter, and have more room in the status bar
- For users of the Rust library: `saved_run` is gone, and some `RuntimeError`
  variants have new fields

### Fixed

- The keys in the status bar no longer move when you play or pause
- The keys in the status bar are readable with every terminal color scheme

## 1.2.0

### Added

- `typedef`, `enum`, macros with arguments, and `#undef`
- `goto` into a nested block
- Struct definitions inside functions, without a name, or with variables
- `--no-ui` prints the output and any error without opening the screen
- `w` saves a run to a file, and `crustty file.crustty` opens it
- `PgUp`, `PgDn`, `Home`, and `End` scroll the selected pane
- The Heap Memory pane highlights the bytes that the last step changed

### Changed

- Assigning or passing a pointer or struct of another type is an error
- `malloc(0)` and `calloc(0, n)` return a block of 0 bytes, as gcc does
- Large arrays and heap blocks are shown in full, not only the first 1000 rows
- A screen with many heap blocks or function calls draws in under 2 ms; it took
  about 90 ms
- Release downloads are named by version and target, such as
  `crustty-v1.2.0-x86_64-unknown-linux-gnu.tar.gz`
- For users of the Rust library: the scroll state types of the panes are now one
  `ScrollState`, and the render data of the stack and heap panes has other fields

## 1.1.0

### Added

- Global variables, function prototypes, and several variables per declaration
- Initializer lists and string initializers for arrays and structs
- Multi-dimensional arrays and array parameters (`int a[]`)
- Constant macros (`#define SIZE 10`), hex and octal literals
- `&=`, `|=`, `^=`, `<<=`, `>>=`, the comma operator, and backward `goto`
- `&` on array elements and struct fields
- `printf` flags, width, and precision, plus `%i`, `%o`, `%X`, and `%p`
- `calloc`, `puts`, `putchar`, `strlen`, `strcpy`, `strcat`, `strcmp`, `memset`, `memcpy`, `abs`
- `--help`, `--version`, and `Ctrl+C` to quit

### Fixed

- Pointers use their declared type, so `p = malloc(8); p[0] = 1;` works without a cast
- Writing an `int` through a `char *` no longer overwrites the next 3 bytes
- Assignments, arguments, and return values convert between `int` and `char`
- A pointer to a shadowed variable no longer changes the inner variable
- Out-of-bounds heap writes are reported instead of changing the next block
- Uninitialized struct fields and pointers to dead variables are reported
- An infinite loop stops at the 1 GB history limit instead of using all memory
- Freed memory counts as free again
- Play mode no longer quits the program at the last step
- Stepping back works after a runtime error
- The interface no longer lags with very large arrays and heap blocks
- Crashes on non-ASCII source text and on struct pointers to small heap blocks

### Changed

- History steps share unchanged memory
- Reading an uninitialized struct field is an error; it used to read as 0
- Rust 1.88 or later is required

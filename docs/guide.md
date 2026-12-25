# CRusTTY guide

Only remember two keys: `→` runs a line, `←` goes back.

![CRusTTY paused inside a function](step.png)

| I want to | Go to |
|---|---|
| move through a program | [Keys](#keys) |
| understand what is on the screen | [Screen](#screen) |
| type input for `scanf` | [Input](#input) |
| know what an error means | [Errors](#errors) |
| check that my C will run | [Supported C](#supported-c) |
| fix a problem | [Troubleshooting](#troubleshooting) |

## Start

| Command | Does |
|---|---|
| `crustty file.c` | runs your program |
| `crustty a.c b.c` | runs a program that is split over several files |
| `crustty default` | runs the bundled example |
| `crustty --no-ui file.c` | prints the output and any error, without the screen |
| `crustty --help` | shows the commands |

One of the files needs a `main` function. A file that you include, such as
`#include "list.h"`, also adds `list.c` from the same folder, so naming the file
with `main` is enough.

With `--no-ui`, `scanf` reads standard input. The exit code is the one `main`
returns or gives to `exit`, or 1 after an error. A note says if heap memory was never freed.

## Keys

### Move through the program

| Key | Does |
|---|---|
| `→` `←` | one step forward, back |
| `1` to `9` | that many steps forward |
| `s` `a` | step over a loop or function call, forward or back |
| `Enter` `Backspace` | go to the end, the start |
| `Space` | play one step a second, or pause |

### Look around

| Key | Does |
|---|---|
| `Tab` `Shift+Tab` | next, previous pane |
| `↑` `↓` | scroll that pane |
| `PgUp` `PgDn` | scroll that pane by a page |
| `Home` `End` | go to its top, its bottom |
| `q` `Ctrl+C` | quit |

## Screen

| Pane | Shows |
|---|---|
| Source Code | the file that is running, with the line that ran last highlighted |
| Call Stack | each function that is running, and its variables |
| Heap Memory | each block from `malloc`, `calloc` or `realloc`, until you free it |
| Terminal | what the program printed |
| Stored Input | what you typed for `scanf` |

Each variable has its address on the left and its type on the right. To follow a
pointer, find its value among the addresses:

| Address | Is in |
|---|---|
| `0x00000004` and up | the call stack |
| `0x70000000` and up | a function, which is shown by its name |
| `0x7fff0000` and up | the heap |

More than 8 equal elements in a row share one line, such as
`[3..1023] : [uninit]` in the call stack, or `× 1021` in the heap.

`[uninit]` marks a variable that has no value yet. In the heap, `??` is a byte
that has no value yet, and green bytes are the ones the last step changed.

## Input

![A program waiting for a number](input.png)

1. When the program needs input, type the input. `q` and the other letters
   are typed too.
2. Press `Enter`.
3. Press `→` to go on.

To end the input, so that `scanf` returns `EOF`, press `Ctrl+D`.

`Esc` or `←` steps back out of the prompt. Your answers are kept when you step
back, so to give different ones, quit and start again.

## Errors

![The program stopped at a use-after-free](error.png)

When a line goes wrong, it turns red and the message is at the bottom. The memory
it is about turns red too, such as the array that is too small or the block you
already freed. Press `←` to see what led to it. To go straight to an error, press
`Enter`, then `→`.

| Message | Usually means |
|---|---|
| Read from uninitialized variable | you used a variable before giving it a value |
| Buffer overrun | an index is past the end of an array or heap block |
| Null pointer dereference | you followed a pointer that is `NULL` |
| Use-after-free | you used a heap block after `free` |
| Double free | you freed the same block twice |
| Invalid free | you freed an address that did not come from `malloc` |
| Invalid pointer | the pointer's variable is gone, such as a local of a function that returned |
| Attempted to modify const variable | you wrote to a `const` or a string literal |
| Type error | the types do not match, such as an `int *` given to a `char *` |
| Integer overflow | a result does not fit in its type, such as `int` |
| Assertion failed | the condition of an `assert` is false |
| Invalid printf format | the value does not match, such as `%d` for a `double` |
| Stack overflow | a function keeps calling itself, over 1000 calls deep |
| Snapshot memory limit exceeded | a loop never ends |

`Parse Error` means CRusTTY could not read the program. Check for a typo, then
for C that is [not supported](#supported-c).

## Supported C

This covers the C taught in CS 137 and CS 136 at the University of Waterloo.

| | Works |
|---|---|
| numbers | `int`, `char`, `short`, `long`, `long long`, `unsigned`, `float`, `double`, `bool`, `size_t`, `int32_t` and the like |
| other types | structs, `enum`, `typedef`, pointers, function pointers, arrays of any dimension |
| arrays | sizes known only at run time, such as `int a[n]`, and `int data[]` at the end of a struct |
| declarations | globals, prototypes, `const`, `static`, `extern` |
| initializers | `{1, 2}`, `{.x = 1}`, `{[3] = 1}`, `(struct point){1, 2}` |
| control flow | `if`, `while`, `for`, `do`, `switch`, `break`, `continue`, `goto`, `return` |
| operators | arithmetic, logic, bits, comparison, `?:`, `,`, `sizeof`, casts, `+=` and the like |
| preprocessor | `#define`, `#undef`, `#include`, `#if`, `#ifdef`, `#ifndef`, `#elif`, `#else`, `#endif`, `#pragma once` |

These functions are built in, with or without their `#include`:

| Header | Functions |
|---|---|
| `stdio.h` | `printf`, `fprintf`, `sprintf`, `snprintf`, `puts`, `fputs`, `putchar`, `putc`, `fputc`, `fflush`, `scanf`, `sscanf`, `getchar`, `getc`, `fgetc`, `gets`, `fgets` |
| `stdlib.h` | `malloc`, `calloc`, `realloc`, `free`, `exit`, `abs`, `labs`, `llabs`, `atoi`, `atol`, `atof`, `rand`, `srand`, `qsort`, `bsearch` |
| `string.h` | `strlen`, `strcpy`, `strncpy`, `strcat`, `strncat`, `strcmp`, `strncmp`, `strchr`, `strrchr`, `strstr`, `strdup`, `memset`, `memcpy`, `memmove`, `memcmp`, `memchr` |
| `math.h` | `sqrt`, `pow`, `fabs`, `floor`, `ceil`, `round`, `sin`, `cos`, `tan`, `exp`, `log` and most others |
| others | `assert`, all of `ctype.h`, `time`, `clock`, `sleep`, `usleep` |
| `cs136.h` | `read_int`, `read_char`, and the `trace_` functions |

`sleep` does not wait, `clock` counts steps, and `time` stays the same during a
run. `rand` gives the same numbers as gcc on Linux.

| Does not work | Use instead |
|---|---|
| `union`, files | |
| `long double` | `double` |
| your own functions with `...` | an array and its length |
| `#`, `##` and `...` in macros | a function |

## Troubleshooting

| Problem | Do this |
|---|---|
| your shell cannot find `crustty` | add `~/.cargo/bin` to your `PATH` |
| the message at the bottom is cut off | make the terminal wider |
| a big array does not fit | press `Tab` to go to its pane, then `PgDn` or `End` |
| a long program stops early | its history reached 1 GB: use smaller loops or arrays |

To work on CRusTTY itself, see [Contributing](../CONTRIBUTING.md).

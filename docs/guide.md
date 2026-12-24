# CRusTTY guide

Only remember two keys: `→` runs a line, `←` goes back.

![CRusTTY paused inside a function](step.png)

| I want to | Go to |
|---|---|
| move through a program | [Keys](#keys) |
| understand what is on the screen | [Screen](#screen) |
| type input for `scanf` | [Input](#input) |
| save a run, or share it | [Saved runs](#saved-runs) |
| know what an error means | [Errors](#errors) |
| check that my C will run | [Supported C](#supported-c) |
| fix a problem | [Troubleshooting](#troubleshooting) |

## Start

| Command | Does |
|---|---|
| `crustty file.c` | runs your program |
| `crustty default` | runs the bundled example |
| `crustty file.crustty` | opens a [saved run](#saved-runs) |
| `crustty --no-ui file.c` | prints the output and any error, without the screen |
| `crustty --help` | shows the commands |

CRusTTY needs one `.c` file with a `main` function.

With `--no-ui`, `scanf` reads standard input. The exit code is the one `main`
returns, or 1 after an error. A note says if heap memory was never freed.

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
| `w` | [save the run](#saved-runs) |
| `q` `Ctrl+C` | quit |

## Screen

| Pane | Shows |
|---|---|
| Source Code | your program, with the line that ran last highlighted |
| Call Stack | each function that is running, and its variables |
| Heap Memory | each block from `malloc` or `calloc`, until you free it |
| Terminal | what the program printed |
| Stored Input | what you typed for `scanf` |

Each variable has its address on the left and its type on the right. To follow a
pointer, find its value among the addresses:

| Address | Is in |
|---|---|
| `0x00000004` and up | the call stack |
| `0x7fff0000` and up | the heap |

`[uninit]` marks a variable that has no value yet. In the heap, `??` is a byte
that has no value yet, and green bytes are the ones the last step changed.

## Input

![A program waiting for a number](input.png)

1. When the program reaches a `scanf`, type the input. `q` and the other letters
   are typed too.
2. Press `Enter`.
3. Press `→` to go on.

`Esc` or `←` steps back out of the prompt. Your answers are kept when you step
back, so to give different ones, quit and start again.

## Saved runs

Press `w` to save the program, its input and the current step. `list.c` is saved
as `list.crustty` next to it, over the earlier saved run if there is one. The
message at the bottom says where.

`crustty list.crustty` opens it at the same step. The file holds the program too,
so it is all someone else needs.

## Errors

![The program stopped at a use-after-free](error.png)

When a line goes wrong, it turns red and the message is at the bottom. Press `←`
to see what led to it. To go straight to an error, press `Enter`, then `→`.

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
| Integer overflow | a result does not fit in an `int` |
| Stack overflow | a function keeps calling itself, over 1000 calls deep |
| Snapshot memory limit exceeded | a loop never ends |

`Parse Error` means CRusTTY could not read the program. Check for a typo, then
for C that is [not supported](#supported-c).

## Supported C

| | Works |
|---|---|
| types | `int`, `char`, `void`, structs, `enum`, `typedef`, pointers, arrays of any dimension |
| declarations | globals, prototypes, `const`, initializer lists such as `{1, 2}` |
| control flow | `if`, `while`, `for`, `do`, `switch`, `break`, `continue`, `goto`, `return` |
| operators | arithmetic, logic, bits, comparison, `?:`, `,`, `sizeof`, casts, `+=` and the like |
| macros | `#define SIZE 10`, `#define MAX(a, b) ((a) > (b) ? (a) : (b))`, `#undef` |
| input and output | `printf`, `scanf`, `puts`, `putchar` |
| heap | `malloc`, `calloc`, `free` |
| strings and memory | `strlen`, `strcpy`, `strcat`, `strcmp`, `memset`, `memcpy` |
| other | `abs` |

| Does not work | Use instead |
|---|---|
| `float`, `double` | `int` |
| `long`, `short`, `unsigned` | `int` |
| `#` and `...` in macros | a function |
| `static` | a global variable |
| `union`, function pointers, files | |

`#include` lines are skipped, because the functions above are built in. `#ifdef`
and `#if` are skipped too, so the code between them always runs.

## Troubleshooting

| Problem | Do this |
|---|---|
| your shell cannot find `crustty` | add `~/.cargo/bin` to your `PATH` |
| the message at the bottom is cut off | make the terminal wider |
| a big array does not fit | press `Tab` to go to its pane, then `PgDn` or `End` |
| a long program stops early | its history reached 1 GB: use smaller loops or arrays |

To work on CRusTTY itself, see [Contributing](../CONTRIBUTING.md).

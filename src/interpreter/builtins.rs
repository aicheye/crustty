//! Built-in function implementations
//!
//! These functions are handled by the interpreter instead of user code. A
//! program that defines a function with the same name uses its own version.
//! The `prototypes` module declares them, and arguments are converted to those
//! types before a function here runs.
//!
//! `free` keeps the block's data but marks it freed, so later accesses are
//! reported as use-after-free.

use crate::interpreter::engine::Interpreter;
use crate::interpreter::errors::RuntimeError;
use crate::interpreter::format::{parse_spec, Count, Length, Spec};
use crate::interpreter::input::{
    is_space, scan, Input, Scan, Scanned, Stdin, TextInput,
};
use crate::interpreter::ops::place::Place;
use crate::interpreter::prototypes::{
    builtin_type, math_function, MathFunction,
};
use crate::interpreter::random::Random;
use crate::memory::{sizeof_type, value::Value};
use crate::parser::ast::*;
use crate::snapshot::TerminalLineKind;

/// Longest string or padding a built-in will process.
const MAX_STRING_LENGTH: usize = 100_000;

type BuiltinResult = Result<Value, RuntimeError>;

/// Evaluated arguments of a built-in.
#[derive(Default)]
struct Args {
    values: Vec<Value>,
    /// Types of the arguments in place of `...`
    extra_types: Vec<Type>,
    /// The format string if it is a literal, which is then not in memory
    format: Option<Vec<u8>>,
}

impl Args {
    fn int(&self, index: usize) -> i128 {
        self.values[index].as_integer().unwrap_or(0)
    }

    fn double(&self, index: usize) -> f64 {
        self.values[index].as_double().unwrap_or(0.0)
    }

    fn address(&self, index: usize) -> u64 {
        self.values[index].as_pointer().unwrap_or(0)
    }
}

/// Printf arguments, consumed left to right.
struct FormatArgs<'a> {
    values: std::slice::Iter<'a, Value>,
    location: SourceLocation,
}

impl FormatArgs<'_> {
    fn error(&self, message: String) -> RuntimeError {
        format_error(message, self.location)
    }

    fn next(&mut self) -> Result<&Value, RuntimeError> {
        let missing =
            self.error("Not enough arguments for format string".to_string());
        self.values.next().ok_or(missing)
    }

    /// An integer for a specifier that prints a value of type `ty`.
    fn next_integer(
        &mut self,
        specifier: &str,
        ty: &BaseType,
    ) -> Result<i128, RuntimeError> {
        let value = self.next()?.clone();
        let mismatch = |hint: &str| {
            format!(
                "%{} expects {}, got {}{}",
                specifier,
                Type::new(ty.clone()),
                Interpreter::value_type_name(&value),
                hint
            )
        };
        let Some(n) = value.as_integer() else {
            return Err(self.error(mismatch("")));
        };
        // `%d` prints only half of a `long`
        let range = i128::from(i32::MIN)..=i128::from(u32::MAX);
        if ty.number_size() == Some(4) && !range.contains(&n) {
            let hint = format!(" {}, which does not fit", n);
            return Err(self.error(mismatch(&hint)));
        }
        let converted = Value::from_integer(n, ty);
        Ok(converted.and_then(|v| v.as_integer()).unwrap_or(n))
    }

    fn next_double(&mut self, specifier: char) -> Result<f64, RuntimeError> {
        let value = self.next()?.clone();
        match value {
            Value::Float(_) | Value::Double(_) => {
                Ok(value.as_double().unwrap_or(0.0))
            }
            _ => Err(self.error(format!(
                "%{} expects double, got {}",
                specifier,
                Interpreter::value_type_name(&value)
            ))),
        }
    }

    fn next_pointer(&mut self, specifier: &str) -> Result<u64, RuntimeError> {
        let value = self.next()?.clone();
        value.as_pointer().ok_or_else(|| {
            let expected = if specifier == "s" { "char*" } else { "pointer" };
            self.error(format!(
                "%{} expects {}, got {}",
                specifier,
                expected,
                Interpreter::value_type_name(&value)
            ))
        })
    }

    /// Resolve a width or precision. A negative `*` argument returns `Err(n)`
    /// inside the `Ok`.
    fn count(
        &mut self,
        count: Count,
    ) -> Result<Option<Result<usize, usize>>, RuntimeError> {
        let value = match count {
            Count::None => return Ok(None),
            Count::Fixed(n) => Ok(n),
            Count::FromArg => {
                let n = self.next_integer("*", &BaseType::Int)?;
                let size = n.unsigned_abs() as usize;
                if n < 0 {
                    Err(size)
                } else {
                    Ok(size)
                }
            }
        };
        let (Ok(size) | Err(size)) = value;
        if size > MAX_STRING_LENGTH {
            return Err(self.error(format!(
                "Width or precision {} is larger than {}",
                size, MAX_STRING_LENGTH
            )));
        }
        Ok(Some(value))
    }
}

fn format_error(message: String, location: SourceLocation) -> RuntimeError {
    RuntimeError::InvalidPrintfFormat { message, location }
}

/// Position of the format string in the arguments of `name`.
fn format_index(name: &str) -> Option<usize> {
    match name {
        "printf" | "scanf" => Some(0),
        "fprintf" | "sprintf" | "sscanf" => Some(1),
        "snprintf" => Some(2),
        _ => None,
    }
}

impl Interpreter {
    /// Call a built-in, or return `None` if there is none with this name.
    pub(crate) fn call_builtin(
        &mut self,
        name: &str,
        args: &[AstNode],
        location: SourceLocation,
    ) -> Option<BuiltinResult> {
        let function = builtin_type(name)?;
        let args = self.evaluate_builtin_args(name, function, args, location);
        Some(args.and_then(|args| self.run_builtin(name, &args, location)))
    }

    fn evaluate_builtin_args(
        &mut self,
        name: &str,
        function: &FunctionType,
        args: &[AstNode],
        location: SourceLocation,
    ) -> Result<Args, RuntimeError> {
        check_arg_count(name, function, args.len(), location)?;
        let mut result = Args::default();
        for (i, arg) in args.iter().enumerate() {
            let param = function.params.get(i);
            if let (AstNode::StringLiteral(text, _), true) =
                (arg, format_index(name) == Some(i))
            {
                result.format = Some(text.clone());
                result.values.push(Value::Null);
                continue;
            }
            if let Some(param) = param {
                self.check_conversion(arg, param)?;
            }
            let value = self.evaluate_expr(arg)?;
            let value = match param {
                Some(ty) => self.coerce_value_to_type(value, ty, location)?,
                None => {
                    let ty = self.infer_expr_type(arg)?.decay();
                    result.extra_types.push(ty);
                    value
                }
            };
            result.values.push(value);
        }
        Ok(result)
    }

    /// Call a function with evaluated arguments, as `qsort` does.
    fn call_with_values(
        &mut self,
        name: &str,
        values: Vec<Value>,
        location: SourceLocation,
    ) -> BuiltinResult {
        let builtin = builtin_type(name)
            .filter(|_| !self.function_defs.contains_key(name));
        let Some(function) = builtin else {
            return self.run_function(name, values, location);
        };
        check_arg_count(name, function, values.len(), location)?;
        let args = Args {
            values,
            ..Args::default()
        };
        self.run_builtin(name, &args, location)
    }

    fn run_builtin(
        &mut self,
        name: &str,
        args: &Args,
        location: SourceLocation,
    ) -> BuiltinResult {
        if let Some(function) = math_function(name) {
            let result = match function {
                MathFunction::One(f) => f(args.double(0)),
                MathFunction::Two(f) => f(args.double(0), args.double(1)),
            };
            return Ok(match args.values[0] {
                Value::Float(_) => Value::Float(result as f32),
                _ => Value::Double(result),
            });
        }
        let flag = |is_set: bool| Ok(Value::Int(i32::from(is_set)));
        let nothing = Ok(Value::Uninitialized);

        match name {
            "printf" | "fprintf" | "sprintf" | "snprintf" => {
                self.builtin_printf(name, args, location)
            }
            "puts" => {
                let mut text = self.string_arg(args, 0, location)?;
                text.push(b'\n');
                self.print(&text, TerminalLineKind::Output, location);
                Ok(Value::Int(1))
            }
            "fputs" => {
                let text = self.string_arg(args, 0, location)?;
                let kind = output_stream(args.address(1), location)?;
                self.print(&text, kind, location);
                Ok(Value::Int(1))
            }
            "putchar" | "putc" | "fputc" => {
                let kind = match args.values.get(1) {
                    Some(_) => output_stream(args.address(1), location)?,
                    None => TerminalLineKind::Output,
                };
                let byte = args.int(0) as u8;
                self.print(&[byte], kind, location);
                Ok(Value::Int(i32::from(byte)))
            }
            "fflush" => Ok(Value::Int(0)),

            "scanf" | "sscanf" => self.builtin_scanf(name, args, location),
            "getchar" | "getc" | "fgetc" => {
                if !args.values.is_empty() {
                    check_input_stream(args.address(0), location)?;
                }
                let byte = self.read_stdin_byte(location)?;
                Ok(Value::Int(byte.map_or(-1, i32::from)))
            }
            "gets" | "fgets" => self.builtin_gets(args, location),

            "malloc" => {
                let size = heap_size(args.int(0), location)?;
                self.allocate_heap(size).map(Value::Pointer)
            }
            "calloc" => self.builtin_calloc(args, location),
            "realloc" => self.builtin_realloc(args, location),
            "free" => {
                if args.address(0) != 0 {
                    self.free_block(args.address(0), location)?;
                }
                nothing
            }
            "exit" => Err(RuntimeError::Exit {
                code: args.int(0) as i32,
                location,
            }),

            "abs" | "labs" | "llabs" => {
                let ty = args.values[0].number_type().unwrap_or(BaseType::Int);
                let n = args.int(0);
                Value::from_integer(n.abs(), &ty)
                    .filter(|value| value.as_integer() == Some(n.abs()))
                    .ok_or(RuntimeError::IntegerOverflow {
                        operation: format!("{}({})", name, n),
                        location,
                    })
            }
            "atoi" | "atol" => {
                let n = self.parse_number(b"%ld", args, location)?;
                let n = match n {
                    Some(Scanned::Integer(n)) => n,
                    _ => 0,
                };
                Ok(match name {
                    "atoi" => Value::Int(n as i32),
                    _ => Value::Long(n as i64),
                })
            }
            "atof" => match self.parse_number(b"%lf", args, location)? {
                Some(Scanned::Float(x)) => Ok(Value::Double(x)),
                _ => Ok(Value::Double(0.0)),
            },
            "rand" => Ok(Value::Int(self.random.next())),
            "srand" => {
                self.random = Random::new(args.int(0) as u32);
                nothing
            }
            "qsort" => self.builtin_qsort(args, location),
            "bsearch" => self.builtin_bsearch(args, location),

            "strlen" => {
                let length = self.string_arg(args, 0, location)?.len();
                Ok(Value::ULong(length as u64))
            }
            "strcpy" | "strncpy" | "strcat" | "strncat" => {
                self.builtin_strcpy(name, args, location)
            }
            "strcmp" | "strncmp" => {
                let limit = limit_arg(args, location)?;
                let a = self.string_arg_up_to(args, 0, limit, location)?;
                let b = self.string_arg_up_to(args, 1, limit, location)?;
                Ok(Value::Int(a.cmp(&b) as i32))
            }
            "strchr" | "strrchr" => {
                let mut text = self.string_arg(args, 0, location)?;
                text.push(0); // the terminator can be searched for too
                let byte = args.int(1) as u8;
                let index = match name {
                    "strchr" => text.iter().position(|b| *b == byte),
                    _ => text.iter().rposition(|b| *b == byte),
                };
                Ok(pointer_into(args.address(0), index))
            }
            "strstr" => {
                let text = self.string_arg(args, 0, location)?;
                let part = self.string_arg(args, 1, location)?;
                let index = (0..=text.len())
                    .find(|start| text[*start..].starts_with(&part));
                Ok(pointer_into(args.address(0), index))
            }
            "strdup" => {
                let text = self.string_arg(args, 0, location)?;
                let address = self.allocate_heap(text.len() + 1)?;
                self.write_c_string(address, &text, location)?;
                Ok(Value::Pointer(address))
            }

            "memset" => {
                let address = pointer_arg(args, 0, location)?;
                let size = size_arg(args, 2, location)?;
                self.check_room(address, size, location)?;
                let bytes = vec![Some(args.int(1) as u8); size];
                self.write_bytes(address, &bytes, location)?;
                Ok(args.values[0].clone())
            }
            "memcpy" | "memmove" => {
                let to = pointer_arg(args, 0, location)?;
                let from = pointer_arg(args, 1, location)?;
                let size = size_arg(args, 2, location)?;
                self.check_room(from, size, location)?;
                self.check_room(to, size, location)?;
                let bytes = self.read_bytes(from, size, location)?;
                self.write_bytes(to, &bytes, location)?;
                Ok(args.values[0].clone())
            }
            "memcmp" => {
                let size = size_arg(args, 2, location)?;
                let a = self.memory_arg(args, 0, size, location)?;
                let b = self.memory_arg(args, 1, size, location)?;
                Ok(Value::Int(a.cmp(&b) as i32))
            }
            "memchr" => {
                let size = size_arg(args, 2, location)?;
                let bytes = self.memory_arg(args, 0, size, location)?;
                let byte = args.int(1) as u8;
                let index = bytes.iter().position(|b| *b == byte);
                Ok(pointer_into(args.address(0), index))
            }

            "toupper" | "tolower" => {
                let n = args.int(0) as i32;
                Ok(Value::Int(match u8::try_from(n) {
                    Ok(c) if name == "toupper" => c.to_ascii_uppercase().into(),
                    Ok(c) => c.to_ascii_lowercase().into(),
                    Err(_) => n,
                }))
            }
            "isnan" => flag(args.double(0).is_nan()),
            "isinf" => flag(args.double(0).is_infinite()),
            "isfinite" => flag(args.double(0).is_finite()),

            "time" => {
                let result = Value::Long(self.start_time);
                if args.address(0) != 0 {
                    let place = Place {
                        addr: args.address(0),
                        ty: Type::new(BaseType::Long),
                    };
                    self.store(&place, result.clone(), location)?;
                }
                Ok(result)
            }
            // Counts steps, so that a rerun gives the same result
            "clock" => Ok(Value::Long(self.history_position as i64)),
            "sleep" => Ok(Value::UInt(0)),
            "usleep" => Ok(Value::Int(0)),

            "read_int" => {
                let value = self.scan_stdin(b"%d", location)?;
                Ok(Value::Int(match value.values.first() {
                    Some((_, Scanned::Integer(n))) => *n as i32,
                    _ => i32::MIN, // READ_INT_FAIL
                }))
            }
            "read_char" => {
                let format: &[u8] = match args.int(0) {
                    0 => b"%c",
                    _ => b" %c",
                };
                let value = self.scan_stdin(format, location)?;
                Ok(Value::Char(match value.values.first() {
                    Some((_, Scanned::Chars(chars))) => chars[0] as i8,
                    _ => i8::MIN, // READ_CHAR_FAIL
                }))
            }

            _ => match char_class(name) {
                Some(is_member) => {
                    let byte = u8::try_from(args.int(0));
                    flag(byte.is_ok_and(is_member))
                }
                None => Err(RuntimeError::UndefinedFunction {
                    name: name.to_string(),
                    location,
                }),
            },
        }
    }

    // ===== Argument helpers =====

    fn string_arg(
        &self,
        args: &Args,
        index: usize,
        location: SourceLocation,
    ) -> Result<Vec<u8>, RuntimeError> {
        self.string_arg_up_to(args, index, None, location)
    }

    fn string_arg_up_to(
        &self,
        args: &Args,
        index: usize,
        limit: Option<usize>,
        location: SourceLocation,
    ) -> Result<Vec<u8>, RuntimeError> {
        let address = pointer_arg(args, index, location)?;
        self.read_c_string(address, limit, location)
    }

    /// Read `size` bytes, which must all be initialized.
    fn memory_arg(
        &self,
        args: &Args,
        index: usize,
        size: usize,
        location: SourceLocation,
    ) -> Result<Vec<u8>, RuntimeError> {
        let address = pointer_arg(args, index, location)?;
        self.check_room(address, size, location)?;
        let bytes = self.read_bytes(address, size, location)?;
        let uninitialized = bytes.iter().position(Option::is_none);
        if let Some(i) = uninitialized {
            return Err(RuntimeError::UninitializedRead {
                var: format!("byte {}", i),
                address: Some(address + i as u64),
                location,
            });
        }
        Ok(bytes.into_iter().flatten().collect())
    }

    /// Read the bytes of a NUL-terminated string, stopping after `limit` bytes.
    fn read_c_string(
        &self,
        addr: u64,
        limit: Option<usize>,
        location: SourceLocation,
    ) -> Result<Vec<u8>, RuntimeError> {
        let max = limit.unwrap_or(MAX_STRING_LENGTH);
        let size = self
            .object_bounds(addr)
            .map_or(1, |(start, size)| size - (addr - start) as usize);

        let mut text = Vec::new();
        for (i, byte) in self
            .read_bytes(addr, size, location)?
            .into_iter()
            .take(max)
            .enumerate()
        {
            match byte {
                Some(0) => return Ok(text),
                Some(byte) => text.push(byte),
                None => {
                    return Err(RuntimeError::UninitializedRead {
                        var: format!("string[{}]", i),
                        address: Some(addr + i as u64),
                        location,
                    });
                }
            }
        }
        if limit.is_some_and(|limit| text.len() >= limit) {
            return Ok(text);
        }
        Err(RuntimeError::InvalidString {
            message: "too long, or it has no null terminator".to_string(),
            location,
        })
    }

    /// The format string of `printf`, `scanf`, and their relatives.
    fn format_arg(
        &self,
        name: &str,
        args: &Args,
        location: SourceLocation,
    ) -> Result<Vec<u8>, RuntimeError> {
        match &args.format {
            Some(text) => {
                let end = text.iter().position(|b| *b == 0);
                Ok(text[..end.unwrap_or(text.len())].to_vec())
            }
            None => {
                let index = format_index(name).unwrap_or(0);
                self.string_arg(args, index, location)
            }
        }
    }

    // ===== Output =====

    /// Print bytes to the terminal. A character of several bytes is held back
    /// until all of them are printed.
    fn print(
        &mut self,
        bytes: &[u8],
        kind: TerminalLineKind,
        location: SourceLocation,
    ) {
        if self.unfinished_output.as_ref().is_some_and(|o| o.0 != kind) {
            self.flush_output();
        }
        let mut text = self.unfinished_output.take().unwrap_or_default().1;
        text.extend(bytes);

        let mut output = String::new();
        let mut rest = &text[..];
        while let Err(error) = std::str::from_utf8(rest) {
            let Some(invalid) = error.error_len() else {
                let start = error.valid_up_to();
                self.unfinished_output =
                    Some((kind.clone(), rest[start..].to_vec()));
                rest = &rest[..start];
                break;
            };
            let end = error.valid_up_to() + invalid;
            output.push_str(&String::from_utf8_lossy(&rest[..end]));
            rest = &rest[end..];
        }
        output.push_str(&String::from_utf8_lossy(rest));
        self.terminal.print(output, kind, location);
    }

    /// Print what is left of a character that was never finished.
    pub(crate) fn flush_output(&mut self) {
        if let Some((kind, bytes)) = self.unfinished_output.take() {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            self.terminal.print(text, kind, self.current_location);
        }
    }

    fn builtin_printf(
        &mut self,
        name: &str,
        args: &Args,
        location: SourceLocation,
    ) -> BuiltinResult {
        let format = self.format_arg(name, args, location)?;
        let first = format_index(name).unwrap_or(0) + 1;
        let output =
            self.format_printf(&format, &args.values[first..], location)?;
        let length = Value::Int(output.len() as i32);
        match name {
            "printf" => {
                self.print(&output, TerminalLineKind::Output, location);
            }
            "fprintf" => {
                let kind = output_stream(args.address(0), location)?;
                self.print(&output, kind, location);
            }
            "sprintf" => {
                let to = pointer_arg(args, 0, location)?;
                self.write_c_string(to, &output, location)?;
            }
            _ => {
                let size = size_arg(args, 1, location)?;
                if size > 0 {
                    let to = pointer_arg(args, 0, location)?;
                    let end = output.len().min(size - 1);
                    self.write_c_string(to, &output[..end], location)?;
                }
            }
        }
        Ok(length)
    }

    fn format_printf(
        &self,
        format: &[u8],
        values: &[Value],
        location: SourceLocation,
    ) -> Result<Vec<u8>, RuntimeError> {
        let mut args = FormatArgs {
            values: values.iter(),
            location,
        };
        let mut output = Vec::new();
        let mut chars = format.iter().copied().peekable();

        while let Some(ch) = chars.next() {
            if ch != b'%' {
                output.push(ch);
                continue;
            }

            let mut spec = parse_spec(&mut chars);
            let width = match args.count(spec.width)? {
                None => 0,
                Some(Ok(width)) => width,
                Some(Err(width)) => {
                    // A negative `*` width means left-justify
                    spec.left = true;
                    width
                }
            };
            // A negative `*` precision means no precision
            let precision = args.count(spec.precision)?.and_then(Result::ok);

            match spec.conversion {
                Some('%') => output.push(b'%'),
                Some(c @ ('d' | 'i' | 'u' | 'x' | 'X' | 'o')) => {
                    let n = args
                        .next_integer(&c.to_string(), &spec.integer_type())?;
                    output.extend(spec.format_int(n, width, precision).bytes());
                }
                Some(c @ ('f' | 'F' | 'e' | 'E' | 'g' | 'G')) => {
                    if spec.length == Length::LongDouble {
                        return Err(args.error(format!(
                            "%L{} is for 'long double', use %{}",
                            c, c
                        )));
                    }
                    let x = args.next_double(c)?;
                    output
                        .extend(spec.format_float(x, width, precision).bytes());
                }
                Some('c') => {
                    let c = args.next_integer("c", &BaseType::Int)? as u8;
                    output.extend(spec.pad_bytes(&[c], width));
                }
                Some('s') => {
                    let text = match args.next_pointer("s")? {
                        0 => b"(null)".to_vec(),
                        addr => {
                            self.read_c_string(addr, precision, location)?
                        }
                    };
                    output.extend(spec.pad_bytes(&text, width));
                }
                Some('p') => {
                    let text = match args.next_pointer("p")? {
                        0 => "(nil)".to_string(),
                        addr => format!("0x{:x}", addr),
                    };
                    output.extend(spec.pad_bytes(text.as_bytes(), width));
                }
                Some(other) => {
                    return Err(args.error(format!(
                        "Unsupported format specifier: %{}",
                        other
                    )));
                }
                None => {
                    return Err(args.error(
                        "Format string ends inside a specifier".to_string(),
                    ));
                }
            }
        }
        Ok(output)
    }

    // ===== Input =====

    fn read_stdin_byte(
        &mut self,
        location: SourceLocation,
    ) -> Result<Option<u8>, RuntimeError> {
        let mut input = Stdin {
            interpreter: self,
            location,
        };
        let byte = input.peek()?;
        if byte.is_some() {
            input.advance();
        }
        Ok(byte)
    }

    fn scan_stdin(
        &mut self,
        format: &[u8],
        location: SourceLocation,
    ) -> Result<Scan, RuntimeError> {
        let mut input = Stdin {
            interpreter: self,
            location,
        };
        scan(format, &mut input, location)
    }

    /// Read the number at the start of a string argument.
    fn parse_number(
        &self,
        format: &[u8],
        args: &Args,
        location: SourceLocation,
    ) -> Result<Option<Scanned>, RuntimeError> {
        let text = self.string_arg(args, 0, location)?;
        let mut input = TextInput { text, position: 0 };
        let mut result = scan(format, &mut input, location)?;
        Ok(result.values.pop().map(|(_, value)| value))
    }

    fn builtin_scanf(
        &mut self,
        name: &str,
        args: &Args,
        location: SourceLocation,
    ) -> BuiltinResult {
        let format = self.format_arg(name, args, location)?;
        let result = if name == "scanf" {
            self.scan_stdin(&format, location)?
        } else {
            let text = self.string_arg(args, 0, location)?;
            scan(&format, &mut TextInput { text, position: 0 }, location)?
        };
        if result.is_at_end {
            return Ok(Value::Int(-1)); // EOF
        }

        let first = format_index(name).unwrap_or(0) + 1;
        let count = result.values.len();
        for (i, (spec, value)) in result.values.into_iter().enumerate() {
            let (Some(target), Some(ty)) =
                (args.values.get(first + i), args.extra_types.get(i))
            else {
                return Err(format_error(
                    "Not enough arguments for format string".to_string(),
                    location,
                ));
            };
            self.store_scanned(&spec, value, target, ty, location)?;
        }
        Ok(Value::Int(count as i32))
    }

    /// Store what `scanf` read where the pointer `target` points to.
    fn store_scanned(
        &mut self,
        spec: &Spec,
        value: Scanned,
        target: &Value,
        ty: &Type,
        location: SourceLocation,
    ) -> Result<(), RuntimeError> {
        let base = match value {
            Scanned::Integer(_) => spec.integer_type(),
            Scanned::Float(_) if spec.length == Length::Long => {
                BaseType::Double
            }
            Scanned::Float(_) => BaseType::Float,
            Scanned::Chars(_) | Scanned::Text(_) => BaseType::Char,
        };
        let expected = Type::new(base.clone()).with_pointer();
        let pointee = ty.pointee();
        let is_allowed = pointee
            .is_some_and(|ty| ty.is_void() || ty.same_as(&Type::new(base)));
        if !is_allowed {
            return Err(RuntimeError::TypeError {
                expected: format!(
                    "{} for %{}",
                    expected,
                    spec.conversion.unwrap_or(' ')
                ),
                got: ty.to_string(),
                location,
            });
        }
        let addr = match target.as_pointer() {
            Some(addr) if addr != 0 => addr,
            _ => {
                return Err(RuntimeError::NullDereference {
                    address: None,
                    location,
                });
            }
        };

        // Store with the signedness of the variable
        let pointee = ty.pointee().filter(|ty| !ty.is_void());
        let place_type =
            pointee.or(expected.pointee()).unwrap_or(expected.clone());
        let number = match value {
            Scanned::Text(text) => {
                return self.write_c_string(addr, &text, location);
            }
            Scanned::Chars(chars) => {
                self.check_room(addr, chars.len(), location)?;
                let bytes: Vec<_> = chars.into_iter().map(Some).collect();
                return self.write_bytes(addr, &bytes, location);
            }
            Scanned::Float(x) => Value::Double(x),
            Scanned::Integer(n) => {
                Value::from_integer(n, &place_type.base).unwrap_or_default()
            }
        };
        let place = Place {
            addr,
            ty: place_type,
        };
        let number = self.coerce_value_to_type(number, &place.ty, location)?;
        self.store(&place, number, location)
    }

    /// `gets(s)` or `fgets(s, size, stdin)`
    fn builtin_gets(
        &mut self,
        args: &Args,
        location: SourceLocation,
    ) -> BuiltinResult {
        let to = pointer_arg(args, 0, location)?;
        let is_fgets = args.values.len() > 1;
        let mut max = usize::MAX;
        if is_fgets {
            check_input_stream(args.address(2), location)?;
            max = usize::try_from(args.int(1) - 1).unwrap_or(0);
        }
        let mut line = Vec::new();
        let mut is_at_end = false;
        while line.len() < max {
            let Some(byte) = self.read_stdin_byte(location)? else {
                is_at_end = line.is_empty();
                break;
            };
            // Only `fgets` keeps the newline
            if byte != b'\n' || is_fgets {
                line.push(byte);
            }
            if byte == b'\n' {
                break;
            }
        }
        if is_at_end {
            return Ok(Value::Null);
        }
        self.write_c_string(to, &line, location)?;
        Ok(Value::Pointer(to))
    }

    // ===== Strings and memory =====

    /// Write `text` and a NUL terminator, checking the destination's bounds.
    fn write_c_string(
        &mut self,
        addr: u64,
        text: &[u8],
        location: SourceLocation,
    ) -> Result<(), RuntimeError> {
        self.check_room(addr, text.len() + 1, location)?;
        let bytes: Vec<_> = text.iter().copied().chain([0]).map(Some).collect();
        self.write_bytes(addr, &bytes, location)
    }

    fn check_room(
        &self,
        addr: u64,
        needed: usize,
        location: SourceLocation,
    ) -> Result<(), RuntimeError> {
        let Some((start, size)) = self.object_bounds(addr) else {
            // Reports what is wrong with the address
            return self.read_bytes(addr, needed.min(1), location).map(|_| ());
        };
        let room = size - (addr - start) as usize;
        if needed > room {
            return Err(RuntimeError::BufferOverrun {
                index: needed - 1,
                size: room,
                memory: Some(start..start + size as u64),
                location,
            });
        }
        Ok(())
    }

    /// `strcpy`, `strncpy`, `strcat`, or `strncat`
    fn builtin_strcpy(
        &mut self,
        name: &str,
        args: &Args,
        location: SourceLocation,
    ) -> BuiltinResult {
        let limit = limit_arg(args, location)?;
        let mut to = pointer_arg(args, 0, location)?;
        let text = self.string_arg_up_to(args, 1, limit, location)?;
        if let ("strncpy", Some(size)) = (name, limit) {
            // Fills the rest with zeros, and adds none if there is no rest
            self.check_room(to, size, location)?;
            let zeros = std::iter::repeat(0);
            let bytes = text.into_iter().chain(zeros).take(size);
            let bytes: Vec<_> = bytes.map(Some).collect();
            self.write_bytes(to, &bytes, location)?;
            return Ok(args.values[0].clone());
        }
        if name.ends_with("cat") {
            to += self.read_c_string(to, None, location)?.len() as u64;
        }
        self.write_c_string(to, &text, location)?;
        Ok(args.values[0].clone())
    }

    // ===== Heap =====

    pub(crate) fn allocate_heap(
        &mut self,
        size: usize,
    ) -> Result<u64, RuntimeError> {
        let limit = self.heap.max_size();
        self.heap
            .allocate(size)
            .map_err(|_| RuntimeError::OutOfMemory {
                requested: size,
                limit,
            })
    }

    fn builtin_calloc(
        &mut self,
        args: &Args,
        location: SourceLocation,
    ) -> BuiltinResult {
        let count = heap_size(args.int(0), location)?;
        let size = heap_size(args.int(1), location)?;
        let total = count.checked_mul(size).ok_or_else(|| {
            RuntimeError::IntegerOverflow {
                operation: format!("calloc({}, {})", count, size),
                location,
            }
        })?;
        let addr = self.allocate_heap(total)?;
        self.write_bytes(addr, &vec![Some(0); total], location)?;
        Ok(Value::Pointer(addr))
    }

    fn builtin_realloc(
        &mut self,
        args: &Args,
        location: SourceLocation,
    ) -> BuiltinResult {
        let old = args.address(0);
        let size = heap_size(args.int(1), location)?;
        if old == 0 {
            return self.allocate_heap(size).map(Value::Pointer);
        }
        let old_size = self.heap.get_block(old).map_or(0, |block| block.size);
        self.free_block(old, location)?;
        if size == 0 {
            return Ok(Value::Null);
        }

        let new = self.allocate_heap(size)?;
        let kept = size.min(old_size);
        if let Some(block) = self.heap.allocations().get(&old) {
            let bytes = block.data.iter().zip(&block.init_map);
            let bytes: Vec<_> = bytes
                .take(kept)
                .map(|(byte, is_set)| is_set.then_some(*byte))
                .collect();
            self.write_bytes(new, &bytes, location)?;
        }
        if let Some(ty) = self.pointer_types.get(&old).cloned() {
            self.note_pointer_type(&Value::Pointer(new), &ty.address_of());
        }
        Ok(Value::Pointer(new))
    }

    fn free_block(
        &mut self,
        address: u64,
        location: SourceLocation,
    ) -> Result<(), RuntimeError> {
        if self.literal_addresses.contains(&address) {
            return Err(RuntimeError::InvalidFree { address, location });
        }
        self.heap.free(address).map_err(|e| {
            if e.contains("Double free") {
                RuntimeError::DoubleFree { address, location }
            } else {
                RuntimeError::InvalidFree { address, location }
            }
        })
    }

    // ===== Sorting and searching =====

    /// Call the comparison function of `qsort` or `bsearch`.
    fn compare(
        &mut self,
        function: &str,
        a: u64,
        b: u64,
        location: SourceLocation,
    ) -> Result<i128, RuntimeError> {
        let values = vec![Value::Pointer(a), Value::Pointer(b)];
        self.snapshot_at(location)?;
        let result = self.call_with_values(function, values, location)?;
        result.as_integer().ok_or_else(|| RuntimeError::TypeError {
            expected: "int".to_string(),
            got: Self::value_type_name(&result),
            location,
        })
    }

    /// Insertion sort, which finds each place by binary search. Like glibc, it
    /// keeps the order of equal elements.
    fn builtin_qsort(
        &mut self,
        args: &Args,
        location: SourceLocation,
    ) -> BuiltinResult {
        let count = size_arg(args, 1, location)?;
        let size = size_arg(args, 2, location)?;
        if count == 0 || size == 0 {
            return Ok(Value::Uninitialized);
        }
        let base = pointer_arg(args, 0, location)?;
        self.check_room(base, count.saturating_mul(size), location)?;
        let function = self.pointed_function_name(&args.values[3], location)?;

        let address = |index: usize| base + (index * size) as u64;
        for i in 1..count {
            let (mut low, mut high) = (0, i);
            while low < high {
                // Look at the last one first, for input that is almost sorted
                let middle = match high == i && low == 0 {
                    true => i - 1,
                    false => (low + high) / 2,
                };
                let order = self.compare(
                    &function,
                    address(middle),
                    address(i),
                    location,
                )?;
                if order <= 0 {
                    low = middle + 1;
                } else {
                    high = middle;
                }
            }
            if low < i {
                let length = (i + 1 - low) * size;
                let mut bytes =
                    self.read_bytes(address(low), length, location)?;
                bytes.rotate_right(size);
                self.write_bytes(address(low), &bytes, location)?;
            }
        }
        Ok(Value::Uninitialized)
    }

    fn builtin_bsearch(
        &mut self,
        args: &Args,
        location: SourceLocation,
    ) -> BuiltinResult {
        let count = size_arg(args, 2, location)?;
        let size = size_arg(args, 3, location)?;
        let function = self.pointed_function_name(&args.values[4], location)?;
        let base = args.address(1);
        if count > 0 {
            self.check_room(base, count.saturating_mul(size), location)?;
        }
        let (mut low, mut high) = (0, count);
        while low < high {
            let middle = (low + high) / 2;
            let address = base + (middle * size) as u64;
            let order =
                self.compare(&function, args.address(0), address, location)?;
            match order {
                0 => return Ok(Value::Pointer(address)),
                _ if order < 0 => high = middle,
                _ => low = middle + 1,
            }
        }
        Ok(Value::Null)
    }

    // ===== Functions that print their own source =====

    /// Call `assert`, or a tracing function of the CS 136 library.
    pub(crate) fn execute_source_call(
        &mut self,
        name: &str,
        args: &[AstNode],
        text: &str,
        location: SourceLocation,
    ) -> BuiltinResult {
        if name == "assert" && args.len() == 1 {
            let value = self.evaluate_expr(&args[0])?;
            if Self::value_to_bool(&value, location)? {
                return Ok(Value::Uninitialized);
            }
            return Err(RuntimeError::AssertionFailed {
                expression: text.to_string(),
                location,
            });
        }

        let Some(function) = builtin_type(name) else {
            return Err(RuntimeError::UndefinedFunction {
                name: name.to_string(),
                location,
            });
        };
        let args =
            self.evaluate_builtin_args(name, function, args, location)?;
        let trace = match name {
            "trace_off" => {
                self.is_tracing = false;
                return Ok(Value::Uninitialized);
            }
            "trace_sync" => return Ok(Value::Uninitialized),
            "trace_msg" => {
                let bytes = self.string_arg(&args, 0, location)?;
                String::from_utf8_lossy(&bytes).into_owned()
            }
            _ => {
                let name = text.split(',').next().unwrap_or(text);
                format!(
                    "{} => {}",
                    name,
                    self.traced_value(function, &args, location)?
                )
            }
        };
        if self.is_tracing {
            let (file, line) = find_line(&self.files, location.line);
            let file = if file.is_empty() { "main.c" } else { file };
            let frame = self.stack.current_frame();
            let caller = frame.map_or("", |f| display_name(&f.function_name));
            let line = format!(">>> [{file}|{caller}|{line}] >> {trace}\n");
            self.print(line.as_bytes(), TerminalLineKind::Error, location);
        }
        Ok(Value::Uninitialized)
    }

    /// The value that a tracing function prints.
    fn traced_value(
        &self,
        function: &FunctionType,
        args: &Args,
        location: SourceLocation,
    ) -> Result<String, RuntimeError> {
        let value = &args.values[0];
        // One dimension of an array for each number after it
        if args.values.len() > 1 {
            let dims: Vec<_> =
                (1..args.values.len()).map(|i| args.int(i)).collect();
            let mut address = args.address(0);
            return self.traced_array(&mut address, &dims, location);
        }
        Ok(match value {
            Value::Bool(b) => b.to_string(),
            Value::Char(c) => format!("'{}'", (*c as u8).escape_ascii()),
            Value::Double(x) => format!("{:.6}", x),
            Value::Null => "NULL".to_string(),
            Value::Pointer(address) => match function.params[0].pointee() {
                Some(ty) if ty.base == BaseType::Char => {
                    let bytes = self.read_c_string(*address, None, location)?;
                    format!("\"{}\"", String::from_utf8_lossy(&bytes))
                }
                _ => format!("0x{:x}", address),
            },
            _ => args.int(0).to_string(),
        })
    }

    fn traced_array(
        &self,
        address: &mut u64,
        dims: &[i128],
        location: SourceLocation,
    ) -> Result<String, RuntimeError> {
        let Some((count, inner)) = dims.split_first() else {
            let ty = Type::new(BaseType::Int);
            let size = sizeof_type(&ty, &self.struct_defs) as u64;
            let place = Place { addr: *address, ty };
            *address += size;
            return Ok(match self.load(&place, location)?.as_integer() {
                Some(n) => n.to_string(),
                None => "?".to_string(),
            });
        };
        let mut items = Vec::new();
        for _ in 0..*count {
            items.push(self.traced_array(address, inner, location)?);
        }
        Ok(format!("[{}]", items.join(", ")))
    }
}

fn check_arg_count(
    name: &str,
    function: &FunctionType,
    got: usize,
    location: SourceLocation,
) -> Result<(), RuntimeError> {
    let expected = function.params.len();
    if got == expected || (function.is_variadic && got > expected) {
        return Ok(());
    }
    Err(RuntimeError::ArgumentCountMismatch {
        function: name.to_string(),
        expected,
        got,
        location,
    })
}

/// An address that is about to be accessed.
fn pointer_arg(
    args: &Args,
    index: usize,
    location: SourceLocation,
) -> Result<u64, RuntimeError> {
    match args.address(index) {
        0 => Err(RuntimeError::NullDereference {
            address: None,
            location,
        }),
        address => Ok(address),
    }
}

/// A `size_t` argument. A program that passes a negative number gets a huge
/// one in C, which is reported here.
fn size_arg(
    args: &Args,
    index: usize,
    location: SourceLocation,
) -> Result<usize, RuntimeError> {
    let n = args.int(index) as i64;
    usize::try_from(n).map_err(|_| RuntimeError::InvalidMemoryOperation {
        message: format!("Negative size {}", n),
        location,
    })
}

/// The size in the `n` version of a string function, such as `strncmp`.
fn limit_arg(
    args: &Args,
    location: SourceLocation,
) -> Result<Option<usize>, RuntimeError> {
    if args.values.len() < 3 {
        return Ok(None);
    }
    size_arg(args, 2, location).map(Some)
}

/// The size of a heap block, which must not be negative.
fn heap_size(n: i128, location: SourceLocation) -> Result<usize, RuntimeError> {
    let size = n as i64;
    usize::try_from(size)
        .map_err(|_| RuntimeError::InvalidMallocSize { size, location })
}

/// A pointer to the byte at `index`, or null.
fn pointer_into(start: u64, index: Option<usize>) -> Value {
    index.map_or(Value::Null, |i| Value::Pointer(start + i as u64))
}

/// `stdin`, `stdout`, and `stderr` are pointers with the value 1, 2, and 3.
fn output_stream(
    stream: u64,
    location: SourceLocation,
) -> Result<TerminalLineKind, RuntimeError> {
    match stream {
        2 => Ok(TerminalLineKind::Output),
        3 => Ok(TerminalLineKind::Error),
        _ => Err(RuntimeError::InvalidPointer {
            message: "not stdout or stderr".to_string(),
            address: Some(stream),
            location,
        }),
    }
}

fn check_input_stream(
    stream: u64,
    location: SourceLocation,
) -> Result<(), RuntimeError> {
    if stream == 1 {
        return Ok(());
    }
    Err(RuntimeError::InvalidPointer {
        message: "not stdin".to_string(),
        address: Some(stream),
        location,
    })
}

/// The test of a function of `<ctype.h>`.
fn char_class(name: &str) -> Option<fn(u8) -> bool> {
    Some(match name {
        "isalpha" => |c| c.is_ascii_alphabetic(),
        "isdigit" => |c| c.is_ascii_digit(),
        "isalnum" => |c| c.is_ascii_alphanumeric(),
        "isspace" => is_space,
        "isblank" => |c| c == b' ' || c == b'\t',
        "isupper" => |c| c.is_ascii_uppercase(),
        "islower" => |c| c.is_ascii_lowercase(),
        "ispunct" => |c| c.is_ascii_punctuation(),
        "isprint" => |c| c == b' ' || c.is_ascii_graphic(),
        "isgraph" => |c| c.is_ascii_graphic(),
        "iscntrl" => |c| c.is_ascii_control(),
        "isxdigit" => |c| c.is_ascii_hexdigit(),
        _ => return None,
    })
}

//! Built-in function implementations
//!
//! These functions are handled by the interpreter instead of user code. A
//! program that defines a function with the same name uses its own version.
//!
//! - I/O: `printf`, `scanf`, `puts`, `putchar`
//! - Heap: `malloc`, `calloc`, `free`
//! - Strings and memory: `strlen`, `strcpy`, `strcat`, `strcmp`, `memset`, `memcpy`
//! - Other: `abs`
//!
//! `printf` supports `%d %i %u %x %X %o %c %s %p %%` with flags, width, and
//! precision. `free` keeps the block's data but marks it freed, so later
//! accesses are reported as use-after-free.

use crate::interpreter::engine::Interpreter;
use crate::interpreter::errors::RuntimeError;
use crate::interpreter::format::{parse_spec, Count};
use crate::interpreter::ops::place::Place;
use crate::memory::value::Value;
use crate::parser::ast::{AstNode, BaseType, SourceLocation, Type};

/// Longest string or padding a built-in will process.
const MAX_STRING_LENGTH: usize = 10_000;

type BuiltinResult = Result<Value, RuntimeError>;

/// Printf arguments, consumed left to right.
struct FormatArgs<'a> {
    values: std::slice::Iter<'a, Value>,
    location: SourceLocation,
}

impl FormatArgs<'_> {
    fn error(&self, message: String) -> RuntimeError {
        RuntimeError::InvalidPrintfFormat {
            message,
            location: self.location,
        }
    }

    fn next(&mut self) -> Result<&Value, RuntimeError> {
        let missing =
            self.error("Not enough arguments for format string".to_string());
        self.values.next().ok_or(missing)
    }

    fn next_int(&mut self, specifier: char) -> Result<i32, RuntimeError> {
        match self.next()? {
            Value::Int(n) => Ok(*n),
            Value::Char(c) => Ok(*c as i32),
            other => {
                let message =
                    format!("%{} expects int, got {:?}", specifier, other);
                Err(self.error(message))
            }
        }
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
                let n = self.next_int('*')?;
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

impl Interpreter {
    /// Call a built-in, or return `None` if there is none with this name.
    pub(crate) fn call_builtin(
        &mut self,
        name: &str,
        args: &[AstNode],
        location: SourceLocation,
    ) -> Option<BuiltinResult> {
        if let Err(error) = self.check_builtin_args(name, args) {
            return Some(Err(error));
        }
        Some(match name {
            "printf" => self.builtin_printf(args, location),
            "scanf" => self.builtin_scanf(args, location),
            "puts" => self.builtin_puts(args, location),
            "putchar" => self.builtin_putchar(args, location),
            "malloc" => self.builtin_malloc(args, location),
            "calloc" => self.builtin_calloc(args, location),
            "free" => self.builtin_free(args, location),
            "strlen" => self.builtin_strlen(args, location),
            "strcpy" => self.builtin_strcpy(args, location, false),
            "strcat" => self.builtin_strcpy(args, location, true),
            "strcmp" => self.builtin_strcmp(args, location),
            "memset" => self.builtin_memset(args, location),
            "memcpy" => self.builtin_memcpy(args, location),
            "abs" => self.builtin_abs(args, location),
            _ => return None,
        })
    }

    pub(crate) fn builtin_return_type(name: &str) -> Option<Type> {
        let base = match name {
            "malloc" | "calloc" | "memset" | "memcpy" => BaseType::Void,
            "strcpy" | "strcat" => BaseType::Char,
            "free" => return Some(Type::new(BaseType::Void)),
            "printf" | "scanf" | "puts" | "putchar" | "strlen" | "strcmp"
            | "abs" => return Some(Type::new(BaseType::Int)),
            _ => return None,
        };
        Some(Type::new(base).with_pointer())
    }

    // ===== Argument helpers =====

    /// Check the arguments of a built-in against its C prototype.
    fn check_builtin_args(
        &self,
        name: &str,
        args: &[AstNode],
    ) -> Result<(), RuntimeError> {
        let pointers = match name {
            "strlen" | "puts" => &[BaseType::Char][..],
            "strcpy" | "strcat" | "strcmp" => &[BaseType::Char, BaseType::Char],
            "memcpy" => &[BaseType::Void, BaseType::Void],
            "memset" | "free" => &[BaseType::Void],
            _ => &[],
        };
        for (arg, base) in args.iter().zip(pointers) {
            let target = Type::new(base.clone()).with_pointer();
            self.check_conversion(arg, &target)?;
        }
        Ok(())
    }

    fn evaluate_args<const N: usize>(
        &mut self,
        function: &str,
        args: &[AstNode],
        location: SourceLocation,
    ) -> Result<[Value; N], RuntimeError> {
        if args.len() != N {
            return Err(RuntimeError::ArgumentCountMismatch {
                function: function.to_string(),
                expected: N,
                got: args.len(),
                location,
            });
        }
        let mut values = [const { Value::Uninitialized }; N];
        for (value, arg) in values.iter_mut().zip(args) {
            *value = self.evaluate_expr(arg)?;
        }
        Ok(values)
    }

    fn int_arg(
        &self,
        value: &Value,
        location: SourceLocation,
    ) -> Result<i32, RuntimeError> {
        self.coerce_to_int(value)
            .ok_or_else(|| RuntimeError::TypeError {
                expected: "int".to_string(),
                got: format!("{:?}", value),
                location,
            })
    }

    /// A byte count, which must not be negative.
    fn size_arg(
        &self,
        value: &Value,
        location: SourceLocation,
    ) -> Result<usize, RuntimeError> {
        let n = self.int_arg(value, location)?;
        usize::try_from(n).map_err(|_| RuntimeError::InvalidMemoryOperation {
            message: format!("Negative size {}", n),
            location,
        })
    }

    /// An address that is about to be accessed.
    fn pointer_arg(
        value: &Value,
        location: SourceLocation,
    ) -> Result<u64, RuntimeError> {
        match value.as_pointer() {
            Some(0) => Err(RuntimeError::NullDereference {
                address: None,
                location,
            }),
            Some(addr) => Ok(addr),
            None => Err(RuntimeError::TypeError {
                expected: "pointer".to_string(),
                got: format!("{:?}", value),
                location,
            }),
        }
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

    /// Text of a format argument, which may be a literal or any `char *`.
    fn format_string(
        &mut self,
        function: &str,
        args: &[AstNode],
        location: SourceLocation,
    ) -> Result<String, RuntimeError> {
        match args.first() {
            Some(AstNode::StringLiteral(text, _)) => Ok(text.clone()),
            Some(expr) => {
                let value = self.evaluate_expr(expr)?;
                let addr = Self::pointer_arg(&value, location)?;
                let bytes = self.read_c_string(addr, None, location)?;
                Ok(String::from_utf8_lossy(&bytes).into_owned())
            }
            None => Err(RuntimeError::ArgumentCountMismatch {
                function: function.to_string(),
                expected: 1,
                got: 0,
                location,
            }),
        }
    }

    // ===== Output =====

    fn builtin_printf(
        &mut self,
        args: &[AstNode],
        location: SourceLocation,
    ) -> BuiltinResult {
        let format = self.format_string("printf", args, location)?;
        let mut values = Vec::new();
        for arg in &args[1..] {
            values.push(self.evaluate_expr(arg)?);
        }

        let output = self.format_printf(&format, &values, location)?;
        let length = output.len() as i32;
        self.terminal.print(output, location);
        Ok(Value::Int(length))
    }

    fn format_printf(
        &self,
        format: &str,
        values: &[Value],
        location: SourceLocation,
    ) -> Result<String, RuntimeError> {
        let mut args = FormatArgs {
            values: values.iter(),
            location,
        };
        let mut output = String::new();
        let mut chars = format.chars().peekable();

        while let Some(ch) = chars.next() {
            if ch != '%' {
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
                Some('%') => output.push('%'),
                Some(c @ ('d' | 'i' | 'u' | 'x' | 'X' | 'o')) => {
                    let n = args.next_int(c)?;
                    output.push_str(&spec.format_int(n, width, precision));
                }
                Some('c') => {
                    let c = args.next_int('c')? as u8 as char;
                    output.push_str(&spec.pad(&c.to_string(), width));
                }
                Some('s') => {
                    let value = args.next()?;
                    let text = match value.as_pointer() {
                        Some(0) => "(null)".to_string(),
                        Some(addr) => {
                            let bytes =
                                self.read_c_string(addr, precision, location)?;
                            String::from_utf8_lossy(&bytes).into_owned()
                        }
                        None => {
                            let message =
                                format!("%s expects char*, got {:?}", value);
                            return Err(args.error(message));
                        }
                    };
                    output.push_str(&spec.pad(&text, width));
                }
                Some('p') => {
                    let value = args.next()?;
                    let text = match value.as_pointer() {
                        Some(0) => "(nil)".to_string(),
                        Some(addr) => format!("0x{:x}", addr),
                        None => {
                            let message =
                                format!("%p expects pointer, got {:?}", value);
                            return Err(args.error(message));
                        }
                    };
                    output.push_str(&spec.pad(&text, width));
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

    fn builtin_puts(
        &mut self,
        args: &[AstNode],
        location: SourceLocation,
    ) -> BuiltinResult {
        let [text] = self.evaluate_args("puts", args, location)?;
        let addr = Self::pointer_arg(&text, location)?;
        let bytes = self.read_c_string(addr, None, location)?;
        let line = format!("{}\n", String::from_utf8_lossy(&bytes));
        self.terminal.print(line, location);
        Ok(Value::Int(1))
    }

    fn builtin_putchar(
        &mut self,
        args: &[AstNode],
        location: SourceLocation,
    ) -> BuiltinResult {
        let [c] = self.evaluate_args("putchar", args, location)?;
        let byte = self.int_arg(&c, location)? as u8;
        self.terminal.print((byte as char).to_string(), location);
        Ok(Value::Int(byte as i32))
    }

    // ===== Input =====

    fn builtin_scanf(
        &mut self,
        args: &[AstNode],
        location: SourceLocation,
    ) -> BuiltinResult {
        let format = self.format_string("scanf", args, location)?;
        let matched = self.parse_scanf_input(&format, &args[1..], location)?;
        Ok(Value::Int(matched))
    }

    /// Consume one whitespace-separated input token per conversion and store it
    /// through the matching pointer argument. Returns `ScanfNeedsInput` if the
    /// input runs out. Consumed tokens are echoed to the terminal.
    fn parse_scanf_input(
        &mut self,
        format: &str,
        args: &[AstNode],
        location: SourceLocation,
    ) -> Result<i32, RuntimeError> {
        let initial_index = self.stdin_token_index;
        let mut args = args.iter();
        let mut matched = 0;
        let mut chars = format.chars().peekable();

        while let Some(ch) = chars.next() {
            if ch != '%' {
                continue;
            }
            let spec = parse_spec(&mut chars);
            let Some(conversion) = spec.conversion.filter(|&c| c != '%') else {
                continue;
            };
            // `%*d` reads a value without storing it
            let arg = if spec.width == Count::FromArg {
                None
            } else {
                let Some(arg) = args.next() else { break };
                Some(arg)
            };

            let token = self.stdin_tokens.get(self.stdin_token_index);
            let Some(token) = token.cloned() else {
                if !self.stdin_closed {
                    return Err(RuntimeError::ScanfNeedsInput { location });
                }
                if matched == 0 {
                    matched = -1; // EOF
                }
                break;
            };
            self.stdin_token_index += 1;
            let Some(arg) = arg else { continue };

            let value = match conversion {
                'd' | 'i' => {
                    token.parse::<i64>().ok().map(|n| Value::Int(n as i32))
                }
                'u' => token.parse::<u64>().ok().map(|n| Value::Int(n as i32)),
                'x' | 'X' => {
                    let digits = token
                        .strip_prefix("0x")
                        .or_else(|| token.strip_prefix("0X"))
                        .unwrap_or(&token);
                    u32::from_str_radix(digits, 16)
                        .ok()
                        .map(|n| Value::Int(n as i32))
                }
                'c' => token.bytes().next().map(|c| Value::Char(c as i8)),
                's' => {
                    let mut bytes = token.into_bytes();
                    if let Count::Fixed(width) = spec.width {
                        bytes.truncate(width);
                    }
                    let value = self.evaluate_expr(arg)?;
                    let addr = Self::pointer_arg(&value, location)?;
                    self.write_c_string(addr, &bytes, location)?;
                    matched += 1;
                    continue;
                }
                other => {
                    return Err(RuntimeError::UnsupportedOperation {
                        message: format!("scanf specifier %{}", other),
                        location,
                    });
                }
            };

            if let Some(value) = value {
                let (addr, ty) = self.evaluate_pointer(arg, location)?;
                self.assign(&Place { addr, ty }, arg, value, location)?;
                matched += 1;
            }
        }

        let echo =
            self.stdin_tokens[initial_index..self.stdin_token_index].join(" ");
        if !echo.is_empty() {
            self.terminal.print_input(format!("{}\n", echo), location);
        }
        Ok(matched)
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
        if let Some((start, size)) = self.object_bounds(addr) {
            let room = size - (addr - start) as usize;
            if needed > room {
                return Err(RuntimeError::BufferOverrun {
                    index: needed - 1,
                    size: room,
                    memory: Some(start..start + size as u64),
                    location,
                });
            }
        }
        Ok(())
    }

    fn builtin_strlen(
        &mut self,
        args: &[AstNode],
        location: SourceLocation,
    ) -> BuiltinResult {
        let [text] = self.evaluate_args("strlen", args, location)?;
        let addr = Self::pointer_arg(&text, location)?;
        let bytes = self.read_c_string(addr, None, location)?;
        Ok(Value::Int(bytes.len() as i32))
    }

    /// `strcpy`, or `strcat` when `append` is set.
    fn builtin_strcpy(
        &mut self,
        args: &[AstNode],
        location: SourceLocation,
        append: bool,
    ) -> BuiltinResult {
        let name = if append { "strcat" } else { "strcpy" };
        let [dest, src] = self.evaluate_args(name, args, location)?;
        let src = Self::pointer_arg(&src, location)?;
        let mut addr = Self::pointer_arg(&dest, location)?;
        let text = self.read_c_string(src, None, location)?;
        if append {
            addr += self.read_c_string(addr, None, location)?.len() as u64;
        }
        self.write_c_string(addr, &text, location)?;
        Ok(dest)
    }

    fn builtin_strcmp(
        &mut self,
        args: &[AstNode],
        location: SourceLocation,
    ) -> BuiltinResult {
        let [a, b] = self.evaluate_args("strcmp", args, location)?;
        let a = Self::pointer_arg(&a, location)?;
        let b = Self::pointer_arg(&b, location)?;
        let a = self.read_c_string(a, None, location)?;
        let b = self.read_c_string(b, None, location)?;
        Ok(Value::Int(a.cmp(&b) as i32))
    }

    fn builtin_memset(
        &mut self,
        args: &[AstNode],
        location: SourceLocation,
    ) -> BuiltinResult {
        let [dest, byte, size] =
            self.evaluate_args("memset", args, location)?;
        let addr = Self::pointer_arg(&dest, location)?;
        let byte = self.int_arg(&byte, location)? as u8;
        let size = self.size_arg(&size, location)?;
        self.check_room(addr, size, location)?;
        self.write_bytes(addr, &vec![Some(byte); size], location)?;
        Ok(dest)
    }

    fn builtin_memcpy(
        &mut self,
        args: &[AstNode],
        location: SourceLocation,
    ) -> BuiltinResult {
        let [dest, src, size] = self.evaluate_args("memcpy", args, location)?;
        let to = Self::pointer_arg(&dest, location)?;
        let from = Self::pointer_arg(&src, location)?;
        let size = self.size_arg(&size, location)?;
        self.check_room(from, size, location)?;
        self.check_room(to, size, location)?;
        let bytes = self.read_bytes(from, size, location)?;
        self.write_bytes(to, &bytes, location)?;
        Ok(dest)
    }

    fn builtin_abs(
        &mut self,
        args: &[AstNode],
        location: SourceLocation,
    ) -> BuiltinResult {
        let [n] = self.evaluate_args("abs", args, location)?;
        let n = self.int_arg(&n, location)?;
        n.checked_abs()
            .map(Value::Int)
            .ok_or(RuntimeError::IntegerOverflow {
                operation: format!("abs({})", n),
                location,
            })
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

    fn builtin_malloc(
        &mut self,
        args: &[AstNode],
        location: SourceLocation,
    ) -> BuiltinResult {
        let [size] = self.evaluate_args("malloc", args, location)?;
        let size = self.int_arg(&size, location)?;
        if size < 0 {
            return Err(RuntimeError::InvalidMallocSize { size, location });
        }
        self.allocate_heap(size as usize).map(Value::Pointer)
    }

    fn builtin_calloc(
        &mut self,
        args: &[AstNode],
        location: SourceLocation,
    ) -> BuiltinResult {
        let [count, size] = self.evaluate_args("calloc", args, location)?;
        let count = self.int_arg(&count, location)?;
        let size = self.int_arg(&size, location)?;
        let total = count.checked_mul(size).ok_or_else(|| {
            RuntimeError::IntegerOverflow {
                operation: format!("calloc({}, {})", count, size),
                location,
            }
        })?;
        if count < 0 || size < 0 {
            return Err(RuntimeError::InvalidMallocSize {
                size: count.min(size),
                location,
            });
        }
        let addr = self.allocate_heap(total as usize)?;
        self.write_bytes(addr, &vec![Some(0); total as usize], location)?;
        Ok(Value::Pointer(addr))
    }

    fn builtin_free(
        &mut self,
        args: &[AstNode],
        location: SourceLocation,
    ) -> BuiltinResult {
        let [ptr] = self.evaluate_args("free", args, location)?;
        let address = match ptr.as_pointer() {
            Some(0) => return Ok(Value::Uninitialized),
            Some(address) => address,
            None => {
                return Err(RuntimeError::TypeError {
                    expected: "pointer".to_string(),
                    got: format!("{:?}", ptr),
                    location,
                });
            }
        };
        if self.literal_addresses.contains(&address) {
            return Err(RuntimeError::InvalidFree { address, location });
        }

        self.heap.free(address).map_err(|e| {
            if e.contains("Double free") {
                RuntimeError::DoubleFree { address, location }
            } else {
                RuntimeError::InvalidFree { address, location }
            }
        })?;
        Ok(Value::Uninitialized)
    }
}

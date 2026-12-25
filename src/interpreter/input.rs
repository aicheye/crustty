//! Reading input: `stdin` for the program, and `scanf` conversions.
//!
//! When `stdin` runs out, a read fails with [`RuntimeError::ScanfNeedsInput`]
//! before it changes any variable. The program is run again once there is more.

use crate::interpreter::engine::Interpreter;
use crate::interpreter::errors::RuntimeError;
use crate::interpreter::format::{parse_spec, Count, Spec};
use crate::parser::ast::SourceLocation;

/// Longest number that is read. The rest of a longer one stays in the input.
const MAX_NUMBER_LENGTH: usize = 400;

/// Text that is read one byte at a time.
pub(crate) trait Input {
    /// The next byte, or `None` at the end of the input.
    fn peek(&mut self) -> Result<Option<u8>, RuntimeError>;

    /// Move past the byte that `peek` returned.
    fn advance(&mut self);
}

/// The string that `sscanf` reads.
pub(crate) struct TextInput {
    pub text: Vec<u8>,
    pub position: usize,
}

impl Input for TextInput {
    fn peek(&mut self) -> Result<Option<u8>, RuntimeError> {
        Ok(self.text.get(self.position).copied())
    }

    fn advance(&mut self) {
        self.position += 1;
    }
}

/// `stdin`. Each line is shown in the terminal when the program gets to it.
pub(crate) struct Stdin<'a> {
    pub interpreter: &'a mut Interpreter,
    pub location: SourceLocation,
}

impl Input for Stdin<'_> {
    fn peek(&mut self) -> Result<Option<u8>, RuntimeError> {
        let state = &mut *self.interpreter;
        let position = state.stdin_position;
        let Some(&byte) = state.stdin.get(position) else {
            if state.stdin_closed {
                return Ok(None);
            }
            return Err(RuntimeError::ScanfNeedsInput {
                location: self.location,
            });
        };
        if position >= state.stdin_echoed {
            let rest = &state.stdin[position..];
            let length = rest.iter().position(|b| *b == b'\n');
            let line = &rest[..length.unwrap_or(rest.len())];
            let text = format!("{}\n", String::from_utf8_lossy(line));
            state.stdin_echoed = position + line.len() + 1;
            state.flush_output();
            state.terminal.print_input(text, self.location);
        }
        Ok(Some(byte))
    }

    fn advance(&mut self) {
        self.interpreter.stdin_position += 1;
    }
}

/// A value read by one conversion.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Scanned {
    Integer(i128),
    Float(f64),
    /// For `%c`, which stores no terminator
    Chars(Vec<u8>),
    /// For `%s` and `%[`
    Text(Vec<u8>),
}

/// Result of reading input with a format.
#[derive(Debug, Default)]
pub(crate) struct Scan {
    pub values: Vec<(Spec, Scanned)>,
    /// The input ended before the first conversion
    pub is_at_end: bool,
}

/// Why a conversion gave no value.
enum Failure {
    End,
    Mismatch,
    Error(String),
}

fn skip_whitespace(input: &mut impl Input) -> Result<(), RuntimeError> {
    while input.peek()?.is_some_and(is_space) {
        input.advance();
    }
    Ok(())
}

/// `isspace`
pub(crate) fn is_space(byte: u8) -> bool {
    byte == b' ' || (b'\t'..=b'\r').contains(&byte)
}

/// Read up to `max` bytes that `accepts` allows.
fn take_while(
    input: &mut impl Input,
    max: usize,
    mut accepts: impl FnMut(&[u8], u8) -> bool,
) -> Result<Vec<u8>, RuntimeError> {
    let mut text = Vec::new();
    while text.len() < max {
        match input.peek()? {
            Some(byte) if accepts(&text, byte) => text.push(byte),
            _ => break,
        }
        input.advance();
    }
    Ok(text)
}

/// Read values as `scanf` does. Stops at the first conversion that fails.
pub(crate) fn scan(
    format: &[u8],
    input: &mut impl Input,
    location: SourceLocation,
) -> Result<Scan, RuntimeError> {
    let mut result = Scan::default();
    let mut chars = format.iter().copied().peekable();
    while let Some(ch) = chars.next() {
        if is_space(ch) {
            skip_whitespace(input)?;
            continue;
        }
        let mut literal = ch;
        if ch == b'%' {
            let spec = parse_spec(&mut chars);
            if spec.conversion == Some('%') {
                skip_whitespace(input)?;
                literal = b'%';
            } else {
                let set = match spec.conversion {
                    Some('[') => parse_set(&mut chars),
                    _ => Vec::new(),
                };
                match convert(&spec, &set, input)? {
                    // `%*d` reads a value without storing it
                    Ok(_) if spec.width == Count::FromArg => {}
                    Ok(value) => result.values.push((spec, value)),
                    Err(Failure::Error(message)) => {
                        return Err(RuntimeError::UnsupportedOperation {
                            message,
                            location,
                        });
                    }
                    Err(Failure::End) => {
                        result.is_at_end = result.values.is_empty();
                        break;
                    }
                    Err(Failure::Mismatch) => break,
                }
                continue;
            }
        }
        match input.peek()? {
            Some(byte) if byte == literal => input.advance(),
            Some(_) => break,
            None => {
                result.is_at_end = result.values.is_empty();
                break;
            }
        }
    }
    Ok(result)
}

/// The characters in `%[...]`, after the `[`. The first is `^` if the set is
/// inverted.
fn parse_set(
    chars: &mut std::iter::Peekable<impl Iterator<Item = u8>>,
) -> Vec<u8> {
    let mut set = vec![chars.next_if_eq(&b'^').unwrap_or(0)];
    // A `]` in the first position is part of the set
    set.extend(chars.next_if_eq(&b']'));
    while let Some(ch) = chars.next().filter(|ch| *ch != b']') {
        if ch == b'-' && set.len() > 1 {
            if let Some(end) = chars.next_if(|next| *next != b']') {
                let start = set.last().copied().unwrap_or(end);
                set.extend(start..=end);
                continue;
            }
        }
        set.push(ch);
    }
    set
}

fn convert(
    spec: &Spec,
    set: &[u8],
    input: &mut impl Input,
) -> Result<Result<Scanned, Failure>, RuntimeError> {
    let conversion = spec.conversion.unwrap_or(' ');
    if !matches!(conversion, 'c' | '[') {
        skip_whitespace(input)?;
    }
    if input.peek()?.is_none() {
        return Ok(Err(Failure::End));
    }
    let width = match spec.width {
        Count::Fixed(width) if width > 0 => Some(width),
        _ => None,
    };
    let max = width.unwrap_or(usize::MAX);

    let text = match conversion {
        'c' => {
            let count = width.unwrap_or(1);
            let text = take_while(input, count, |_, _| true)?;
            let is_complete = text.len() == count;
            return Ok(match is_complete {
                true => Ok(Scanned::Chars(text)),
                false => Err(Failure::End),
            });
        }
        's' => take_while(input, max, |_, byte| !is_space(byte))?,
        '[' => {
            let is_inverted = set[0] == b'^';
            let is_in_set = |byte| set[1..].contains(&byte) != is_inverted;
            take_while(input, max, |_, byte| is_in_set(byte))?
        }
        'd' | 'i' | 'u' | 'x' | 'X' | 'o' => {
            return Ok(scan_integer(conversion, max, input)?
                .map(Scanned::Integer)
                .ok_or(Failure::Mismatch));
        }
        'f' | 'e' | 'g' | 'F' | 'E' | 'G' => {
            let text = take_while(input, max.min(MAX_NUMBER_LENGTH), in_float)?;
            let number = std::str::from_utf8(&text).ok();
            return Ok(number
                .and_then(|text| text.parse().ok())
                .map(Scanned::Float)
                .ok_or(Failure::Mismatch));
        }
        _ => {
            let message = format!("scanf specifier %{}", conversion);
            return Ok(Err(Failure::Error(message)));
        }
    };
    Ok(match text.is_empty() {
        true => Err(Failure::Mismatch),
        false => Ok(Scanned::Text(text)),
    })
}

/// Whether `byte` can come after `text` in a number such as `-1.5e+3`.
fn in_float(text: &[u8], byte: u8) -> bool {
    let has_exponent = text.iter().any(|b| b.eq_ignore_ascii_case(&b'e'));
    match byte {
        b'0'..=b'9' => true,
        b'+' | b'-' => {
            text.last().is_none_or(|b| b.eq_ignore_ascii_case(&b'e'))
        }
        b'.' => !has_exponent && !text.contains(&b'.'),
        b'e' | b'E' => !has_exponent && text.iter().any(u8::is_ascii_digit),
        _ => false,
    }
}

fn scan_integer(
    conversion: char,
    max: usize,
    input: &mut impl Input,
) -> Result<Option<i128>, RuntimeError> {
    let mut left = max.min(MAX_NUMBER_LENGTH);
    let sign = take_while(input, left.min(1), |_, b| b == b'+' || b == b'-')?;
    left -= sign.len();

    let mut radix = match conversion {
        'x' | 'X' => 16,
        'o' => 8,
        _ => 10,
    };
    // `%i` accepts `0x1f` and `017`
    let mut digits = Vec::new();
    if matches!(conversion, 'i' | 'x' | 'X') {
        digits = take_while(input, left.min(1), |_, b| b == b'0')?;
        left -= digits.len();
        if !digits.is_empty() {
            let is_x = |_: &[u8], b: u8| b.eq_ignore_ascii_case(&b'x');
            let prefix = take_while(input, left.min(1), is_x)?;
            left -= prefix.len();
            radix = if prefix.is_empty() { radix } else { 16 };
            if conversion == 'i' && prefix.is_empty() {
                radix = 8;
            }
        }
    }
    let is_digit = |_: &[u8], b: u8| char::from(b).is_digit(radix);
    digits.extend(take_while(input, left, is_digit)?);
    if digits.is_empty() {
        return Ok(None);
    }

    let mut n: i128 = 0;
    for digit in digits {
        let digit = char::from(digit).to_digit(radix).unwrap_or(0);
        n = (n * i128::from(radix) + i128::from(digit)).min(u64::MAX.into());
    }
    // glibc reads a `long`, and gives its limit if the number does not fit
    let is_unsigned = !matches!(conversion, 'd' | 'i');
    if sign == b"-" {
        n = -n;
    }
    let highest = if is_unsigned {
        u64::MAX.into()
    } else {
        i64::MAX.into()
    };
    Ok(Some(n.clamp(i64::MIN.into(), highest)))
}

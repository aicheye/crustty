//! Parsing of `printf`/`scanf` conversion specifications (`%-5.2d`).

use std::iter::Peekable;
use std::str::Chars;

/// Width or precision: absent, a number, or `*` (taken from the arguments).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Count {
    #[default]
    None,
    Fixed(usize),
    FromArg,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Spec {
    pub left: bool,
    pub zero: bool,
    pub plus: bool,
    pub space: bool,
    pub alternate: bool,
    pub width: Count,
    pub precision: Count,
    /// Conversion character, or `None` if the format string ended early
    pub conversion: Option<char>,
}

/// Parse the specification that follows a `%`. Length modifiers are ignored
/// because every integer is 32 bits here.
pub(crate) fn parse_spec(chars: &mut Peekable<Chars>) -> Spec {
    let mut spec = Spec::default();
    while let Some(&ch) = chars.peek() {
        match ch {
            '-' => spec.left = true,
            '0' => spec.zero = true,
            '+' => spec.plus = true,
            ' ' => spec.space = true,
            '#' => spec.alternate = true,
            _ => break,
        }
        chars.next();
    }

    spec.width = parse_count(chars);
    if chars.next_if_eq(&'.').is_some() {
        spec.precision = match parse_count(chars) {
            Count::None => Count::Fixed(0),
            count => count,
        };
    }
    while chars.next_if(|c| matches!(c, 'h' | 'l' | 'z')).is_some() {}
    spec.conversion = chars.next();
    spec
}

fn parse_count(chars: &mut Peekable<Chars>) -> Count {
    if chars.next_if_eq(&'*').is_some() {
        return Count::FromArg;
    }
    let mut count = None;
    while let Some(digit) = chars.peek().and_then(|c| c.to_digit(10)) {
        let value = count.unwrap_or(0usize);
        count = Some(value.saturating_mul(10).saturating_add(digit as usize));
        chars.next();
    }
    count.map_or(Count::None, Count::Fixed)
}

impl Spec {
    /// Format an integer for `d i u x X o`.
    pub(crate) fn format_int(
        &self,
        n: i32,
        width: usize,
        precision: Option<usize>,
    ) -> String {
        let unsigned = n as u32;
        let (prefix, mut digits) = match self.conversion {
            Some('u') => ("", unsigned.to_string()),
            Some('x') if self.alternate && n != 0 => {
                ("0x", format!("{:x}", unsigned))
            }
            Some('x') => ("", format!("{:x}", unsigned)),
            Some('X') if self.alternate && n != 0 => {
                ("0X", format!("{:X}", unsigned))
            }
            Some('X') => ("", format!("{:X}", unsigned)),
            Some('o') if self.alternate && n != 0 => {
                ("0", format!("{:o}", unsigned))
            }
            Some('o') => ("", format!("{:o}", unsigned)),
            _ => {
                let sign = match n {
                    _ if n < 0 => "-",
                    _ if self.plus => "+",
                    _ if self.space => " ",
                    _ => "",
                };
                (sign, n.unsigned_abs().to_string())
            }
        };

        match precision {
            Some(0) if n == 0 => digits.clear(),
            Some(precision) => digits = format!("{:0>1$}", digits, precision),
            None if self.zero && !self.left => {
                let width = width.saturating_sub(prefix.len());
                digits = format!("{:0>1$}", digits, width);
            }
            None => {}
        }
        self.pad(&format!("{}{}", prefix, digits), width)
    }

    /// Pad to the field width.
    pub(crate) fn pad(&self, text: &str, width: usize) -> String {
        if self.left {
            format!("{:<1$}", text, width)
        } else {
            format!("{:>1$}", text, width)
        }
    }
}

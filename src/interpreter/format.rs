//! Parsing of `printf`/`scanf` conversion specifications (`%-5.2lf`), and
//! formatting of numbers.

use crate::parser::ast::BaseType;
use std::iter::Peekable;

/// Width or precision: absent, a number, or `*` (taken from the arguments).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Count {
    #[default]
    None,
    Fixed(usize),
    FromArg,
}

/// Length modifier, which gives the size of the number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Length {
    #[default]
    None,
    /// `hh`
    Char,
    /// `h`
    Short,
    /// `l`, `ll`, `z`, `t`, or `j`
    Long,
    /// `L`, for `long double`
    LongDouble,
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
    pub length: Length,
    /// Conversion character, or `None` if the format string ended early
    pub conversion: Option<char>,
}

/// Parse the specification that follows a `%`.
pub(crate) fn parse_spec<I: Iterator<Item = u8>>(
    chars: &mut Peekable<I>,
) -> Spec {
    let mut spec = Spec::default();
    while let Some(&ch) = chars.peek() {
        match ch {
            b'-' => spec.left = true,
            b'0' => spec.zero = true,
            b'+' => spec.plus = true,
            b' ' => spec.space = true,
            b'#' => spec.alternate = true,
            _ => break,
        }
        chars.next();
    }

    spec.width = parse_count(chars);
    if chars.next_if_eq(&b'.').is_some() {
        spec.precision = match parse_count(chars) {
            Count::None => Count::Fixed(0),
            count => count,
        };
    }
    while let Some(ch) = chars.next_if(|c| b"hlzjtL".contains(c)) {
        spec.length = match ch {
            b'h' if spec.length == Length::Short => Length::Char,
            b'h' => Length::Short,
            b'L' => Length::LongDouble,
            _ => Length::Long,
        };
    }
    spec.conversion = chars.next().map(char::from);
    spec
}

fn parse_count<I: Iterator<Item = u8>>(chars: &mut Peekable<I>) -> Count {
    if chars.next_if_eq(&b'*').is_some() {
        return Count::FromArg;
    }
    let mut count = None;
    while let Some(digit) = chars.next_if(u8::is_ascii_digit) {
        let value = count.unwrap_or(0usize);
        count = Some(
            value
                .saturating_mul(10)
                .saturating_add(usize::from(digit - b'0')),
        );
    }
    count.map_or(Count::None, Count::Fixed)
}

impl Spec {
    /// The type of integer that `d i u x X o` is for.
    pub(crate) fn integer_type(&self) -> BaseType {
        let is_signed = matches!(self.conversion, Some('d' | 'i'));
        match (self.length, is_signed) {
            (Length::Char, true) => BaseType::Char,
            (Length::Char, false) => BaseType::UChar,
            (Length::Short, true) => BaseType::Short,
            (Length::Short, false) => BaseType::UShort,
            (Length::Long, true) => BaseType::Long,
            (Length::Long, false) => BaseType::ULong,
            (_, true) => BaseType::Int,
            (_, false) => BaseType::UInt,
        }
    }

    fn sign(&self, is_negative: bool) -> &'static str {
        match is_negative {
            true => "-",
            false if self.plus => "+",
            false if self.space => " ",
            false => "",
        }
    }

    /// Format an integer for `d i u x X o`.
    pub(crate) fn format_int(
        &self,
        n: i128,
        width: usize,
        precision: Option<usize>,
    ) -> String {
        let is_alternate = self.alternate && n != 0;
        let (prefix, mut digits) = match self.conversion {
            Some('u') => ("", n.to_string()),
            Some('x') if is_alternate => ("0x", format!("{:x}", n)),
            Some('x') => ("", format!("{:x}", n)),
            Some('X') if is_alternate => ("0X", format!("{:X}", n)),
            Some('X') => ("", format!("{:X}", n)),
            Some('o') if is_alternate => ("0", format!("{:o}", n)),
            Some('o') => ("", format!("{:o}", n)),
            _ => (self.sign(n < 0), n.unsigned_abs().to_string()),
        };

        match precision {
            Some(0) if n == 0 => digits.clear(),
            Some(precision) => digits = format!("{:0>1$}", digits, precision),
            None => self.pad_zeros(&mut digits, prefix, width),
        }
        self.pad(&format!("{}{}", prefix, digits), width)
    }

    /// Format a number for `f F e E g G`.
    pub(crate) fn format_float(
        &self,
        x: f64,
        width: usize,
        precision: Option<usize>,
    ) -> String {
        let conversion = self.conversion.unwrap_or('f');
        let sign = self.sign(x.is_sign_negative());
        let magnitude = x.abs();
        let precision = precision.unwrap_or(6);

        let mut digits = if x.is_nan() {
            "nan".to_string()
        } else if x.is_infinite() {
            "inf".to_string()
        } else {
            match conversion.to_ascii_lowercase() {
                'e' => exponential(magnitude, precision),
                'g' => self.format_general(magnitude, precision.max(1)),
                _ => format!("{:.*}", precision, magnitude),
            }
        };
        if conversion.is_ascii_uppercase() {
            digits.make_ascii_uppercase();
        }
        if x.is_finite() {
            self.pad_zeros(&mut digits, sign, width);
        }
        self.pad(&format!("{}{}", sign, digits), width)
    }

    /// `%g`: the shorter of `%e` and `%f`, with `precision` digits in total.
    fn format_general(&self, x: f64, precision: usize) -> String {
        let scientific = exponential(x, precision - 1);
        let (mantissa, exponent) =
            scientific.split_once('e').unwrap_or((&scientific, "0"));
        let power: i32 = exponent.parse().unwrap_or(0);

        let trim = |digits: &str| {
            if self.alternate || !digits.contains('.') {
                return digits.to_string();
            }
            let digits = digits.trim_end_matches('0');
            digits.trim_end_matches('.').to_string()
        };
        if power < -4 || power >= precision as i32 {
            return format!("{}e{}", trim(mantissa), exponent);
        }
        let decimals = (precision as i32 - 1 - power) as usize;
        trim(&format!("{:.*}", decimals, x))
    }

    fn pad_zeros(&self, digits: &mut String, prefix: &str, width: usize) {
        if self.zero && !self.left {
            let width = width.saturating_sub(prefix.len());
            *digits = format!("{:0>1$}", digits, width);
        }
    }

    /// Pad to the field width.
    fn pad(&self, text: &str, width: usize) -> String {
        if self.left {
            format!("{:<1$}", text, width)
        } else {
            format!("{:>1$}", text, width)
        }
    }

    /// Pad text to the field width, which counts bytes as C does.
    pub(crate) fn pad_bytes(&self, text: &[u8], width: usize) -> Vec<u8> {
        let padding = vec![b' '; width.saturating_sub(text.len())];
        if self.left {
            [text, &padding].concat()
        } else {
            [&padding, text].concat()
        }
    }
}

/// `%e`: Rust writes `1.5e2` where C writes `1.5e+02`.
fn exponential(x: f64, precision: usize) -> String {
    let text = format!("{:.*e}", precision, x);
    let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{}e{}{:02}", mantissa, sign, exponent.abs())
}

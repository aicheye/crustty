//! Lexer (tokenizer) for C source code
//!
//! Converts raw source text into a flat [`Token`] stream consumed by the parser.
//! `#define` and `#undef` are applied (see `macros.rs`), and so are `#if` and
//! its relatives. `#include "file.h"` reads the file if the program was loaded
//! from disk. `#include <file.h>` is skipped, because the library is built in.

use super::ast::{BaseType, SourceLocation};
use super::declarations::evaluate_condition;
use super::macros::MacroTable;
use super::project::FileSet;
use crate::memory::value::Value;
use rustc_hash::FxHashSet;
use std::cell::RefCell;
use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;

/// Files that may include each other before it counts as endless.
const MAX_INCLUDE_DEPTH: usize = 100;

/// A keyword that is part of a number type, such as `unsigned`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeWord {
    Short,
    Long,
    Signed,
    Unsigned,
    Float,
    Double,
}

/// A keyword that says how a name is stored or used, not what type it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Specifier {
    Static,
    Extern,
    /// `inline`, `register`, `volatile`, or `restrict`, which change nothing
    Hint,
}

/// All token variants produced by the lexer.
///
/// Every variant carries a [`SourceLocation`] so that parse errors can report
/// an accurate line and column without a separate token→location table.
#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    // Literals
    IntLiteral(i32, SourceLocation),
    /// A number that is not an `int`
    NumberLiteral(Value, BaseType, SourceLocation),
    CharLiteral(i8, SourceLocation),
    StringLiteral(Vec<u8>, SourceLocation),

    // Identifiers
    Ident(String, SourceLocation),

    // Keywords
    Int(SourceLocation),
    Char(SourceLocation),
    Void(SourceLocation),
    TypeWord(TypeWord, SourceLocation),
    Specifier(Specifier, SourceLocation),
    Struct(SourceLocation),
    Const(SourceLocation),
    Enum(SourceLocation),
    Typedef(SourceLocation),
    If(SourceLocation),
    Else(SourceLocation),
    While(SourceLocation),
    Do(SourceLocation),
    For(SourceLocation),
    Switch(SourceLocation),
    Case(SourceLocation),
    Default(SourceLocation),
    Break(SourceLocation),
    Continue(SourceLocation),
    Return(SourceLocation),
    Goto(SourceLocation),
    Sizeof(SourceLocation),
    Null(SourceLocation),

    // Operators (single and multi-character)
    // Arithmetic
    Plus(SourceLocation),    // +
    Minus(SourceLocation),   // -
    Star(SourceLocation),    // *
    Slash(SourceLocation),   // /
    Percent(SourceLocation), // %

    // Comparison
    EqEq(SourceLocation),  // ==
    NotEq(SourceLocation), // !=
    Lt(SourceLocation),    // <
    Le(SourceLocation),    // <=
    Gt(SourceLocation),    // >
    Ge(SourceLocation),    // >=

    // Logical
    AndAnd(SourceLocation), // &&
    OrOr(SourceLocation),   // ||
    Bang(SourceLocation),   // !

    // Bitwise
    Amp(SourceLocation),   // &
    Pipe(SourceLocation),  // |
    Caret(SourceLocation), // ^
    Tilde(SourceLocation), // ~
    LtLt(SourceLocation),  // <<
    GtGt(SourceLocation),  // >>

    // Assignment
    Eq(SourceLocation),        // =
    PlusEq(SourceLocation),    // +=
    MinusEq(SourceLocation),   // -=
    StarEq(SourceLocation),    // *=
    SlashEq(SourceLocation),   // /=
    PercentEq(SourceLocation), // %=
    AmpEq(SourceLocation),     // &=
    PipeEq(SourceLocation),    // |=
    CaretEq(SourceLocation),   // ^=
    LtLtEq(SourceLocation),    // <<=
    GtGtEq(SourceLocation),    // >>= // %=

    // Increment/Decrement
    PlusPlus(SourceLocation),   // ++
    MinusMinus(SourceLocation), // --

    // Member access
    Dot(SourceLocation),   // .
    Arrow(SourceLocation), // ->

    // Ternary
    Question(SourceLocation), // ?
    Colon(SourceLocation),    // :

    // Punctuation
    LParen(SourceLocation),    // (
    RParen(SourceLocation),    // )
    LBrace(SourceLocation),    // {
    RBrace(SourceLocation),    // }
    LBracket(SourceLocation),  // [
    RBracket(SourceLocation),  // ]
    Semicolon(SourceLocation), // ;
    Comma(SourceLocation),     // ,
    Ellipsis(SourceLocation),  // ...

    // End of file
    Eof(SourceLocation),
}

impl Token {
    /// Returns the source location where this token appears.
    pub fn location(&self) -> SourceLocation {
        match self {
            Token::IntLiteral(_, loc)
            | Token::NumberLiteral(_, _, loc)
            | Token::TypeWord(_, loc)
            | Token::Specifier(_, loc)
            | Token::Ellipsis(loc)
            | Token::CharLiteral(_, loc)
            | Token::StringLiteral(_, loc)
            | Token::Ident(_, loc)
            | Token::Int(loc)
            | Token::Char(loc)
            | Token::Void(loc)
            | Token::Struct(loc)
            | Token::Const(loc)
            | Token::Enum(loc)
            | Token::Typedef(loc)
            | Token::If(loc)
            | Token::Else(loc)
            | Token::While(loc)
            | Token::Do(loc)
            | Token::For(loc)
            | Token::Switch(loc)
            | Token::Case(loc)
            | Token::Default(loc)
            | Token::Break(loc)
            | Token::Continue(loc)
            | Token::Return(loc)
            | Token::Goto(loc)
            | Token::Sizeof(loc)
            | Token::Null(loc)
            | Token::Plus(loc)
            | Token::Minus(loc)
            | Token::Star(loc)
            | Token::Slash(loc)
            | Token::Percent(loc)
            | Token::EqEq(loc)
            | Token::NotEq(loc)
            | Token::Lt(loc)
            | Token::Le(loc)
            | Token::Gt(loc)
            | Token::Ge(loc)
            | Token::AndAnd(loc)
            | Token::OrOr(loc)
            | Token::Bang(loc)
            | Token::Amp(loc)
            | Token::Pipe(loc)
            | Token::Caret(loc)
            | Token::Tilde(loc)
            | Token::LtLt(loc)
            | Token::GtGt(loc)
            | Token::Eq(loc)
            | Token::PlusEq(loc)
            | Token::MinusEq(loc)
            | Token::StarEq(loc)
            | Token::SlashEq(loc)
            | Token::PercentEq(loc)
            | Token::AmpEq(loc)
            | Token::PipeEq(loc)
            | Token::CaretEq(loc)
            | Token::LtLtEq(loc)
            | Token::GtGtEq(loc)
            | Token::PlusPlus(loc)
            | Token::MinusMinus(loc)
            | Token::Dot(loc)
            | Token::Arrow(loc)
            | Token::Question(loc)
            | Token::Colon(loc)
            | Token::LParen(loc)
            | Token::RParen(loc)
            | Token::LBrace(loc)
            | Token::RBrace(loc)
            | Token::LBracket(loc)
            | Token::RBracket(loc)
            | Token::Semicolon(loc)
            | Token::Comma(loc)
            | Token::Eof(loc) => *loc,
        }
    }
}

impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Token::IntLiteral(n, _) => write!(f, "int literal {}", n),
            Token::CharLiteral(c, _) => {
                let byte = *c as u8;
                if byte.is_ascii_graphic() || byte == b' ' {
                    write!(f, "char literal '{}'", byte as char)
                } else {
                    write!(f, "char literal '\\x{:02x}'", byte)
                }
            }
            Token::NumberLiteral(value, ..) => {
                match (value.as_integer(), value.as_double()) {
                    (Some(n), _) => write!(f, "number {}", n),
                    (_, x) => write!(f, "number {:?}", x.unwrap_or(0.0)),
                }
            }
            Token::TypeWord(word, _) => {
                write!(f, "'{}'", format!("{word:?}").to_lowercase())
            }
            Token::Specifier(Specifier::Hint, _) => {
                write!(f, "a storage keyword")
            }
            Token::Specifier(word, _) => {
                write!(f, "'{}'", format!("{word:?}").to_lowercase())
            }
            Token::Ellipsis(_) => write!(f, "'...'"),
            Token::StringLiteral(s, _) => {
                write!(f, "string literal \"{}\"", String::from_utf8_lossy(s))
            }
            Token::Ident(s, _) => write!(f, "identifier '{}'", s),
            Token::Int(_) => write!(f, "'int'"),
            Token::Char(_) => write!(f, "'char'"),
            Token::Void(_) => write!(f, "'void'"),
            Token::Struct(_) => write!(f, "'struct'"),
            Token::Const(_) => write!(f, "'const'"),
            Token::Enum(_) => write!(f, "'enum'"),
            Token::Typedef(_) => write!(f, "'typedef'"),
            Token::If(_) => write!(f, "'if'"),
            Token::Else(_) => write!(f, "'else'"),
            Token::While(_) => write!(f, "'while'"),
            Token::Do(_) => write!(f, "'do'"),
            Token::For(_) => write!(f, "'for'"),
            Token::Switch(_) => write!(f, "'switch'"),
            Token::Case(_) => write!(f, "'case'"),
            Token::Default(_) => write!(f, "'default'"),
            Token::Break(_) => write!(f, "'break'"),
            Token::Continue(_) => write!(f, "'continue'"),
            Token::Return(_) => write!(f, "'return'"),
            Token::Goto(_) => write!(f, "'goto'"),
            Token::Sizeof(_) => write!(f, "'sizeof'"),
            Token::Null(_) => write!(f, "'NULL'"),
            Token::Plus(_) => write!(f, "'+'"),
            Token::Minus(_) => write!(f, "'-'"),
            Token::Star(_) => write!(f, "'*'"),
            Token::Slash(_) => write!(f, "'/'"),
            Token::Percent(_) => write!(f, "'%'"),
            Token::EqEq(_) => write!(f, "'=='"),
            Token::NotEq(_) => write!(f, "'!='"),
            Token::Lt(_) => write!(f, "'<'"),
            Token::Le(_) => write!(f, "'<='"),
            Token::Gt(_) => write!(f, "'>'"),
            Token::Ge(_) => write!(f, "'>='"),
            Token::AndAnd(_) => write!(f, "'&&'"),
            Token::OrOr(_) => write!(f, "'||'"),
            Token::Bang(_) => write!(f, "'!'"),
            Token::Amp(_) => write!(f, "'&'"),
            Token::Pipe(_) => write!(f, "'|'"),
            Token::Caret(_) => write!(f, "'^'"),
            Token::Tilde(_) => write!(f, "'~'"),
            Token::LtLt(_) => write!(f, "'<<'"),
            Token::GtGt(_) => write!(f, "'>>'"),
            Token::Eq(_) => write!(f, "'='"),
            Token::PlusEq(_) => write!(f, "'+='"),
            Token::MinusEq(_) => write!(f, "'-='"),
            Token::StarEq(_) => write!(f, "'*='"),
            Token::SlashEq(_) => write!(f, "'/='"),
            Token::PercentEq(_) => write!(f, "'%='"),
            Token::AmpEq(_) => write!(f, "'&='"),
            Token::PipeEq(_) => write!(f, "'|='"),
            Token::CaretEq(_) => write!(f, "'^='"),
            Token::LtLtEq(_) => write!(f, "'<<='"),
            Token::GtGtEq(_) => write!(f, "'>>='"),
            Token::PlusPlus(_) => write!(f, "'++'"),
            Token::MinusMinus(_) => write!(f, "'--'"),
            Token::Dot(_) => write!(f, "'.'"),
            Token::Arrow(_) => write!(f, "'->'"),
            Token::Question(_) => write!(f, "'?'"),
            Token::Colon(_) => write!(f, "':'"),
            Token::LParen(_) => write!(f, "'('"),
            Token::RParen(_) => write!(f, "')'"),
            Token::LBrace(_) => write!(f, "'{{'"),
            Token::RBrace(_) => write!(f, "'}}'"),
            Token::LBracket(_) => write!(f, "'['"),
            Token::RBracket(_) => write!(f, "']'"),
            Token::Semicolon(_) => write!(f, "';'"),
            Token::Comma(_) => write!(f, "','"),
            Token::Eof(_) => write!(f, "end of file"),
        }
    }
}

/// The tokens as C code, with a space where the source has a gap.
pub(crate) fn source_text(tokens: &[Token]) -> String {
    let mut text = String::new();
    let mut end = None;
    for token in tokens {
        let start = token.location();
        if end.is_some_and(|end: SourceLocation| {
            end.line != start.line || end.column < start.column
        }) {
            text.push(' ');
        }
        let word = match token {
            Token::IntLiteral(n, _) => n.to_string(),
            Token::NumberLiteral(value, ..) => {
                match (value.as_integer(), value.as_double()) {
                    (Some(n), _) => n.to_string(),
                    (_, x) => format!("{:?}", x.unwrap_or(0.0)),
                }
            }
            Token::CharLiteral(c, _) => {
                format!("'{}'", (*c as u8).escape_ascii())
            }
            Token::StringLiteral(s, _) => format!("\"{}\"", s.escape_ascii()),
            Token::Ident(name, _) => name.clone(),
            other => other.to_string().trim_matches('\'').to_string(),
        };
        text.push_str(&word);
        let column = start.column + word.chars().count();
        end = Some(SourceLocation::new(start.line, column));
    }
    text
}

/// Lexer error type
#[derive(Debug)]
pub struct LexError {
    pub message: String,
    pub location: SourceLocation,
}

impl fmt::Display for LexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Lexer error at line {}, column {}: {}",
            self.location.line, self.location.column, self.message
        )
    }
}

impl std::error::Error for LexError {}

/// Lexer for C source code
pub struct Lexer {
    input: Vec<char>,
    position: usize,
    line: usize,
    column: usize,
    macros: MacroTable,
    /// Files being read, outermost first, with the one before each `#include`
    includes: Vec<IncludeState>,
    /// The files of the program, if it was loaded from disk
    files: Option<Rc<RefCell<FileSet>>>,
    /// Path of the file being read
    path: PathBuf,
    /// Files with `#pragma once`
    once: FxHashSet<PathBuf>,
    /// For each open `#if`, whether one of its branches was used
    conditions: Vec<bool>,
}

/// Where to go on after an included file ends.
struct IncludeState {
    input: Vec<char>,
    position: usize,
    line: usize,
    column: usize,
    path: PathBuf,
}

impl Lexer {
    /// Create a new lexer for the given source string.
    pub fn new(input: &str) -> Self {
        Self {
            input: input.chars().collect(),
            position: 0,
            line: 1,
            column: 1,
            macros: MacroTable::default(),
            includes: Vec::new(),
            files: None,
            path: PathBuf::new(),
            once: FxHashSet::default(),
            conditions: Vec::new(),
        }
    }

    /// Create a lexer for the file at `index` in `files`, which can include
    /// other files.
    pub(crate) fn for_file(files: Rc<RefCell<FileSet>>, index: usize) -> Self {
        let (text, line, path) = files.borrow().file(index);
        let mut lexer = Lexer::new(&text);
        lexer.line = line;
        lexer.path = path;
        lexer.files = Some(files);
        lexer
    }

    /// Tokenize the entire input
    pub fn tokenize(&mut self) -> Result<Vec<Token>, LexError> {
        let mut tokens = Vec::new();
        // Tokens since the last directive, expanded once the next one is reached
        let mut pending = Vec::new();

        loop {
            self.skip_whitespace_and_comments()?;

            if self.is_at_end() {
                if let Some(outer) = self.includes.pop() {
                    self.input = outer.input;
                    self.position = outer.position;
                    self.line = outer.line;
                    self.column = outer.column;
                    self.path = outer.path;
                    continue;
                }
                let end = self.end_location();
                if !self.conditions.is_empty() {
                    return Err(LexError {
                        message: "Expected #endif before the end of the file"
                            .to_string(),
                        location: end,
                    });
                }
                tokens.extend(self.macros.expand(pending)?);
                tokens.push(Token::Eof(end));
                return Ok(tokens);
            }

            if self.peek() == Some('#') {
                tokens
                    .extend(self.macros.expand(std::mem::take(&mut pending))?);
                self.preprocessor_directive()?;
                continue;
            }

            pending.push(self.next_token()?);
        }
    }

    /// The end of the file, on its last line if there are other files. The line
    /// after it would be the first line of the next file.
    fn end_location(&self) -> SourceLocation {
        let is_past_end = self.files.is_some()
            && self.column == 1
            && self.position > 0
            && self.line > 1;
        let line = self.line - usize::from(is_past_end);
        SourceLocation::new(line, self.column)
    }

    /// Tokenize `text` as if it appeared at `location`, without expanding macros.
    pub(crate) fn raw_tokens(
        text: &str,
        location: SourceLocation,
    ) -> Result<Vec<Token>, LexError> {
        let mut lexer = Lexer::new(text);
        lexer.line = location.line;
        lexer.column = location.column;
        let mut tokens = Vec::new();
        loop {
            lexer.skip_whitespace_and_comments()?;
            if lexer.is_at_end() {
                return Ok(tokens);
            }
            tokens.push(lexer.next_token()?);
        }
    }

    /// Get next token
    fn next_token(&mut self) -> Result<Token, LexError> {
        let loc = self.current_location();
        let ch = self.advance().ok_or_else(|| LexError {
            message: "Unexpected end of file".to_string(),
            location: loc,
        })?;

        match ch {
            // String literals
            '"' => self.string_literal(),

            // Character literals
            '\'' => self.char_literal(),

            // Numeric literals
            '0'..='9' => self.number_literal(ch),
            '.' if self.peek().is_some_and(|c| c.is_ascii_digit()) => {
                self.number_literal(ch)
            }

            // Identifiers and keywords
            'a'..='z' | 'A'..='Z' | '_' => self.identifier_or_keyword(ch),

            // Operators and punctuation
            '+' => {
                if self.peek() == Some('+') {
                    self.advance();
                    Ok(Token::PlusPlus(loc))
                } else if self.peek() == Some('=') {
                    self.advance();
                    Ok(Token::PlusEq(loc))
                } else {
                    Ok(Token::Plus(loc))
                }
            }
            '-' => {
                if self.peek() == Some('-') {
                    self.advance();
                    Ok(Token::MinusMinus(loc))
                } else if self.peek() == Some('=') {
                    self.advance();
                    Ok(Token::MinusEq(loc))
                } else if self.peek() == Some('>') {
                    self.advance();
                    Ok(Token::Arrow(loc))
                } else {
                    Ok(Token::Minus(loc))
                }
            }
            '*' => {
                if self.peek() == Some('=') {
                    self.advance();
                    Ok(Token::StarEq(loc))
                } else {
                    Ok(Token::Star(loc))
                }
            }
            '/' => {
                if self.peek() == Some('=') {
                    self.advance();
                    Ok(Token::SlashEq(loc))
                } else {
                    Ok(Token::Slash(loc))
                }
            }
            '%' => {
                if self.peek() == Some('=') {
                    self.advance();
                    Ok(Token::PercentEq(loc))
                } else {
                    Ok(Token::Percent(loc))
                }
            }
            '=' => {
                if self.peek() == Some('=') {
                    self.advance();
                    Ok(Token::EqEq(loc))
                } else {
                    Ok(Token::Eq(loc))
                }
            }
            '!' => {
                if self.peek() == Some('=') {
                    self.advance();
                    Ok(Token::NotEq(loc))
                } else {
                    Ok(Token::Bang(loc))
                }
            }
            '<' => {
                if self.peek() == Some('=') {
                    self.advance();
                    Ok(Token::Le(loc))
                } else if self.peek() == Some('<') {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        Ok(Token::LtLtEq(loc))
                    } else {
                        Ok(Token::LtLt(loc))
                    }
                } else {
                    Ok(Token::Lt(loc))
                }
            }
            '>' => {
                if self.peek() == Some('=') {
                    self.advance();
                    Ok(Token::Ge(loc))
                } else if self.peek() == Some('>') {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        Ok(Token::GtGtEq(loc))
                    } else {
                        Ok(Token::GtGt(loc))
                    }
                } else {
                    Ok(Token::Gt(loc))
                }
            }
            '&' => {
                if self.peek() == Some('&') {
                    self.advance();
                    Ok(Token::AndAnd(loc))
                } else if self.peek() == Some('=') {
                    self.advance();
                    Ok(Token::AmpEq(loc))
                } else {
                    Ok(Token::Amp(loc))
                }
            }
            '|' => {
                if self.peek() == Some('|') {
                    self.advance();
                    Ok(Token::OrOr(loc))
                } else if self.peek() == Some('=') {
                    self.advance();
                    Ok(Token::PipeEq(loc))
                } else {
                    Ok(Token::Pipe(loc))
                }
            }
            '^' => {
                if self.peek() == Some('=') {
                    self.advance();
                    Ok(Token::CaretEq(loc))
                } else {
                    Ok(Token::Caret(loc))
                }
            }
            '~' => Ok(Token::Tilde(loc)),
            '.' if self.peek() == Some('.')
                && self.peek_ahead(1) == Some('.') =>
            {
                self.advance();
                self.advance();
                Ok(Token::Ellipsis(loc))
            }
            '.' => Ok(Token::Dot(loc)),
            '?' => Ok(Token::Question(loc)),
            ':' => Ok(Token::Colon(loc)),
            '(' => Ok(Token::LParen(loc)),
            ')' => Ok(Token::RParen(loc)),
            '{' => Ok(Token::LBrace(loc)),
            '}' => Ok(Token::RBrace(loc)),
            '[' => Ok(Token::LBracket(loc)),
            ']' => Ok(Token::RBracket(loc)),
            ';' => Ok(Token::Semicolon(loc)),
            ',' => Ok(Token::Comma(loc)),

            _ => Err(LexError {
                message: format!("Unexpected character: '{}'", ch),
                location: loc,
            }),
        }
    }

    /// Parse string literal
    fn string_literal(&mut self) -> Result<Token, LexError> {
        let loc = SourceLocation::new(self.line, self.column - 1);
        let mut string = Vec::new();

        while let Some(ch) = self.peek() {
            if ch == '"' {
                self.advance(); // consume closing quote
                return Ok(Token::StringLiteral(string, loc));
            }

            if ch == '\\' {
                self.advance();
                let escaped = self.advance().ok_or_else(|| LexError {
                    message: "Unexpected end of file in string literal"
                        .to_string(),
                    location: self.current_location(),
                })?;

                string.push(self.escape_sequence(escaped)?);
            } else {
                let mut buffer = [0; 4];
                string.extend(ch.encode_utf8(&mut buffer).bytes());
                self.advance();
            }
        }

        Err(LexError {
            message: "Unterminated string literal".to_string(),
            location: loc,
        })
    }

    /// Parse character literal
    fn char_literal(&mut self) -> Result<Token, LexError> {
        let loc = SourceLocation::new(self.line, self.column - 1);

        let ch = self.advance().ok_or_else(|| LexError {
            message: "Unexpected end of file in character literal".to_string(),
            location: self.current_location(),
        })?;

        let value = if ch == '\\' {
            // Handle escape sequences
            let escaped = self.advance().ok_or_else(|| LexError {
                message: "Unexpected end of file in character literal"
                    .to_string(),
                location: self.current_location(),
            })?;

            self.escape_sequence(escaped)? as i8
        } else {
            ch as i8
        };

        // Expect closing quote
        if self.advance() != Some('\'') {
            return Err(LexError {
                message: "Expected closing quote in character literal"
                    .to_string(),
                location: self.current_location(),
            });
        }

        Ok(Token::CharLiteral(value, loc))
    }

    /// Decode the escape sequence whose first character after `\\` is `escaped`.
    fn escape_sequence(&mut self, escaped: char) -> Result<u8, LexError> {
        Ok(match escaped {
            'n' => b'\n',
            't' => b'\t',
            'r' => b'\r',
            'a' => 0x07,
            'b' => 0x08,
            'f' => 0x0c,
            'v' => 0x0b,
            '\\' | '\'' | '"' | '?' => escaped as u8,
            '0'..='7' => {
                let mut value = escaped.to_digit(8).unwrap_or(0);
                for _ in 0..2 {
                    match self.peek().and_then(|c| c.to_digit(8)) {
                        Some(digit) => value = value * 8 + digit,
                        None => break,
                    }
                    self.advance();
                }
                value as u8
            }
            'x' => {
                let mut value = None;
                while let Some(digit) = self.peek().and_then(|c| c.to_digit(16))
                {
                    value = Some((value.unwrap_or(0u32) << 4 | digit) & 0xff);
                    self.advance();
                }
                value.ok_or_else(|| LexError {
                    message: "Incomplete hex escape sequence".to_string(),
                    location: self.current_location(),
                })? as u8
            }
            _ => {
                return Err(LexError {
                    message: format!("Unknown escape sequence: \\{}", escaped),
                    location: self.current_location(),
                });
            }
        })
    }

    /// Parse a number: decimal, octal (`010`), hex (`0xFF`), or floating-point
    /// (`1.5`, `2e-3`), with an optional suffix. The type is the first one that
    /// holds the value, as in C.
    fn number_literal(&mut self, first: char) -> Result<Token, LexError> {
        let loc = SourceLocation::new(self.line, self.column - 1);
        let mut text = String::from(first);
        while let Some(ch) = self.peek() {
            let is_hex = text.starts_with("0x") || text.starts_with("0X");
            let is_exponent_sign = matches!(ch, '+' | '-')
                && !is_hex
                && text.ends_with(['e', 'E']);
            if !ch.is_ascii_alphanumeric()
                && !matches!(ch, '_' | '.')
                && !is_exponent_sign
            {
                break;
            }
            text.push(ch);
            self.advance();
        }

        let lower = text.to_lowercase();
        let hex = lower.strip_prefix("0x");
        let token = match hex {
            None if lower.contains(['.', 'e']) => float_token(&lower, loc),
            _ => integer_token(&lower, hex, loc),
        };
        token.ok_or_else(|| LexError {
            message: format!("Invalid number: {}", text),
            location: loc,
        })
    }

    /// Parse identifier or keyword
    fn identifier_or_keyword(
        &mut self,
        first_char: char,
    ) -> Result<Token, LexError> {
        let loc = SourceLocation::new(self.line, self.column - 1);
        let mut ident = String::new();
        ident.push(first_char);

        while let Some(ch) = self.peek() {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                ident.push(ch);
                self.advance();
            } else {
                break;
            }
        }

        // Check if it's a keyword
        let token = match ident.as_str() {
            "int" => Token::Int(loc),
            "char" => Token::Char(loc),
            "void" => Token::Void(loc),
            "short" => Token::TypeWord(TypeWord::Short, loc),
            "long" => Token::TypeWord(TypeWord::Long, loc),
            "signed" => Token::TypeWord(TypeWord::Signed, loc),
            "unsigned" => Token::TypeWord(TypeWord::Unsigned, loc),
            "float" => Token::TypeWord(TypeWord::Float, loc),
            "double" => Token::TypeWord(TypeWord::Double, loc),
            "static" => Token::Specifier(Specifier::Static, loc),
            "extern" => Token::Specifier(Specifier::Extern, loc),
            "inline" | "register" | "volatile" | "restrict" => {
                Token::Specifier(Specifier::Hint, loc)
            }
            "struct" => Token::Struct(loc),
            "const" => Token::Const(loc),
            "enum" => Token::Enum(loc),
            "typedef" => Token::Typedef(loc),
            "if" => Token::If(loc),
            "else" => Token::Else(loc),
            "while" => Token::While(loc),
            "do" => Token::Do(loc),
            "for" => Token::For(loc),
            "switch" => Token::Switch(loc),
            "case" => Token::Case(loc),
            "default" => Token::Default(loc),
            "break" => Token::Break(loc),
            "continue" => Token::Continue(loc),
            "return" => Token::Return(loc),
            "goto" => Token::Goto(loc),
            "sizeof" => Token::Sizeof(loc),
            "NULL" => Token::Null(loc),
            _ => Token::Ident(ident, loc),
        };

        Ok(token)
    }

    /// Skip whitespace and comments
    fn skip_whitespace_and_comments(&mut self) -> Result<(), LexError> {
        loop {
            match self.peek() {
                Some(' ') | Some('\t') | Some('\r') | Some('\n') => {
                    self.advance();
                }
                Some('/') => {
                    if self.peek_ahead(1) == Some('/') {
                        // Single-line comment
                        self.skip_line_comment();
                    } else if self.peek_ahead(1) == Some('*') {
                        // Multi-line comment
                        self.skip_block_comment()?;
                    } else {
                        break;
                    }
                }
                _ => break,
            }
        }
        Ok(())
    }

    /// Skip single-line comment (// ...)
    fn skip_line_comment(&mut self) {
        while let Some(ch) = self.peek() {
            self.advance();
            if ch == '\n' {
                break;
            }
        }
    }

    /// Skip multi-line comment (/* ... */)
    fn skip_block_comment(&mut self) -> Result<(), LexError> {
        let start_loc = self.current_location();
        self.advance(); // skip '/'
        self.advance(); // skip '*'

        while !self.is_at_end() {
            if self.peek() == Some('*') && self.peek_ahead(1) == Some('/') {
                self.advance(); // skip '*'
                self.advance(); // skip '/'
                return Ok(());
            }
            self.advance();
        }

        Err(LexError {
            message: "Unterminated block comment".to_string(),
            location: start_loc,
        })
    }

    /// Read the rest of the line, joining lines that end in `\\`.
    fn directive_line(&mut self) -> String {
        let mut line = String::new();
        while let Some(ch) = self.advance() {
            match ch {
                '\n' if line.ends_with('\\') => {
                    line.pop();
                }
                '\n' => break,
                '\r' => {}
                _ => line.push(ch),
            }
        }
        line
    }

    /// Apply the directive at the current `#`. Unknown ones are skipped.
    fn preprocessor_directive(&mut self) -> Result<(), LexError> {
        let location = self.current_location();
        let line = self.directive_line();
        let (name, argument) = split_directive(&line);
        let error = |message: String| LexError { message, location };

        match name {
            "define" => self.macros.define(argument, location)?,
            "undef" => self.macros.undefine(argument),
            "include" => self.include(argument, location)?,
            "pragma" if argument.trim() == "once" => {
                self.once.insert(self.path.clone());
            }
            "error" => {
                return Err(error(format!("#error {}", argument.trim())));
            }
            "if" | "ifdef" | "ifndef" => {
                let holds = self.condition(name, argument, location)?;
                self.conditions.push(holds);
                if !holds {
                    self.skip_branches(location)?;
                }
            }
            "elif" | "else" | "endif" => {
                if self.conditions.is_empty() {
                    return Err(error(format!("#{} without #if", name)));
                }
                // Reached at the end of a branch that was used
                if name == "endif" {
                    self.conditions.pop();
                } else {
                    self.skip_branches(location)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Whether the condition of `#if`, `#ifdef`, `#ifndef`, or `#elif` holds.
    fn condition(
        &self,
        name: &str,
        argument: &str,
        location: SourceLocation,
    ) -> Result<bool, LexError> {
        match name {
            "ifdef" => Ok(self.macros.is_defined(argument)),
            "ifndef" => Ok(!self.macros.is_defined(argument)),
            _ => {
                let mut tokens = Lexer::raw_tokens(argument, location)?;
                self.macros.replace_defined(&mut tokens);
                let tokens = self.macros.expand(tokens)?;
                evaluate_condition(tokens, location)
            }
        }
    }

    /// Skip lines until a branch of the innermost `#if` applies, or its
    /// `#endif`.
    fn skip_branches(&mut self, start: SourceLocation) -> Result<(), LexError> {
        let mut depth = 0;
        while !self.is_at_end() {
            let location = self.current_location();
            let line = self.directive_line();
            if !line.trim_start().starts_with('#') {
                continue;
            }
            let (name, argument) = split_directive(line.trim_start());
            match name {
                "if" | "ifdef" | "ifndef" => depth += 1,
                "endif" if depth > 0 => depth -= 1,
                "endif" => {
                    self.conditions.pop();
                    return Ok(());
                }
                "elif" | "else" if depth == 0 => {
                    let was_used = self.conditions.last() == Some(&true);
                    let holds = !was_used
                        && (name == "else"
                            || self.condition(name, argument, location)?);
                    if holds {
                        if let Some(used) = self.conditions.last_mut() {
                            *used = true;
                        }
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
        Err(LexError {
            message: "#if without #endif".to_string(),
            location: start,
        })
    }

    /// Continue in the file of `#include "file.h"`.
    fn include(
        &mut self,
        argument: &str,
        location: SourceLocation,
    ) -> Result<(), LexError> {
        let quoted = argument.trim_start().strip_prefix('"');
        let name = quoted.and_then(|rest| rest.split_once('"'));
        let (Some((name, _)), Some(files)) = (name, &self.files) else {
            return Ok(());
        };
        let path = self.path.with_file_name(name);
        // The CS 136 library is built in, but a file with its name is preferred
        if name == "cs136.h" && !path.exists() {
            return Ok(());
        }
        if self.once.contains(&path) {
            return Ok(());
        }
        if self.includes.len() >= MAX_INCLUDE_DEPTH {
            return Err(LexError {
                message: format!("'{}' includes itself", name),
                location,
            });
        }

        let mut files = files.borrow_mut();
        let index = files.load(&path).map_err(|e| LexError {
            message: format!("Cannot read '{}': {}", name, e),
            location,
        })?;
        let (text, line, path) = files.file(index);
        self.includes.push(IncludeState {
            input: std::mem::replace(&mut self.input, text.chars().collect()),
            position: std::mem::replace(&mut self.position, 0),
            line: std::mem::replace(&mut self.line, line),
            column: std::mem::replace(&mut self.column, 1),
            path: std::mem::replace(&mut self.path, path),
        });
        Ok(())
    }

    /// Peek at current character without consuming
    fn peek(&self) -> Option<char> {
        if self.position < self.input.len() {
            Some(self.input[self.position])
        } else {
            None
        }
    }

    /// Peek ahead n characters
    fn peek_ahead(&self, n: usize) -> Option<char> {
        let pos = self.position + n;
        if pos < self.input.len() {
            Some(self.input[pos])
        } else {
            None
        }
    }

    /// Advance to next character
    fn advance(&mut self) -> Option<char> {
        if self.position >= self.input.len() {
            return None;
        }

        let ch = self.input[self.position];
        self.position += 1;

        if ch == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }

        Some(ch)
    }

    /// Check if at end of input
    fn is_at_end(&self) -> bool {
        self.position >= self.input.len()
    }

    /// Get current source location
    fn current_location(&self) -> SourceLocation {
        SourceLocation::new(self.line, self.column)
    }
}

/// Split `# name argument`.
fn split_directive(line: &str) -> (&str, &str) {
    let rest = line.strip_prefix('#').unwrap_or(line).trim_start();
    let end = rest
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(rest.len());
    rest.split_at(end)
}

fn float_token(text: &str, loc: SourceLocation) -> Option<Token> {
    let (value, ty) = match text.strip_suffix('f') {
        Some(digits) => (Value::Float(digits.parse().ok()?), BaseType::Float),
        None => {
            let digits = text.strip_suffix('l').unwrap_or(text);
            (Value::Double(digits.parse().ok()?), BaseType::Double)
        }
    };
    Some(Token::NumberLiteral(value, ty, loc))
}

/// `hex` is the part of `text` after `0x`.
fn integer_token(
    text: &str,
    hex: Option<&str>,
    loc: SourceLocation,
) -> Option<Token> {
    let digits = text.trim_end_matches(['u', 'l']);
    let suffix = &text[digits.len()..];
    let is_unsigned = match suffix.matches('u').count() {
        0 => false,
        1 if !suffix.contains("lul") => true,
        _ => return None,
    };
    let longs = suffix.matches('l').count();

    let is_decimal = hex.is_none() && (digits == "0" || !text.starts_with('0'));
    let value = if hex.is_some() {
        u64::from_str_radix(digits.strip_prefix("0x")?, 16)
    } else if is_decimal {
        digits.parse()
    } else {
        u64::from_str_radix(digits, 8)
    };
    let value = i128::from(value.ok()?);

    let types = match longs {
        0 => &[
            BaseType::Int,
            BaseType::UInt,
            BaseType::Long,
            BaseType::ULong,
        ][..],
        1 => &[BaseType::Long, BaseType::ULong],
        2 => &[BaseType::LongLong, BaseType::ULongLong],
        _ => return None,
    };
    let ty = types.iter().find(|ty| {
        // Decimal numbers become unsigned only with a `u`
        let is_allowed = match ty.is_unsigned() {
            true => is_unsigned || !is_decimal,
            false => !is_unsigned,
        };
        let fits = Value::from_integer(value, ty)
            .is_some_and(|v| v.as_integer() == Some(value));
        is_allowed && fits
    })?;
    Some(match Value::from_integer(value, ty)? {
        Value::Int(n) => Token::IntLiteral(n, loc),
        value => Token::NumberLiteral(value, ty.clone(), loc),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_simple_tokens() {
        let mut lexer = Lexer::new("int main() { return 0; }");
        let tokens = lexer.tokenize().unwrap();

        assert!(matches!(tokens[0], Token::Int(_)));
        assert!(matches!(tokens[1], Token::Ident(ref s, _) if s == "main"));
        assert!(matches!(tokens[2], Token::LParen(_)));
        assert!(matches!(tokens[3], Token::RParen(_)));
        assert!(matches!(tokens[4], Token::LBrace(_)));
        assert!(matches!(tokens[5], Token::Return(_)));
        assert!(matches!(tokens[6], Token::IntLiteral(0, _)));
        assert!(matches!(tokens[7], Token::Semicolon(_)));
        assert!(matches!(tokens[8], Token::RBrace(_)));
        assert!(matches!(tokens[9], Token::Eof(_)));
    }

    #[test]
    fn test_operators() {
        let mut lexer = Lexer::new("++ -- += -= == != && ||");
        let tokens = lexer.tokenize().unwrap();

        assert!(matches!(tokens[0], Token::PlusPlus(_)));
        assert!(matches!(tokens[1], Token::MinusMinus(_)));
        assert!(matches!(tokens[2], Token::PlusEq(_)));
        assert!(matches!(tokens[3], Token::MinusEq(_)));
        assert!(matches!(tokens[4], Token::EqEq(_)));
        assert!(matches!(tokens[5], Token::NotEq(_)));
        assert!(matches!(tokens[6], Token::AndAnd(_)));
        assert!(matches!(tokens[7], Token::OrOr(_)));
    }

    #[test]
    fn test_comments() {
        let mut lexer =
            Lexer::new("int x; // comment\nint y; /* block\ncomment */ int z;");
        let tokens = lexer.tokenize().unwrap();

        // Should skip comments
        assert!(matches!(tokens[0], Token::Int(_)));
        assert!(matches!(tokens[1], Token::Ident(ref s, _) if s == "x"));
        assert!(matches!(tokens[2], Token::Semicolon(_)));
        assert!(matches!(tokens[3], Token::Int(_)));
        assert!(matches!(tokens[4], Token::Ident(ref s, _) if s == "y"));
        assert!(matches!(tokens[5], Token::Semicolon(_)));
        assert!(matches!(tokens[6], Token::Int(_)));
        assert!(matches!(tokens[7], Token::Ident(ref s, _) if s == "z"));
    }

    #[test]
    fn test_string_literal() {
        let mut lexer = Lexer::new(r#""hello\nworld""#);
        let tokens = lexer.tokenize().unwrap();

        match &tokens[0] {
            Token::StringLiteral(s, _) => {
                assert_eq!(s, b"hello\nworld");
            }
            _ => panic!("Expected string literal"),
        }
    }

    #[test]
    fn numbers_have_the_first_type_that_holds_them() {
        for (source, expected) in [
            ("1.5", BaseType::Double),
            (".5", BaseType::Double),
            ("2e-3", BaseType::Double),
            ("1.5f", BaseType::Float),
            ("2147483648", BaseType::Long),
            ("0xffffffff", BaseType::UInt),
            ("1u", BaseType::UInt),
            ("1UL", BaseType::ULong),
            ("1ll", BaseType::LongLong),
        ] {
            let tokens = Lexer::new(source).tokenize().unwrap();
            assert!(
                matches!(&tokens[0], Token::NumberLiteral(_, ty, _) if *ty == expected),
                "{source}: {tokens:?}"
            );
        }
        for source in ["1.2.3", "09", "0x", "12abc", "99999999999999999999"] {
            assert!(Lexer::new(source).tokenize().is_err(), "{source}");
        }
    }

    #[test]
    fn conditions_choose_a_branch() {
        for (source, expected) in [
            ("#ifdef A\n1\n#else\n2\n#endif\n3", vec![2, 3]),
            ("#ifndef A\n1\n#define A\n#endif\n3", vec![1, 3]),
            (
                "#define A 2\n#if A == 1\n1\n#elif A == 2\n2\n#else\n3\n#endif",
                vec![2],
            ),
            ("#if 0\ndon't\n#if 1\n1\n#endif\n2\n#endif\n3", vec![3]),
            ("#if defined(A) || !defined B\n1\n#endif", vec![1]),
        ] {
            let tokens = Lexer::new(source).tokenize().unwrap();
            let numbers: Vec<i32> = tokens
                .iter()
                .filter_map(|token| match token {
                    Token::IntLiteral(n, _) => Some(*n),
                    _ => None,
                })
                .collect();
            assert_eq!(numbers, expected, "{source}");
        }
        for source in ["#if 1\n1", "#ifdef A\n1", "#endif", "#if x +\n#endif"] {
            assert!(Lexer::new(source).tokenize().is_err(), "{source}");
        }
    }

    #[test]
    fn test_preprocessor_skip() {
        let mut lexer = Lexer::new("#include <stdio.h>\nint x;");
        let tokens = lexer.tokenize().unwrap();

        // Should skip #include line
        assert!(matches!(tokens[0], Token::Int(_)));
        assert!(matches!(tokens[1], Token::Ident(ref s, _) if s == "x"));
    }
}

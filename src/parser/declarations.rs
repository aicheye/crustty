//! Declaration parsing implementation
//!
//! This module handles parsing of top-level declarations in C programs:
//!
//! - Struct and enum definitions: `struct Name { ... }`, `enum Name { ... }`
//! - Type names: `typedef type name;`
//! - Function definitions and prototypes: `type name(params) { ... }`
//! - Global variables: `type name = init;`
//! - Type parsing: base types, pointers, arrays
//! - Function parameters and struct fields
//!
//! # Grammar
//!
//! ```text
//! declaration ::= typedef | type ";" | function_def | prototype | var_decl
//! typedef     ::= "typedef" base_type declarator ("," declarator)* ";"
//! struct_type ::= "struct" identifier? "{" field_list "}"
//! enum_type   ::= "enum" identifier? "{" identifier ("=" constant)? , ... "}"
//! function_def ::= type identifier "(" params ")" "{" statements "}"
//! type        ::= base_type pointer* array_dims*
//! declarator  ::= pointer* identifier array_dims*
//! ```
//!
//! All parsing methods are implemented as `pub(crate)` methods on the [`Parser`] struct.

use crate::parser::ast::*;
use crate::parser::lexer::Token;
use crate::parser::parse::{ParseError, Parser};
use crate::parser::symbols::Symbol;

/// Start of the internal name of a struct that has neither a tag nor a typedef.
const UNNAMED_STRUCT: &str = ":struct <";

impl Parser {
    /// Parse a top-level declaration and append the resulting nodes.
    ///
    /// Prototypes produce no node because functions are looked up by name
    /// after the whole file is parsed.
    pub(crate) fn parse_top_level_declaration(
        &mut self,
        nodes: &mut Vec<AstNode>,
    ) -> Result<(), ParseError> {
        let result = self.parse_external_declaration();
        nodes.append(&mut self.new_structs);
        nodes.extend(result?);
        Ok(())
    }

    fn parse_external_declaration(
        &mut self,
    ) -> Result<Vec<AstNode>, ParseError> {
        if self.match_token(&Token::Typedef(self.current_location())) {
            self.parse_typedef()?;
            return Ok(Vec::new());
        }

        let base = self.parse_base_type()?;
        // `struct Name { ... };` or `enum { ... };` without a variable
        if self.match_token(&Token::Semicolon(self.current_location())) {
            return Ok(Vec::new());
        }
        let (decl_type, name) = self.parse_declarator(&base)?;
        let loc = self.previous_name_location;

        if self.check(&Token::LParen(loc)) {
            let function = self.parse_function_rest(decl_type, name, loc)?;
            return Ok(function.into_iter().collect());
        }

        self.parse_declarators_rest(&base, decl_type, name)
    }

    /// Parse the rest of `typedef type name, *name;`
    pub(crate) fn parse_typedef(&mut self) -> Result<(), ParseError> {
        let structs_before = self.new_structs.len();
        let mut base = self.parse_base_type()?;
        loop {
            let (mut ty, name) = self.parse_declarator(&base)?;
            let location = self.previous_name_location;
            if ty.array_dims.first() == Some(&None) {
                return Err(ParseError {
                    message: format!("Array type '{}' needs a size", name),
                    location,
                });
            }

            // `typedef struct { ... } Point`: name the struct after the typedef
            if self.new_structs.len() > structs_before && ty.is_struct() {
                if let Some(AstNode::StructDef { name: tag, .. }) =
                    self.new_structs.last_mut()
                {
                    let is_unnamed = tag.starts_with(UNNAMED_STRUCT);
                    if is_unnamed && ty.base == BaseType::Struct(tag.clone()) {
                        *tag = format!("{UNTAGGED}{name}");
                        base.base = BaseType::Struct(tag.clone());
                        ty.base = base.base.clone();
                    }
                }
            }

            self.declare(&name, Symbol::Typedef(ty), location)?;
            if !self.match_token(&Token::Comma(location)) {
                break;
            }
        }
        self.expect_semicolon("after typedef")
    }

    /// Add a name to the current scope.
    pub(crate) fn declare(
        &mut self,
        name: &str,
        symbol: Symbol,
        location: SourceLocation,
    ) -> Result<(), ParseError> {
        if self.symbols.declare(name, symbol) {
            return Ok(());
        }
        Err(ParseError {
            message: format!("'{}' is already defined", name),
            location,
        })
    }

    /// Record a struct or enum tag, which may be defined only once.
    fn define_tag(
        &mut self,
        tag: String,
        location: SourceLocation,
    ) -> Result<(), ParseError> {
        let message = format!("'{}' is already defined", tag);
        if self.symbols.define_tag(tag) {
            return Ok(());
        }
        Err(ParseError { message, location })
    }

    /// Parse the rest of `struct Name`, `struct Name { fields }`, or
    /// `struct { fields }`.
    fn parse_struct_type(&mut self) -> Result<BaseType, ParseError> {
        let location = self.previous_location();
        let name = if self.check(&Token::LBrace(location)) {
            format!("{UNNAMED_STRUCT}{}:{}>", location.line, location.column)
        } else {
            self.expect_identifier()?
        };
        if !self.match_token(&Token::LBrace(location)) {
            return Ok(BaseType::Struct(name));
        }
        if !name.starts_with(UNTAGGED) {
            self.define_tag(format!("struct {name}"), location)?;
        }

        let mut fields = Vec::new();
        while !self.check(&Token::RBrace(location)) {
            let base = self.parse_base_type()?;
            loop {
                let (field_type, name) = self.parse_declarator(&base)?;
                fields.push(Field { name, field_type });
                if !self.match_token(&Token::Comma(location)) {
                    break;
                }
            }
            self.expect_semicolon("after struct field")?;
        }
        self.expect_rbrace("after struct fields")?;
        self.expect_after_definition("struct")?;

        self.new_structs.push(AstNode::StructDef {
            name: name.clone(),
            fields,
            location,
        });
        Ok(BaseType::Struct(name))
    }

    /// Parse the rest of `enum Name`, `enum Name { A, B = 5 }`, or
    /// `enum { A, B }`. An enum is an `int`.
    fn parse_enum_type(&mut self) -> Result<BaseType, ParseError> {
        let location = self.previous_location();
        let name = if self.check(&Token::LBrace(location)) {
            None
        } else {
            Some(self.expect_identifier()?)
        };
        if !self.match_token(&Token::LBrace(location)) {
            let tag = format!("enum {}", name.unwrap_or_default());
            if self.symbols.has_tag(&tag) {
                return Ok(BaseType::Int);
            }
            return Err(ParseError {
                message: format!("'{}' is not defined", tag),
                location,
            });
        }
        if let Some(name) = name {
            self.define_tag(format!("enum {name}"), location)?;
        }

        let mut next = Some(0);
        while !self.check(&Token::RBrace(location)) {
            let name = self.expect_identifier()?;
            let location = self.previous_location();
            if self.match_token(&Token::Eq(location)) {
                next = Some(self.parse_constant("Enum value")?);
            }
            let value = next.ok_or_else(|| ParseError {
                message: format!("Enum value '{}' is too large", name),
                location,
            })?;
            self.declare(&name, Symbol::EnumConstant(value), location)?;
            next = value.checked_add(1);
            if !self.match_token(&Token::Comma(location)) {
                break;
            }
        }
        self.expect_rbrace("after enum values")?;
        self.expect_after_definition("enum")?;
        Ok(BaseType::Int)
    }

    /// Catch the common mistake of leaving out the `;` after `}`.
    fn expect_after_definition(&self, kind: &str) -> Result<(), ParseError> {
        match self.peek() {
            Token::Semicolon(_)
            | Token::Star(_)
            | Token::Ident(..)
            | Token::Const(_) => Ok(()),
            // `sizeof(struct { ... })`
            Token::RParen(_) => Ok(()),
            other => Err(ParseError {
                message: format!(
                    "Expected ';' after {kind} definition, found {other}"
                ),
                location: self.current_location(),
            }),
        }
    }

    /// Parse an integer expression whose value is known before the program runs.
    fn parse_constant(&mut self, what: &str) -> Result<i32, ParseError> {
        let location = self.current_location();
        let expr = self.parse_ternary()?;
        const_eval(&expr).ok_or_else(|| ParseError {
            message: format!("{what} must be a constant integer"),
            location,
        })
    }

    /// Parse everything after a function's name. Returns `None` for a prototype.
    fn parse_function_rest(
        &mut self,
        return_type: Type,
        name: String,
        location: SourceLocation,
    ) -> Result<Option<AstNode>, ParseError> {
        self.in_scope(|parser| {
            parser.expect_lparen("after function name")?;
            let params = parser.parse_parameter_list()?;
            parser.expect_rparen("after parameters")?;

            if parser.match_token(&Token::Semicolon(location)) {
                return Ok(None);
            }

            parser.expect_lbrace("before function body")?;
            if params.iter().any(|p| p.name.is_empty()) {
                return Err(ParseError {
                    message: format!(
                        "Unnamed parameter in function '{}'",
                        name
                    ),
                    location,
                });
            }

            let body = parser.parse_block_statements()?;
            parser.expect_rbrace("after function body")?;

            Ok(Some(AstNode::FunctionDef {
                name,
                params,
                return_type,
                body,
                location,
            }))
        })
    }

    /// Parse parameter list: (type name, type name, ...)
    ///
    /// Names are optional here because prototypes may omit them. Array
    /// parameters become pointers, as in C.
    fn parse_parameter_list(&mut self) -> Result<Vec<Param>, ParseError> {
        let mut params = Vec::new();
        let loc = self.current_location();

        if self.check(&Token::RParen(loc)) {
            return Ok(params);
        }

        // Special case: (void) means no parameters in C
        if self.check(&Token::Void(loc))
            && matches!(self.peek_ahead(1), Some(Token::RParen(_)))
        {
            self.advance(); // consume 'void'
            return Ok(params);
        }

        loop {
            let base = self.parse_base_type()?;
            let (param_type, name) =
                self.parse_optional_declarator(&base, true)?;
            if !name.is_empty() {
                self.symbols.declare(&name, Symbol::Variable);
            }
            params.push(Param {
                name,
                param_type: param_type.decay(),
            });

            if !self.match_token(&Token::Comma(self.current_location())) {
                break;
            }
        }

        Ok(params)
    }

    /// Parse the part of a type shared by all declarators: `[const] base [const]`
    pub(crate) fn parse_base_type(&mut self) -> Result<Type, ParseError> {
        let mut is_const =
            self.match_token(&Token::Const(self.current_location()));

        let loc = self.current_location();
        if let Token::Ident(name, _) = self.peek() {
            if let Some(ty) = self.symbols.typedef(name) {
                let mut ty = ty.clone();
                self.advance();
                is_const |= self.match_token(&Token::Const(loc));
                // `const IntPtr p` makes the pointer constant, not the `int`.
                // Constant pointers are not enforced.
                ty.is_const |= is_const && ty.pointer_depth == 0;
                return Ok(ty);
            }
        }

        let base = if self.match_token(&Token::Int(loc)) {
            BaseType::Int
        } else if self.match_token(&Token::Char(loc)) {
            BaseType::Char
        } else if self.match_token(&Token::Void(loc)) {
            BaseType::Void
        } else if self.match_token(&Token::Struct(loc)) {
            self.parse_struct_type()?
        } else if self.match_token(&Token::Enum(loc)) {
            self.parse_enum_type()?
        } else {
            return Err(ParseError {
                message: format!("Expected type, found {}", self.peek()),
                location: loc,
            });
        };

        is_const |= self.match_token(&Token::Const(self.current_location()));

        Ok(Type {
            is_const,
            ..Type::new(base)
        })
    }

    /// Parse a type without a name, as in a cast: `[const] base [*]* [[size]]*`
    pub(crate) fn parse_type(&mut self) -> Result<Type, ParseError> {
        let base = self.parse_base_type()?;
        let (ty, _) = self.parse_optional_declarator(&base, false)?;
        Ok(ty)
    }

    /// Parse one declarator: `[*]* name [[size]]*`
    pub(crate) fn parse_declarator(
        &mut self,
        base: &Type,
    ) -> Result<(Type, String), ParseError> {
        let (ty, name) = self.parse_optional_declarator(base, true)?;
        if name.is_empty() {
            self.expect_identifier()?; // always fails here
        }
        Ok((ty, name))
    }

    /// Parse a declarator whose name may be missing, which gives an empty name.
    fn parse_optional_declarator(
        &mut self,
        base: &Type,
        allow_name: bool,
    ) -> Result<(Type, String), ParseError> {
        let mut ty = base.clone();
        let location = self.current_location();
        // `const` after a `*` is accepted but not enforced
        while self.match_token(&Token::Star(location)) {
            ty.pointer_depth += 1;
            self.match_token(&Token::Const(location));
        }
        if ty.pointer_depth > base.pointer_depth && !base.array_dims.is_empty()
        {
            return Err(ParseError {
                message: format!(
                    "Pointers to the array type '{}' are not supported",
                    base
                ),
                location,
            });
        }

        let mut dims = Vec::new();
        self.parse_array_dims(&mut dims)?; // `int[5] name`, a CRusTTY extension
        let mut name = String::new();
        if allow_name && matches!(self.peek(), Token::Ident(..)) {
            name = self.expect_identifier()?;
            self.previous_name_location = self.previous_location();
            self.parse_array_dims(&mut dims)?;
        }
        // An array of an array typedef: its own dimensions come first
        dims.append(&mut ty.array_dims);
        ty.array_dims = dims;
        Ok((ty, name))
    }

    /// Parse `[size]*` and append the sizes to `dims`.
    fn parse_array_dims(
        &mut self,
        dims: &mut Vec<Option<usize>>,
    ) -> Result<(), ParseError> {
        while self.match_token(&Token::LBracket(self.current_location())) {
            let loc = self.current_location();
            if self.match_token(&Token::RBracket(loc)) {
                dims.push(None);
                continue;
            }

            let size = self.parse_constant("Array size")?;
            if size <= 0 {
                return Err(ParseError {
                    message: format!(
                        "Array size must be positive, got {}",
                        size
                    ),
                    location: loc,
                });
            }
            dims.push(Some(size as usize));
            self.expect_token(
                &Token::RBracket(self.current_location()),
                "Expected ']' after array size",
            )?;
        }
        Ok(())
    }
}

/// Evaluate a constant integer expression, or `None` if it is not constant.
pub(crate) fn const_eval(node: &AstNode) -> Option<i32> {
    match node {
        AstNode::IntLiteral(n, _) => Some(*n),
        AstNode::CharLiteral(c, _) => Some(*c as i32),
        AstNode::UnaryOp {
            op: UnOp::Neg,
            operand,
            ..
        } => const_eval(operand)?.checked_neg(),
        AstNode::UnaryOp {
            op: UnOp::BitNot,
            operand,
            ..
        } => Some(!const_eval(operand)?),
        AstNode::BinaryOp {
            op, left, right, ..
        } => {
            let (a, b) = (const_eval(left)?, const_eval(right)?);
            match op {
                BinOp::Add => a.checked_add(b),
                BinOp::Sub => a.checked_sub(b),
                BinOp::Mul => a.checked_mul(b),
                BinOp::Div => a.checked_div(b),
                BinOp::Mod => a.checked_rem(b),
                BinOp::BitAnd => Some(a & b),
                BinOp::BitOr => Some(a | b),
                BinOp::BitXor => Some(a ^ b),
                BinOp::BitShl if (0..32).contains(&b) => Some(a << b),
                BinOp::BitShr if (0..32).contains(&b) => Some(a >> b),
                _ => None,
            }
        }
        _ => None,
    }
}

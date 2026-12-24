//! Declaration parsing implementation
//!
//! This module handles parsing of top-level declarations in C programs:
//!
//! - Struct definitions: `struct Name { ... }`
//! - Function definitions and prototypes: `type name(params) { ... }`
//! - Global variables: `type name = init;`
//! - Type parsing: base types, pointers, arrays
//! - Function parameters and struct fields
//!
//! # Grammar
//!
//! ```text
//! declaration ::= struct_def | function_def | prototype | var_decl
//! struct_def  ::= "struct" identifier "{" field_list "}"
//! function_def ::= type identifier "(" params ")" "{" statements "}"
//! type        ::= base_type pointer* array_dims*
//! declarator  ::= pointer* identifier array_dims*
//! ```
//!
//! All parsing methods are implemented as `pub(crate)` methods on the [`Parser`] struct.

use crate::parser::ast::*;
use crate::parser::lexer::Token;
use crate::parser::parse::{ParseError, Parser};

impl Parser {
    /// Parse a top-level declaration and append the resulting nodes.
    ///
    /// Prototypes produce no node because functions are looked up by name
    /// after the whole file is parsed.
    pub(crate) fn parse_top_level_declaration(
        &mut self,
        nodes: &mut Vec<AstNode>,
    ) -> Result<(), ParseError> {
        // `struct Name {` starts a definition; `struct Name` is a type.
        if matches!(self.peek(), Token::Struct(_))
            && matches!(self.peek_ahead(2), Some(Token::LBrace(_)))
        {
            self.advance(); // consume 'struct'
            nodes.push(self.parse_struct_definition()?);
            return Ok(());
        }

        let base = self.parse_base_type()?;
        let (decl_type, name) = self.parse_declarator(&base)?;
        let loc = self.previous_name_location;

        if self.check(&Token::LParen(loc)) {
            if let Some(function) =
                self.parse_function_rest(decl_type, name, loc)?
            {
                nodes.push(function);
            }
            return Ok(());
        }

        nodes.extend(self.parse_declarators_rest(&base, decl_type, name)?);
        Ok(())
    }

    /// Parse struct definition: struct Name { fields };
    pub(crate) fn parse_struct_definition(
        &mut self,
    ) -> Result<AstNode, ParseError> {
        let loc = self.previous_location();

        let name = self.expect_identifier()?;

        self.expect_lbrace("after struct name")?;

        let mut fields = Vec::new();
        while !self.check(&Token::RBrace(self.current_location())) {
            let base = self.parse_base_type()?;
            loop {
                let (field_type, name) = self.parse_declarator(&base)?;
                fields.push(Field { name, field_type });
                if !self.match_token(&Token::Comma(self.current_location())) {
                    break;
                }
            }
            self.expect_semicolon("after struct field")?;
        }

        self.expect_rbrace("after struct fields")?;
        self.expect_semicolon("after struct definition")?;

        Ok(AstNode::StructDef {
            name,
            fields,
            location: loc,
        })
    }

    /// Parse everything after a function's name. Returns `None` for a prototype.
    fn parse_function_rest(
        &mut self,
        return_type: Type,
        name: String,
        location: SourceLocation,
    ) -> Result<Option<AstNode>, ParseError> {
        self.expect_lparen("after function name")?;
        let params = self.parse_parameter_list()?;
        self.expect_rparen("after parameters")?;

        if self.match_token(&Token::Semicolon(location)) {
            return Ok(None);
        }

        self.expect_lbrace("before function body")?;
        if params.iter().any(|p| p.name.is_empty()) {
            return Err(ParseError {
                message: format!("Unnamed parameter in function '{}'", name),
                location,
            });
        }

        let body = self.parse_block_statements()?;
        self.expect_rbrace("after function body")?;

        Ok(Some(AstNode::FunctionDef {
            name,
            params,
            return_type,
            body,
            location,
        }))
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
            let mut param_type = self.parse_type()?;
            let name = if matches!(self.peek(), Token::Ident(_, _)) {
                self.expect_identifier()?
            } else {
                String::new()
            };
            self.parse_array_dims(&mut param_type)?;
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
        let base = if self.match_token(&Token::Int(loc)) {
            BaseType::Int
        } else if self.match_token(&Token::Char(loc)) {
            BaseType::Char
        } else if self.match_token(&Token::Void(loc)) {
            BaseType::Void
        } else if self.match_token(&Token::Struct(loc)) {
            BaseType::Struct(self.expect_identifier()?)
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

    /// Parse `*`s. `const` after a `*` is accepted but not enforced.
    fn parse_pointers(&mut self, ty: &mut Type) {
        while self.match_token(&Token::Star(self.current_location())) {
            ty.pointer_depth += 1;
            self.match_token(&Token::Const(self.current_location()));
        }
    }

    /// Parse type: `[const] base [*]* [[size]]*`
    pub(crate) fn parse_type(&mut self) -> Result<Type, ParseError> {
        let mut ty = self.parse_base_type()?;
        self.parse_pointers(&mut ty);
        self.parse_array_dims(&mut ty)?;
        Ok(ty)
    }

    /// Parse one declarator: `[*]* name [[size]]*`
    pub(crate) fn parse_declarator(
        &mut self,
        base: &Type,
    ) -> Result<(Type, String), ParseError> {
        let mut ty = base.clone();
        self.parse_pointers(&mut ty);
        self.parse_array_dims(&mut ty)?; // `int[5] name`, a CRusTTY extension
        let name = self.expect_identifier()?;
        self.previous_name_location = self.previous_location();
        self.parse_array_dims(&mut ty)?;
        Ok((ty, name))
    }

    /// Parse `[size]*` and append the dimensions to `ty`.
    fn parse_array_dims(&mut self, ty: &mut Type) -> Result<(), ParseError> {
        while self.match_token(&Token::LBracket(self.current_location())) {
            let loc = self.current_location();
            if self.match_token(&Token::RBracket(loc)) {
                ty.array_dims.push(None);
                continue;
            }

            let size = self.parse_expression()?;
            match const_eval(&size) {
                Some(n) if n > 0 => ty.array_dims.push(Some(n as usize)),
                Some(n) => {
                    return Err(ParseError {
                        message: format!(
                            "Array size must be positive, got {}",
                            n
                        ),
                        location: loc,
                    });
                }
                None => {
                    return Err(ParseError {
                        message: "Array size must be a constant integer"
                            .to_string(),
                        location: loc,
                    });
                }
            }
            self.expect_token(
                &Token::RBracket(self.current_location()),
                "Expected ']' after array size",
            )?;
        }
        Ok(())
    }
}

/// Evaluate a constant integer expression, or `None` if it is not constant.
fn const_eval(node: &AstNode) -> Option<i32> {
    match node {
        AstNode::IntLiteral(n, _) => Some(*n),
        AstNode::CharLiteral(c, _) => Some(*c as i32),
        AstNode::UnaryOp {
            op: UnOp::Neg,
            operand,
            ..
        } => const_eval(operand)?.checked_neg(),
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
                _ => None,
            }
        }
        _ => None,
    }
}

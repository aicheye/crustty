//! Expression parsing implementation
//!
//! This module handles parsing of C expressions using precedence climbing
//! for binary operators and recursive descent for other expression forms.
//!
//! # Supported Expressions
//!
//! - Literals: integers, characters, strings
//! - Identifiers and variables
//! - Binary operators: arithmetic, comparison, logical, bitwise
//! - Unary operators: `-`, `!`, `&`, `*`, `++`, `--`
//! - Postfix: `[]`, `.`, `->`, `()`, `++`, `--`
//! - Ternary: `? :`
//! - Type casts: `(type)expr`
//! - `sizeof` operator
//!
//! # Precedence
//!
//! Binary operators follow C precedence rules using a precedence climbing
//! algorithm for efficient and correct parsing.
//!
//! All parsing methods are implemented as `pub(crate)` methods on the [`Parser`] struct.

use crate::memory::value::Value;
use crate::parser::ast::*;
use crate::parser::lexer::{source_text, Token};
use crate::parser::parse::{ParseError, Parser};
use crate::parser::symbols::Symbol;

/// Built-in functions that print the source of their argument.
fn prints_source(name: &str) -> bool {
    name == "assert" || name.starts_with("trace_")
}

impl Parser {
    /// Parse expression (top-level entry point), including the comma operator
    pub(crate) fn parse_expression(&mut self) -> Result<AstNode, ParseError> {
        let dummy_loc = SourceLocation::new(0, 0);
        self.parse_left_assoc_binary(
            Self::parse_assignment,
            &[(Token::Comma(dummy_loc), BinOp::Comma)],
        )
    }

    /// Parse assignment or ternary (right-associative)
    pub(crate) fn parse_assignment(&mut self) -> Result<AstNode, ParseError> {
        let expr = self.parse_ternary()?;

        // Check for assignment operators
        let loc = self.current_location();
        if self.match_token(&Token::Eq(loc)) {
            let rhs = Box::new(self.parse_assignment()?);
            return Ok(AstNode::Assignment {
                lhs: Box::new(expr),
                rhs,
                location: loc,
            });
        }

        // Compound assignments
        let compound_op = if self.match_token(&Token::PlusEq(loc)) {
            Some(BinOp::AddAssign)
        } else if self.match_token(&Token::MinusEq(loc)) {
            Some(BinOp::SubAssign)
        } else if self.match_token(&Token::StarEq(loc)) {
            Some(BinOp::MulAssign)
        } else if self.match_token(&Token::SlashEq(loc)) {
            Some(BinOp::DivAssign)
        } else if self.match_token(&Token::PercentEq(loc)) {
            Some(BinOp::ModAssign)
        } else if self.match_token(&Token::AmpEq(loc)) {
            Some(BinOp::BitAndAssign)
        } else if self.match_token(&Token::PipeEq(loc)) {
            Some(BinOp::BitOrAssign)
        } else if self.match_token(&Token::CaretEq(loc)) {
            Some(BinOp::BitXorAssign)
        } else if self.match_token(&Token::LtLtEq(loc)) {
            Some(BinOp::ShlAssign)
        } else if self.match_token(&Token::GtGtEq(loc)) {
            Some(BinOp::ShrAssign)
        } else {
            None
        };

        if let Some(op) = compound_op {
            let rhs = Box::new(self.parse_assignment()?);
            return Ok(AstNode::CompoundAssignment {
                lhs: Box::new(expr),
                op,
                rhs,
                location: loc,
            });
        }

        Ok(expr)
    }

    /// Parse ternary: condition ? true_expr : false_expr
    pub(crate) fn parse_ternary(&mut self) -> Result<AstNode, ParseError> {
        let expr = self.parse_logical_or()?;

        if self.match_token(&Token::Question(self.current_location())) {
            let loc = self.previous_location();
            let true_expr = Box::new(self.parse_expression()?);
            self.expect_token(
                &Token::Colon(self.current_location()),
                "Expected ':' in ternary expression",
            )?;
            let false_expr = Box::new(self.parse_ternary()?);

            return Ok(AstNode::TernaryOp {
                condition: Box::new(expr),
                true_expr,
                false_expr,
                location: loc,
            });
        }

        Ok(expr)
    }

    fn parse_left_assoc_binary<F>(
        &mut self,
        next_level_parser: F,
        operators: &[(Token, BinOp)],
    ) -> Result<AstNode, ParseError>
    where
        F: Fn(&mut Self) -> Result<AstNode, ParseError>,
    {
        let mut left = next_level_parser(self)?;

        loop {
            let loc = self.current_location();
            let mut matched_op = None;

            for (token, op) in operators {
                if self.match_token(token) {
                    matched_op = Some(op.clone());
                    break;
                }
            }

            if let Some(op) = matched_op {
                let right = Box::new(next_level_parser(self)?);
                left = AstNode::BinaryOp {
                    op,
                    left: Box::new(left),
                    right,
                    location: loc,
                };
            } else {
                break;
            }
        }

        Ok(left)
    }

    /// Parse logical OR (||)
    fn parse_logical_or(&mut self) -> Result<AstNode, ParseError> {
        let dummy_loc = SourceLocation::new(0, 0);
        self.parse_left_assoc_binary(
            Self::parse_logical_and,
            &[(Token::OrOr(dummy_loc), BinOp::Or)],
        )
    }

    /// Parse logical AND (&&)
    fn parse_logical_and(&mut self) -> Result<AstNode, ParseError> {
        let dummy_loc = SourceLocation::new(0, 0);
        self.parse_left_assoc_binary(
            Self::parse_bitwise_or,
            &[(Token::AndAnd(dummy_loc), BinOp::And)],
        )
    }

    /// Parse bitwise OR (|)
    fn parse_bitwise_or(&mut self) -> Result<AstNode, ParseError> {
        let dummy_loc = SourceLocation::new(0, 0);
        self.parse_left_assoc_binary(
            Self::parse_bitwise_xor,
            &[(Token::Pipe(dummy_loc), BinOp::BitOr)],
        )
    }

    /// Parse bitwise XOR (^)
    fn parse_bitwise_xor(&mut self) -> Result<AstNode, ParseError> {
        let dummy_loc = SourceLocation::new(0, 0);
        self.parse_left_assoc_binary(
            Self::parse_bitwise_and,
            &[(Token::Caret(dummy_loc), BinOp::BitXor)],
        )
    }

    /// Parse bitwise AND (&)
    fn parse_bitwise_and(&mut self) -> Result<AstNode, ParseError> {
        let dummy_loc = SourceLocation::new(0, 0);
        self.parse_left_assoc_binary(
            Self::parse_equality,
            &[(Token::Amp(dummy_loc), BinOp::BitAnd)],
        )
    }

    /// Parse equality (== !=)
    fn parse_equality(&mut self) -> Result<AstNode, ParseError> {
        let dummy_loc = SourceLocation::new(0, 0);
        self.parse_left_assoc_binary(
            Self::parse_relational,
            &[
                (Token::EqEq(dummy_loc), BinOp::Eq),
                (Token::NotEq(dummy_loc), BinOp::Ne),
            ],
        )
    }

    /// Parse relational (< <= > >=)
    fn parse_relational(&mut self) -> Result<AstNode, ParseError> {
        let dummy_loc = SourceLocation::new(0, 0);
        self.parse_left_assoc_binary(
            Self::parse_shift,
            &[
                (Token::Lt(dummy_loc), BinOp::Lt),
                (Token::Le(dummy_loc), BinOp::Le),
                (Token::Gt(dummy_loc), BinOp::Gt),
                (Token::Ge(dummy_loc), BinOp::Ge),
            ],
        )
    }

    /// Parse bitwise shift (<< >>)
    fn parse_shift(&mut self) -> Result<AstNode, ParseError> {
        let dummy_loc = SourceLocation::new(0, 0);
        self.parse_left_assoc_binary(
            Self::parse_additive,
            &[
                (Token::LtLt(dummy_loc), BinOp::BitShl),
                (Token::GtGt(dummy_loc), BinOp::BitShr),
            ],
        )
    }

    /// Parse additive (+ -)
    fn parse_additive(&mut self) -> Result<AstNode, ParseError> {
        let dummy_loc = SourceLocation::new(0, 0);
        self.parse_left_assoc_binary(
            Self::parse_multiplicative,
            &[
                (Token::Plus(dummy_loc), BinOp::Add),
                (Token::Minus(dummy_loc), BinOp::Sub),
            ],
        )
    }

    /// Parse multiplicative (* / %)
    fn parse_multiplicative(&mut self) -> Result<AstNode, ParseError> {
        let dummy_loc = SourceLocation::new(0, 0);
        self.parse_left_assoc_binary(
            Self::parse_cast,
            &[
                (Token::Star(dummy_loc), BinOp::Mul),
                (Token::Slash(dummy_loc), BinOp::Div),
                (Token::Percent(dummy_loc), BinOp::Mod),
            ],
        )
    }

    /// Parse cast: (Type*)expr
    fn parse_cast(&mut self) -> Result<AstNode, ParseError> {
        // `(` followed by a type can only be a cast
        let is_cast = matches!(self.peek(), Token::LParen(_))
            && self.peek_ahead(1).is_some_and(|t| self.starts_type(t));
        if !is_cast {
            return self.parse_unary();
        }

        self.advance(); // consume '('
        let target_type = self.parse_type()?;
        self.expect_rparen("after cast type")?;
        let location = self.previous_location();
        if self.check(&Token::LBrace(location)) {
            let literal = AstNode::CompoundLiteral {
                target_type,
                init: Box::new(self.parse_initializer()?),
                location,
            };
            return self.parse_postfix_of(literal);
        }
        let expr = Box::new(self.parse_cast()?);
        Ok(AstNode::Cast {
            target_type,
            expr,
            location,
        })
    }

    /// Parse unary (! ~ - + & * ++ -- sizeof)
    fn parse_unary(&mut self) -> Result<AstNode, ParseError> {
        let loc = self.current_location();

        // Prefix operators
        if self.match_token(&Token::Bang(loc)) {
            let operand = Box::new(self.parse_cast()?);
            return Ok(AstNode::UnaryOp {
                op: UnOp::Not,
                operand,
                location: loc,
            });
        }

        if self.match_token(&Token::Tilde(loc)) {
            let operand = Box::new(self.parse_cast()?);
            return Ok(AstNode::UnaryOp {
                op: UnOp::BitNot,
                operand,
                location: loc,
            });
        }

        if self.match_token(&Token::Minus(loc)) {
            let operand = Box::new(self.parse_cast()?);
            return Ok(AstNode::UnaryOp {
                op: UnOp::Neg,
                operand,
                location: loc,
            });
        }

        if self.match_token(&Token::Plus(loc)) {
            // Unary plus: just return the operand
            return self.parse_cast();
        }

        if self.match_token(&Token::Amp(loc)) {
            let operand = Box::new(self.parse_cast()?);
            return Ok(AstNode::UnaryOp {
                op: UnOp::AddrOf,
                operand,
                location: loc,
            });
        }

        if self.match_token(&Token::Star(loc)) {
            let operand = Box::new(self.parse_cast()?);
            return Ok(AstNode::UnaryOp {
                op: UnOp::Deref,
                operand,
                location: loc,
            });
        }

        if self.match_token(&Token::PlusPlus(loc)) {
            let operand = Box::new(self.parse_unary()?);
            return Ok(AstNode::UnaryOp {
                op: UnOp::PreInc,
                operand,
                location: loc,
            });
        }

        if self.match_token(&Token::MinusMinus(loc)) {
            let operand = Box::new(self.parse_unary()?);
            return Ok(AstNode::UnaryOp {
                op: UnOp::PreDec,
                operand,
                location: loc,
            });
        }

        if self.match_token(&Token::Sizeof(loc)) {
            // sizeof(type)
            let saved_pos = self.position;
            if self.match_token(&Token::LParen(loc)) && self.is_type_start() {
                let target_type = self.parse_type()?;
                self.expect_rparen("after sizeof type")?;
                return Ok(AstNode::SizeofType {
                    target_type,
                    location: loc,
                });
            }

            // sizeof expr
            self.position = saved_pos;
            let expr = Box::new(self.parse_unary()?);
            return Ok(AstNode::SizeofExpr {
                expr,
                location: loc,
            });
        }

        self.parse_postfix()
    }

    /// Parse postfix (++ -- [] . -> ())
    fn parse_postfix(&mut self) -> Result<AstNode, ParseError> {
        let expr = self.parse_primary()?;
        self.parse_postfix_of(expr)
    }

    fn parse_postfix_of(
        &mut self,
        mut expr: AstNode,
    ) -> Result<AstNode, ParseError> {
        loop {
            let loc = self.current_location();

            if self.match_token(&Token::PlusPlus(loc)) {
                expr = AstNode::UnaryOp {
                    op: UnOp::PostInc,
                    operand: Box::new(expr),
                    location: loc,
                };
            } else if self.match_token(&Token::MinusMinus(loc)) {
                expr = AstNode::UnaryOp {
                    op: UnOp::PostDec,
                    operand: Box::new(expr),
                    location: loc,
                };
            } else if self.match_token(&Token::LBracket(loc)) {
                let index = Box::new(self.parse_expression()?);
                self.expect_token(
                    &Token::RBracket(self.current_location()),
                    "Expected ']' after array index",
                )?;
                expr = AstNode::ArrayAccess {
                    array: Box::new(expr),
                    index,
                    location: loc,
                };
            } else if self.match_token(&Token::Dot(loc)) {
                let member = self.expect_identifier()?;
                expr = AstNode::MemberAccess {
                    object: Box::new(expr),
                    member,
                    location: loc,
                };
            } else if self.match_token(&Token::Arrow(loc)) {
                let member = self.expect_identifier()?;
                expr = AstNode::PointerMemberAccess {
                    object: Box::new(expr),
                    member,
                    location: loc,
                };
            } else if self.match_token(&Token::LParen(loc)) {
                // Function call
                let start = self.position;
                let args = self.parse_argument_list()?;
                let end = self.position;
                self.expect_token(
                    &Token::RParen(self.current_location()),
                    "Expected ')' after function arguments",
                )?;

                expr = match expr {
                    AstNode::Variable(name, _)
                        if prints_source(&name)
                            && self.symbols.get(&name).is_none() =>
                    {
                        AstNode::SourceCall {
                            name,
                            args,
                            text: source_text(&self.tokens[start..end]),
                            location: loc,
                        }
                    }
                    AstNode::Variable(name, _) => AstNode::FunctionCall {
                        name,
                        args,
                        location: loc,
                    },
                    function => AstNode::IndirectCall {
                        function: Box::new(function),
                        args,
                        location: loc,
                    },
                };
            } else {
                break;
            }
        }

        Ok(expr)
    }

    /// Parse argument list: (expr, expr, ...)
    fn parse_argument_list(&mut self) -> Result<Vec<AstNode>, ParseError> {
        let mut args = Vec::new();

        if self.check(&Token::RParen(self.current_location())) {
            return Ok(args);
        }

        loop {
            args.push(self.parse_assignment()?);

            if !self.match_token(&Token::Comma(self.current_location())) {
                break;
            }
        }

        Ok(args)
    }

    /// Parse primary (literals, variables, parenthesized expressions)
    fn parse_primary(&mut self) -> Result<AstNode, ParseError> {
        let loc = self.current_location();

        // Integer literal
        if let Token::IntLiteral(n, loc) = self.peek_token() {
            self.advance();
            return Ok(AstNode::IntLiteral(n, loc));
        }

        if let Token::NumberLiteral(value, ty, loc) = self.peek_token() {
            self.advance();
            return Ok(AstNode::NumberLiteral(value, ty, loc));
        }

        // Character literal
        if let Token::CharLiteral(c, loc) = self.peek_token() {
            self.advance();
            return Ok(AstNode::CharLiteral(c, loc));
        }

        // String literal
        if let Token::StringLiteral(mut s, loc) = self.peek_token() {
            self.advance();
            // Adjacent literals are one string
            while let Token::StringLiteral(next, _) = self.peek_token() {
                s.extend(next);
                self.advance();
            }
            return Ok(AstNode::StringLiteral(s, loc));
        }

        // NULL
        if self.match_token(&Token::Null(loc)) {
            return Ok(AstNode::Null { location: loc });
        }

        // Identifier
        if let Token::Ident(name, loc) = self.peek_token() {
            let node = match self.symbols.get(&name).cloned() {
                Some(Symbol::Typedef(_)) => {
                    return Err(ParseError {
                        message: format!(
                            "Expected a value, found type '{}'",
                            name
                        ),
                        location: loc,
                    });
                }
                Some(Symbol::Constant(Value::Int(n), _)) => {
                    AstNode::IntLiteral(n, loc)
                }
                Some(Symbol::Constant(value, ty)) => {
                    AstNode::NumberLiteral(value, ty, loc)
                }
                Some(Symbol::Stream(number)) => AstNode::Cast {
                    target_type: Type::new(BaseType::Struct(
                        "FILE".to_string(),
                    ))
                    .with_pointer(),
                    // 0 would be a null pointer
                    expr: Box::new(AstNode::IntLiteral(number + 1, loc)),
                    location: loc,
                },
                Some(Symbol::Static(unique)) => AstNode::Variable(unique, loc),
                Some(Symbol::Variable) | None => AstNode::Variable(name, loc),
            };
            self.advance();
            return Ok(node);
        }

        // Parenthesized expression
        if self.match_token(&Token::LParen(loc)) {
            let expr = self.parse_expression()?;
            self.expect_token(
                &Token::RParen(self.current_location()),
                "Expected ')' after expression",
            )?;
            return Ok(expr);
        }

        Err(ParseError {
            message: format!("Unexpected token: {}", self.peek()),
            location: loc,
        })
    }
}

//! Statement parsing implementation
//!
//! This module handles parsing of all C statement types:
//!
//! - Variable declarations: `int x = 42;`
//! - Control flow: `if`, `while`, `for`, `do-while`, `switch`
//! - Jump statements: `return`, `break`, `continue`
//! - Compound statements: `{ ... }`
//! - Expression statements: function calls, assignments
//!
//! # Grammar
//!
//! ```text
//! statement ::= var_decl | if_stmt | while_stmt | for_stmt
//!             | do_while_stmt | switch_stmt | return_stmt
//!             | break_stmt | continue_stmt | block | expr_stmt
//! ```
//!
//! All parsing methods are implemented as `pub(crate)` methods on the [`Parser`] struct.

use crate::parser::ast::*;
use crate::parser::const_eval;
use crate::parser::lexer::{Specifier, Token};
use crate::parser::parse::{ParseError, Parser};
use crate::parser::symbols::Symbol;

impl Parser {
    /// Parse block statements (inside braces, excluding the braces themselves)
    pub(crate) fn parse_block_statements(
        &mut self,
    ) -> Result<Vec<AstNode>, ParseError> {
        let mut statements = Vec::new();

        while !self.check(&Token::RBrace(self.current_location()))
            && !self.is_at_end()
        {
            statements.push(self.parse_statement()?);
        }

        Ok(statements)
    }

    /// Parse a statement
    pub(crate) fn parse_statement(&mut self) -> Result<AstNode, ParseError> {
        let loc = self.current_location();

        // Check for keywords first
        if self.match_token(&Token::Return(loc)) {
            return self.parse_return_statement();
        }

        if self.match_token(&Token::If(loc)) {
            return self.parse_if_statement();
        }

        if self.match_token(&Token::While(loc)) {
            return self.parse_while_statement();
        }

        if self.match_token(&Token::Do(loc)) {
            return self.parse_do_while_statement();
        }

        if self.match_token(&Token::For(loc)) {
            return self.in_scope(Self::parse_for_statement);
        }

        if self.match_token(&Token::Switch(loc)) {
            return self.in_scope(Self::parse_switch_statement);
        }

        if self.match_token(&Token::Break(loc)) {
            self.expect_token(
                &Token::Semicolon(self.current_location()),
                "Expected ';' after 'break'",
            )?;
            return Ok(AstNode::Break { location: loc });
        }

        if self.match_token(&Token::Continue(loc)) {
            self.expect_token(
                &Token::Semicolon(self.current_location()),
                "Expected ';' after 'continue'",
            )?;
            return Ok(AstNode::Continue { location: loc });
        }

        if self.match_token(&Token::Goto(loc)) {
            let label = self.expect_identifier()?;
            self.expect_token(
                &Token::Semicolon(self.current_location()),
                "Expected ';' after 'goto'",
            )?;
            return Ok(AstNode::Goto {
                label,
                location: loc,
            });
        }

        // Empty statement
        if self.match_token(&Token::Semicolon(loc)) {
            return Ok(AstNode::Block {
                statements: Vec::new(),
                location: loc,
            });
        }

        if self.match_token(&Token::LBrace(loc)) {
            let statements = self.in_scope(Self::parse_block_statements)?;
            self.expect_token(
                &Token::RBrace(self.current_location()),
                "Expected '}' after block",
            )?;
            return Ok(AstNode::Block {
                statements,
                location: loc,
            });
        }

        // Check for label: identifier followed by colon
        if let Token::Ident(_, _) = self.peek_token() {
            if self
                .peek_ahead(1)
                .map(|t| matches!(t, Token::Colon(_)))
                .unwrap_or(false)
            {
                let name = self.expect_identifier()?;
                self.expect_token(
                    &Token::Colon(self.current_location()),
                    "Expected ':' after label",
                )?;
                return Ok(AstNode::Label {
                    name,
                    location: loc,
                });
            }
        }

        // A typedef has nothing to execute
        if self.match_token(&Token::Typedef(loc)) {
            self.parse_typedef()?;
            return Ok(AstNode::Block {
                statements: Vec::new(),
                location: loc,
            });
        }

        // Check for variable declaration (type followed by identifier)
        if self.is_type_start() {
            return self.parse_variable_declaration();
        }

        // Otherwise, it's an expression statement
        let expr = self.parse_expression()?;
        self.expect_token(
            &Token::Semicolon(self.current_location()),
            "Expected ';' after expression",
        )?;
        Ok(AstNode::ExpressionStatement {
            expr: Box::new(expr),
            location: loc,
        })
    }

    /// Parse return statement
    fn parse_return_statement(&mut self) -> Result<AstNode, ParseError> {
        let loc = self.previous_location();

        let expr = if self.check(&Token::Semicolon(self.current_location())) {
            None
        } else {
            Some(Box::new(self.parse_expression()?))
        };

        self.expect_token(
            &Token::Semicolon(self.current_location()),
            "Expected ';' after return",
        )?;

        Ok(AstNode::Return {
            expr,
            location: loc,
        })
    }

    /// Parse if statement
    fn parse_if_statement(&mut self) -> Result<AstNode, ParseError> {
        let loc = self.previous_location();

        self.expect_lparen("after 'if'")?;
        let condition = Box::new(self.parse_expression()?);
        self.expect_token(
            &Token::RParen(self.current_location()),
            "Expected ')' after if condition",
        )?;

        let then_branch = self.parse_statement_or_block()?;

        let else_branch =
            if self.match_token(&Token::Else(self.current_location())) {
                Some(self.parse_statement_or_block()?)
            } else {
                None
            };

        Ok(AstNode::If {
            condition,
            then_branch,
            else_branch,
            location: loc,
        })
    }

    /// Parse while statement
    fn parse_while_statement(&mut self) -> Result<AstNode, ParseError> {
        let loc = self.previous_location();

        self.expect_lparen("after 'while'")?;
        let condition = Box::new(self.parse_expression()?);
        self.expect_token(
            &Token::RParen(self.current_location()),
            "Expected ')' after while condition",
        )?;

        let body = self.parse_statement_or_block()?;

        Ok(AstNode::While {
            condition,
            body,
            location: loc,
        })
    }

    /// Parse do-while statement
    fn parse_do_while_statement(&mut self) -> Result<AstNode, ParseError> {
        let loc = self.previous_location();

        let body = self.parse_statement_or_block()?;

        self.expect_token(
            &Token::While(self.current_location()),
            "Expected 'while' after do body",
        )?;
        self.expect_lparen("after 'while'")?;
        let condition = Box::new(self.parse_expression()?);
        self.expect_token(
            &Token::RParen(self.current_location()),
            "Expected ')' after do-while condition",
        )?;
        self.expect_token(
            &Token::Semicolon(self.current_location()),
            "Expected ';' after do-while",
        )?;

        Ok(AstNode::DoWhile {
            body,
            condition,
            location: loc,
        })
    }

    /// Parse for statement
    fn parse_for_statement(&mut self) -> Result<AstNode, ParseError> {
        let loc = self.previous_location();

        self.expect_lparen("after 'for'")?;

        // Init (optional)
        let init = if self.check(&Token::Semicolon(self.current_location())) {
            self.advance();
            None
        } else if self.is_type_start() {
            // Variable declaration
            let decl = self.parse_variable_declaration()?;
            // Declaration includes semicolon, so don't expect another
            Some(Box::new(decl))
        } else {
            // Expression
            let expr = self.parse_expression()?;
            self.expect_token(
                &Token::Semicolon(self.current_location()),
                "Expected ';' after for init",
            )?;
            Some(Box::new(expr))
        };

        // Condition (optional)
        let condition =
            if self.check(&Token::Semicolon(self.current_location())) {
                None
            } else {
                Some(Box::new(self.parse_expression()?))
            };
        self.expect_token(
            &Token::Semicolon(self.current_location()),
            "Expected ';' after for condition",
        )?;

        // Increment (optional)
        let increment = if self.check(&Token::RParen(self.current_location())) {
            None
        } else {
            Some(Box::new(self.parse_expression()?))
        };

        self.expect_token(
            &Token::RParen(self.current_location()),
            "Expected ')' after for clauses",
        )?;

        let body = self.parse_statement_or_block()?;

        Ok(AstNode::For {
            init,
            condition,
            increment,
            body,
            location: loc,
        })
    }

    /// Parse switch statement
    fn parse_switch_statement(&mut self) -> Result<AstNode, ParseError> {
        let loc = self.previous_location();

        self.expect_lparen("after 'switch'")?;
        let expr = Box::new(self.parse_expression()?);
        self.expect_token(
            &Token::RParen(self.current_location()),
            "Expected ')' after switch expression",
        )?;
        self.expect_token(
            &Token::LBrace(self.current_location()),
            "Expected '{' before switch body",
        )?;

        let mut cases = Vec::new();

        while !self.check(&Token::RBrace(self.current_location()))
            && !self.is_at_end()
        {
            if self.match_token(&Token::Case(self.current_location())) {
                let case_loc = self.previous_location(); // Capture case keyword location
                let value = self.parse_expression()?;
                self.expect_token(
                    &Token::Colon(self.current_location()),
                    "Expected ':' after case value",
                )?;

                let statements = self.parse_case_body()?;

                cases.push(CaseNode::Case {
                    value: Box::new(value),
                    statements,
                    location: case_loc,
                });
            } else if self.match_token(&Token::Default(self.current_location()))
            {
                let default_loc = self.previous_location(); // Capture default keyword location
                self.expect_token(
                    &Token::Colon(self.current_location()),
                    "Expected ':' after 'default'",
                )?;

                let statements = self.parse_case_body()?;

                cases.push(CaseNode::Default {
                    statements,
                    location: default_loc,
                });
            } else {
                return Err(ParseError {
                    message: "Expected 'case' or 'default' in switch body"
                        .to_string(),
                    location: self.current_location(),
                });
            }
        }

        self.expect_token(
            &Token::RBrace(self.current_location()),
            "Expected '}' after switch body",
        )?;

        Ok(AstNode::Switch {
            expr,
            cases,
            location: loc,
        })
    }

    fn parse_case_body(&mut self) -> Result<Vec<AstNode>, ParseError> {
        let mut statements = Vec::new();
        while !self.check(&Token::Case(self.current_location()))
            && !self.check(&Token::Default(self.current_location()))
            && !self.check(&Token::RBrace(self.current_location()))
            && !self.is_at_end()
        {
            statements.push(self.parse_statement()?);
        }
        Ok(statements)
    }

    /// Parse variable declaration: `type declarator [= init] {, declarator [= init]};`
    pub(crate) fn parse_variable_declaration(
        &mut self,
    ) -> Result<AstNode, ParseError> {
        let start = self.current_location();
        let nothing = AstNode::Block {
            statements: Vec::new(),
            location: start,
        };
        let base = self.parse_base_type()?;
        let storage = self.storage;
        // `struct Name { ... };` or `enum { ... };` without a variable
        if self.match_token(&Token::Semicolon(start)) {
            return Ok(nothing);
        }
        let (var_type, name) = self.parse_declarator(&base)?;
        let location = self.previous_name_location;
        let mut decls =
            self.parse_declarators_rest(&base, var_type, name, storage)?;

        Ok(match decls.len() {
            // A prototype, or `static` variables, which exist from the start
            0 => nothing,
            1 => decls.remove(0),
            _ => AstNode::Declarations { decls, location },
        })
    }

    /// Parse the rest of a declaration whose first declarator is already parsed.
    pub(crate) fn parse_declarators_rest(
        &mut self,
        base: &Type,
        mut var_type: Type,
        mut name: String,
        storage: Option<Specifier>,
    ) -> Result<Vec<AstNode>, ParseError> {
        let mut decls = Vec::new();
        loop {
            let location = self.previous_name_location;
            let sizes = std::mem::take(&mut self.sizes);
            let is_static_local =
                self.function.is_some() && storage == Some(Specifier::Static);
            // A function or variable that is defined somewhere else
            let is_defined = !var_type.is_function()
                && (storage != Some(Specifier::Extern)
                    || self.check(&Token::Eq(location)));

            if is_static_local {
                name = self.declare_static_local(name, location)?;
            } else if self.function.is_none() {
                name = self.declare_global(name, storage, location)?;
            } else {
                self.declare(&name, Symbol::Variable, location)?;
            }
            let init = if self.match_token(&Token::Eq(location)) {
                Some(Box::new(self.parse_initializer()?))
            } else {
                None
            };
            let decl = AstNode::VarDecl {
                name,
                var_type,
                init,
                sizes,
                location,
            };
            if is_static_local {
                self.static_locals.push(decl);
            } else if is_defined {
                decls.push(decl);
            }

            if !self.match_token(&Token::Comma(location)) {
                break;
            }
            (var_type, name) = self.parse_declarator(base)?;
        }

        self.expect_semicolon("after variable declaration")?;
        Ok(decls)
    }

    /// Declare a `static` variable of a function. It is stored as a global
    /// variable, such as `count@next_id`. Returns that name.
    fn declare_static_local(
        &mut self,
        name: String,
        location: SourceLocation,
    ) -> Result<String, ParseError> {
        let function = self.function.as_deref().unwrap_or_default();
        let unit = self.unit.as_deref().unwrap_or_default();
        let unique = format!(
            "{name}{QUALIFIER}{function}{QUALIFIER}{unit}{}",
            location.line
        );
        self.declare(&name, Symbol::Static(unique.clone()), location)?;
        Ok(unique)
    }

    /// Parse initializer: `expr` or `{init, init, ...}`
    pub(crate) fn parse_initializer(&mut self) -> Result<AstNode, ParseError> {
        let location = self.current_location();
        if !self.match_token(&Token::LBrace(location)) {
            return self.parse_assignment();
        }

        let mut items = Vec::new();
        while !self.check(&Token::RBrace(location)) {
            items.push(self.parse_initializer_item()?);
            if !self.match_token(&Token::Comma(location)) {
                break;
            }
        }
        self.expect_rbrace("after initializer list")?;
        Ok(AstNode::InitList { items, location })
    }

    /// Parse one item of a brace initializer: `init`, `.field = init`, or
    /// `[index] = init`
    fn parse_initializer_item(&mut self) -> Result<AstNode, ParseError> {
        let location = self.current_location();
        let designator = if self.match_token(&Token::Dot(location)) {
            Designator::Field(self.expect_identifier()?)
        } else if self.match_token(&Token::LBracket(location)) {
            let index = self.parse_ternary()?;
            self.expect_token(
                &Token::RBracket(self.current_location()),
                "Expected ']' after index",
            )?;
            let index = const_eval(&index).and_then(|n| n.try_into().ok());
            Designator::Index(index.ok_or_else(|| ParseError {
                message: "Index must be a constant integer".to_string(),
                location,
            })?)
        } else {
            return self.parse_initializer();
        };

        let next = self.current_location();
        let value = if self.match_token(&Token::Eq(next)) {
            self.parse_initializer()?
        } else if matches!(self.peek(), Token::Dot(_) | Token::LBracket(_)) {
            self.parse_initializer_item()? // `.pos.x = 1`
        } else {
            return Err(ParseError {
                message: format!("Expected '=', found {}", self.peek()),
                location: next,
            });
        };
        Ok(AstNode::Designated {
            designator,
            value: Box::new(value),
            location,
        })
    }

    /// Parse statement or block (for if/while/for bodies)
    pub(crate) fn parse_statement_or_block(
        &mut self,
    ) -> Result<Vec<AstNode>, ParseError> {
        if self.match_token(&Token::LBrace(self.current_location())) {
            let statements = self.in_scope(Self::parse_block_statements)?;
            self.expect_token(
                &Token::RBrace(self.current_location()),
                "Expected '}' after block",
            )?;
            Ok(statements)
        } else {
            // Single statement
            Ok(vec![self.parse_statement()?])
        }
    }
}

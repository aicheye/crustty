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
//! type        ::= base_type declarator, without a name
//! declarator  ::= pointer* (identifier | "(" declarator ")") suffix
//! suffix      ::= array_dims* | "(" params ")"
//! ```
//!
//! All parsing methods are implemented as `pub(crate)` methods on the [`Parser`] struct.

use crate::memory::value::Value;
use crate::parser::ast::*;
use crate::parser::lexer::{LexError, Specifier, Token, TypeWord};
use crate::parser::parse::{ParseError, Parser};
use crate::parser::symbols::Symbol;
use std::sync::Arc;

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
        nodes.append(&mut self.static_locals);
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
        let storage = self.storage;
        // `struct Name { ... };` or `enum { ... };` without a variable
        if self.match_token(&Token::Semicolon(self.current_location())) {
            return Ok(Vec::new());
        }
        let (decl_type, name) = self.parse_declarator(&base)?;
        let loc = self.previous_name_location;

        if self.check(&Token::LBrace(loc)) {
            if let BaseType::Function(function) = &decl_type.base {
                let function = Arc::clone(function);
                let definition =
                    self.parse_function_body(&function, name, storage, loc)?;
                return Ok(vec![definition]);
            }
        }

        self.parse_declarators_rest(&base, decl_type, name, storage)
    }

    /// Declare a function or a variable outside functions. Returns the name to
    /// use for it in the program.
    pub(crate) fn declare_global(
        &mut self,
        name: String,
        storage: Option<Specifier>,
        location: SourceLocation,
    ) -> Result<String, ParseError> {
        // Two files can each have a `static` function with the same name
        let unique = match (&self.unit, self.symbols.get(&name)) {
            (Some(unit), _) if storage == Some(Specifier::Static) => {
                format!("{name}{QUALIFIER}{unit}")
            }
            // Defined after a `static` prototype
            (_, Some(Symbol::Static(unique))) => unique.clone(),
            _ => {
                self.declare(&name, Symbol::Variable, location)?;
                return Ok(name);
            }
        };
        self.declare(&name, Symbol::Static(unique.clone()), location)?;
        Ok(unique)
    }

    /// Parse the rest of `typedef type name, *name;`
    pub(crate) fn parse_typedef(&mut self) -> Result<(), ParseError> {
        let structs_before = self.new_structs.len();
        let mut base = self.parse_base_type()?;
        loop {
            let (mut ty, name) = self.parse_declarator(&base)?;
            let location = self.previous_name_location;
            self.require_constant_sizes(location)?;
            if ty.array_dims.first() == Some(&None) {
                return Err(ParseError {
                    message: format!("Array type '{}' needs a size", name),
                    location,
                });
            }

            // `typedef struct { ... } Point`: name the struct after the typedef
            if self.new_structs.len() > structs_before && ty.is_struct() {
                if let Some(AstNode::StructDef {
                    name: tag,
                    location,
                    ..
                }) = self.new_structs.last_mut()
                {
                    let is_unnamed = tag.starts_with(UNNAMED_STRUCT);
                    if is_unnamed && ty.base == BaseType::Struct(tag.clone()) {
                        *tag = format!("{UNTAGGED}{name}");
                        let other = self.other_structs.get(tag);
                        if other.is_some_and(|other| other != location) {
                            let unit = self.unit.as_deref().unwrap_or_default();
                            *tag = format!("{tag}{QUALIFIER}{unit}");
                        }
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
            let tag = self.expect_identifier()?;
            self.renamed_structs.get(&tag).cloned().unwrap_or(tag)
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
                let (mut field_type, name) = self.parse_declarator(&base)?;
                let location = self.previous_name_location;
                self.require_constant_sizes(location)?;
                if field_type.array_dims == [None] {
                    let is_last = matches!(self.peek(), Token::Semicolon(_))
                        && matches!(self.peek_ahead(1), Some(Token::RBrace(_)));
                    if !is_last {
                        return Err(ParseError {
                            message: format!(
                                "Array '{}' needs a size, or must be the last field",
                                name
                            ),
                            location,
                        });
                    }
                    field_type.array_dims = vec![Some(0)];
                }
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
                next = Some(self.parse_enum_value()?);
            }
            let value = next.ok_or_else(|| ParseError {
                message: format!("Enum value '{}' is too large", name),
                location,
            })?;
            let symbol = Symbol::Constant(Value::Int(value), BaseType::Int);
            self.declare(&name, symbol, location)?;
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
            | Token::LParen(_)
            | Token::Specifier(..)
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

    fn parse_enum_value(&mut self) -> Result<i32, ParseError> {
        let location = self.current_location();
        let expr = self.parse_ternary()?;
        const_eval(&expr)
            .and_then(|n| i32::try_from(n).ok())
            .ok_or_else(|| ParseError {
                message: "Enum value must be a constant integer".to_string(),
                location,
            })
    }

    /// Parse the body of a function whose declarator is already parsed.
    fn parse_function_body(
        &mut self,
        function: &FunctionType,
        name: String,
        storage: Option<Specifier>,
        location: SourceLocation,
    ) -> Result<AstNode, ParseError> {
        let params = std::mem::take(&mut self.params);
        let error = |message: String| ParseError { message, location };
        if function.is_variadic {
            return Err(error(format!(
                "Function '{}' cannot have '...', which is not supported",
                name
            )));
        }
        if params.iter().any(|p| p.name.is_empty()) {
            return Err(error(format!(
                "Unnamed parameter in function '{}'",
                name
            )));
        }
        let unique = self.declare_global(name.clone(), storage, location)?;

        self.function = Some(name);
        let body = self.in_scope(|parser| {
            for param in &params {
                parser.symbols.declare(&param.name, Symbol::Variable);
            }
            parser.expect_lbrace("before function body")?;
            let body = parser.parse_block_statements()?;
            parser.expect_rbrace("after function body")?;
            Ok(body)
        });
        self.function = None;

        Ok(AstNode::FunctionDef {
            name: unique,
            params,
            return_type: function.return_type.clone(),
            body: body?,
            location,
        })
    }

    /// Parse `(type name, type name, ...)`. Also returns the kind of list, as
    /// `(is_variadic, is_unspecified)`.
    ///
    /// Names are optional here because prototypes may omit them. Array
    /// parameters become pointers, as in C.
    fn parse_parameter_list(
        &mut self,
    ) -> Result<(Vec<Param>, bool, bool), ParseError> {
        self.expect_lparen("after function name")?;
        let mut params = Vec::new();
        if self.match_token(&Token::RParen(self.current_location())) {
            return Ok((params, false, true));
        }

        // Special case: (void) means no parameters in C
        if self.check(&Token::Void(self.current_location()))
            && matches!(self.peek_ahead(1), Some(Token::RParen(_)))
        {
            self.position += 2;
            return Ok((params, false, false));
        }

        let mut is_variadic = false;
        loop {
            if self.match_token(&Token::Ellipsis(self.current_location())) {
                is_variadic = true;
                break;
            }
            let base = self.parse_base_type()?;
            let (mut param_type, name) =
                self.parse_optional_declarator(&base, true)?;
            let mut sizes = std::mem::take(&mut self.sizes);
            if param_type.array_dims.first() == Some(&Some(0)) {
                sizes.remove(0); // `int a[n]` is `int *a`
            }
            param_type = param_type.decay();
            if !name.is_empty() {
                self.symbols.declare(&name, Symbol::Variable);
            }
            params.push(Param {
                name,
                param_type,
                sizes,
            });

            if !self.match_token(&Token::Comma(self.current_location())) {
                break;
            }
        }
        self.expect_rparen("after parameters")?;
        Ok((params, is_variadic, false))
    }

    /// Parse the part of a type shared by all declarators, such as
    /// `static const unsigned int`. The words can be in any order.
    pub(crate) fn parse_base_type(&mut self) -> Result<Type, ParseError> {
        let start = self.current_location();
        let mut is_const = false;
        let mut storage = None;
        let mut words = Vec::new();
        let mut base: Option<Type> = None;

        loop {
            match self.peek_token() {
                Token::Const(_) => is_const = true,
                Token::Specifier(Specifier::Hint, _) => {}
                Token::Specifier(word, _) => storage = Some(word),
                Token::TypeWord(word, _) => words.push(word),
                _ if base.is_some() => break,
                Token::Int(_) => base = Some(Type::new(BaseType::Int)),
                Token::Char(_) => base = Some(Type::new(BaseType::Char)),
                Token::Void(_) => base = Some(Type::new(BaseType::Void)),
                Token::Struct(_) => {
                    self.advance();
                    base = Some(Type::new(self.parse_struct_type()?));
                    continue;
                }
                Token::Enum(_) => {
                    self.advance();
                    base = Some(Type::new(self.parse_enum_type()?));
                    continue;
                }
                Token::Ident(name, _) if words.is_empty() => {
                    match self.symbols.typedef(&name) {
                        Some(ty) => base = Some(ty.clone()),
                        None => break,
                    }
                }
                _ => break,
            }
            self.advance();
        }

        let mut ty = if words.is_empty() {
            base.ok_or_else(|| ParseError {
                message: format!("Expected type, found {}", self.peek()),
                location: start,
            })?
        } else {
            let base = number_type(&words, base.map(|ty| ty.base));
            Type::new(base.map_err(|message| ParseError {
                message: message.to_string(),
                location: start,
            })?)
        };
        if is_const {
            // `const IntPtr p` makes the pointer constant, not the `int`
            ty.make_read_only();
        }
        self.storage = storage;
        Ok(ty)
    }

    /// Parse a type without a name, as in a cast: `const char *`
    pub(crate) fn parse_type(&mut self) -> Result<Type, ParseError> {
        let location = self.current_location();
        // This type can be inside an array size, as in `int a[n][sizeof(int)]`
        let sizes = std::mem::take(&mut self.sizes);
        let storage = self.storage;
        let base = self.parse_base_type()?;
        let (ty, _) = self.parse_optional_declarator(&base, false)?;
        self.require_constant_sizes(location)?;
        self.sizes = sizes;
        self.storage = storage;
        Ok(ty)
    }

    /// Parse one declarator: `*name[size]`, `(*name)(params)`
    pub(crate) fn parse_declarator(
        &mut self,
        base: &Type,
    ) -> Result<(Type, String), ParseError> {
        let (ty, name) = self.parse_optional_declarator(base, true)?;
        if name.is_empty() {
            self.expect_identifier()?;
            return Err(ParseError {
                message: "Expected a name".to_string(),
                location: self.previous_location(),
            });
        }
        Ok((ty, name))
    }

    /// Fail if the last declarator has an array size that is not constant.
    fn require_constant_sizes(
        &mut self,
        location: SourceLocation,
    ) -> Result<(), ParseError> {
        if self.sizes.is_empty() {
            return Ok(());
        }
        self.sizes.clear();
        Err(ParseError {
            message: "Array size must be a constant integer".to_string(),
            location,
        })
    }

    /// Parse a declarator whose name may be missing, which gives an empty name.
    /// Leaves array sizes that are not constant in `self.sizes`.
    fn parse_optional_declarator(
        &mut self,
        base: &Type,
        allow_name: bool,
    ) -> Result<(Type, String), ParseError> {
        self.sizes.clear();
        self.parse_declarator_part(base.clone(), allow_name)
    }

    fn parse_declarator_part(
        &mut self,
        mut ty: Type,
        allow_name: bool,
    ) -> Result<(Type, String), ParseError> {
        let location = self.current_location();
        while self.match_token(&Token::Star(location)) {
            ty = pointer_to(ty, location)?;
            loop {
                if self.match_token(&Token::Const(location)) {
                    ty.make_read_only();
                } else if matches!(self.peek(), Token::Specifier(..)) {
                    self.advance(); // restrict, volatile
                } else {
                    break;
                }
            }
        }

        // In `(*f)(int)`, what follows the parentheses applies first
        let is_nested = self.check(&Token::LParen(location))
            && match self.peek_ahead(1) {
                Some(Token::Star(_) | Token::LParen(_)) => true,
                Some(token @ Token::Ident(..)) => {
                    allow_name && !self.starts_type(token)
                }
                _ => false,
            };
        if is_nested {
            let start = self.position + 1;
            self.skip_parentheses()?;
            ty = self.parse_suffix(ty, String::new())?;
            let end = self.position;
            let mut outer_sizes = std::mem::take(&mut self.sizes);

            self.position = start;
            let result = self.parse_declarator_part(ty, allow_name)?;
            self.expect_rparen("after declarator")?;
            self.sizes.append(&mut outer_sizes);
            self.position = end;
            return Ok(result);
        }

        let mut name = String::new();
        // `int[5] name`, a CRusTTY extension
        let mut dims = Vec::new();
        self.parse_array_dims(&mut dims)?;
        if allow_name && matches!(self.peek(), Token::Ident(..)) {
            name = self.expect_identifier()?;
            self.previous_name_location = self.previous_location();
        }
        if !dims.is_empty() {
            self.parse_array_dims(&mut dims)?;
            return Ok((array_of(ty, dims, location)?, name));
        }
        ty = self.parse_suffix(ty, name.clone())?;
        Ok((ty, name))
    }

    /// Move past `( ... )`.
    fn skip_parentheses(&mut self) -> Result<(), ParseError> {
        let mut depth = 0;
        loop {
            match self.peek() {
                Token::LParen(_) => depth += 1,
                Token::RParen(_) => depth -= 1,
                Token::Eof(_) => return self.expect_rparen("after declarator"),
                _ => {}
            }
            self.advance();
            if depth == 0 {
                return Ok(());
            }
        }
    }

    /// Parse `[size]*` or `(params)` after a declarator. `name` is the name
    /// directly before it, if any.
    fn parse_suffix(
        &mut self,
        ty: Type,
        name: String,
    ) -> Result<Type, ParseError> {
        let location = self.current_location();
        if self.check(&Token::LBracket(location)) {
            let mut dims = Vec::new();
            self.parse_array_dims(&mut dims)?;
            return array_of(ty, dims, location);
        }
        if !self.check(&Token::LParen(location)) {
            return Ok(ty);
        }

        if !ty.array_dims.is_empty() || ty.is_function() {
            return Err(ParseError {
                message: format!("A function cannot return '{}'", ty),
                location,
            });
        }
        let name_location = self.previous_name_location;
        let sizes = std::mem::take(&mut self.sizes);
        let storage = self.storage;
        let (params, is_variadic, is_unspecified) =
            self.in_scope(Self::parse_parameter_list)?;
        self.previous_name_location = name_location;
        self.sizes = sizes;
        self.storage = storage;

        let function = FunctionType {
            return_type: ty,
            params: params.iter().map(|p| p.param_type.clone()).collect(),
            is_variadic,
            is_unspecified,
        };
        if !name.is_empty() {
            self.params = params;
        }
        Ok(Type::new(BaseType::Function(Arc::new(function))))
    }

    /// Parse `[size]*` and append the sizes to `dims`. A size that is not
    /// constant is `Some(0)`, and its expression goes to `self.sizes`.
    fn parse_array_dims(
        &mut self,
        dims: &mut Vec<Option<usize>>,
    ) -> Result<(), ParseError> {
        while self.match_token(&Token::LBracket(self.current_location())) {
            let loc = self.current_location();
            // `int a[static 10]` in a parameter
            while matches!(self.peek(), Token::Specifier(..) | Token::Const(_))
            {
                self.advance();
            }
            if self.match_token(&Token::RBracket(loc)) {
                dims.push(None);
                continue;
            }

            let size = self.parse_assignment()?;
            match const_eval(&size) {
                Some(n) if n <= 0 => {
                    return Err(ParseError {
                        message: format!(
                            "Array size must be positive, got {}",
                            n
                        ),
                        location: loc,
                    });
                }
                Some(n) => dims.push(Some(n as usize)),
                None => {
                    dims.push(Some(0));
                    self.sizes.push(size);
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

/// The type named by words such as `unsigned long`. `base` is `int`, `char`,
/// or another type if there was one too.
fn number_type(
    words: &[TypeWord],
    base: Option<BaseType>,
) -> Result<BaseType, &'static str> {
    const INVALID: &str = "Invalid combination of type names";
    let count = |word| words.iter().filter(|w| **w == word).count();
    let is_unsigned = count(TypeWord::Unsigned) > 0;
    let has_sign = is_unsigned || count(TypeWord::Signed) > 0;
    let longs = count(TypeWord::Long);
    let is_short = count(TypeWord::Short) > 0;

    if count(TypeWord::Double) + count(TypeWord::Float) > 0 {
        return match words {
            [TypeWord::Double] if base.is_none() => Ok(BaseType::Double),
            [TypeWord::Float] if base.is_none() => Ok(BaseType::Float),
            [TypeWord::Long, TypeWord::Double]
            | [TypeWord::Double, TypeWord::Long] => {
                Err("'long double' is not supported, use 'double'")
            }
            _ => Err(INVALID),
        };
    }
    let (signed, unsigned) = match (base, longs, is_short) {
        (Some(BaseType::Char), 0, false) if has_sign => {
            (BaseType::Char, BaseType::UChar)
        }
        (None | Some(BaseType::Int), 0, true) => {
            (BaseType::Short, BaseType::UShort)
        }
        (None | Some(BaseType::Int), 0, false) => {
            (BaseType::Int, BaseType::UInt)
        }
        (None | Some(BaseType::Int), 1, false) => {
            (BaseType::Long, BaseType::ULong)
        }
        (None | Some(BaseType::Int), 2, false) => {
            (BaseType::LongLong, BaseType::ULongLong)
        }
        _ => return Err(INVALID),
    };
    Ok(if is_unsigned { unsigned } else { signed })
}

fn pointer_to(ty: Type, location: SourceLocation) -> Result<Type, ParseError> {
    // Pointers to pointers to arrays, and more than 32 `*`
    if ty.array_dims.first() == Some(&None) || ty.pointer_depth >= 32 {
        return Err(ParseError {
            message: format!("Pointers to '{}' are not supported", ty),
            location,
        });
    }
    Ok(ty.address_of())
}

/// An array of `ty`. The dimensions of `ty` come after `dims`.
fn array_of(
    mut ty: Type,
    mut dims: Vec<Option<usize>>,
    location: SourceLocation,
) -> Result<Type, ParseError> {
    if ty.is_function() || ty.array_dims.first() == Some(&None) {
        return Err(ParseError {
            message: format!("Arrays of '{}' are not supported", ty),
            location,
        });
    }
    dims.append(&mut ty.array_dims);
    ty.array_dims = dims;
    Ok(ty)
}

/// Whether the expression after `#if` is not 0.
pub(crate) fn evaluate_condition(
    mut tokens: Vec<Token>,
    location: SourceLocation,
) -> Result<bool, LexError> {
    // A name that is not a macro counts as 0
    for token in &mut tokens {
        if let Token::Ident(name, _) = token {
            *token = Token::IntLiteral(i32::from(name == "true"), location);
        }
    }
    tokens.push(Token::Eof(location));
    let mut parser = Parser::from_tokens(tokens);
    let value = parser.parse_ternary().ok().and_then(|e| const_eval(&e));
    match value {
        Some(value) if parser.is_at_end() => Ok(value != 0),
        _ => Err(LexError {
            message: "Expected a constant integer after #if".to_string(),
            location,
        }),
    }
}

/// Evaluate a constant integer expression, or `None` if it is not constant.
pub(crate) fn const_eval(node: &AstNode) -> Option<i64> {
    match node {
        AstNode::IntLiteral(n, _) => Some(i64::from(*n)),
        AstNode::NumberLiteral(value, ..) => {
            value.as_integer().and_then(|n| n.try_into().ok())
        }
        AstNode::CharLiteral(c, _) => Some(i64::from(*c)),
        AstNode::SizeofType { target_type, .. } => const_sizeof(target_type),
        AstNode::Cast {
            target_type, expr, ..
        } => {
            let n = i128::from(const_eval(expr)?);
            let base = target_type.number().filter(|ty| ty.is_integer())?;
            Value::from_integer(n, base)?.as_integer()?.try_into().ok()
        }
        AstNode::TernaryOp {
            condition,
            true_expr,
            false_expr,
            ..
        } => match const_eval(condition)? {
            0 => const_eval(false_expr),
            _ => const_eval(true_expr),
        },
        AstNode::UnaryOp { op, operand, .. } => {
            let n = const_eval(operand)?;
            match op {
                UnOp::Neg => n.checked_neg(),
                UnOp::BitNot => Some(!n),
                UnOp::Not => Some(i64::from(n == 0)),
                _ => None,
            }
        }
        AstNode::BinaryOp {
            op, left, right, ..
        } => {
            let a = const_eval(left)?;
            // The right side of `&&` and `||` may be invalid if it is not used
            match op {
                BinOp::And if a == 0 => return Some(0),
                BinOp::Or if a != 0 => return Some(1),
                _ => {}
            }
            let b = const_eval(right)?;
            match op {
                BinOp::Add => a.checked_add(b),
                BinOp::Sub => a.checked_sub(b),
                BinOp::Mul => a.checked_mul(b),
                BinOp::Div => a.checked_div(b),
                BinOp::Mod => a.checked_rem(b),
                BinOp::BitAnd => Some(a & b),
                BinOp::BitOr => Some(a | b),
                BinOp::BitXor => Some(a ^ b),
                BinOp::BitShl if (0..63).contains(&b) => Some(a << b),
                BinOp::BitShr if (0..63).contains(&b) => Some(a >> b),
                BinOp::Eq => Some(i64::from(a == b)),
                BinOp::Ne => Some(i64::from(a != b)),
                BinOp::Lt => Some(i64::from(a < b)),
                BinOp::Le => Some(i64::from(a <= b)),
                BinOp::Gt => Some(i64::from(a > b)),
                BinOp::Ge => Some(i64::from(a >= b)),
                BinOp::And | BinOp::Or => Some(i64::from(b != 0)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The size of a type without structs.
fn const_sizeof(ty: &Type) -> Option<i64> {
    if ty.is_pointer() {
        return Some(8);
    }
    let base = match ty.pointer_depth {
        0 => ty.base.number_size()?,
        _ => 8,
    };
    let count: usize = ty.array_dims.iter().flatten().product();
    i64::try_from(base * count).ok()
}

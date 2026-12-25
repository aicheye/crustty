//! Expansion of `#define` macros, with and without parameters.
//!
//! Follows the C rules: arguments are expanded before they are substituted,
//! the result is scanned again together with the tokens after it, and a macro
//! is not expanded inside its own expansion.

use super::ast::SourceLocation;
use super::lexer::{LexError, Lexer, Token};
use rustc_hash::FxHashMap;
use std::rc::Rc;

/// Tokens one stretch of source may expand to. Nested macros can grow
/// exponentially.
const MAX_EXPANDED_TOKENS: usize = 1_000_000;

#[derive(Debug, Clone)]
struct Macro {
    /// `None` for `#define NAME text`, `Some` for `#define NAME(a, b) text`
    params: Option<Vec<String>>,
    /// Replacement text, tokenized where the macro is used
    body: String,
}

/// Names of the macros a token came from, which must not expand it again.
#[derive(Debug, Clone, Default)]
struct Origin(Option<Rc<(String, Origin)>>);

impl Origin {
    fn contains(&self, name: &str) -> bool {
        let mut next = &self.0;
        while let Some(node) = next {
            if node.0 == name {
                return true;
            }
            next = &node.1 .0;
        }
        false
    }

    fn with(&self, name: &str) -> Self {
        Origin(Some(Rc::new((name.to_string(), self.clone()))))
    }
}

type Tagged = (Token, Origin);

/// All macros defined so far.
#[derive(Debug, Default)]
pub(crate) struct MacroTable {
    macros: FxHashMap<String, Macro>,
}

impl MacroTable {
    /// Record the text after `#define`.
    pub fn define(
        &mut self,
        definition: &str,
        location: SourceLocation,
    ) -> Result<(), LexError> {
        let definition = definition.trim_start();
        let (name, rest) = split_name(definition);
        if name.is_empty() {
            return Err(error("Expected a macro name".to_string(), location));
        }

        // A `(` directly after the name starts a parameter list
        let (params, body) = match rest.strip_prefix('(') {
            None => (None, rest),
            Some(rest) => {
                let (list, body) = rest.split_once(')').ok_or_else(|| {
                    error(
                        format!("Expected ')' after parameters of '{}'", name),
                        location,
                    )
                })?;
                (Some(parse_params(name, list, location)?), body)
            }
        };
        self.macros.insert(
            name.to_string(),
            Macro {
                params,
                body: body.to_string(),
            },
        );
        Ok(())
    }

    /// Forget a macro, as `#undef` does.
    pub fn undefine(&mut self, name: &str) {
        self.macros.remove(split_name(name.trim_start()).0);
    }

    pub fn is_defined(&self, name: &str) -> bool {
        self.macros.contains_key(split_name(name.trim_start()).0)
    }

    /// Replace `defined X` and `defined(X)` with 1 or 0.
    pub fn replace_defined(&self, tokens: &mut Vec<Token>) {
        let mut i = 0;
        while i < tokens.len() {
            let is_defined = |token: &Token| match token {
                Token::Ident(name, _) => {
                    Some(self.macros.contains_key(name.as_str()))
                }
                _ => None,
            };
            let (length, value) = match &tokens[i..] {
                [Token::Ident(word, _), Token::LParen(_), name, Token::RParen(_), ..]
                    if word == "defined" =>
                {
                    (4, is_defined(name))
                }
                [Token::Ident(word, _), name, ..] if word == "defined" => {
                    (2, is_defined(name))
                }
                _ => (1, None),
            };
            if let Some(value) = value {
                let location = tokens[i].location();
                let value = Token::IntLiteral(i32::from(value), location);
                tokens.splice(i..i + length, [value]);
            }
            i += 1;
        }
    }

    /// Replace every macro in `tokens`.
    pub fn expand(&self, tokens: Vec<Token>) -> Result<Vec<Token>, LexError> {
        if self.macros.is_empty() {
            return Ok(tokens);
        }
        let tagged = tokens.into_iter().map(|t| (t, Origin::default()));
        let mut budget = MAX_EXPANDED_TOKENS;
        let expanded = self.expand_tagged(tagged.collect(), &mut budget)?;
        Ok(expanded.into_iter().map(|(token, _)| token).collect())
    }

    fn expand_tagged(
        &self,
        tokens: Vec<Tagged>,
        budget: &mut usize,
    ) -> Result<Vec<Tagged>, LexError> {
        let mut output = Vec::with_capacity(tokens.len());
        // A stack, so the next token is at the end
        let mut input = tokens;
        input.reverse();

        while let Some((token, origin)) = input.pop() {
            let Token::Ident(name, location) = &token else {
                output.push((token, origin));
                continue;
            };
            let (name, location) = (name.as_str(), *location);
            let definition =
                self.macros.get(name).filter(|_| !origin.contains(name));
            let is_call = matches!(input.last(), Some((Token::LParen(_), _)));
            let args = match definition.map(|m| &m.params) {
                Some(None) => Vec::new(),
                Some(Some(params)) if is_call => {
                    take_args(name, params.len(), &mut input, location)?
                }
                // Not a macro, or its name without a `(`
                _ => {
                    output.push((token, origin));
                    continue;
                }
            };

            let mut expanded_args = Vec::with_capacity(args.len());
            for arg in args {
                expanded_args.push(self.expand_tagged(arg, budget)?);
            }
            let origin = origin.with(name);
            let result =
                self.substitute(name, &expanded_args, &origin, location)?;
            *budget =
                budget.checked_sub(result.len() + 1).ok_or_else(|| {
                    error(
                        format!("Macro '{}' expands to too much code", name),
                        location,
                    )
                })?;
            input.extend(result.into_iter().rev());
        }
        Ok(output)
    }

    /// The body of macro `name`, with each parameter replaced by its argument.
    fn substitute(
        &self,
        name: &str,
        args: &[Vec<Tagged>],
        origin: &Origin,
        location: SourceLocation,
    ) -> Result<Vec<Tagged>, LexError> {
        let definition = &self.macros[name];
        let params = definition.params.as_deref().unwrap_or_default();
        let mut result = Vec::new();
        for token in Lexer::raw_tokens(&definition.body, location)? {
            let param = match &token {
                Token::Ident(word, _) => params.iter().position(|p| p == word),
                _ => None,
            };
            match param {
                Some(index) => result.extend(args[index].iter().cloned()),
                None => result.push((token, origin.clone())),
            }
        }
        Ok(result)
    }
}

/// Remove `(arg, arg, ...)` from the top of the `input` stack.
fn take_args(
    name: &str,
    expected: usize,
    input: &mut Vec<Tagged>,
    location: SourceLocation,
) -> Result<Vec<Vec<Tagged>>, LexError> {
    input.pop(); // (
    let mut args = vec![Vec::new()];
    let mut depth = 0;
    loop {
        let (token, origin) = input.pop().ok_or_else(|| {
            error(
                format!("Expected ')' after arguments of macro '{}'", name),
                location,
            )
        })?;
        match token {
            Token::RParen(_) if depth == 0 => break,
            Token::Comma(_) if depth == 0 => {
                args.push(Vec::new());
                continue;
            }
            Token::LParen(_) => depth += 1,
            Token::RParen(_) => depth -= 1,
            _ => {}
        }
        if let Some(arg) = args.last_mut() {
            arg.push((token, origin));
        }
    }

    // `F()` is no arguments for `F()`, and one empty argument for `F(x)`
    if expected == 0 && args.len() == 1 && args[0].is_empty() {
        args.clear();
    }
    if args.len() != expected {
        return Err(error(
            format!(
                "Macro '{}' expects {} argument{}, got {}",
                name,
                expected,
                if expected == 1 { "" } else { "s" },
                args.len()
            ),
            location,
        ));
    }
    Ok(args)
}

fn parse_params(
    name: &str,
    list: &str,
    location: SourceLocation,
) -> Result<Vec<String>, LexError> {
    if list.trim().is_empty() {
        return Ok(Vec::new());
    }
    list.split(',')
        .map(|param| match split_name(param.trim()) {
            (word, "") if !word.is_empty() => Ok(word.to_string()),
            _ => Err(error(
                format!(
                    "Parameter '{}' of macro '{}' is not supported",
                    param.trim(),
                    name
                ),
                location,
            )),
        })
        .collect()
}

/// Split `text` after its leading identifier.
fn split_name(text: &str) -> (&str, &str) {
    let end = text
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .unwrap_or(text.len());
    text.split_at(end)
}

fn error(message: String, location: SourceLocation) -> LexError {
    LexError { message, location }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The integers and names left after expanding `source`.
    fn expand(source: &str) -> Result<String, LexError> {
        let words = Lexer::new(source).tokenize()?;
        let words = words.iter().filter_map(|token| match token {
            Token::IntLiteral(n, _) => Some(n.to_string()),
            Token::Ident(name, _) => Some(name.clone()),
            Token::Plus(_) => Some("+".to_string()),
            Token::Star(_) => Some("*".to_string()),
            Token::LParen(_) => Some("(".to_string()),
            Token::RParen(_) => Some(")".to_string()),
            _ => None,
        });
        Ok(words.collect::<Vec<_>>().join(" "))
    }

    #[test]
    fn arguments_are_substituted() {
        for (source, expected) in [
            ("#define SQ(x) x * x\nSQ(1 + 2)", "1 + 2 * 1 + 2"),
            ("#define ADD(a, b) a + b\nADD(f(1, 2), 3)", "f ( 1 2 ) + 3"),
            ("#define ONE() 1\nONE()", "1"),
            ("#define SQ(x) x * x\nSQ(SQ(2))", "2 * 2 * 2 * 2"),
            // An invocation can span lines
            ("#define ADD(a, b) a + b\nADD(1,\n2)", "1 + 2"),
            // The name alone is not an invocation
            ("#define F(x) x\nF + F(1)", "F + 1"),
            // The result is scanned together with the following tokens
            ("#define G(x) x\n#define F G\nF(7)", "7"),
        ] {
            assert_eq!(expand(source).unwrap(), expected, "{source}");
        }
    }

    #[test]
    fn a_macro_does_not_expand_itself() {
        assert_eq!(expand("#define A A\nA").unwrap(), "A");
        assert_eq!(expand("#define A B\n#define B A\nA B").unwrap(), "A B");
        assert_eq!(expand("#define f(x) f(x + 1)\nf(2)").unwrap(), {
            "f ( 2 + 1 )"
        });
    }

    #[test]
    fn undef_removes_a_macro() {
        assert_eq!(expand("#define A 1\nA\n#undef A\nA").unwrap(), "1 A");
    }

    #[test]
    fn bad_macros_are_errors() {
        for source in [
            "#define F(x) x\nF(1, 2)",
            "#define F(x) x\nF(1",
            "#define F(x x",
            "#define F(...) 1",
            "#define F(x) #x\nF(1)",
        ] {
            assert!(expand(source).is_err(), "{source}");
        }
    }

    #[test]
    fn exponential_expansion_stops() {
        let mut source = "#define M0 1\n".to_string();
        for i in 1..40 {
            let line = format!("#define M{i} M{0} M{0}\n", i - 1);
            source.push_str(&line);
        }
        assert!(expand(&format!("{source}M39")).is_err());
    }
}

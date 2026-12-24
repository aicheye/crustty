//! Names whose meaning changes how C is parsed: typedefs and enum constants.

use crate::parser::ast::Type;
use rustc_hash::{FxHashMap, FxHashSet};

#[derive(Debug, Clone)]
pub(crate) enum Symbol {
    Typedef(Type),
    EnumConstant(i32),
    /// A variable, which hides a typedef or constant of an outer scope
    Variable,
}

/// Symbols by scope, innermost last.
pub(crate) struct SymbolTable {
    scopes: Vec<FxHashMap<String, Symbol>>,
    /// Every struct and enum tag defined so far, as `struct Name`
    tags: FxHashSet<String>,
}

impl SymbolTable {
    pub fn new() -> Self {
        SymbolTable {
            scopes: vec![FxHashMap::default()],
            tags: FxHashSet::default(),
        }
    }

    pub fn enter_scope(&mut self) {
        self.scopes.push(FxHashMap::default());
    }

    pub fn exit_scope(&mut self) {
        self.scopes.pop();
    }

    /// Add a name to the innermost scope. Returns false if the scope already
    /// has a typedef or constant with this name.
    pub fn declare(&mut self, name: &str, symbol: Symbol) -> bool {
        let Some(scope) = self.scopes.last_mut() else {
            return true;
        };
        let is_repeat = match (scope.get(name), &symbol) {
            (None | Some(Symbol::Variable), Symbol::Variable) => false,
            // C allows the same typedef twice
            (Some(Symbol::Typedef(old)), Symbol::Typedef(new)) => old != new,
            (old, _) => old.is_some(),
        };
        if !is_repeat {
            scope.insert(name.to_string(), symbol);
        }
        !is_repeat
    }

    pub fn typedef(&self, name: &str) -> Option<&Type> {
        match self.get(name)? {
            Symbol::Typedef(ty) => Some(ty),
            _ => None,
        }
    }

    pub fn enum_constant(&self, name: &str) -> Option<i32> {
        match self.get(name)? {
            Symbol::EnumConstant(value) => Some(*value),
            _ => None,
        }
    }

    fn get(&self, name: &str) -> Option<&Symbol> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
    }

    /// Record a definition such as `struct Name`. Returns false if it exists.
    pub fn define_tag(&mut self, tag: String) -> bool {
        self.tags.insert(tag)
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.contains(tag)
    }
}

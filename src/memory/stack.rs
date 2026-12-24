//! Call stack implementation
//!
//! This module provides the call stack for function execution:
//! - [`Stack`]: The call stack containing frames
//! - [`StackFrame`]: A single function's activation record
//! - [`LocalVar`]: A local variable with type and initialization state
//! - [`InitState`]: Per-field initialization tracking for structs
//!
//! # Initialization Tracking
//!
//! Local variables track initialization state at a granular level:
//! - Simple types (`int`, `char`): single `Initialized` / `Uninitialized` state
//! - Structs: per-field tracking with [`InitState::PartiallyInitialized`]
//!
//! This enables detection of uninitialized reads even for partially-initialized structs.

use super::value::Value;
use crate::parser::ast::{SourceLocation, Type};
use std::collections::HashMap;
use std::mem::size_of;
use std::sync::Arc;

/// Initialization state tracking for variables
#[derive(Debug, Clone, PartialEq)]
pub enum InitState {
    Uninitialized,
    PartiallyInitialized(HashMap<String, InitState>), // For structs: field name -> init state
    Initialized,
}

impl InitState {
    /// Compute the initialization state of a value from its contents.
    pub fn of(value: &Value) -> Self {
        fn all_uninit(state: &InitState) -> bool {
            matches!(state, InitState::Uninitialized)
        }

        match value {
            Value::Uninitialized => InitState::Uninitialized,
            Value::Struct(fields) => {
                let map: HashMap<String, InitState> = fields
                    .iter()
                    .map(|(name, v)| (name.clone(), InitState::of(v)))
                    .collect();
                if map.values().all(InitState::is_initialized) {
                    InitState::Initialized
                } else if map.values().all(all_uninit) {
                    InitState::Uninitialized
                } else {
                    InitState::PartiallyInitialized(map)
                }
            }
            Value::Array(elements) => {
                let (mut any_init, mut any_uninit) = (false, false);
                for state in elements.iter().map(InitState::of) {
                    any_init |= !all_uninit(&state);
                    any_uninit |= !state.is_initialized();
                }
                match (any_init, any_uninit) {
                    (_, false) => InitState::Initialized,
                    (false, true) => InitState::Uninitialized,
                    (true, true) => {
                        InitState::PartiallyInitialized(HashMap::new())
                    }
                }
            }
            _ => InitState::Initialized,
        }
    }

    /// Check if fully initialized
    pub fn is_initialized(&self) -> bool {
        matches!(self, InitState::Initialized)
    }

    /// Create initialization state for a struct with given fields
    pub fn for_struct(fields: &[String]) -> Self {
        let mut map = HashMap::new();
        for field in fields {
            map.insert(field.clone(), InitState::Uninitialized);
        }
        InitState::PartiallyInitialized(map)
    }

    /// Mark a field as initialized (for structs)
    pub fn mark_field_initialized(
        &mut self,
        field: &str,
    ) -> Result<(), String> {
        match self {
            InitState::PartiallyInitialized(map) => {
                if let Some(state) = map.get_mut(field) {
                    *state = InitState::Initialized;
                    // Check if all fields are now initialized
                    if map.values().all(|s| s.is_initialized()) {
                        *self = InitState::Initialized;
                    }
                    Ok(())
                } else {
                    Err(format!("Unknown field: {}", field))
                }
            }
            _ => Err("Not a struct".to_string()),
        }
    }

    /// Check if a specific field is initialized
    pub fn is_field_initialized(&self, field: &str) -> bool {
        match self {
            InitState::PartiallyInitialized(map) => {
                map.get(field).is_some_and(|s| s.is_initialized())
            }
            InitState::Initialized => true,
            InitState::Uninitialized => false,
        }
    }
}

/// Local variable on the stack
#[derive(Debug, Clone)]
pub struct LocalVar {
    pub value: Value,
    pub var_type: Type,
    pub is_const: bool,
    pub init_state: InitState,
    pub address: u64, // Virtual address for this variable
}

impl LocalVar {
    pub fn new(var_type: Type, init_state: InitState, address: u64) -> Self {
        LocalVar {
            value: Value::Uninitialized,
            var_type: var_type.clone(),
            is_const: var_type.is_read_only(),
            init_state,
            address,
        }
    }
}

/// Stack frame for a function call
#[derive(Debug, Clone)]
pub struct StackFrame {
    pub function_name: String,
    pub locals: HashMap<String, LocalVar>,
    pub return_location: Option<SourceLocation>, // Where to return to
    pub insertion_order: Vec<String>, // Track order of variable declarations
    scope_stack: Vec<ScopeData>,
}

#[derive(Debug, Clone)]
struct ScopeData {
    shadowed: Vec<(String, LocalVar)>,
    declared: Vec<String>,
}

impl StackFrame {
    pub fn new(
        function_name: String,
        return_location: Option<SourceLocation>,
    ) -> Self {
        StackFrame {
            function_name,
            locals: HashMap::new(),
            return_location,
            insertion_order: Vec::new(),
            scope_stack: Vec::new(),
        }
    }

    /// Enter a new scope
    pub fn push_scope(&mut self) {
        self.scope_stack.push(ScopeData {
            shadowed: Vec::new(),
            declared: Vec::new(),
        });
    }

    /// Exit the current scope
    pub fn pop_scope(&mut self) {
        if let Some(scope) = self.scope_stack.pop() {
            // Remove variables declared in this scope
            for name in scope.declared {
                self.locals.remove(&name);
                if let Some(pos) =
                    self.insertion_order.iter().rposition(|x| x == &name)
                {
                    self.insertion_order.remove(pos);
                }
            }

            // Restore shadowed variables
            for (name, var) in scope.shadowed {
                self.locals.insert(name, var);
            }
        }
    }

    /// Declare a new local variable
    pub fn declare_var(
        &mut self,
        name: String,
        var_type: Type,
        init_state: InitState, // Passed by value
        address: u64,
    ) {
        let new_var = LocalVar::new(var_type, init_state, address);
        let redeclared = self.is_declared_in_scope(&name);

        // Handle scoping if we are in a nested scope
        if let Some(scope) = self.scope_stack.last_mut() {
            // A backward goto can run the same declaration twice in one scope
            if redeclared {
                self.locals.insert(name, new_var);
                return;
            }

            if let Some(old_var) = self.locals.insert(name.clone(), new_var) {
                // If variable existed, track it as shadowed
                scope.shadowed.push((name, old_var));
                // Don't modify insertion_order as name is already there
            } else {
                // New variable in this scope
                scope.declared.push(name.clone());
                self.insertion_order.push(name);
            }
        } else {
            // Top-level function scope
            if !self.locals.contains_key(&name) {
                self.insertion_order.push(name.clone());
            }
            self.locals.insert(name, new_var);
        }
    }

    /// True if the innermost open scope already declares `name`
    pub fn is_declared_in_scope(&self, name: &str) -> bool {
        match self.scope_stack.last() {
            Some(scope) => {
                scope.declared.iter().any(|n| n == name)
                    || scope.shadowed.iter().any(|(n, _)| n == name)
            }
            None => self.locals.contains_key(name),
        }
    }

    /// Get a local variable
    pub fn get_var(&self, name: &str) -> Option<&LocalVar> {
        self.locals.get(name)
    }

    /// Get a mutable reference to a local variable
    pub fn get_var_mut(&mut self, name: &str) -> Option<&mut LocalVar> {
        self.locals.get_mut(name)
    }

    /// Get the variable stored at `address`, even if an inner scope shadows it
    pub fn var_at(&self, name: &str, address: u64) -> Option<&LocalVar> {
        self.locals
            .get(name)
            .into_iter()
            .chain(self.shadowed().filter(|(n, _)| n == name).map(|(_, v)| v))
            .find(|var| var.address == address)
    }

    /// Mutable version of [`StackFrame::var_at`]
    pub fn var_at_mut(
        &mut self,
        name: &str,
        address: u64,
    ) -> Option<&mut LocalVar> {
        self.locals
            .get_mut(name)
            .into_iter()
            .chain(
                self.scope_stack
                    .iter_mut()
                    .flat_map(|scope| &mut scope.shadowed)
                    .filter(|(n, _)| n == name)
                    .map(|(_, v)| v),
            )
            .find(|var| var.address == address)
    }

    fn shadowed(&self) -> impl Iterator<Item = &(String, LocalVar)> {
        self.scope_stack.iter().flat_map(|scope| &scope.shadowed)
    }

    /// Approximate memory used by this frame, in bytes
    pub fn estimated_size(&self) -> usize {
        // The map allocates at least 4 slots and fills at most 7/8 of them
        const SLOT: usize = size_of::<(String, LocalVar)>() + 1;
        // Two short name strings, with allocator overhead
        const NAMES: usize = 64;

        let slots = (self.locals.capacity() * 8 / 7).max(4);
        let vars = self
            .locals
            .values()
            .chain(self.shadowed().map(|(_, var)| var))
            .map(|var| NAMES + var.value.heap_size())
            .sum::<usize>();
        let scopes = self
            .scope_stack
            .iter()
            .map(|scope| {
                size_of::<ScopeData>()
                    + scope.declared.len() * NAMES
                    + scope.shadowed.len() * SLOT
            })
            .sum::<usize>();
        size_of::<StackFrame>() + slots * SLOT + vars + scopes
    }
}

/// The call stack
///
/// Frames are copy-on-write: cloning the stack for a snapshot shares every
/// frame, and a frame is copied only when it is next modified.
#[derive(Debug, Clone)]
pub struct Stack {
    frames: Vec<Arc<StackFrame>>,
}

impl Stack {
    pub fn new() -> Self {
        Stack { frames: Vec::new() }
    }

    /// Push a new stack frame
    pub fn push_frame(
        &mut self,
        function_name: String,
        return_location: Option<SourceLocation>,
    ) {
        self.frames
            .push(Arc::new(StackFrame::new(function_name, return_location)));
    }

    /// Pop the top stack frame
    pub fn pop_frame(&mut self) -> Option<Arc<StackFrame>> {
        self.frames.pop()
    }

    /// Get the current (top) frame
    pub fn current_frame(&self) -> Option<&StackFrame> {
        self.frames.last().map(Arc::as_ref)
    }

    /// Get a mutable reference to the current frame
    pub fn current_frame_mut(&mut self) -> Option<&mut StackFrame> {
        self.frames.last_mut().map(Arc::make_mut)
    }

    /// Get all frames (for UI display)
    pub fn frames(&self) -> &[Arc<StackFrame>] {
        &self.frames
    }

    /// Get the depth of the call stack
    pub fn depth(&self) -> usize {
        self.frames.len()
    }

    /// Check if stack is empty
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// Get a mutable reference to a specific frame by index
    pub fn frame_mut(&mut self, index: usize) -> Option<&mut StackFrame> {
        self.frames.get_mut(index).map(Arc::make_mut)
    }
}

impl Default for Stack {
    fn default() -> Self {
        Self::new()
    }
}

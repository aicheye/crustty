//! Core execution engine for the C interpreter
//!
//! This module defines the [`Interpreter`] struct and provides the main execution logic
//! for running C programs from their parsed AST representation.
//!
//! # Responsibilities
//!
//! - Interpreter initialization and configuration
//! - Main execution loop (`run()` and `step()`)
//! - Snapshot management for time-travel debugging
//! - State queries (getters for stack, heap, terminal output, etc.)
//! - Helper functions for value conversion and location tracking
//!
//! # Related Modules
//!
//! The interpreter functionality is distributed across multiple modules:
//! - [`super::statements`]: Statement execution implementation
//! - [`super::expressions`]: Expression evaluation implementation
//! - [`super::builtins`]: Built-in function implementations
//! - [`super::ops::place`]: Resolving, reading, and writing lvalues
//! - [`super::type_system`]: Type inference and compatibility

use crate::interpreter::constants::{
    FUNCTION_ADDRESS_START, GLOBALS_FRAME, STACK_ADDRESS_START,
};
use crate::interpreter::errors::RuntimeError;
use crate::interpreter::prototypes::builtin_type;
use crate::interpreter::random::Random;
use crate::memory::{
    heap::{BlockState, Heap},
    stack::{LocalVar, Stack},
    value::Value,
};
use crate::parser::ast::{StructDef as AstStructDef, *};
use crate::snapshot::{
    MockTerminal, Snapshot, SnapshotManager, TerminalLineKind,
};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum ControlFlow {
    #[default]
    Normal,
    Break,
    Continue,
    Return,
    Goto(String),
    Finished,
}

/// The main interpreter that executes a C program
pub struct Interpreter {
    /// Call stack
    pub(crate) stack: Stack,

    /// Heap memory
    pub(crate) heap: Heap,

    /// Mock terminal for printf output
    pub(crate) terminal: MockTerminal,

    /// Current source location being executed
    pub(crate) current_location: SourceLocation,

    /// Snapshot manager for reverse execution
    pub(crate) snapshot_manager: SnapshotManager,

    /// Current position in execution history (for stepping backward/forward)
    pub(crate) history_position: usize,

    /// Current execution depth (for step over functionality)
    pub(crate) execution_depth: usize,

    /// Struct definitions (name -> StructDef)
    pub(crate) struct_defs: Arc<FxHashMap<String, AstStructDef>>,

    /// Function definitions (name -> FunctionDef)
    pub(crate) function_defs: FxHashMap<String, Arc<FunctionDef>>,

    /// Global variable declarations, in source order
    pub(crate) globals: Vec<AstNode>,

    /// Current execution control flow state
    pub(crate) control_flow: ControlFlow,

    /// Mapping from stack addresses to (frame_depth, variable_name)
    pub(crate) stack_address_map: Arc<BTreeMap<u64, (usize, String)>>,

    /// First address used by each open scope, to unmap its variables on exit
    pub(crate) scope_starts: Vec<u64>,

    /// Next available stack address
    pub(crate) next_stack_address: u64,

    /// Return value from the last function call
    pub(crate) return_value: Option<Value>,

    /// Mapping from heap pointer addresses to their types
    pub(crate) pointer_types: Arc<FxHashMap<u64, Type>>,

    /// Heap address of each string literal evaluated so far
    pub(crate) string_literals: FxHashMap<Vec<u8>, u64>,

    /// The addresses in `string_literals`; these blocks are read-only
    pub(crate) literal_addresses: FxHashSet<u64>,

    /// Last runtime error that occurred during execution (if any)
    pub(crate) last_runtime_error: Option<RuntimeError>,

    /// All input so far, shared across reads
    pub(crate) stdin: Vec<u8>,

    /// Bytes of `stdin` that the program has read (reset to 0 on rerun)
    pub(crate) stdin_position: usize,

    /// Bytes of `stdin` that are shown in the terminal (reset to 0 on rerun)
    pub(crate) stdin_echoed: usize,

    /// First bytes of a printed character whose other bytes are still missing
    pub(crate) unfinished_output: Option<(TerminalLineKind, Vec<u8>)>,

    /// False after the program calls `trace_off`
    pub(crate) is_tracing: bool,

    /// Functions that a pointer was made to. The index gives the address.
    pub(crate) pointed_functions: Vec<String>,

    /// State of `rand`
    pub(crate) random: Random,

    /// Result of `time`, which stays the same so that a rerun does the same
    pub(crate) start_time: i64,

    /// The files of the program, to turn lines into file names
    pub(crate) files: Vec<SourceFile>,

    /// Whether `scanf` returns EOF instead of pausing when the input runs out
    pub(crate) stdin_closed: bool,

    /// Whether execution is currently paused at a scanf waiting for user input
    pub(crate) paused_at_scanf: bool,

    /// Whether execution has run to completion (as opposed to paused at scanf)
    pub(crate) execution_finished: bool,

    /// Memory limit for snapshots (stored so we can recreate the manager on rerun)
    pub(crate) snapshot_memory_limit: usize,
}

impl Interpreter {
    /// Create a new interpreter with the parsed program
    pub fn new(program: Program, snapshot_memory_limit: usize) -> Self {
        let mut struct_defs = FxHashMap::default();
        let mut function_defs = FxHashMap::default();
        let mut globals = Vec::new();

        // Index structs and functions for fast lookup
        for node in &program.nodes {
            match node {
                AstNode::StructDef { name, fields, .. } => {
                    struct_defs.insert(
                        name.clone(),
                        AstStructDef {
                            name: name.clone(),
                            fields: fields.clone(),
                        },
                    );
                }
                AstNode::FunctionDef {
                    name,
                    params,
                    body,
                    return_type,
                    location,
                } => {
                    function_defs.insert(
                        name.clone(),
                        Arc::new(FunctionDef {
                            params: params.clone(),
                            body: body.clone(),
                            return_type: return_type.clone(),
                            location: *location,
                        }),
                    );
                }
                AstNode::VarDecl { .. } => globals.push(node.clone()),
                _ => {}
            }
        }

        Interpreter {
            stack: Stack::new(),
            heap: Heap::default(),
            terminal: MockTerminal::new(),
            current_location: SourceLocation::new(1, 1),
            snapshot_manager: SnapshotManager::new(snapshot_memory_limit),
            history_position: 0,
            execution_depth: 0,
            struct_defs: Arc::new(struct_defs),
            function_defs,
            globals,
            control_flow: ControlFlow::Normal,
            stack_address_map: Arc::default(),
            scope_starts: Vec::new(),
            next_stack_address: STACK_ADDRESS_START,
            return_value: None,
            pointer_types: Arc::default(),
            string_literals: FxHashMap::default(),
            literal_addresses: FxHashSet::default(),
            last_runtime_error: None,
            stdin: Vec::new(),
            stdin_position: 0,
            stdin_echoed: 0,
            unfinished_output: None,
            is_tracing: true,
            pointed_functions: Vec::new(),
            random: Random::new(1),
            start_time: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |time| time.as_secs() as i64),
            files: program.files,
            stdin_closed: false,
            paused_at_scanf: false,
            execution_finished: false,
            snapshot_memory_limit,
        }
    }

    pub(crate) fn should_exit_block(&self) -> bool {
        !matches!(self.control_flow, ControlFlow::Normal)
    }

    /// Run the program from start to finish (or until a scanf needs input)
    pub fn run(&mut self) -> Result<(), RuntimeError> {
        // Find main function
        let main_fn = self
            .function_defs
            .get("main")
            .ok_or(RuntimeError::NoMainFunction)?
            .clone();

        let result = self.run_program(&main_fn);
        self.flush_output();
        if let Err(e) = &result {
            // Record the state at the failing line
            if let Some(location) = e.location() {
                self.current_location = *location;
            }
            let is_exit = matches!(e, RuntimeError::Exit { .. });
            if let RuntimeError::Exit { code, .. } = e {
                self.return_value = Some(Value::Int(*code));
            }
            let _ = self.take_snapshot();

            if e.is_execution_signal() {
                self.paused_at_scanf = !is_exit;
                self.execution_finished = is_exit;
                return Ok(());
            }
            self.last_runtime_error = Some(e.clone());
            return result;
        }

        self.control_flow = ControlFlow::Finished;
        self.execution_finished = true;
        Ok(())
    }

    fn run_program(
        &mut self,
        main_fn: &FunctionDef,
    ) -> Result<(), RuntimeError> {
        self.take_snapshot()?;

        if !self.globals.is_empty() {
            self.stack.push_frame(GLOBALS_FRAME.to_string(), None);
            for decl in self.globals.clone() {
                self.execute_statement(&decl)?;
                self.take_snapshot()?;
            }
        }

        self.stack.push_frame("main".to_string(), None);
        self.declare_main_params(&main_fn.params, main_fn.location)?;
        self.snapshot_at(main_fn.location)?;
        self.execute_statements(&main_fn.body)?;
        self.check_goto_resolved()
    }

    /// Declare `argc` and `argv`. The only argument is the program's name.
    fn declare_main_params(
        &mut self,
        params: &[Param],
        location: SourceLocation,
    ) -> Result<(), RuntimeError> {
        for (i, param) in params.iter().enumerate() {
            let value = if i == 0 {
                Value::Int(1)
            } else {
                let name = self.string_literal_address(b"program", location)?;
                let mut bytes = name.to_le_bytes().to_vec();
                bytes.extend([0; 8]); // argv[argc] is NULL
                let argv = self.allocate_heap(bytes.len())?;
                let bytes: Vec<_> = bytes.into_iter().map(Some).collect();
                self.write_bytes(argv, &bytes, location)?;
                self.literal_addresses.insert(argv);
                Value::Pointer(argv)
            };
            let value =
                self.coerce_value_to_type(value, &param.param_type, location)?;
            self.declare_local(
                &param.name,
                &param.param_type,
                value,
                location,
            )?;
        }
        Ok(())
    }

    /// Reset all mutable execution state so we can rerun the same program.
    /// Preserves the program, `stdin`, and `snapshot_memory_limit`.
    fn reset_for_rerun(&mut self) {
        self.stack = Stack::new();
        self.heap = Heap::default();
        self.terminal = MockTerminal::new();
        self.snapshot_manager =
            SnapshotManager::new(self.snapshot_memory_limit);
        self.history_position = 0;
        self.execution_depth = 0;
        self.control_flow = ControlFlow::Normal;
        self.stack_address_map = Arc::default();
        self.scope_starts.clear();
        self.next_stack_address = STACK_ADDRESS_START;
        self.return_value = None;
        self.pointer_types = Arc::default();
        self.string_literals.clear();
        self.literal_addresses.clear();
        self.last_runtime_error = None;
        self.stdin_position = 0;
        self.stdin_echoed = 0;
        self.unfinished_output = None;
        self.is_tracing = true;
        self.random = Random::new(1);
        self.paused_at_scanf = false;
        self.execution_finished = false;
        self.current_location = SourceLocation::new(1, 1);
    }

    /// Provide a line of stdin input, without the newline. The program is
    /// re-executed with all input so far. After this call the interpreter is
    /// positioned at the snapshot just after the scanf.
    pub fn provide_scanf_input(
        &mut self,
        input: String,
    ) -> Result<(), RuntimeError> {
        self.continue_with_input(input + "\n");
        Ok(())
    }

    /// Provide the last input, after which reads return EOF.
    pub fn provide_end_of_input(&mut self, input: String) {
        self.close_input();
        self.continue_with_input(input);
    }

    fn continue_with_input(&mut self, input: String) {
        let position_before = self.history_position;
        // An error is kept in `last_runtime_error` and reported when the user
        // steps to it
        let _ = self.rerun_with_input(input);
        // Navigate to the post-scanf snapshot.  position_before is the index of
        // the "at-scanf" snapshot (taken just before pausing); after rerun that
        // same index holds the completed-scanf state.
        self.jump_to(position_before);
    }

    /// Add input and run the program again from the start.
    pub fn rerun_with_input(
        &mut self,
        input: String,
    ) -> Result<(), RuntimeError> {
        self.stdin.extend(input.into_bytes());
        self.reset_for_rerun();
        self.run()
    }

    /// Let `scanf` return EOF, as a real program does at the end of its input.
    /// Without this it pauses to ask for more.
    pub fn close_input(&mut self) {
        self.stdin_closed = true;
    }

    /// Heap blocks the program has not freed, as `(address, size)`. String
    /// literals are left out because a program cannot free them.
    pub fn unfreed_blocks(&self) -> Vec<(u64, usize)> {
        self.heap
            .allocations()
            .iter()
            .filter(|(addr, block)| {
                block.state == BlockState::Allocated
                    && !self.literal_addresses.contains(addr)
            })
            .map(|(addr, block)| (*addr, block.size))
            .collect()
    }

    /// The heap one step before the current one.
    pub fn previous_heap(&self) -> Option<&Heap> {
        let previous = self.history_position.checked_sub(1)?;
        Some(&self.snapshot_manager.get(previous)?.heap)
    }

    /// Returns true if execution is paused waiting for scanf input.
    pub fn is_paused_at_scanf(&self) -> bool {
        self.paused_at_scanf
    }

    /// Returns true if the program has run to completion (not paused at scanf).
    pub fn is_execution_complete(&self) -> bool {
        self.execution_finished
    }

    /// Helper to take a snapshot at a specific location
    pub(crate) fn snapshot_at(
        &mut self,
        location: SourceLocation,
    ) -> Result<(), RuntimeError> {
        self.current_location = location;
        self.take_snapshot()
    }

    /// Enter a new scope in the current stack frame
    pub(crate) fn enter_scope(&mut self) {
        if let Some(frame) = self.stack.current_frame_mut() {
            frame.push_scope();
        }
        self.scope_starts.push(self.next_stack_address);
    }

    /// Find a variable in the current frame, then among the globals
    pub(crate) fn find_var(&self, name: &str) -> Option<&LocalVar> {
        let globals = self
            .stack
            .frames()
            .first()
            .filter(|frame| frame.function_name == GLOBALS_FRAME);
        self.stack
            .current_frame()?
            .get_var(name)
            .or_else(|| globals?.get_var(name))
    }

    /// Type of a function of the program or the library, by name
    pub(crate) fn function_type(&self, name: &str) -> Option<Type> {
        let Some(function) = self.function_defs.get(name) else {
            return builtin_type(name)
                .map(|ty| Type::new(BaseType::Function(Arc::clone(ty))));
        };
        let params = &function.params;
        let ty = FunctionType {
            return_type: function.return_type.clone(),
            params: params.iter().map(|p| p.param_type.clone()).collect(),
            is_variadic: false,
            is_unspecified: false,
        };
        Some(Type::new(BaseType::Function(Arc::new(ty))))
    }

    /// The address a pointer to the function `name` holds
    pub(crate) fn function_address(&mut self, name: &str) -> u64 {
        let known = self.pointed_functions.iter().position(|f| f == name);
        let index = known.unwrap_or_else(|| {
            self.pointed_functions.push(name.to_string());
            self.pointed_functions.len() - 1
        });
        FUNCTION_ADDRESS_START + 16 * index as u64
    }

    /// The function that a function pointer points to
    pub(crate) fn pointed_function_name(
        &self,
        pointer: &Value,
        location: SourceLocation,
    ) -> Result<String, RuntimeError> {
        let address = pointer.as_pointer().unwrap_or(0);
        if address == 0 {
            return Err(RuntimeError::NullDereference {
                address: None,
                location,
            });
        }
        function_at(&self.pointed_functions, address)
            .map(str::to_string)
            .ok_or_else(|| RuntimeError::InvalidPointer {
                message: "not the address of a function".to_string(),
                address: Some(address),
                location,
            })
    }

    /// True while global declarations are being executed
    pub(crate) fn in_globals(&self) -> bool {
        self.stack
            .current_frame()
            .is_some_and(|frame| frame.function_name == GLOBALS_FRAME)
    }

    /// Unmap every stack address from `start` up. Addresses are never reused,
    /// so a pointer to a dead variable is always detected.
    pub(crate) fn forget_addresses_from(&mut self, start: u64) {
        if self.stack_address_map.range(start..).next().is_some() {
            Arc::make_mut(&mut self.stack_address_map).split_off(&start);
        }
    }

    /// Exit the current scope in the current stack frame
    pub(crate) fn exit_scope(&mut self) {
        if let Some(frame) = self.stack.current_frame_mut() {
            frame.pop_scope();
        }
        if let Some(start) = self.scope_starts.pop() {
            self.forget_addresses_from(start);
        }
    }

    /// Execute a single statement
    /// Returns true if a snapshot should be taken after this statement
    pub(crate) fn execute_statement(
        &mut self,
        stmt: &AstNode,
    ) -> Result<bool, RuntimeError> {
        // Update current location
        self.current_location = *stmt.location();

        match stmt {
            AstNode::VarDecl {
                name,
                var_type,
                init,
                sizes,
                location,
            } => {
                self.execute_var_decl(
                    name,
                    var_type,
                    sizes,
                    init.as_deref(),
                    *location,
                )?;
                Ok(true)
            }

            AstNode::Declarations { decls, .. } => {
                for (i, decl) in decls.iter().enumerate() {
                    if i > 0 {
                        self.take_snapshot()?;
                    }
                    self.execute_statement(decl)?;
                }
                Ok(true)
            }

            AstNode::Return { expr, location } => {
                self.execute_return(expr.as_deref(), *location)?;
                Ok(false)
            }

            AstNode::If {
                condition,
                then_branch,
                else_branch,
                location,
            } => {
                self.execute_if(
                    condition,
                    then_branch,
                    else_branch.as_ref().map(|v| v.as_slice()),
                    *location,
                )?;
                Ok(false)
            }

            AstNode::While {
                condition,
                body,
                location,
            } => {
                self.execute_while(condition, body, *location)?;
                Ok(false)
            }

            AstNode::DoWhile {
                body,
                condition,
                location,
            } => {
                self.execute_do_while(body, condition, *location)?;
                Ok(false)
            }

            AstNode::For {
                init,
                condition,
                increment,
                body,
                location,
            } => {
                self.execute_for(
                    init.as_deref(),
                    condition.as_deref(),
                    increment.as_deref(),
                    body,
                    *location,
                )?;
                Ok(false)
            }

            AstNode::Block {
                statements,
                location: _,
            } => {
                self.enter_scope();
                self.execute_statements(statements)?;
                self.exit_scope();
                Ok(false)
            }

            AstNode::ExpressionStatement { expr, .. } => {
                self.evaluate_expr(expr)?;
                Ok(true)
            }

            AstNode::Break { .. } => {
                self.control_flow = ControlFlow::Break;
                Ok(true)
            }

            AstNode::Continue { .. } => {
                self.control_flow = ControlFlow::Continue;
                Ok(true)
            }

            AstNode::Switch {
                expr,
                cases,
                location,
            } => {
                self.execute_switch(expr, cases, *location)?;
                Ok(false)
            }

            AstNode::Goto { label, location } => {
                self.current_location = *location;
                self.control_flow = ControlFlow::Goto(label.clone());
                Ok(true)
            }

            AstNode::Label { location, .. } => {
                // Labels are no-ops when not targeted by a goto
                self.current_location = *location;
                Ok(true)
            }

            // An expression without a statement wrapper, as in `for (i = 0; ...)`
            _ => {
                self.evaluate_expr(stmt)?;
                Ok(true)
            }
        }
    }

    /// Take a snapshot of the current execution state
    pub(crate) fn take_snapshot(&mut self) -> Result<(), RuntimeError> {
        let snapshot = Snapshot {
            stack: self.stack.clone(),
            heap: self.heap.clone(),
            terminal: self.terminal.clone(),
            current_statement_index: self.history_position,
            source_location: self.current_location,
            return_value: self.return_value.clone(),
            pointer_types: self.pointer_types.clone(),
            stack_address_map: self.stack_address_map.clone(),
            next_stack_address: self.next_stack_address,
            execution_depth: self.execution_depth,
        };

        self.snapshot_manager.push(snapshot).map_err(|_| {
            RuntimeError::SnapshotLimitExceeded {
                current: self.snapshot_manager.memory_usage(),
                limit: self.snapshot_manager.memory_limit(),
            }
        })?;

        self.history_position += 1;
        Ok(())
    }

    /// Restore execution state from a snapshot
    fn restore_snapshot(&mut self, snapshot: &Snapshot) {
        self.stack = snapshot.stack.clone();
        self.heap = snapshot.heap.clone();
        self.terminal = snapshot.terminal.clone();
        self.current_location = snapshot.source_location;
        self.history_position = snapshot.current_statement_index;
        self.return_value = snapshot.return_value.clone();
        self.pointer_types = snapshot.pointer_types.clone();
        self.stack_address_map = snapshot.stack_address_map.clone();
        self.next_stack_address = snapshot.next_stack_address;
        self.execution_depth = snapshot.execution_depth;
    }

    /// Step backward in execution (restore previous snapshot)
    pub fn step_backward(&mut self) -> Result<(), RuntimeError> {
        if self.history_position == 0 {
            return Err(RuntimeError::HistoryOperationFailed {
                message: "Already at the beginning of execution".to_string(),
                location: self.current_location,
            });
        }

        self.history_position -= 1;

        if let Some(snapshot) = self.snapshot_manager.get(self.history_position)
        {
            let snapshot = snapshot.clone();
            self.restore_snapshot(&snapshot);
            Ok(())
        } else {
            Err(RuntimeError::HistoryOperationFailed {
                message: "Snapshot not found in history".to_string(),
                location: self.current_location,
            })
        }
    }

    /// Step forward in execution (restore next snapshot if available)
    pub fn step_forward(&mut self) -> Result<(), RuntimeError> {
        if let Some(snapshot) =
            self.snapshot_manager.get(self.history_position + 1)
        {
            self.history_position += 1;
            let snapshot = snapshot.clone();
            self.restore_snapshot(&snapshot);
            Ok(())
        } else {
            Err(self.end_of_history_error())
        }
    }

    /// The runtime error that ended execution, or a plain end-of-history error
    fn end_of_history_error(&self) -> RuntimeError {
        self.last_runtime_error.clone().unwrap_or_else(|| {
            RuntimeError::HistoryOperationFailed {
                message: "Reached end of execution".to_string(),
                location: self.current_location,
            }
        })
    }

    /// Step over: advance until execution depth returns to current level or lower
    pub fn step_over(&mut self) -> Result<(), RuntimeError> {
        let starting_depth = self.execution_depth;

        loop {
            if let Some(snapshot) =
                self.snapshot_manager.get(self.history_position + 1)
            {
                self.history_position += 1;
                let snapshot = snapshot.clone();
                self.restore_snapshot(&snapshot);

                if self.execution_depth <= starting_depth {
                    return Ok(());
                }
            } else {
                return Err(self.end_of_history_error());
            }
        }
    }

    /// Step backward over: rewind until execution depth returns to current level or lower
    pub fn step_back_over(&mut self) -> Result<(), RuntimeError> {
        let starting_depth = self.execution_depth;

        loop {
            self.step_backward()?;

            if self.execution_depth <= starting_depth {
                return Ok(());
            }
        }
    }

    // ========== Getter methods for UI ==========

    pub fn current_location(&self) -> SourceLocation {
        self.current_location
    }

    pub fn stack(&self) -> &Stack {
        &self.stack
    }

    pub fn heap(&self) -> &Heap {
        &self.heap
    }

    pub fn return_value(&self) -> Option<&Value> {
        self.return_value.as_ref()
    }

    pub fn terminal(&self) -> &MockTerminal {
        &self.terminal
    }

    pub fn pointer_types(&self) -> &FxHashMap<u64, Type> {
        &self.pointer_types
    }

    pub fn history_position(&self) -> usize {
        self.history_position
    }

    pub fn total_snapshots(&self) -> usize {
        self.snapshot_manager.len()
    }

    pub fn struct_defs(&self) -> &FxHashMap<String, AstStructDef> {
        &self.struct_defs
    }

    pub fn function_defs(&self) -> &FxHashMap<String, Arc<FunctionDef>> {
        &self.function_defs
    }

    /// The files the program was read from. Empty if it came from a string.
    pub fn files(&self) -> &[SourceFile] {
        &self.files
    }

    /// Functions that a pointer was made to, for [`function_at`]
    pub fn pointed_functions(&self) -> &[String] {
        &self.pointed_functions
    }

    /// Jump to the last snapshot
    pub fn jump_to_end(&mut self) {
        self.jump_to(usize::MAX);
    }

    /// Jump to a snapshot by index, or to the last one if there are fewer
    fn jump_to(&mut self, step: usize) {
        let last = self.snapshot_manager.len().saturating_sub(1);
        let snapshot = self.snapshot_manager.get(step.min(last)).cloned();
        if let Some(snapshot) = snapshot {
            self.restore_snapshot(&snapshot);
        }
    }

    /// Rewind to the beginning of execution history
    pub fn rewind_to_start(&mut self) -> Result<(), RuntimeError> {
        if self.snapshot_manager.is_empty() {
            return Err(RuntimeError::HistoryOperationFailed {
                message: "No snapshots available".to_string(),
                location: self.current_location,
            });
        }

        self.history_position = 0;
        if let Some(snapshot) = self.snapshot_manager.get(0).cloned() {
            self.restore_snapshot(&snapshot);
            Ok(())
        } else {
            Err(RuntimeError::HistoryOperationFailed {
                message: "Failed to restore initial snapshot".to_string(),
                location: self.current_location,
            })
        }
    }

    /// Convert the error of a heap access at `address`.
    pub(crate) fn map_heap_error(
        error: String,
        address: u64,
        location: SourceLocation,
    ) -> RuntimeError {
        if error.starts_with("Use-after-free") {
            return RuntimeError::UseAfterFree { address, location };
        }
        RuntimeError::InvalidMemoryOperation {
            message: error,
            location,
        }
    }
}

/// The function with this address, given [`Interpreter::pointed_functions`].
pub fn function_at(functions: &[String], address: u64) -> Option<&str> {
    let offset = address.checked_sub(FUNCTION_ADDRESS_START)?;
    let name = functions.get(usize::try_from(offset / 16).ok()?)?;
    (offset % 16 == 0).then_some(name)
}

/// Represents a parsed C function, stored by the interpreter after its initial scan of the AST.
///
/// Functions are indexed into [`Interpreter::function_defs`] before execution begins, allowing
/// forward references (functions can call functions defined later in the file).
#[derive(Clone, Debug)]
pub struct FunctionDef {
    /// Formal parameters in declaration order.
    pub params: Vec<Param>,
    /// Statement body of the function.
    pub body: Vec<AstNode>,
    /// Declared return type.
    pub return_type: Type,
    /// Source location of the opening brace (used for stepping into the function).
    pub location: SourceLocation,
}

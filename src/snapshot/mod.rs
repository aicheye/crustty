// Snapshot management for reverse execution

use crate::memory::{heap::Heap, stack::Stack, value::Value};
use crate::parser::ast::{SourceLocation, Type};
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use std::mem::size_of;
use std::sync::Arc;

/// Distinguishes program output (printf) from user input echoed by scanf
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum TerminalLineKind {
    /// Output produced by printf / similar
    #[default]
    Output,
    /// Output to `stderr`
    Error,
    /// User input echoed by scanf
    Input,
}

/// Mock terminal for capturing printf output and scanf input echoes
#[derive(Debug, Clone)]
pub struct MockTerminal {
    pub lines: Vec<Arc<TerminalLine>>,
}

impl MockTerminal {
    pub fn new() -> Self {
        MockTerminal { lines: Vec::new() }
    }

    /// Append program output, to `stdout` or `stderr`
    pub fn print(
        &mut self,
        text: String,
        kind: TerminalLineKind,
        location: SourceLocation,
    ) {
        if !text.is_empty() {
            self.push(text, location, kind);
        }
    }

    /// Append a scanf input echo as a distinct line (always starts a new line)
    pub fn print_input(&mut self, text: String, location: SourceLocation) {
        self.push(text, location, TerminalLineKind::Input);
    }

    fn push(
        &mut self,
        text: String,
        location: SourceLocation,
        kind: TerminalLineKind,
    ) {
        self.lines.push(Arc::new(TerminalLine {
            text,
            location,
            kind,
        }));
    }

    /// Get all output/input lines as `(text, kind)` pairs, split on newlines.
    /// Consecutive output without a newline is joined into one line.
    pub fn get_output(&self) -> Vec<(String, TerminalLineKind)> {
        let mut result: Vec<(String, TerminalLineKind)> = Vec::new();
        let mut line_open = false;

        for entry in &self.lines {
            for piece in entry.text.split_inclusive('\n') {
                let text = piece.strip_suffix('\n').unwrap_or(piece);
                match result.last_mut() {
                    Some((last, kind)) if line_open && *kind == entry.kind => {
                        last.push_str(text);
                    }
                    _ => result.push((text.to_string(), entry.kind.clone())),
                }
                line_open = !piece.ends_with('\n');
            }
        }
        result
    }
}

impl Default for MockTerminal {
    fn default() -> Self {
        Self::new()
    }
}

/// A line of terminal output with source location tracking
#[derive(Debug, Clone)]
pub struct TerminalLine {
    pub text: String,
    pub location: SourceLocation,
    pub kind: TerminalLineKind,
}

/// Snapshot of execution state
///
/// State that did not change since the previous snapshot is shared with it.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub stack: Stack,
    pub heap: Heap,
    pub terminal: MockTerminal,
    pub current_statement_index: usize, // Index into statement list
    pub source_location: SourceLocation,
    pub return_value: Option<Value>,
    pub pointer_types: Arc<FxHashMap<u64, Type>>,
    pub stack_address_map: Arc<BTreeMap<u64, (usize, String)>>,
    pub next_stack_address: u64,
    pub execution_depth: usize,
}

impl Snapshot {
    /// Estimate the bytes this snapshot adds on top of `previous`, not counting
    /// the frames, heap blocks, and maps that the two share.
    pub fn estimated_size(&self, previous: Option<&Snapshot>) -> usize {
        const POINTER: usize = size_of::<usize>();
        const MAP_ENTRY: usize = 96;

        let old_frames = previous.map_or(&[][..], |p| p.stack.frames());
        let stack: usize = self
            .stack
            .frames()
            .iter()
            .enumerate()
            .map(|(i, frame)| match old_frames.get(i) {
                Some(old) if Arc::ptr_eq(old, frame) => POINTER,
                _ => POINTER + frame.estimated_size(),
            })
            .sum();

        let heap: usize = self
            .heap
            .allocations()
            .iter()
            .map(|(addr, block)| {
                let old = previous.and_then(|p| p.heap.allocations().get(addr));
                match old {
                    Some(old) if Arc::ptr_eq(old, block) => 3 * POINTER,
                    _ => 2 * block.size + MAP_ENTRY,
                }
            })
            .sum();

        let old_lines = previous.map_or(0, |p| p.terminal.lines.len());
        let terminal: usize = self.terminal.lines.len() * POINTER
            + self
                .terminal
                .lines
                .iter()
                .skip(old_lines)
                .map(|line| size_of::<TerminalLine>() + line.text.len())
                .sum::<usize>();

        let mut maps = 0;
        if !previous
            .is_some_and(|p| Arc::ptr_eq(&p.pointer_types, &self.pointer_types))
        {
            maps += self.pointer_types.len() * MAP_ENTRY;
        }
        if !previous.is_some_and(|p| {
            Arc::ptr_eq(&p.stack_address_map, &self.stack_address_map)
        }) {
            maps += self.stack_address_map.len() * MAP_ENTRY;
        }

        size_of::<Snapshot>() + stack + heap + terminal + maps
    }
}

/// Manages execution history for reverse execution
#[derive(Debug)]
pub struct SnapshotManager {
    snapshots: Vec<Snapshot>,
    max_memory: usize,
    current_memory: usize,
}

impl SnapshotManager {
    pub fn new(max_memory: usize) -> Self {
        SnapshotManager {
            snapshots: Vec::new(),
            max_memory,
            current_memory: 0,
        }
    }

    /// Add a snapshot to history
    pub fn push(&mut self, snapshot: Snapshot) -> Result<(), String> {
        let snapshot_size = snapshot.estimated_size(self.snapshots.last());

        if self.current_memory + snapshot_size > self.max_memory {
            return Err(format!(
                "Snapshot memory limit exceeded: {} + {} > {}",
                self.current_memory, snapshot_size, self.max_memory
            ));
        }

        self.current_memory += snapshot_size;
        self.snapshots.push(snapshot);
        Ok(())
    }

    /// Get a snapshot by index
    pub fn get(&self, index: usize) -> Option<&Snapshot> {
        self.snapshots.get(index)
    }

    /// Get the number of snapshots
    pub fn len(&self) -> usize {
        self.snapshots.len()
    }

    /// Check if empty
    pub fn is_empty(&self) -> bool {
        self.snapshots.is_empty()
    }

    /// Get current memory usage
    pub fn memory_usage(&self) -> usize {
        self.current_memory
    }

    /// Get max memory limit
    pub fn memory_limit(&self) -> usize {
        self.max_memory
    }
}

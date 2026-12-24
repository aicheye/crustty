//! Heap implementation for the interpreter
//!
//! This module provides heap memory management with:
//! - Explicit allocation/deallocation (malloc/free)
//! - Tombstone tracking for freed blocks (enables reverse execution)
//! - Per-byte initialization tracking
//! - Use-after-free and double-free detection
//!
//! # Error Handling
//!
//! Methods return `Result<_, String>` for errors. While a custom error type would be
//! more idiomatic, this is an internal API and the string errors are converted to
//! `RuntimeError` at the interpreter boundary. Refactoring to a custom type would
//! require changes to 50+ call sites with minimal functional benefit.

use super::value::Address;
use crate::interpreter::constants::{HEAP_ADDRESS_START, HEAP_BLOCK_GAP};
use std::collections::BTreeMap;
use std::sync::Arc;

/// State of a heap block
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockState {
    Allocated,
    Tombstone, // Freed but kept for reverse execution
}

/// A block of heap memory
#[derive(Debug, Clone)]
pub struct HeapBlock {
    pub data: Vec<u8>, // Raw bytes
    pub size: usize,
    pub state: BlockState,
    pub init_map: Vec<bool>, // Per-byte initialization tracking
}

impl HeapBlock {
    pub fn new(size: usize) -> Self {
        HeapBlock {
            data: vec![0; size],
            size,
            state: BlockState::Allocated,
            init_map: vec![false; size],
        }
    }

    /// Check if a byte range is initialized
    pub fn is_initialized(&self, offset: usize, size: usize) -> bool {
        if offset + size > self.size {
            return false;
        }
        self.init_map[offset..offset + size].iter().all(|&b| b)
    }

    /// Mark a byte range as initialized
    pub fn mark_initialized(&mut self, offset: usize, size: usize) {
        if offset + size <= self.size {
            for i in offset..offset + size {
                self.init_map[i] = true;
            }
        }
    }

    /// Mark a byte range as uninitialized
    pub fn mark_uninitialized(&mut self, offset: usize, size: usize) {
        if offset + size <= self.size {
            for i in offset..offset + size {
                self.init_map[i] = false;
            }
        }
    }

    /// Read bytes from the block
    pub fn read_bytes(&self, offset: usize, size: usize) -> Option<&[u8]> {
        if offset + size <= self.size {
            Some(&self.data[offset..offset + size])
        } else {
            None
        }
    }

    /// Write bytes to the block
    pub fn write_bytes(
        &mut self,
        offset: usize,
        bytes: &[u8],
    ) -> Result<(), String> {
        if offset + bytes.len() > self.size {
            return Err(format!(
                "Buffer overrun: attempted to write {} bytes at offset {} in block of size {}",
                bytes.len(),
                offset,
                self.size
            ));
        }
        self.data[offset..offset + bytes.len()].copy_from_slice(bytes);
        self.mark_initialized(offset, bytes.len());
        Ok(())
    }
}

/// The heap
///
/// Blocks are copy-on-write, so snapshots share every block that did not change.
/// Unallocated bytes separate the blocks, so an overrun hits no other block.
#[derive(Debug, Clone)]
pub struct Heap {
    allocations: BTreeMap<Address, Arc<HeapBlock>>,
    next_address: Address,
    total_allocated_bytes: usize,
    max_heap_size: usize,
}

impl Heap {
    /// Create a new heap with a maximum size limit
    pub fn new(max_heap_size: usize) -> Self {
        Heap {
            allocations: BTreeMap::new(),
            next_address: HEAP_ADDRESS_START, // Start heap at high address
            total_allocated_bytes: 0,
            max_heap_size,
        }
    }

    /// Allocate a block of memory
    pub fn allocate(&mut self, size: usize) -> Result<Address, String> {
        if self.total_allocated_bytes.saturating_add(size) > self.max_heap_size
        {
            return Err(format!(
                "Out of memory: requested {} bytes, {} already allocated, limit is {}",
                size, self.total_allocated_bytes, self.max_heap_size
            ));
        }

        let addr = self.next_address;
        self.next_address = (addr + size as u64 + HEAP_BLOCK_GAP)
            .next_multiple_of(HEAP_BLOCK_GAP);
        self.allocations
            .insert(addr, Arc::new(HeapBlock::new(size)));
        self.total_allocated_bytes += size;

        Ok(addr)
    }

    /// Free a block of memory (mark as tombstone)
    pub fn free(&mut self, addr: Address) -> Result<(), String> {
        match self.allocations.get_mut(&addr) {
            Some(block) if block.state == BlockState::Allocated => {
                self.total_allocated_bytes -= block.size;
                Arc::make_mut(block).state = BlockState::Tombstone;
                Ok(())
            }
            Some(block) if block.state == BlockState::Tombstone => {
                Err(format!("Double free detected at address 0x{:x}", addr))
            }
            None => Err(format!(
                "Invalid free: address 0x{:x} was never allocated",
                addr
            )),
            _ => unreachable!(),
        }
    }

    /// Get a heap block (returns error if tombstone or doesn't exist)
    pub fn get_block(&self, addr: Address) -> Result<&HeapBlock, String> {
        match self.allocations.get(&addr) {
            Some(block) if block.state == BlockState::Allocated => Ok(block),
            Some(_) => Err(format!(
                "Use-after-free: address 0x{:x} has been freed",
                addr
            )),
            None => Err(format!(
                "Invalid pointer: address 0x{:x} not allocated",
                addr
            )),
        }
    }

    /// Get a mutable heap block
    pub fn get_block_mut(
        &mut self,
        addr: Address,
    ) -> Result<&mut HeapBlock, String> {
        match self.allocations.get_mut(&addr) {
            Some(block) if block.state == BlockState::Allocated => {
                Ok(Arc::make_mut(block))
            }
            Some(_) => Err(format!(
                "Use-after-free: address 0x{:x} has been freed",
                addr
            )),
            None => Err(format!(
                "Invalid pointer: address 0x{:x} not allocated",
                addr
            )),
        }
    }

    /// Get all allocations (for UI display, includes tombstones)
    pub fn allocations(&self) -> &BTreeMap<Address, Arc<HeapBlock>> {
        &self.allocations
    }

    /// Find the block that contains `addr`, freed blocks included
    pub fn block_containing(
        &self,
        addr: Address,
    ) -> Option<(Address, &HeapBlock)> {
        let (&start, block) = self.allocations.range(..=addr).next_back()?;
        (addr < start + block.size as u64).then_some((start, block.as_ref()))
    }

    /// Get total allocated bytes (freed blocks excluded)
    pub fn total_allocated(&self) -> usize {
        self.total_allocated_bytes
    }

    /// Get max heap size
    pub fn max_size(&self) -> usize {
        self.max_heap_size
    }

    /// Write a single byte to an address
    pub fn write_byte(
        &mut self,
        addr: Address,
        byte: u8,
    ) -> Result<(), String> {
        let (block_addr, _) = self.block_containing(addr).ok_or_else(|| {
            format!(
                "Invalid write: address 0x{:x} not in any allocated block",
                addr
            )
        })?;

        let block = self.get_block_mut(block_addr)?;
        let offset = (addr - block_addr) as usize;
        block.data[offset] = byte;
        block.init_map[offset] = true;
        Ok(())
    }

    /// Read a single byte from an address
    pub fn read_byte(&self, addr: Address) -> Result<u8, String> {
        let (block_addr, _) = self.block_containing(addr).ok_or_else(|| {
            format!(
                "Invalid read: address 0x{:x} not in any allocated block",
                addr
            )
        })?;

        let block = self.get_block(block_addr)?;
        let offset = (addr - block_addr) as usize;

        if !block.init_map[offset] {
            return Err(format!("Uninitialized read at address 0x{:x}", addr));
        }

        Ok(block.data[offset])
    }

    /// Read `size` bytes from one block; `None` marks an uninitialized byte
    pub fn read_range(
        &self,
        addr: Address,
        size: usize,
    ) -> Result<Vec<Option<u8>>, String> {
        let (block_addr, offset) = self.check_range(addr, size, "read")?;
        let block = self.get_block(block_addr)?;
        let range = offset..offset + size;
        Ok(block.data[range.clone()]
            .iter()
            .zip(&block.init_map[range])
            .map(|(&byte, &init)| init.then_some(byte))
            .collect())
    }

    /// Write bytes within one block; `None` marks the byte uninitialized
    pub fn write_range(
        &mut self,
        addr: Address,
        bytes: &[Option<u8>],
    ) -> Result<(), String> {
        let (block_addr, offset) =
            self.check_range(addr, bytes.len(), "write")?;
        let block = self.get_block_mut(block_addr)?;
        for (i, byte) in bytes.iter().enumerate() {
            block.data[offset + i] = byte.unwrap_or(0);
            block.init_map[offset + i] = byte.is_some();
        }
        Ok(())
    }

    /// Return the containing block and the offset of `addr` within it
    fn check_range(
        &self,
        addr: Address,
        size: usize,
        access: &str,
    ) -> Result<(Address, usize), String> {
        let outside = |bad: Address| {
            format!(
                "Invalid {}: address 0x{:x} not in any allocated block",
                access, bad
            )
        };
        let (start, block) =
            self.block_containing(addr).ok_or_else(|| outside(addr))?;
        let end = start + block.size as u64;
        if addr + size as u64 > end {
            return Err(outside(end));
        }
        Ok((start, (addr - start) as usize))
    }

    /// Write multiple bytes starting at an address
    pub fn write_bytes_at(
        &mut self,
        addr: Address,
        bytes: &[u8],
    ) -> Result<(), String> {
        for (i, &byte) in bytes.iter().enumerate() {
            self.write_byte(addr + i as u64, byte)?;
        }
        Ok(())
    }

    /// Read multiple bytes starting at an address
    pub fn read_bytes_at(
        &self,
        addr: Address,
        size: usize,
    ) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::with_capacity(size);
        for i in 0..size {
            bytes.push(self.read_byte(addr + i as u64)?);
        }
        Ok(bytes)
    }
}

impl Default for Heap {
    fn default() -> Self {
        // Default heap size: 10 MB
        Self::new(10 * 1024 * 1024)
    }
}

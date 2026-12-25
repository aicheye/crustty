//! Heap pane rendering with memory allocations and hex dumps
//!
//! This module renders the heap pane, showing dynamically allocated memory
//! blocks with their contents, types, and allocation status.
//!
//! # Features
//!
//! - Memory block visualization with addresses and sizes
//! - Allocation status indicators (allocated, freed, never allocated)
//! - Typed value rendering for allocated blocks
//! - Hex dump view for raw memory inspection
//! - Scroll support for large heaps
//!
//! # Display Modes
//!
//! - **Typed View**: Shows values interpreted according to their declared type
//! - **Hex Dump**: Shows raw byte values for low-level inspection
//! - **Struct Layout**: Visualizes struct field layout with offsets

use super::utils::{
    aligned_line, calculate_field_offsets, error_index, error_line, is_error,
    max_value_width, read_typed_value, render_rows, Label, Rows, ScrollState,
};
use crate::memory::heap::{BlockState, Heap, HeapBlock};
use crate::memory::sizeof_type;
use crate::parser::ast::{BaseType, StructDef, Type};
use crate::ui::theme::DEFAULT_THEME;
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::ListItem,
    Frame,
};

use std::collections::HashMap;
use std::hash::BuildHasher;
use std::ops::Range;
use std::sync::Arc;

/// Bytes shown on one row. The rest of a larger element is left out.
const BYTES_PER_ROW: usize = 16;

/// Width of `  0x7fff0000: `
const ADDRESS_WIDTH: usize = 14;

/// Data needed to render the heap pane
pub struct HeapRenderData<'a, S: BuildHasher, T: BuildHasher> {
    pub heap: &'a Heap,
    /// The heap one step earlier, to highlight the bytes that changed
    pub previous: Option<&'a Heap>,
    pub pointer_types: &'a HashMap<u64, Type, S>,
    pub struct_defs: &'a HashMap<String, StructDef, T>,
    /// Functions that pointers point to
    pub functions: &'a [String],
    pub error_memory: Option<Range<u64>>,
    pub is_focused: bool,
    pub scroll_state: &'a mut ScrollState,
}

/// One heap block and its state one step earlier.
struct BlockView<'a> {
    address: u64,
    block: &'a HeapBlock,
    /// `None` if the block is new or did not change
    previous: Option<&'a HeapBlock>,
    /// Memory that the current error is about
    error: Option<&'a Range<u64>>,
    functions: &'a [String],
    width: usize,
}

/// Render the heap pane
pub fn render_heap_pane<S: BuildHasher, T: BuildHasher>(
    frame: &mut Frame,
    area: Rect,
    data: HeapRenderData<S, T>,
) {
    let allocations = data.heap.allocations();
    let error = data.error_memory.as_ref();
    // A freed block is shown only if the error is about it
    let blocks: Vec<BlockView> = allocations
        .iter()
        .filter(|(&address, block)| {
            block.state == BlockState::Allocated
                || error.is_some_and(|error| {
                    // A block of 0 bytes still has an address
                    let size = block.size.max(1) as u64;
                    (address..address + size).contains(&error.start)
                })
        })
        .map(|(&address, block)| BlockView {
            address,
            block,
            previous: data
                .previous
                .and_then(|heap| heap.allocations().get(&address))
                .filter(|old| !Arc::ptr_eq(old, block))
                .map(Arc::as_ref),
            error,
            functions: data.functions,
            width: area.width.saturating_sub(2) as usize, // borders
        })
        .collect();

    render_rows(
        frame,
        area,
        "Heap Memory",
        data.is_focused,
        data.scroll_state,
        |rows| {
            if blocks.is_empty() {
                let text = if allocations.is_empty() {
                    "(no allocations)"
                } else {
                    "(no active allocations)"
                };
                rows.push(|| {
                    ListItem::new(text)
                        .style(Style::default().fg(DEFAULT_THEME.comment))
                });
            }
            for (i, view) in blocks.iter().enumerate() {
                if i > 0 {
                    rows.push(|| "");
                }
                let ty = data.pointer_types.get(&view.address);
                if view.is_header_error() {
                    rows.mark();
                }
                rows.push(|| view.header(ty));
                view.add_contents(rows, ty, data.struct_defs);
            }
        },
    );
}

impl BlockView<'_> {
    fn is_header_error(&self) -> bool {
        self.block.state == BlockState::Tombstone
            || is_error(self.range(0..self.block.size), false, self.error)
    }

    fn range(&self, bytes: Range<usize>) -> Range<u64> {
        self.address + bytes.start as u64..self.address + bytes.end as u64
    }

    /// Add a row about `bytes`, which is marked if the error is about them.
    fn push(
        &self,
        rows: &mut Rows,
        bytes: &Range<usize>,
        build: impl FnOnce() -> Vec<Span<'static>>,
    ) {
        let is_error = is_error(self.range(bytes.clone()), true, self.error);
        if is_error {
            rows.mark();
        }
        rows.push(|| error_line(Line::from(build()), is_error));
    }

    fn header(&self, ty: Option<&Type>) -> Line<'static> {
        let mut spans = vec![
            Span::styled(format!("0x{:08x}", self.address), comment()),
            Span::raw(" | "),
            Span::styled(
                format!("{} bytes", self.block.size),
                Style::default().fg(DEFAULT_THEME.primary),
            ),
        ];
        if self.block.state == BlockState::Tombstone {
            spans.push(Span::raw(", freed"));
        }
        let changed = (0..self.block.size).filter(|&i| self.is_changed(i));
        let changed = changed.count();
        if changed > 0 {
            spans.push(Span::styled(
                format!(", {} changed", changed),
                changed_style(),
            ));
        }
        let type_name = Span::styled(
            ty.map(Type::to_string).unwrap_or_default(),
            Style::default().fg(DEFAULT_THEME.type_name),
        );
        let line = aligned_line(spans, type_name, self.width);
        error_line(line, self.is_header_error())
    }

    /// Add the bytes of the block, split by its type if that is known.
    fn add_contents<S: BuildHasher>(
        &self,
        rows: &mut Rows,
        ty: Option<&Type>,
        struct_defs: &HashMap<String, StructDef, S>,
    ) {
        let size = self.block.size;
        let element_size = ty.map_or(0, |ty| sizeof_type(ty, struct_defs));
        let mut shown = 0;

        if let Some(def) = ty.and_then(|ty| struct_def(ty, struct_defs)) {
            let last = def.fields.last().map(|field| &field.field_type);
            let flexible =
                last.filter(|ty| ty.array_dims.first() == Some(&Some(0)));
            // A block smaller than the struct shows the fields that fit
            let count = match flexible {
                Some(_) => 1,
                None => size.checked_div(element_size).unwrap_or(0).max(1),
            };
            self.add_structs(rows, def, count, element_size, struct_defs);
            shown = (count * element_size).min(size);
            if let Some(ty) = flexible {
                let ty = ty.element_type();
                shown += self.add_elements(rows, shown, &ty, struct_defs);
            }
        } else if let Some(ty) = ty {
            shown = self.add_elements(rows, 0, ty, struct_defs);
        }

        // Untyped bytes, or a rest too small for another element
        let per_row = (self.width.saturating_sub(ADDRESS_WIDTH) / 3)
            .clamp(1, BYTES_PER_ROW);
        let rest = self.address + shown as u64;
        let focus = error_index(rest, per_row, self.error);
        let count = (size - shown).div_ceil(per_row);
        let is_same = |i| self.is_same(shown, per_row, i);
        rows.repeat_runs(count, focus, true, is_same, |rows, range| {
            let start = shown + range.start * per_row;
            let bytes = start..(start + per_row).min(size);
            self.push(rows, &bytes, || {
                let mut spans = self.hex(bytes.clone(), 0);
                spans.extend(times(&range));
                spans
            });
        });
    }

    /// Add one row per element of type `ty`, from the byte `first` on. Returns
    /// the number of bytes shown.
    fn add_elements<S: BuildHasher>(
        &self,
        rows: &mut Rows,
        first: usize,
        ty: &Type,
        struct_defs: &HashMap<String, StructDef, S>,
    ) -> usize {
        let element_size = sizeof_type(ty, struct_defs);
        let rest = self.block.size - first;
        let count = rest.checked_div(element_size).unwrap_or(0);
        let hex_width = 3 * element_size.min(BYTES_PER_ROW);
        let address = self.address + first as u64;
        let focus = error_index(address, element_size, self.error);
        let is_same = |i| self.is_same(first, element_size, i);
        rows.repeat_runs(count, focus, true, is_same, |rows, range| {
            let start = first + range.start * element_size;
            let bytes = start..start + element_size;
            self.push(rows, &bytes, || {
                let mut spans = self.hex(bytes.clone(), hex_width);
                let value = self.value(bytes.clone(), ty, struct_defs);
                if let Some(value) = value {
                    spans.push(Span::styled("  => ", comment()));
                    spans.push(value);
                }
                spans.extend(times(&range));
                spans
            });
        });
        count * element_size
    }

    /// Add one row per field, or two if the pane is narrow.
    fn add_structs<S: BuildHasher>(
        &self,
        rows: &mut Rows,
        def: &StructDef,
        count: usize,
        struct_size: usize,
        struct_defs: &HashMap<String, StructDef, S>,
    ) {
        // `.x` in a single struct, `[1].x` in an array
        let label = |range: &Range<usize>, name: &str| {
            let index = Label::Index(range.start, range.end - 1);
            if count > 1 {
                format!("{}.{}", index, name)
            } else {
                format!(".{}", name)
            }
        };
        let mut fields = calculate_field_offsets(def, struct_defs);
        // A flexible array member, whose elements get their own rows
        fields.retain(|(_, _, size, _)| *size > 0);
        let label_width = fields
            .iter()
            .map(|(name, ..)| label(&(count - 1..count), name).len())
            .max()
            .unwrap_or(0);
        let hex_width = fields
            .iter()
            .map(|(_, _, size, _)| 3 * size.min(&BYTES_PER_ROW))
            .max()
            .unwrap_or(0);

        let focus = error_index(self.address, struct_size, self.error);
        let is_same = |i| self.is_same(0, struct_size, i);
        rows.repeat_runs(count, focus, true, is_same, |rows, range| {
            for (name, offset, size, ty) in &fields {
                let start = range.start * struct_size + offset;
                if start >= self.block.size {
                    continue;
                }
                let bytes = start..(start + size).min(self.block.size);
                let note = || {
                    vec![
                        Span::styled("=> ", comment()),
                        Span::styled(
                            format!("{:<label_width$} : ", label(&range, name)),
                            Style::default().fg(DEFAULT_THEME.fg),
                        ),
                        self.value(bytes.clone(), ty, struct_defs)
                            .unwrap_or(Span::styled("?", comment())),
                    ]
                };

                // Decided by the widest possible value, so that every struct
                // in an array has the same number of rows
                let note_width = 3 + label_width + 3 + max_value_width(ty);
                let one_line = ADDRESS_WIDTH + hex_width + 2 + note_width;
                if one_line <= self.width.saturating_sub(2) {
                    self.push(rows, &bytes, || {
                        let mut spans = self.hex(bytes.clone(), hex_width);
                        spans.push(Span::raw("  "));
                        spans.extend(note());
                        spans
                    });
                } else {
                    self.push(rows, &bytes, || self.hex(bytes.clone(), 0));
                    self.push(rows, &bytes, || {
                        let mut spans = vec![Span::raw(" ".repeat(10))];
                        spans.extend(note());
                        spans
                    });
                }
            }
        });
    }

    /// Whether element `i` and the one after it look the same. `first` is the
    /// offset of element 0.
    fn is_same(&self, first: usize, size: usize, i: usize) -> bool {
        let start = first + i * size;
        start + 2 * size <= self.block.size
            && (start..start + size).all(|i| {
                let look = |i: usize| {
                    let is_set = self.block.init_map[i];
                    let byte = is_set.then_some(self.block.data[i]);
                    (byte, self.is_changed(i))
                };
                look(i) == look(i + size)
            })
    }

    /// Address and hex dump of `bytes`, padded to `width`. Uninitialized bytes
    /// are `??`, and bytes that changed in this step are highlighted.
    fn hex(&self, bytes: Range<usize>, width: usize) -> Vec<Span<'static>> {
        let address = self.address + bytes.start as u64;
        let mut spans =
            vec![Span::styled(format!("  0x{:08x}: ", address), comment())];

        let is_cut = bytes.len() > BYTES_PER_ROW;
        // The last cell holds the `…`
        let shown = bytes.len().min(BYTES_PER_ROW - usize::from(is_cut));
        for i in bytes.start..bytes.start + shown {
            let text = if self.block.init_map[i] {
                format!("{:02x} ", self.block.data[i])
            } else {
                "?? ".to_string()
            };
            let style = if self.is_changed(i) {
                changed_style()
            } else {
                comment()
            };
            spans.push(Span::styled(text, style));
        }
        if is_cut {
            spans.push(Span::styled("…  ", comment()));
        }
        let used = 3 * (shown + usize::from(is_cut));
        spans.push(Span::raw(" ".repeat(width.saturating_sub(used))));
        spans
    }

    /// The value stored in `bytes`, or `None` if it has no short form.
    fn value<S: BuildHasher>(
        &self,
        bytes: Range<usize>,
        ty: &Type,
        struct_defs: &HashMap<String, StructDef, S>,
    ) -> Option<Span<'static>> {
        let text = read_typed_value(
            &self.block.data[bytes.clone()],
            &self.block.init_map[bytes],
            ty,
            struct_defs,
            self.functions,
        )?;
        let is_missing = text == "[uninit]" || text == "[partial]";
        let color = if text == "NULL" || is_missing {
            DEFAULT_THEME.error
        } else {
            DEFAULT_THEME.secondary
        };
        Some(Span::styled(text, Style::default().fg(color)))
    }

    fn is_changed(&self, i: usize) -> bool {
        self.previous.is_some_and(|old| {
            old.data[i] != self.block.data[i]
                || old.init_map[i] != self.block.init_map[i]
        })
    }
}

fn struct_def<'a, S: BuildHasher>(
    ty: &Type,
    struct_defs: &'a HashMap<String, StructDef, S>,
) -> Option<&'a StructDef> {
    match &ty.base {
        BaseType::Struct(name) if ty.is_struct() => struct_defs.get(name),
        _ => None,
    }
}

/// `× 1021` for a row that stands for that many equal ones.
fn times(range: &Range<usize>) -> Option<Span<'static>> {
    let text = format!("  × {}", range.len());
    (range.len() > 1).then(|| Span::styled(text, comment()))
}

fn comment() -> Style {
    Style::default().fg(DEFAULT_THEME.comment)
}

fn changed_style() -> Style {
    Style::default()
        .fg(DEFAULT_THEME.success)
        .add_modifier(Modifier::BOLD)
}

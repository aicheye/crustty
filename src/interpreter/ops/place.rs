//! Memory places: resolving, reading, and writing lvalues.
//!
//! A `Place` is an address plus the *declared* type of what is stored there.
//! Every read, write, and `&` goes through one, for stack and heap alike, so
//! nested accesses like `a[i].p->q` need no special cases.

use crate::interpreter::constants::HEAP_ADDRESS_START;
use crate::interpreter::encoding::{decode, encode, locate, locate_mut};
use crate::interpreter::engine::Interpreter;
use crate::interpreter::errors::RuntimeError;
use crate::memory::stack::{InitState, LocalVar};
use crate::memory::{field_offsets, sizeof_type, value::Value};
use crate::parser::ast::{
    display_name, struct_label, AstNode, BaseType, BinOp, SourceLocation, Type,
    UnOp, QUALIFIER,
};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub(crate) struct Place {
    pub addr: u64,
    pub ty: Type,
}

/// Short source-like text for an lvalue, used in error messages.
pub(crate) fn describe(expr: &AstNode) -> String {
    match expr {
        AstNode::Variable(name, _) => display_name(name).to_string(),
        AstNode::IntLiteral(n, _) => n.to_string(),
        AstNode::ArrayAccess { array, index, .. } => {
            format!("{}[{}]", describe(array), describe(index))
        }
        AstNode::MemberAccess { object, member, .. } => {
            format!("{}.{}", describe(object), member)
        }
        AstNode::PointerMemberAccess { object, member, .. } => {
            format!("{}->{}", describe(object), member)
        }
        AstNode::UnaryOp {
            op: UnOp::Deref,
            operand,
            ..
        } => format!("*{}", describe(operand)),
        _ => "...".to_string(),
    }
}

/// True if `expr` names a memory location.
pub(crate) fn is_lvalue(expr: &AstNode) -> bool {
    match expr {
        AstNode::Variable(..)
        | AstNode::ArrayAccess { .. }
        | AstNode::PointerMemberAccess { .. }
        | AstNode::UnaryOp {
            op: UnOp::Deref, ..
        } => true,
        AstNode::MemberAccess { object, .. } => is_lvalue(object),
        // An array is used through its address
        AstNode::CompoundLiteral { target_type, .. } => {
            !target_type.array_dims.is_empty()
        }
        _ => false,
    }
}

impl Interpreter {
    // ===== Resolving =====

    pub(crate) fn resolve_place(
        &mut self,
        expr: &AstNode,
    ) -> Result<Place, RuntimeError> {
        match expr {
            AstNode::Variable(name, location) => {
                if let Some(var) = self.find_var(name) {
                    return Ok(Place {
                        addr: var.address,
                        ty: var.var_type.clone(),
                    });
                }
                match self.function_type(name) {
                    Some(ty) => Ok(Place {
                        addr: self.function_address(name),
                        ty,
                    }),
                    None => Err(RuntimeError::UndefinedVariable {
                        name: display_name(name).to_string(),
                        location: *location,
                    }),
                }
            }

            // Stored like a variable without a name
            AstNode::CompoundLiteral {
                target_type,
                init,
                location,
            } => {
                let (value, ty) =
                    self.evaluate_initializer(init, target_type, *location)?;
                let name = format!(
                    "literal{QUALIFIER}{}:{}",
                    location.line, location.column
                );
                let addr = self.next_stack_address;
                self.declare_local(&name, &ty, value, *location)?;
                Ok(Place { addr, ty })
            }

            AstNode::ArrayAccess {
                array,
                index,
                location,
            } => self.resolve_index(array, index, false, *location),

            AstNode::UnaryOp {
                op: UnOp::Deref,
                operand,
                location,
            } => {
                // *(p + i) is p[i], which also gets bounds checking
                if let AstNode::BinaryOp {
                    op: BinOp::Add,
                    left,
                    right,
                    ..
                } = operand.as_ref()
                {
                    if self.infer_expr_type(left)?.decay().is_pointer() {
                        return self
                            .resolve_index(left, right, false, *location);
                    }
                }
                let (addr, ty) = self.evaluate_pointer(operand, *location)?;
                Ok(Place { addr, ty })
            }

            AstNode::MemberAccess {
                object,
                member,
                location,
            } => {
                let object = self.resolve_place(object)?;
                self.resolve_field(object, member, *location)
            }

            AstNode::PointerMemberAccess {
                object,
                member,
                location,
            } => {
                let (addr, ty) = self.evaluate_pointer(object, *location)?;
                self.resolve_field(Place { addr, ty }, member, *location)
            }

            _ => Err(RuntimeError::UnsupportedOperation {
                message: "Expression is not assignable".to_string(),
                location: *expr.location(),
            }),
        }
    }

    /// Resolve `array[index]`. `allow_end` permits `&a[n]`, the address one
    /// past the last element.
    pub(crate) fn resolve_index(
        &mut self,
        array: &AstNode,
        index: &AstNode,
        allow_end: bool,
        location: SourceLocation,
    ) -> Result<Place, RuntimeError> {
        let array_type = self.infer_expr_type(array)?;
        let (base, ty) = self.evaluate_pointer(array, location)?;
        let index_value = self.evaluate_expr(index)?;
        let index =
            index_value
                .as_integer()
                .ok_or_else(|| RuntimeError::TypeError {
                    expected: "int".to_string(),
                    got: Self::value_type_name(&index_value),
                    location,
                })? as i64;

        let elem_size = sizeof_type(&ty, &self.struct_defs) as i64;
        let target = (base as i64).wrapping_add(index.wrapping_mul(elem_size));

        let mut memory = None;
        let (first, len) = match array_type.array_dims.first() {
            // A flexible array member goes on to the end of its block
            Some(Some(0)) => match self.object_bounds(base) {
                Some((start, size)) if elem_size > 0 => {
                    let end = start + size as u64;
                    memory = Some(base..end);
                    (index, (end - base) as i64 / elem_size)
                }
                _ => (index, 0),
            },
            Some(Some(len)) => {
                let size = *len as u64 * elem_size as u64;
                memory = Some(base..base + size);
                (index, *len as i64)
            }
            // For a plain pointer, use the bounds of the object it points into
            _ => match self.object_bounds(base) {
                Some((start, size)) if elem_size > 0 => {
                    memory = Some(start..start + size as u64);
                    (
                        (target - start as i64).div_euclid(elem_size),
                        size as i64 / elem_size,
                    )
                }
                _ => (0, 1),
            },
        };
        if first < 0 || first > len || (first == len && !allow_end) {
            return Err(RuntimeError::BufferOverrun {
                index: first as usize,
                size: len as usize,
                memory,
                location,
            });
        }

        Ok(Place {
            addr: target as u64,
            ty,
        })
    }

    fn resolve_field(
        &self,
        object: Place,
        member: &str,
        location: SourceLocation,
    ) -> Result<Place, RuntimeError> {
        let (offset, mut ty) = self.field_info(&object.ty, member, location)?;
        if object.ty.is_const {
            ty.make_read_only();
        }
        Ok(Place {
            addr: object.addr + offset as u64,
            ty,
        })
    }

    /// Byte offset and type of a struct member.
    pub(crate) fn field_info(
        &self,
        struct_type: &Type,
        member: &str,
        location: SourceLocation,
    ) -> Result<(usize, Type), RuntimeError> {
        let name = match &struct_type.base {
            BaseType::Struct(name) if struct_type.is_struct() => name,
            _ => {
                return Err(RuntimeError::TypeError {
                    expected: "struct".to_string(),
                    got: struct_type.to_string(),
                    location,
                });
            }
        };
        let def = self.struct_defs.get(name).ok_or_else(|| {
            RuntimeError::StructNotDefined {
                name: name.clone(),
                location,
            }
        })?;

        if let Some((field, offset)) = field_offsets(def, &self.struct_defs)
            .find(|(field, _)| field.name == member)
        {
            return Ok((offset, field.field_type.clone()));
        }
        Err(RuntimeError::MissingStructField {
            struct_name: struct_label(name),
            field_name: member.to_string(),
            location,
        })
    }

    /// Evaluate a pointer that is about to be dereferenced. Returns the address
    /// and the pointee type.
    pub(crate) fn evaluate_pointer(
        &mut self,
        expr: &AstNode,
        location: SourceLocation,
    ) -> Result<(u64, Type), RuntimeError> {
        let ty = self.infer_expr_type(expr)?.decay();
        let pointee = ty
            .pointee()
            .filter(|t| t.base != BaseType::Void || t.pointer_depth > 0);
        let Some(pointee) = pointee else {
            return Err(RuntimeError::TypeError {
                expected: "typed pointer".to_string(),
                got: ty.to_string(),
                location,
            });
        };
        self.ensure_type_complete(&pointee, location)?;

        // For a stored pointer, an error can say where it is
        let (value, address) = if is_lvalue(expr) {
            let place = self.resolve_place(expr)?;
            let value = self.read_place(&place, expr, *expr.location())?;
            (value, Some(place.addr))
        } else {
            (self.evaluate_expr(expr)?, None)
        };
        match value {
            Value::Null | Value::Pointer(0) => {
                Err(RuntimeError::NullDereference { address, location })
            }
            Value::Pointer(addr) => Ok((addr, pointee)),
            other => Err(RuntimeError::TypeError {
                expected: "pointer".to_string(),
                got: Self::value_type_name(&other),
                location,
            }),
        }
    }

    // ===== Reading and writing =====

    /// Read an lvalue expression. Arrays evaluate to their address.
    pub(crate) fn read_lvalue(
        &mut self,
        expr: &AstNode,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        let place = self.resolve_place(expr)?;
        self.read_place(&place, expr, location)
    }

    pub(crate) fn read_place(
        &self,
        place: &Place,
        expr: &AstNode,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        if place.ty.is_array() || place.ty.is_function() {
            return Ok(Value::Pointer(place.addr));
        }
        match self.load(place, location)? {
            Value::Uninitialized => Err(RuntimeError::UninitializedRead {
                var: describe(expr),
                address: Some(place.addr),
                location,
            }),
            value => Ok(value),
        }
    }

    /// Convert `value` to the type of `place` and store it. Returns the stored
    /// value.
    pub(crate) fn assign(
        &mut self,
        place: &Place,
        expr: &AstNode,
        value: Value,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        if place.ty.is_read_only() {
            return Err(RuntimeError::ConstModification {
                var: describe(expr),
                location,
            });
        }
        if place.ty.is_array() || place.ty.is_function() {
            return Err(RuntimeError::TypeError {
                expected: "assignable value".to_string(),
                got: place.ty.to_string(),
                location,
            });
        }
        let value = self.coerce_value_to_type(value, &place.ty, location)?;
        self.store(place, value.clone(), location)?;
        Ok(value)
    }

    /// Read a value. Uninitialized scalars are returned as
    /// [`Value::Uninitialized`].
    pub(crate) fn load(
        &self,
        place: &Place,
        location: SourceLocation,
    ) -> Result<Value, RuntimeError> {
        if place.addr < HEAP_ADDRESS_START {
            // Without this, reading one element would copy the whole array
            let (base, var) = self.stack_var(place.addr, location)?;
            let offset = (place.addr - base) as usize;
            let defs = &self.struct_defs;
            let part =
                locate(&var.value, &var.var_type, offset, &place.ty, defs);
            if let Some(value) = part {
                return Ok(value.clone());
            }
        }
        let size = sizeof_type(&place.ty, &self.struct_defs);
        let bytes = self.read_bytes(place.addr, size, location)?;
        Ok(decode(&bytes, &place.ty, &self.struct_defs))
    }

    /// Write a value that already has the type of `place`.
    pub(crate) fn store(
        &mut self,
        place: &Place,
        value: Value,
        location: SourceLocation,
    ) -> Result<(), RuntimeError> {
        self.note_pointer_type(&value, &place.ty);

        if place.addr < HEAP_ADDRESS_START {
            let defs = Arc::clone(&self.struct_defs);
            let (base, var) = self.stack_var_mut(place.addr, location)?;
            let offset = (place.addr - base) as usize;
            if let Some(slot) = locate_mut(
                &mut var.value,
                &var.var_type,
                offset,
                &place.ty,
                &defs,
            ) {
                *slot = value;
                var.init_state = InitState::of(&var.value);
                return Ok(());
            }
        }

        let mut bytes = Vec::new();
        encode(&value, &place.ty, &self.struct_defs, &mut bytes);
        self.write_bytes(place.addr, &bytes, location)
    }

    /// Read raw bytes from one stack variable or heap block.
    pub(crate) fn read_bytes(
        &self,
        addr: u64,
        size: usize,
        location: SourceLocation,
    ) -> Result<Vec<Option<u8>>, RuntimeError> {
        // No bytes are touched, and a zero-size block contains no address
        if size == 0 {
            return Ok(Vec::new());
        }
        if addr >= HEAP_ADDRESS_START {
            return self
                .heap
                .read_range(addr, size)
                .map_err(|e| Self::map_heap_error(e, addr, location));
        }

        let (base, var) = self.stack_var(addr, location)?;
        let mut bytes = Vec::new();
        encode(&var.value, &var.var_type, &self.struct_defs, &mut bytes);
        let start = (addr - base) as usize;
        bytes
            .get(start..start + size)
            .map(<[_]>::to_vec)
            .ok_or_else(|| Self::bad_stack_access(addr, location))
    }

    /// Write raw bytes to one stack variable or heap block.
    pub(crate) fn write_bytes(
        &mut self,
        addr: u64,
        new: &[Option<u8>],
        location: SourceLocation,
    ) -> Result<(), RuntimeError> {
        if new.is_empty() {
            return Ok(());
        }
        if addr >= HEAP_ADDRESS_START {
            let block = self.heap.block_containing(addr).map(|(a, _)| a);
            if block.is_some_and(|a| self.literal_addresses.contains(&a)) {
                return Err(RuntimeError::ConstModification {
                    var: "string literal".to_string(),
                    location,
                });
            }
            return self
                .heap
                .write_range(addr, new)
                .map_err(|e| Self::map_heap_error(e, addr, location));
        }

        let defs = Arc::clone(&self.struct_defs);
        let (base, var) = self.stack_var_mut(addr, location)?;
        let mut bytes = Vec::new();
        encode(&var.value, &var.var_type, &defs, &mut bytes);
        let start = (addr - base) as usize;
        bytes
            .get_mut(start..start + new.len())
            .ok_or_else(|| Self::bad_stack_access(addr, location))?
            .copy_from_slice(new);
        var.value = decode(&bytes, &var.var_type, &defs);
        var.init_state = InitState::of(&var.value);
        Ok(())
    }

    // ===== Address lookup =====

    /// Start and size in bytes of the variable or heap block holding `addr`.
    pub(crate) fn object_bounds(&self, addr: u64) -> Option<(u64, usize)> {
        if addr >= HEAP_ADDRESS_START {
            let (start, block) = self.heap.block_containing(addr)?;
            return Some((start, block.size));
        }
        let (start, var) = self.stack_var(addr, self.current_location).ok()?;
        Some((start, sizeof_type(&var.var_type, &self.struct_defs)))
    }

    /// The live variable whose storage contains `addr`, and its base address.
    fn stack_var(
        &self,
        addr: u64,
        location: SourceLocation,
    ) -> Result<(u64, &LocalVar), RuntimeError> {
        self.stack_address_map
            .range(..=addr)
            .next_back()
            .and_then(|(&base, (depth, name))| {
                let var =
                    self.stack.frames().get(*depth)?.var_at(name, base)?;
                let size = sizeof_type(&var.var_type, &self.struct_defs);
                (addr < base + size as u64).then_some((base, var))
            })
            .ok_or_else(|| Self::bad_stack_access(addr, location))
    }

    fn stack_var_mut(
        &mut self,
        addr: u64,
        location: SourceLocation,
    ) -> Result<(u64, &mut LocalVar), RuntimeError> {
        let (base, _) = self.stack_var(addr, location)?;
        let (depth, name) = &self.stack_address_map[&base];
        self.stack
            .frame_mut(*depth)
            .and_then(|frame| frame.var_at_mut(name, base))
            .map(|var| (base, var))
            .ok_or_else(|| Self::bad_stack_access(addr, location))
    }

    fn bad_stack_access(addr: u64, location: SourceLocation) -> RuntimeError {
        RuntimeError::InvalidPointer {
            message: "out of bounds, or the variable is gone".to_string(),
            address: Some(addr),
            location,
        }
    }

    /// Remember what a heap block holds so the heap pane can show typed values.
    pub(crate) fn note_pointer_type(&mut self, value: &Value, ty: &Type) {
        let Value::Pointer(addr) = value else {
            return;
        };
        let Some(pointee) = ty.pointee() else {
            return;
        };
        let is_void =
            pointee.base == BaseType::Void && pointee.pointer_depth == 0;
        if !is_void
            && self.heap.allocations().contains_key(addr)
            && self.pointer_types.get(addr) != Some(&pointee)
        {
            Arc::make_mut(&mut self.pointer_types).insert(*addr, pointee);
        }
    }
}

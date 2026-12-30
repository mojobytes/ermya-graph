// SPDX-License-Identifier: MIT

use std::collections::HashMap;

use ermya_graph::{EdgeId, NodeId, PatternMatch, gql::ffi_ast};

use crate::{
    Status,
    property::{ByteView, PropertyView, read_slice, to_properties, utf8},
};

#[repr(C)]
struct BindingView {
    name: ByteView,
    label: ByteView,
    properties: *const PropertyView,
    count: usize,
    id: u64,
    source: u64,
    target: u64,
    edge: u8,
}

#[repr(C)]
pub struct BindingsView {
    values: *const BindingView,
    count: usize,
}

impl BindingsView {
    /// All input buffers must remain live and readable for this call.
    pub(super) unsafe fn read(self) -> Result<PatternMatch, Status> {
        // SAFETY: The export guarantees readable nested buffers and alignment.
        let bindings = unsafe { read_slice(self.values, self.count)? };
        let mut nodes = HashMap::new();
        let mut edges = HashMap::new();
        for binding in bindings {
            // SAFETY: The export guarantees readable string and property buffers.
            let (name, label, properties) = unsafe {
                (
                    utf8(binding.name.bytes()?)?.to_owned(),
                    utf8(binding.label.bytes()?)?,
                    to_properties(read_slice(binding.properties, binding.count)?)?,
                )
            };
            let duplicate = match binding.edge {
                0 => nodes
                    .insert(
                        name,
                        ffi_ast::node_snapshot(NodeId::from_raw(binding.id), label, properties),
                    )
                    .is_some(),
                1 => edges
                    .insert(
                        name,
                        ffi_ast::edge_snapshot(
                            EdgeId::from_raw(binding.id),
                            label,
                            NodeId::from_raw(binding.source),
                            NodeId::from_raw(binding.target),
                            properties,
                        ),
                    )
                    .is_some(),
                _ => return Err(Status::InvalidArgument),
            };
            if duplicate {
                return Err(Status::InvalidArgument);
            }
        }
        Ok(ffi_ast::pattern_match(nodes, edges))
    }
}

// SPDX-License-Identifier: MIT

use ermya_graph::{Direction, GraphAccess, PatternBuilder, PatternMatch};

use crate::{
    GraphHandle, Status,
    entities::{entity_error, receive_output, send_properties},
    graph_access::{self, AccessCallback},
    property::{ByteView, PropertyView, read_slice, utf8},
};

#[repr(C)]
struct Operation {
    text: ByteView,
    value: PropertyView,
    kind: u8,
    direction: u8,
}

#[repr(C)]
pub struct PatternInput {
    operations: *const Operation,
    operation_count: usize,
    projection: *const ByteView,
    projection_count: usize,
    has_projection: u8,
}

type BoundNodeReceiver = extern "C" fn(ByteView, u64, ByteView, *const PropertyView, usize) -> u32;
type BoundEdgeReceiver =
    extern "C" fn(ByteView, u64, u64, u64, ByteView, *const PropertyView, usize) -> u32;
type MatchReceiver = extern "C" fn() -> u32;

struct Matches<'a> {
    rows: Vec<PatternMatch>,
    nodes: Vec<&'a str>,
    edges: Vec<&'a str>,
}

/// # Safety
/// The handle, input arrays, nested buffers, and receivers must stay valid for
/// the call. A receiver must copy anything it needs before returning.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_match_pattern(
    graph: *const GraphHandle,
    input: PatternInput,
    node: Option<BoundNodeReceiver>,
    edge: Option<BoundEdgeReceiver>,
    end_match: Option<MatchReceiver>,
) -> Status {
    crate::error_details::clear();
    let (Some(node), Some(edge), Some(end_match)) = (node, edge, end_match) else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export guarantees the nested input and receiver lifetimes.
    unsafe {
        receive_output(
            graph,
            |graph| execute(graph, &input),
            |matches| send_matches(matches, node, edge, end_match),
        )
    }
}

/// # Safety
/// Keep the input and nested buffers live and keep callbacks synchronous.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_access_match_pattern(
    access: Option<AccessCallback>,
    input: PatternInput,
    node: Option<BoundNodeReceiver>,
    edge: Option<BoundEdgeReceiver>,
    end_match: Option<MatchReceiver>,
) -> Status {
    crate::error_details::clear();
    let (Some(node), Some(edge), Some(end_match)) = (node, edge, end_match) else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export guarantees readable input buffers and callback scope.
    graph_access::receive(
        access,
        |graph| unsafe { execute(graph, &input) },
        |matches| send_matches(matches, node, edge, end_match),
    )
}

unsafe fn execute<'a>(
    graph: &dyn GraphAccess,
    input: &'a PatternInput,
) -> Result<Matches<'a>, Status> {
    let mut builder = PatternBuilder::new(graph);
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    // SAFETY: The export guarantees the nested input lifetimes and alignment.
    let operations = unsafe { read_slice(input.operations, input.operation_count)? };
    for operation in operations {
        let text = utf8(unsafe { operation.text.bytes()? })?;
        builder = match operation.kind {
            1 => {
                nodes.push(text);
                builder.node(text)
            }
            2 => builder.edge(direction(operation.direction)?),
            3 => {
                edges.push(text);
                builder.edge_var(text, direction(operation.direction)?)
            }
            4 => builder.label(text),
            5 => builder.where_prop(text, unsafe { operation.value.decode()? }),
            6 => builder.where_edge_prop(text, unsafe { operation.value.decode()? }),
            _ => return Err(Status::InvalidArgument),
        };
    }
    match input.has_projection {
        0 => {}
        1 => {
            let projection = unsafe { read_slice(input.projection, input.projection_count)? };
            let keys = projection
                .iter()
                .map(|key| Ok(utf8(unsafe { key.bytes()? })?.to_owned()))
                .collect::<Result<Vec<_>, Status>>()?;
            builder = builder.project(keys);
        }
        _ => return Err(Status::InvalidArgument),
    }
    let rows = builder
        .execute()
        .and_then(Iterator::collect)
        .map_err(entity_error)?;
    Ok(Matches { rows, nodes, edges })
}

fn direction(value: u8) -> Result<Direction, Status> {
    match value {
        0 => Ok(Direction::Both),
        1 => Ok(Direction::Outgoing),
        2 => Ok(Direction::Incoming),
        _ => Err(Status::InvalidArgument),
    }
}

fn send_matches(
    matches: Matches<'_>,
    receive_node: BoundNodeReceiver,
    receive_edge: BoundEdgeReceiver,
    end_match: MatchReceiver,
) -> u32 {
    for row in matches.rows {
        for &name in &matches.nodes {
            let node = row.get_node(name).expect("validated node binding");
            let name = ByteView::from_bytes(name.as_bytes());
            let status =
                send_properties(node.label(), node.properties(), |label, properties, len| {
                    receive_node(name, node.id().as_u64(), label, properties, len)
                });
            if status != 0 {
                return status;
            }
        }
        for &name in &matches.edges {
            let edge = row.get_edge(name).expect("validated edge binding");
            let name = ByteView::from_bytes(name.as_bytes());
            let status =
                send_properties(edge.label(), edge.properties(), |label, properties, len| {
                    receive_edge(
                        name,
                        edge.id().as_u64(),
                        edge.source().as_u64(),
                        edge.target().as_u64(),
                        label,
                        properties,
                        len,
                    )
                });
            if status != 0 {
                return status;
            }
        }
        let status = end_match();
        if status != 0 {
            return status;
        }
    }
    0
}

//! Deterministic directed-cycle algorithms over integer vertex identifiers.
//!
//! Every search keeps its own work stack or queue, so long dependency chains cannot overflow the
//! thread stack.

mod johnson_cycles;
mod shortest_cycles;
mod tarjan_scc;

use std::collections::{BTreeMap, BTreeSet};

pub(super) use johnson_cycles::johnson_cycles;
pub(super) use shortest_cycles::shortest_cycles;

pub(super) type Adjacency = BTreeMap<usize, BTreeSet<usize>>;

/// Lists every endpoint as a vertex and removes self-loops, which never form a reportable cycle.
fn without_self_loops(adjacency: &Adjacency) -> Adjacency {
    let vertices = adjacency
        .iter()
        .flat_map(|(source, targets)| std::iter::once(*source).chain(targets.iter().copied()))
        .collect::<BTreeSet<_>>();

    vertices
        .into_iter()
        .map(|vertex| {
            let neighbours = adjacency
                .get(&vertex)
                .into_iter()
                .flatten()
                .copied()
                .filter(|neighbour| *neighbour != vertex)
                .collect();
            (vertex, neighbours)
        })
        .collect()
}

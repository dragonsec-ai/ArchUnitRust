use std::collections::{BTreeMap, BTreeSet};

use super::{Adjacency, tarjan_scc::tarjan_scc, without_self_loops};

/// Lists, for every vertex on a directed cycle, one shortest cycle through it.
///
/// Each strongly connected component is searched breadth-first from its vertices in ascending
/// order, visiting neighbours in ascending order. Self-loops are ignored. Every cycle starts at
/// its smallest vertex, a cycle shared by several vertices is listed once, and the list is
/// ordered by length, then by vertices.
///
/// The number of elementary cycles can grow exponentially with the size of a tangle, so listing
/// all of them can take very long and buries the few dependencies that cause them. These cycles
/// stay few, at most one per vertex, and still pass through every vertex that lies on a cycle.
pub(crate) fn shortest_cycles(adjacency: &Adjacency) -> Vec<Vec<usize>> {
    let adjacency = without_self_loops(adjacency);
    let mut cycles = BTreeSet::new();

    for component in tarjan_scc(&adjacency, adjacency.keys().copied()) {
        if component.len() > 1 {
            cycles.extend(ComponentSearch::new(&adjacency, component).shortest_cycles());
        }
    }

    let mut cycles = cycles.into_iter().collect::<Vec<_>>();
    cycles.sort_by_key(Vec::len);
    cycles
}

/// The breadth-first searches inside one strongly connected component.
///
/// Vertices are numbered by their position in the sorted component, so positions keep the order
/// of the original vertices.
struct ComponentSearch {
    vertices: Vec<usize>,
    successors: Vec<Vec<usize>>,
    predecessor_counts: Vec<usize>,
    reached_from: Vec<usize>,
    previous: Vec<usize>,
    queue: Vec<usize>,
}

impl ComponentSearch {
    fn new(adjacency: &Adjacency, vertices: Vec<usize>) -> Self {
        let positions = vertices
            .iter()
            .enumerate()
            .map(|(position, vertex)| (*vertex, position))
            .collect::<BTreeMap<_, _>>();
        let successors = vertices
            .iter()
            .map(|vertex| {
                adjacency
                    .get(vertex)
                    .into_iter()
                    .flatten()
                    .filter_map(|neighbour| positions.get(neighbour).copied())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let mut predecessor_counts = vec![0; vertices.len()];
        for target in successors.iter().flatten() {
            predecessor_counts[*target] += 1;
        }
        let count = vertices.len();

        Self {
            vertices,
            successors,
            predecessor_counts,
            reached_from: vec![usize::MAX; count],
            previous: vec![0; count],
            queue: Vec::with_capacity(count),
        }
    }

    fn shortest_cycles(mut self) -> Vec<Vec<usize>> {
        let mut covered = vec![false; self.vertices.len()];
        let mut cycles = Vec::new();

        for start in 0..self.vertices.len() {
            if covered[start] {
                continue;
            }
            if let Some(cycle) = self.shortest_cycle_through(start) {
                self.cover_vertices_sharing_every_cycle(&cycle, &mut covered);
                cycles.push(self.original_vertices(cycle));
            }
        }
        cycles
    }

    /// Returns the shortest path from `start` back to `start`, beginning with `start`.
    fn shortest_cycle_through(&mut self, start: usize) -> Option<Vec<usize>> {
        self.queue.clear();
        self.queue.push(start);
        self.reached_from[start] = start;
        let mut head = 0;

        while let Some(vertex) = self.queue.get(head).copied() {
            head += 1;
            for &next in &self.successors[vertex] {
                if next == start {
                    return Some(self.path_back(start, vertex));
                }
                if self.reached_from[next] != start {
                    self.reached_from[next] = start;
                    self.previous[next] = vertex;
                    self.queue.push(next);
                }
            }
        }
        None
    }

    /// Follows the search tree from `last` back to `start` and returns the path from `start`.
    fn path_back(&self, start: usize, last: usize) -> Vec<usize> {
        let mut path = vec![last];
        let mut vertex = last;
        while vertex != start {
            vertex = self.previous[vertex];
            path.push(vertex);
        }
        path.reverse();
        path
    }

    /// Marks the vertices that lie on exactly the same cycles as the first vertex of `cycle`.
    ///
    /// When a vertex has one successor in the component and that successor has one predecessor,
    /// every cycle through either of them uses the dependency between them. A chain of such
    /// dependencies, as in a long ring of modules, therefore shares one shortest cycle, and its
    /// other vertices need no search of their own.
    fn cover_vertices_sharing_every_cycle(&self, cycle: &[usize], covered: &mut [bool]) {
        let is_forced = |source: usize, target: usize| {
            self.successors[source].len() == 1 && self.predecessor_counts[target] == 1
        };

        for pair in cycle.windows(2) {
            if !is_forced(pair[0], pair[1]) {
                break;
            }
            covered[pair[1]] = true;
        }

        let Some((&start, rest)) = cycle.split_first() else {
            return;
        };
        let mut target = start;
        for &source in rest.iter().rev() {
            if !is_forced(source, target) {
                break;
            }
            covered[source] = true;
            target = source;
        }
    }

    /// Maps a cycle of positions back to original vertices, starting at its smallest vertex.
    fn original_vertices(&self, mut cycle: Vec<usize>) -> Vec<usize> {
        if let Some(first) = (0..cycle.len()).min_by_key(|index| cycle[*index]) {
            cycle.rotate_left(first);
        }
        cycle
            .into_iter()
            .map(|position| self.vertices[position])
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::shortest_cycles;
    use crate::common::projection::cycles::johnson_cycles;

    type Adjacency = BTreeMap<usize, BTreeSet<usize>>;

    fn graph(edges: &[(usize, usize)]) -> Adjacency {
        let mut adjacency = Adjacency::new();
        for (source, target) in edges.iter().copied() {
            adjacency.entry(source).or_default().insert(target);
            adjacency.entry(target).or_default();
        }
        adjacency
    }

    #[test]
    fn finds_no_cycle_without_a_strongly_connected_pair() {
        assert!(shortest_cycles(&graph(&[])).is_empty());
        assert!(shortest_cycles(&graph(&[(0, 1), (1, 2)])).is_empty());
        assert!(shortest_cycles(&graph(&[(0, 1), (2, 3)])).is_empty());
        assert!(shortest_cycles(&graph(&[(0, 0)])).is_empty());
    }

    #[test]
    fn lists_the_shortest_cycle_through_each_vertex_once_shortest_first() {
        let adjacency = graph(&[
            (1, 2),
            (1, 5),
            (2, 3),
            (3, 1),
            (3, 2),
            (3, 4),
            (3, 6),
            (4, 5),
            (5, 2),
            (6, 4),
            (7, 1),
        ]);

        assert_eq!(
            shortest_cycles(&adjacency),
            [
                vec![2, 3],
                vec![1, 2, 3],
                vec![1, 5, 2, 3],
                vec![2, 3, 4, 5],
                vec![2, 3, 6, 4, 5],
            ]
        );
    }

    #[test]
    fn stays_small_where_the_number_of_elementary_cycles_explodes() {
        let modules = 1..=12;
        let mut edges = modules
            .clone()
            .flat_map(|module| [(0, module), (module, 0)])
            .collect::<Vec<_>>();
        for source in modules.clone() {
            edges.extend(modules.clone().map(|target| (source, target)));
        }

        let cycles = shortest_cycles(&graph(&edges));

        assert_eq!(
            cycles,
            modules.map(|module| vec![0, module]).collect::<Vec<_>>()
        );
    }

    #[test]
    fn separates_independent_tangles() {
        let adjacency = graph(&[(0, 1), (1, 0), (2, 3), (3, 4), (4, 2)]);

        assert_eq!(shortest_cycles(&adjacency), [vec![0, 1], vec![2, 3, 4]]);
    }

    #[test]
    fn a_shortcut_shortens_the_cycle_only_for_the_modules_it_bypasses() {
        let adjacency = graph(&[(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 0), (3, 0)]);

        assert_eq!(
            shortest_cycles(&adjacency),
            [vec![0, 1, 2, 3], vec![0, 1, 2, 3, 4, 5]]
        );
    }

    #[test]
    fn finds_a_ring_of_twenty_thousand_modules_without_recursion() {
        let length = 20_000;
        let edges = (0..length)
            .map(|vertex| (vertex, (vertex + 1) % length))
            .collect::<Vec<_>>();

        let cycles = shortest_cycles(&graph(&edges));

        assert_eq!(cycles, [(0..length).collect::<Vec<_>>()]);
    }

    #[test]
    fn matches_the_shortest_elementary_cycles_for_every_four_vertex_graph() {
        let directed_pairs = (0..4)
            .flat_map(|source| {
                (0..4)
                    .filter(move |target| *target != source)
                    .map(move |target| (source, target))
            })
            .collect::<Vec<_>>();

        for mask in 0..(1_u16 << directed_pairs.len()) {
            let edges = directed_pairs
                .iter()
                .copied()
                .enumerate()
                .filter(|(bit, _)| mask & (1_u16 << bit) != 0)
                .map(|(_, pair)| pair)
                .collect::<Vec<_>>();
            let adjacency = graph(&edges);
            let all = johnson_cycles(&adjacency);
            let listed = shortest_cycles(&adjacency);

            assert!(
                listed.iter().all(|cycle| all.contains(cycle)),
                "{mask:#05x}"
            );
            assert!(
                listed
                    .windows(2)
                    .all(|pair| (pair[0].len(), &pair[0]) < (pair[1].len(), &pair[1])),
                "{mask:#05x}"
            );
            for vertex in all.iter().flatten().collect::<BTreeSet<_>>() {
                let shortest = |cycles: &[Vec<usize>]| {
                    cycles
                        .iter()
                        .filter(|cycle| cycle.contains(vertex))
                        .map(Vec::len)
                        .min()
                };
                assert_eq!(shortest(&listed), shortest(&all), "{mask:#05x} {vertex}");
            }
        }
    }
}

use std::collections::{BTreeMap, BTreeSet};

use super::{
    CargoProject, DependencyLocation, Edge, ExtractionDiagnostic, ExtractionDiagnosticKind, Graph,
    IncompleteDependencyAnalysis, SourceOptions, enumerate_source_files,
    extract_dependencies::{
        BlockingDiagnosticsBySource, SourceDependencies, extract_dependencies_from_sources,
    },
};
use crate::common::{ArchUnitError, TechnicalError};

/// A deterministic dependency graph together with non-fatal extraction diagnostics.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct GraphExtraction {
    graph: Graph,
    diagnostics: Vec<ExtractionDiagnostic>,
    path_blockers: BlockingDiagnosticsBySource,
    module_facades: ModuleFacades,
}

impl GraphExtraction {
    fn new(
        graph: Graph,
        diagnostics: Vec<ExtractionDiagnostic>,
        path_blockers: BlockingDiagnosticsBySource,
        module_facades: ModuleFacades,
    ) -> Self {
        Self {
            graph,
            diagnostics,
            path_blockers,
            module_facades,
        }
    }

    /// Returns the fully classified, merged dependency graph.
    #[must_use]
    pub const fn graph(&self) -> &Graph {
        &self.graph
    }

    /// Returns non-fatal parse and resolution diagnostics in deterministic order.
    #[must_use]
    pub fn diagnostics(&self) -> &[ExtractionDiagnostic] {
        &self.diagnostics
    }

    /// Consumes the extraction result and returns its graph.
    #[must_use]
    pub fn into_graph(self) -> Graph {
        self.graph
    }

    /// Returns where the graph's modules declare a child or re-export a name from a submodule.
    pub(crate) const fn module_facades(&self) -> &ModuleFacades {
        &self.module_facades
    }

    pub(crate) fn require_complete_for(
        &self,
        includes_source: impl Fn(&str) -> bool,
    ) -> Result<(), ArchUnitError> {
        let selected_path_blockers = self
            .path_blockers
            .iter()
            .filter(|(source, _)| includes_source(source))
            .flat_map(|(_, diagnostics)| diagnostics)
            .collect::<BTreeSet<_>>();
        let blocking = self
            .diagnostics()
            .iter()
            .filter(|diagnostic| {
                selected_path_blockers.contains(diagnostic)
                    || !diagnostic.is_in_unreached_file()
                        && match diagnostic.kind() {
                            ExtractionDiagnosticKind::ReadFile
                            | ExtractionDiagnosticKind::ParseFile
                            | ExtractionDiagnosticKind::MissingModule
                            | ExtractionDiagnosticKind::ModuleCycle
                            | ExtractionDiagnosticKind::InvalidPathAttribute => {
                                includes_source(diagnostic.source())
                            }
                            ExtractionDiagnosticKind::AmbiguousModule => {
                                includes_source(diagnostic.source())
                                    || diagnostic
                                        .candidates()
                                        .iter()
                                        .any(|candidate| includes_source(candidate))
                            }
                            ExtractionDiagnosticKind::AmbiguousReference
                            | ExtractionDiagnosticKind::UnknownReference
                            | ExtractionDiagnosticKind::UnreachedFile => false,
                        }
            })
            .cloned()
            .collect::<Vec<_>>();
        if blocking.is_empty() {
            return Ok(());
        }

        Err(TechnicalError::with_source(
            "could not verify the dependency rule",
            IncompleteDependencyAnalysis::new(blocking),
        )
        .into())
    }
}

/// The locations of the `mod` declarations and of the `pub use` re-exports of names from
/// submodules in a graph, by source and target file. Together they make up the facades of modules,
/// which cycle rules can ignore.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ModuleFacades(BTreeMap<String, BTreeMap<String, BTreeSet<DependencyLocation>>>);

impl ModuleFacades {
    pub(crate) fn insert(&mut self, edge: &Edge, location: DependencyLocation) {
        self.0
            .entry(edge.source.clone())
            .or_default()
            .entry(edge.target.clone())
            .or_default()
            .insert(location);
    }

    /// Returns whether `location` of the edge from `source` to `target` belongs to a facade.
    pub(crate) fn contains(
        &self,
        source: &str,
        target: &str,
        location: &DependencyLocation,
    ) -> bool {
        self.0
            .get(source)
            .and_then(|targets| targets.get(target))
            .is_some_and(|locations| locations.contains(location))
    }
}

/// Extracts one deterministic graph from the selected Cargo project targets.
///
/// Every discovered Rust source receives a marker self-edge, apart from a file that production
/// targets compile only for tests while test code is left out. Classified dependency references
/// become internal or external edges, while ambiguous and unknown references remain diagnostics.
/// Parallel endpoint pairs are merged by [`Graph`].
pub(crate) fn extract_graph_uncached(
    project: &CargoProject,
    options: SourceOptions,
) -> Result<GraphExtraction, ArchUnitError> {
    let sources = enumerate_source_files(project, options)?;
    let SourceDependencies {
        dependencies,
        path_blockers,
        test_files,
        module_facades: facade_references,
    } = extract_dependencies_from_sources(project, options, &sources);
    let mut edges = sources
        .iter()
        .filter(|source| !test_files.contains(source.identifier()))
        .map(|source| Edge::self_edge(source.identifier()))
        .collect::<Vec<_>>();

    let mut module_facades = ModuleFacades::default();
    for reference in dependencies.references() {
        let Some(target) = reference.target() else {
            continue;
        };
        let mut location = DependencyLocation::new(
            reference.line(),
            reference.column(),
            reference.kind(),
            reference.written(),
        );
        if let Some(path) = reference.external_path() {
            location = location.with_external_path(path);
        }
        let edge = Edge::new(
            reference.source(),
            target.as_str(),
            target.is_external(),
            [reference.kind()],
        );
        if !edge.is_self_edge() && facade_references.contains(reference) {
            module_facades.insert(&edge, location.clone());
        }
        edges.push(edge.with_locations([location]));
    }

    Ok(GraphExtraction::new(
        Graph::from_edges(edges),
        dependencies.diagnostics().to_vec(),
        path_blockers,
        module_facades,
    ))
}

use std::collections::BTreeSet;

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
}

impl GraphExtraction {
    fn new(
        graph: Graph,
        diagnostics: Vec<ExtractionDiagnostic>,
        path_blockers: BlockingDiagnosticsBySource,
    ) -> Self {
        Self {
            graph,
            diagnostics,
            path_blockers,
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
    } = extract_dependencies_from_sources(project, options, &sources);
    let mut edges = sources
        .iter()
        .filter(|source| !test_files.contains(source.identifier()))
        .map(|source| Edge::self_edge(source.identifier()))
        .collect::<Vec<_>>();

    edges.extend(dependencies.references().iter().filter_map(|reference| {
        reference.target().map(|target| {
            let mut location = DependencyLocation::new(
                reference.line(),
                reference.column(),
                reference.kind(),
                reference.written(),
            );
            if let Some(path) = reference.external_path() {
                location = location.with_external_path(path);
            }
            Edge::new(
                reference.source(),
                target.as_str(),
                target.is_external(),
                [reference.kind()],
            )
            .with_locations([location])
        })
    }));

    Ok(GraphExtraction::new(
        Graph::from_edges(edges),
        dependencies.diagnostics().to_vec(),
        path_blockers,
    ))
}

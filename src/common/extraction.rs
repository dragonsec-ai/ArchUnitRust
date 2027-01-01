mod cargo_project;
mod dependency;
mod dependency_location;
mod edge;
mod enumerate_source_files;
mod extract_dependencies;
mod extract_graph;
mod graph;
mod graph_cache;
mod identifier;
mod ignore_directive;
mod import_kind;
mod incomplete_dependency_analysis;
mod locate_project;
mod module_tree;
mod project_locator;
mod reference_visitor;
mod source_exclusions;
mod source_file;
mod source_options;
mod test_code;
mod use_tree;

pub use cargo_project::{CargoProject, CargoTarget, CargoTargetKind};
pub use dependency::{
    DependencyExtraction, DependencyReference, DependencyTarget, ExtractionDiagnostic,
    ExtractionDiagnosticKind,
};
pub use dependency_location::DependencyLocation;
pub use edge::Edge;
pub use enumerate_source_files::{DEFAULT_EXCLUDED_DIRECTORIES, enumerate_source_files};
pub use extract_dependencies::extract_dependencies;
pub use extract_graph::GraphExtraction;
pub(crate) use extract_graph::ModuleFacades;
pub use graph::Graph;
pub use graph_cache::{clear_graph_cache, extract_graph, extract_graph_with_options};
pub(crate) use identifier::normalize_identifier;
pub use import_kind::{ImportKind, ImportKindSet};
pub use incomplete_dependency_analysis::IncompleteDependencyAnalysis;
pub use locate_project::{locate_project, locate_project_from};
pub use project_locator::ProjectLocator;
pub use source_file::SourceFile;
pub use source_options::SourceOptions;

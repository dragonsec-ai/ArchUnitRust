use std::slice;

use super::ImportKind;
use super::ignore_directive::DeclarationSpan;

/// The category of a non-fatal source extraction diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum ExtractionDiagnosticKind {
    /// A source file could not be read.
    ReadFile,
    /// `syn` could not parse a source file.
    ParseFile,
    /// An outlined module declaration had no matching source file.
    MissingModule,
    /// Both supported outlined module layouts matched one declaration, or two declarations that
    /// do not depend on `cfg` named different files for one module.
    AmbiguousModule,
    /// Following module declarations would revisit a file in the same module ancestry.
    ModuleCycle,
    /// A `#[path]` attribute was not a literal string.
    InvalidPathAttribute,
    /// A qualified path matched more than one viable internal or Cargo-visible target.
    AmbiguousReference,
    /// A path's first segment matched neither an internal module nor Cargo's external prelude.
    UnknownReference,
    /// No `mod` declaration reached a source file, so it was read as the module its location
    /// names, or not read when no module can be named. The detail says which.
    UnreachedFile,
}

impl ExtractionDiagnosticKind {
    /// Returns the stable report spelling for this diagnostic category.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReadFile => "read-file",
            Self::ParseFile => "parse-file",
            Self::MissingModule => "missing-module",
            Self::AmbiguousModule => "ambiguous-module",
            Self::ModuleCycle => "module-cycle",
            Self::InvalidPathAttribute => "invalid-path-attribute",
            Self::AmbiguousReference => "ambiguous-reference",
            Self::UnknownReference => "unknown-reference",
            Self::UnreachedFile => "unreached-file",
        }
    }
}

/// The classified destination of one extracted Rust dependency reference.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum DependencyTarget {
    /// A normalized workspace-relative Rust source file.
    Internal(String),
    /// A Cargo-visible crate name, including dependency renames.
    External(String),
}

impl DependencyTarget {
    /// Returns the internal file or external Cargo-visible crate name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Internal(target) | Self::External(target) => target,
        }
    }

    /// Returns whether this target is outside the analyzed workspace.
    #[must_use]
    pub const fn is_external(&self) -> bool {
        matches!(self, Self::External(_))
    }
}

/// One non-fatal limitation encountered while extracting Rust dependencies.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub struct ExtractionDiagnostic {
    source: String,
    line: Option<usize>,
    kind: ExtractionDiagnosticKind,
    subject: Option<String>,
    candidates: Vec<String>,
    detail: Option<String>,
    /// Whether the diagnostic is about a file that no `mod` declaration reaches, which never
    /// keeps a rule from being checked.
    unreached: bool,
}

impl ExtractionDiagnostic {
    pub(crate) fn new(
        source: impl Into<String>,
        line: Option<usize>,
        kind: ExtractionDiagnosticKind,
        subject: Option<String>,
        mut candidates: Vec<String>,
        detail: Option<String>,
    ) -> Self {
        candidates.sort();
        candidates.dedup();
        Self {
            source: source.into(),
            line,
            kind,
            subject,
            candidates,
            detail,
            unreached: kind == ExtractionDiagnosticKind::UnreachedFile,
        }
    }

    /// Marks a diagnostic about a file that no `mod` declaration reaches, which never keeps a
    /// rule from being checked.
    pub(crate) fn in_unreached_file(mut self) -> Self {
        self.unreached = true;
        self
    }

    /// Returns whether the diagnostic is about a file that no `mod` declaration reaches.
    pub(crate) const fn is_in_unreached_file(&self) -> bool {
        self.unreached
    }

    /// Returns the normalized file identifier where extraction was limited.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Returns the one-based source line when syntax identified one.
    #[must_use]
    pub const fn line(&self) -> Option<usize> {
        self.line
    }

    /// Returns this diagnostic's stable category.
    #[must_use]
    pub const fn kind(&self) -> ExtractionDiagnosticKind {
        self.kind
    }

    /// Returns the module or path involved, when one exists.
    #[must_use]
    pub fn subject(&self) -> Option<&str> {
        self.subject.as_deref()
    }

    /// Returns every viable target for an ambiguity in deterministic order.
    #[must_use]
    pub fn candidates(&self) -> &[String] {
        &self.candidates
    }

    /// Returns parser or I/O detail intended for extraction reports.
    #[must_use]
    pub fn detail(&self) -> Option<&str> {
        self.detail.as_deref()
    }
}

/// One dependency syntax occurrence extracted from a Rust source file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub struct DependencyReference {
    source: String,
    referenced_path: String,
    target: Option<DependencyTarget>,
    kind: ImportKind,
    line: usize,
    column: usize,
    written: String,
    external_path: Option<String>,
}

impl DependencyReference {
    pub(crate) fn new(
        source: impl Into<String>,
        referenced_path: impl Into<String>,
        target: Option<DependencyTarget>,
        kind: ImportKind,
        line: usize,
        column: usize,
    ) -> Self {
        let referenced_path = referenced_path.into();
        Self {
            source: source.into(),
            written: referenced_path.clone(),
            referenced_path,
            target,
            kind,
            line,
            column,
            external_path: None,
        }
    }

    /// Replaces the text printed for this reference, which defaults to the referenced path.
    pub(crate) fn with_written(mut self, written: impl Into<String>) -> Self {
        self.written = written.into();
        self
    }

    /// Records the path that the reference names in its external crate.
    pub(crate) fn with_external_path(mut self, path: impl Into<String>) -> Self {
        self.external_path = Some(path.into());
        self
    }

    /// Returns the normalized workspace-relative file containing the syntax.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Returns the Rust path before Cargo-aware external classification.
    #[must_use]
    pub fn referenced_path(&self) -> &str {
        &self.referenced_path
    }

    /// Returns the classified destination, or `None` when a diagnostic prevented classification.
    #[must_use]
    pub const fn target(&self) -> Option<&DependencyTarget> {
        self.target.as_ref()
    }

    /// Returns the resolved workspace file when the target is internal.
    #[must_use]
    pub fn internal_target(&self) -> Option<&str> {
        match &self.target {
            Some(DependencyTarget::Internal(target)) => Some(target),
            Some(DependencyTarget::External(_)) | None => None,
        }
    }

    /// Returns the Cargo-visible crate name when the target is external.
    #[must_use]
    pub fn external_target(&self) -> Option<&str> {
        match &self.target {
            Some(DependencyTarget::External(target)) => Some(target),
            Some(DependencyTarget::Internal(_)) | None => None,
        }
    }

    /// Returns the path that the reference names in its external crate, from the crate's
    /// Cargo-visible name on, when the target is external.
    ///
    /// Imports are followed, so `fs::read_to_string` after `use std::fs;` names
    /// `std::fs::read_to_string`. When imports for different `cfg`s lead to different paths, only
    /// the part they share is kept, such as `std::os`.
    #[must_use]
    pub fn external_path(&self) -> Option<&str> {
        self.external_path.as_deref()
    }

    /// Returns the Rust syntax category that produced the reference.
    #[must_use]
    pub const fn kind(&self) -> ImportKind {
        self.kind
    }

    /// Returns the one-based source line of the dependency syntax.
    #[must_use]
    pub const fn line(&self) -> usize {
        self.line
    }

    /// Returns the one-based column, counted in characters, at which the dependency syntax starts.
    #[must_use]
    pub const fn column(&self) -> usize {
        self.column
    }

    /// Returns the dependency as written in source, such as `pub(crate) use tokio::sync::*`,
    /// `use crate::db::Pool as P` or `$crate::audit::record`.
    ///
    /// Unlike [`Self::referenced_path`], it keeps visibility, globs, renames and `$crate`, so it
    /// can be found with a text search. Paths keep their segments without generic arguments.
    #[must_use]
    pub fn written(&self) -> &str {
        &self.written
    }
}

/// The deterministic result of Rust dependency extraction before graph-edge merging.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DependencyExtraction {
    references: Vec<DependencyReference>,
    diagnostics: Vec<ExtractionDiagnostic>,
}

impl DependencyExtraction {
    pub(crate) fn new(
        mut references: Vec<DependencyReference>,
        mut diagnostics: Vec<ExtractionDiagnostic>,
    ) -> Self {
        references.sort();
        references.dedup();
        diagnostics.sort();
        diagnostics.dedup();
        Self {
            references,
            diagnostics,
        }
    }

    /// Returns extracted dependency syntax in deterministic order.
    #[must_use]
    pub fn references(&self) -> &[DependencyReference] {
        &self.references
    }

    /// Returns non-fatal extraction diagnostics in deterministic order.
    #[must_use]
    pub fn diagnostics(&self) -> &[ExtractionDiagnostic] {
        &self.diagnostics
    }

    /// Iterates over extracted dependency references.
    pub fn iter(&self) -> slice::Iter<'_, DependencyReference> {
        self.references.iter()
    }
}

/// Where a reference was written, which limits how its first segment may resolve.
///
/// The variants are ordered from the most to the least reliable context.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ReferenceOrigin {
    /// Syntax that `syn` parsed as part of the source file.
    #[default]
    Source,
    /// Code read from macro or attribute arguments. A relative path resolves only from the module
    /// that contains it, never through the crate-root fallback.
    MacroInput,
    /// A `macro_rules!` transcriber. Its relative paths resolve wherever the macro is called, so
    /// only `crate::` and `$crate::` paths and Cargo dependency names are resolved.
    MacroTemplate,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct LogicalModule {
    pub package: String,
    pub dependency_scope: super::cargo_project::CargoDependencyScope,
    pub target: String,
    pub segments: Vec<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct RawReference {
    pub source: String,
    pub module: LogicalModule,
    pub segments: Vec<String>,
    pub leading_colon: bool,
    pub kind: ImportKind,
    pub line: usize,
    pub column: usize,
    pub binding: Option<String>,
    pub declaration: Option<DeclarationSpan>,
    pub ignored: bool,
    pub origin: ReferenceOrigin,
    /// The reference as written, such as `pub(crate) use tokio::sync::*`.
    pub written: String,
}

impl RawReference {
    pub fn rendered_path(&self) -> String {
        let path = self.segments.join("::");
        if self.leading_colon {
            format!("::{path}")
        } else {
            path
        }
    }
}

/// The module of the workspace that a path leads to.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct InternalResolution {
    /// The file of the module.
    pub source: String,
    /// The module, in the crate where the path was resolved.
    pub module: LogicalModule,
    /// The segments of the path after the module, such as the name of an item.
    pub tail: Vec<String>,
}

impl InternalResolution {
    /// Returns whether the path goes on after the module.
    pub fn has_tail(&self) -> bool {
        !self.tail.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DependencyExtraction, DependencyReference, DependencyTarget, ExtractionDiagnostic,
        ExtractionDiagnosticKind,
    };
    use crate::common::ImportKind;

    #[test]
    fn extraction_results_sort_and_deduplicate_data() {
        let reference = DependencyReference::new(
            "src/lib.rs",
            "crate::api::Handler",
            Some(DependencyTarget::Internal("src/api.rs".to_owned())),
            ImportKind::PathReference,
            4,
            9,
        );
        let diagnostic = ExtractionDiagnostic::new(
            "src/lib.rs",
            Some(3),
            ExtractionDiagnosticKind::MissingModule,
            Some("missing".to_owned()),
            Vec::new(),
            None,
        );

        let result = DependencyExtraction::new(
            vec![reference.clone(), reference],
            vec![diagnostic.clone(), diagnostic],
        );

        assert_eq!(result.references().len(), 1);
        assert_eq!(result.references()[0].line(), 4);
        assert_eq!(result.references()[0].column(), 9);
        assert_eq!(result.diagnostics().len(), 1);
        assert_eq!(result.diagnostics()[0].kind().as_str(), "missing-module");
    }
}

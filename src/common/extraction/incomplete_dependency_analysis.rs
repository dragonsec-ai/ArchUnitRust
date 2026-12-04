use std::{error::Error, fmt};

use super::ExtractionDiagnostic;

/// The extraction diagnostics that prevented a dependency rule from verifying a pass.
///
/// This error is the source of a [technical error](crate::TechnicalError) returned by the rule.
#[derive(Debug)]
pub struct IncompleteDependencyAnalysis {
    diagnostics: Vec<ExtractionDiagnostic>,
}

impl IncompleteDependencyAnalysis {
    pub(super) fn new(diagnostics: Vec<ExtractionDiagnostic>) -> Self {
        Self { diagnostics }
    }

    /// Returns the blocking diagnostics in extraction order.
    #[must_use]
    pub fn diagnostics(&self) -> &[ExtractionDiagnostic] {
        &self.diagnostics
    }
}

impl fmt::Display for IncompleteDependencyAnalysis {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("dependency analysis is incomplete for selected source")?;
        for diagnostic in &self.diagnostics {
            write!(formatter, "\n  {}", diagnostic.source())?;
            if let Some(line) = diagnostic.line() {
                write!(formatter, ":{line}")?;
            }
            write!(formatter, " [{}]", diagnostic.kind().as_str())?;
            if let Some(subject) = diagnostic.subject() {
                write!(formatter, " {subject}")?;
            }
            if !diagnostic.candidates().is_empty() {
                write!(formatter, " ({})", diagnostic.candidates().join(", "))?;
            }
            if let Some(detail) = diagnostic.detail() {
                write!(formatter, " {detail}")?;
            }
        }
        Ok(())
    }
}

impl Error for IncompleteDependencyAnalysis {}

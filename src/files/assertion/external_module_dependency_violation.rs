use crate::common::ProjectedEdge;

/// One external crate dependency that disagrees with a file rule.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ExternalModuleDependencyViolation {
    /// The projected dependency with the raw Rust references that fail the rule. References to
    /// the same crate that pass the rule, such as `std::collections::HashMap` under a rule that
    /// forbids `std::fs`, are left out.
    pub dependency: ProjectedEdge,
    /// Whether this dependency matched a forbidden crate rather than missing an allowed crate.
    pub is_negated: bool,
    /// For a forbidden dependency, the forbidden modules that the references use, each as the
    /// shortest part of a reference's path that a pattern matches, such as `std::fs` for
    /// `std::fs::read_to_string` under a rule that forbids `std::fs`. Empty for an allowlist.
    pub forbidden_modules: Vec<String>,
}

impl ExternalModuleDependencyViolation {
    /// Creates data for one external dependency that failed a rule.
    #[must_use]
    pub const fn new(dependency: ProjectedEdge, is_negated: bool) -> Self {
        Self {
            dependency,
            is_negated,
            forbidden_modules: Vec::new(),
        }
    }

    /// Records the forbidden modules that the references of a forbidden dependency use.
    #[must_use]
    pub fn with_forbidden_modules(mut self, modules: impl IntoIterator<Item = String>) -> Self {
        self.forbidden_modules = modules.into_iter().collect();
        self
    }
}

#[cfg(test)]
mod tests {
    use crate::common::{Edge, ImportKind, ProjectedEdge};

    use super::ExternalModuleDependencyViolation;

    #[test]
    fn retains_external_dependency_evidence_with_the_mood() {
        let raw = Edge::new("src/api.rs", "tokio", true, [ImportKind::MacroReference]);
        let dependency = ProjectedEdge::new("src/api.rs", "tokio", [raw.clone()]);

        let violation = ExternalModuleDependencyViolation::new(dependency, true);

        assert_eq!(violation.dependency.source_label, "src/api.rs");
        assert_eq!(violation.dependency.target_label, "tokio");
        assert_eq!(violation.dependency.cumulated_edges, [raw]);
        assert!(violation.is_negated);
    }
}

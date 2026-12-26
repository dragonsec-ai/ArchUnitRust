use crate::common::Filter;

/// What a rule names as the target of its dependencies, when that target matched nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EmptyTarget {
    /// The dependency target files of a file rule: no file matches the selectors.
    Files,
    /// The files of a layer that a dependency policy names as a target.
    Layer(String),
    /// A slice that a rule names, to which no file belongs.
    Slice {
        /// The slice name as the rule writes it.
        name: String,
        /// The slices that the rule's projection finds.
        existing: Vec<String>,
    },
    /// An external module pattern whose crate, the part before the first `::`, matches no crate
    /// that the code can name as external: no dependency in a `Cargo.toml` of the workspace and
    /// no sysroot crate such as `std`.
    ExternalCrate {
        /// The crates of this workspace that the pattern names instead. Dependencies on them are
        /// dependencies on files, which external module rules never see.
        workspace_crates: Vec<String>,
    },
}

/// A rule selected no subject and therefore judged nothing, or a target of the rule matched
/// nothing.
///
/// Zero matches is a violation by default because a stale or misspelled selector would otherwise
/// pass forever. On the target side, such as `depend_on_files().in_path("src/dbb/**")`, a selector
/// that matches nothing would make a negated rule pass without checking anything.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct EmptyTestViolation {
    /// The rule family's subject vocabulary, such as `files`, `layers`, or `slices`.
    pub subject: String,
    /// The selectors that, taken together, matched nothing, in fluent-chain order.
    pub selectors: Vec<Filter>,
    /// Whether the empty selection occurred in a negated rule.
    pub is_negated: bool,
    /// Whether a subject needs to match only one of the selectors, as with the patterns that
    /// define one layer. Otherwise each selector narrows the selection of the one before.
    pub alternative_selectors: bool,
    /// The target that matched nothing, or `None` when the rule's subjects did.
    pub target: Option<EmptyTarget>,
}

impl EmptyTestViolation {
    /// Records the subject and selectors that matched nothing.
    #[must_use]
    pub fn new(subject: impl Into<String>, selectors: impl IntoIterator<Item = Filter>) -> Self {
        Self::new_with_mood(subject, selectors, false)
    }

    /// Records the subject, selectors and fluent mood that matched nothing.
    #[must_use]
    pub fn new_with_mood(
        subject: impl Into<String>,
        selectors: impl IntoIterator<Item = Filter>,
        is_negated: bool,
    ) -> Self {
        Self {
            subject: subject.into(),
            selectors: selectors.into_iter().collect(),
            is_negated,
            alternative_selectors: false,
            target: None,
        }
    }

    /// Records a target of the rule that matched nothing, with the selectors that define it.
    #[must_use]
    pub fn for_target(
        target: EmptyTarget,
        selectors: impl IntoIterator<Item = Filter>,
        is_negated: bool,
    ) -> Self {
        let subject = match &target {
            EmptyTarget::Files => "dependency target files".to_owned(),
            EmptyTarget::Layer(name) => format!("target layer '{name}'"),
            EmptyTarget::Slice { name, .. } => format!("slice '{name}'"),
            EmptyTarget::ExternalCrate { .. } => "external module target".to_owned(),
        };
        Self {
            target: Some(target),
            ..Self::new_with_mood(subject, selectors, is_negated)
        }
    }

    /// Marks the selectors as alternatives: a subject needs to match only one of them.
    #[must_use]
    pub fn with_alternative_selectors(mut self) -> Self {
        self.alternative_selectors = true;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::{EmptyTarget, EmptyTestViolation};
    use crate::common::RegexFactory;

    #[test]
    fn carries_selector_data_in_chain_order() {
        let factory = RegexFactory::default();
        let folder = factory
            .folder_matcher("src/apis/**")
            .expect("fixture glob should compile");
        let filename = factory
            .filename_matcher("*_handler.rs")
            .expect("fixture glob should compile");

        let violation = EmptyTestViolation::new("files", [folder.clone(), filename.clone()]);

        assert_eq!(violation.subject, "files");
        assert_eq!(violation.selectors.len(), 2);
        assert!(!violation.is_negated);
        assert!(!violation.alternative_selectors);
        assert_eq!(
            violation.selectors[0].pattern().source(),
            folder.pattern().source()
        );
        assert_eq!(
            violation.selectors[1].pattern().source(),
            filename.pattern().source()
        );
    }

    #[test]
    fn owns_its_selector_collection() {
        let selector = RegexFactory::default()
            .path_matcher("src/**")
            .expect("fixture glob should compile");
        let mut selectors = vec![selector];

        let violation = EmptyTestViolation::new("files", selectors.clone());
        selectors.clear();

        assert_eq!(violation.selectors.len(), 1);
    }

    #[test]
    fn supports_a_subject_without_explicit_selectors() {
        let violation = EmptyTestViolation::new("project files", []);

        assert_eq!(violation.subject, "project files");
        assert!(violation.selectors.is_empty());
    }

    #[test]
    fn explicit_constructor_retains_the_negated_mood() {
        let violation = EmptyTestViolation::new_with_mood("files", [], true);

        assert!(violation.is_negated);
    }

    #[test]
    fn records_a_target_that_matched_nothing() {
        let selector = RegexFactory::default()
            .path_matcher("src/dbb/**")
            .expect("fixture glob should compile");

        let files = EmptyTestViolation::for_target(EmptyTarget::Files, [selector], true);
        let subjects = EmptyTestViolation::new("files", []);

        assert_eq!(files.target, Some(EmptyTarget::Files));
        assert_eq!(files.subject, "dependency target files");
        assert!(files.is_negated);
        assert_eq!(subjects.target, None);
    }

    #[test]
    fn marks_selectors_as_alternatives_only_when_asked() {
        let violation = EmptyTestViolation::new("layer 'api'", []).with_alternative_selectors();

        assert!(violation.alternative_selectors);
    }
}

use crate::common::{Filter, PatternError, ProjectLocator, RegexFactory};

use super::{DependOnExternalModuleCondition, MatchPatternFileConditionBuilder};

/// Immutable object stage selecting external crates, or modules below them, by their paths.
#[derive(Debug, Clone)]
#[must_use = "an external dependency stage has no effect until it is selected and checked"]
pub struct DependOnExternalModuleConditionBuilder {
    condition: MatchPatternFileConditionBuilder,
}

impl DependOnExternalModuleConditionBuilder {
    pub(super) const fn new(condition: MatchPatternFileConditionBuilder) -> Self {
        Self { condition }
    }

    /// Returns the subject scope and mood carried into this object stage.
    pub const fn condition(&self) -> &MatchPatternFileConditionBuilder {
        &self.condition
    }

    /// Returns where Cargo project discovery begins.
    #[must_use]
    pub const fn project_locator(&self) -> &ProjectLocator {
        self.condition.project_locator()
    }

    /// Returns the subject-file filters in chain order.
    #[must_use]
    pub fn subject_filters(&self) -> &[Filter] {
        self.condition.filters()
    }

    /// Returns whether matching crate dependencies are forbidden rather than allowed.
    #[must_use]
    pub const fn is_negated(&self) -> bool {
        self.condition.is_negated()
    }

    /// Returns the first invalid subject-scope selector.
    #[must_use]
    pub const fn selector_error(&self) -> Option<&PatternError> {
        self.condition.selector_error()
    }

    /// Selects the external modules that `pattern` matches.
    ///
    /// The pattern is a glob for a path into a crate, from the name the code uses for the crate
    /// on. It matches the path it names and every path below it: `std` matches everything in
    /// `std`, and `std::fs` matches `std::fs::read_to_string`, also when the code writes
    /// `fs::read_to_string` after `use std::fs;`. A pattern without `::` names a crate and is
    /// matched against crate names only, so `*serde*` matches the paths into `serde_json` but not
    /// `chrono::serde`. To match a module in any crate, write `*::serde`.
    pub fn matching(
        self,
        pattern: impl Into<crate::common::PatternSpec>,
    ) -> DependOnExternalModuleCondition {
        let filter = RegexFactory::default().module_path_matcher(pattern);
        DependOnExternalModuleCondition::new(self, filter)
    }
}

#[cfg(test)]
mod tests {
    use crate::{common::PatternTarget, files::project_files_in};

    #[test]
    fn enters_the_module_selector_with_the_subject_mood_intact() {
        let scope = project_files_in("examples/layered").in_folder("src/api");
        let positive = scope
            .clone()
            .should()
            .depend_on_external_modules()
            .matching("std");
        let negative = scope
            .should_not()
            .depend_on_external_modules()
            .matching("tokio");

        assert!(!positive.is_negated());
        assert!(negative.is_negated());
        assert_eq!(positive.module_filters().len(), 1);
        assert_eq!(
            positive.module_filters()[0].target(),
            PatternTarget::ModulePath
        );
    }
}

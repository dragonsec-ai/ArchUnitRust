use crate::checkable::{execute_logged_check, finish_dependency_check};
use crate::common::fluentapi::{RuleRationale, subject_phrase, target_selector_phrase};
use crate::{
    checkable::{CheckResult, Checkable},
    common::{
        ArchUnitError, CheckOptions, Filter, PatternError, ProjectLocator, RegexFactory,
        RuleDescription, UserError, extract_graph_with_options, locate_project_from,
        per_internal_edge, project_edges,
    },
    files::assertion::gather_file_dependency_violations_per_selector_kind,
};

use super::{
    DependOnFileConditionBuilder,
    file_rule_support::{empty_selection_violation, empty_target_violations, selected_nodes},
};

/// Executable rule over dependencies between project files.
///
/// Target selectors of different kinds narrow one another: a dependency target must match
/// `with_name`, `in_folder` and `in_path`, as far as the rule has selectors of that kind. Repeated
/// selectors of one kind are alternatives, so `in_path("src/db/**").in_path("src/cache/**")`
/// selects both directories, while `in_folder("src/shared").with_name("types.rs")` selects only
/// `src/shared/types.rs`.
#[derive(Debug, Clone)]
#[must_use = "an architecture rule has no effect until it is checked"]
pub struct DependOnFileCondition {
    builder: DependOnFileConditionBuilder,
    object_filters: Vec<Filter>,
    object_selector_error: Option<PatternError>,
    rationale: RuleRationale,
}

impl DependOnFileCondition {
    pub(super) fn new(
        builder: DependOnFileConditionBuilder,
        object_filter: Result<Filter, PatternError>,
    ) -> Self {
        let (object_filters, object_selector_error) = match object_filter {
            Ok(filter) => (vec![filter], None),
            Err(error) => (Vec::new(), Some(error)),
        };
        Self {
            builder,
            object_filters,
            object_selector_error,
            rationale: RuleRationale::new(),
        }
    }

    /// Records why this rule exists. The reason is printed with every failure of this rule.
    ///
    /// The reason is trimmed; a blank reason makes the check fail with a user error.
    pub fn because(mut self, reason: impl Into<String>) -> Self {
        self.rationale = RuleRationale::because(reason);
        self
    }

    /// Returns the object-stage builder that owns the subject scope and mood.
    pub const fn builder(&self) -> &DependOnFileConditionBuilder {
        &self.builder
    }

    /// Returns where Cargo project discovery begins.
    #[must_use]
    pub const fn project_locator(&self) -> &ProjectLocator {
        self.builder.project_locator()
    }

    /// Returns the subject-file filters in chain order.
    #[must_use]
    pub fn subject_filters(&self) -> &[Filter] {
        self.builder.subject_filters()
    }

    /// Returns the dependency-target filters in chain order.
    ///
    /// Filters of one [`crate::PatternTarget`] are alternatives, and filters of different targets
    /// narrow one another.
    #[must_use]
    pub fn object_filters(&self) -> &[Filter] {
        &self.object_filters
    }

    /// Returns whether matching object dependencies are forbidden rather than allowed.
    #[must_use]
    pub const fn is_negated(&self) -> bool {
        self.builder.is_negated()
    }

    /// Returns the first invalid subject or object selector in sentence order.
    #[must_use]
    pub fn selector_error(&self) -> Option<&PatternError> {
        self.builder
            .selector_error()
            .or(self.object_selector_error.as_ref())
    }

    /// Further restricts dependency targets by filename. Repeated `with_name` selectors are
    /// alternatives.
    pub fn with_name(self, pattern: impl Into<crate::common::PatternSpec>) -> Self {
        let filter = RegexFactory::default().filename_matcher(pattern);
        self.with_filter(filter)
    }

    /// Further restricts dependency targets by containing folder. Repeated `in_folder` selectors
    /// are alternatives.
    pub fn in_folder(self, pattern: impl Into<crate::common::PatternSpec>) -> Self {
        let filter = RegexFactory::default().folder_matcher(pattern);
        self.with_filter(filter)
    }

    /// Further restricts dependency targets by complete path. Repeated `in_path` selectors are
    /// alternatives.
    pub fn in_path(self, pattern: impl Into<crate::common::PatternSpec>) -> Self {
        let filter = RegexFactory::default().path_matcher(pattern);
        self.with_filter(filter)
    }

    fn with_filter(mut self, filter: Result<Filter, PatternError>) -> Self {
        if self.object_selector_error.is_some() {
            return self;
        }

        match filter {
            Ok(filter) => self.object_filters.push(filter),
            Err(error) => self.object_selector_error = Some(error),
        }
        self
    }
}

impl Checkable for DependOnFileCondition {
    fn check_with(&self, options: &CheckOptions) -> CheckResult {
        execute_logged_check("files.dependencies", options, |logger| {
            self.rationale.validate()?;
            if let Some(error) = self.builder.selector_error() {
                return Err(ArchUnitError::from(UserError::with_source(
                    "the file scope contains an invalid selector",
                    error.clone(),
                )));
            }
            if let Some(error) = &self.object_selector_error {
                return Err(ArchUnitError::from(UserError::with_source(
                    "the dependency target contains an invalid selector",
                    error.clone(),
                )));
            }

            logger.log_progress("extracting project graph")?;
            let project = locate_project_from(self.project_locator())?;
            let extraction = extract_graph_with_options(&project, options)?;
            let selected = selected_nodes(extraction.graph(), self.subject_filters());
            logger.log_progress(format!("selected files={}", selected.len()))?;
            logger.log_subjects("selected file", selected.iter().map(|node| &node.label))?;
            if let Some(violation) = empty_selection_violation(
                &selected,
                self.subject_filters(),
                self.is_negated(),
                options,
            ) {
                return Ok(vec![violation]);
            }
            let empty_targets = empty_target_violations(
                extraction.graph(),
                self.object_filters(),
                self.is_negated(),
                options,
            );
            if !empty_targets.is_empty() {
                return Ok(empty_targets);
            }

            let edges = project_edges(extraction.graph(), per_internal_edge());
            logger.log_progress(format!("internal dependencies={}", edges.len()))?;

            let violations = gather_file_dependency_violations_per_selector_kind(
                &edges,
                self.subject_filters(),
                self.object_filters(),
                self.is_negated(),
            );
            finish_dependency_check(&extraction, violations, |source| {
                selected.iter().any(|node| node.label == source)
            })
        })
    }

    fn rule_description(&self) -> Option<RuleDescription> {
        let subject = subject_phrase("files", self.subject_filters());
        let relation = if self.is_negated() {
            "should not depend on"
        } else {
            "should only depend on"
        };
        let targets = if self.object_filters().is_empty() {
            "files".to_owned()
        } else {
            format!("files {}", target_selector_phrase(self.object_filters()))
        };
        let description = RuleDescription::new(format!("{subject} {relation} {targets}"))
            .with_filters(self.subject_filters())
            .with_filters(self.object_filters())
            .with_reason(self.rationale.reason());
        Some(description)
    }
}

#[cfg(test)]
mod tests {
    use crate::{common::PatternTarget, files::project_files_in};

    #[test]
    fn object_selectors_chain_immutably() {
        let base = project_files_in("examples/layered")
            .should_not()
            .depend_on_files()
            .in_folder("src/service");
        let named = base.clone().with_name("*_service.rs");
        let path = base.clone().in_path("src/**");

        assert_eq!(base.object_filters().len(), 1);
        assert_eq!(named.object_filters().len(), 2);
        assert_eq!(path.object_filters().len(), 2);
        assert_eq!(
            named.object_filters()[0].target(),
            PatternTarget::PathWithoutFilename
        );
        assert_eq!(named.object_filters()[1].target(), PatternTarget::Filename);
        assert_eq!(path.object_filters()[1].target(), PatternTarget::Path);
        assert!(named.is_negated());
    }

    #[test]
    fn retains_the_first_invalid_object_selector_without_breaking_the_chain() {
        let rule = project_files_in("examples/layered")
            .should()
            .depend_on_files()
            .in_folder("src/[service")
            .with_name("*.rs");

        assert!(rule.object_filters().is_empty());
        assert_eq!(
            rule.selector_error().map(|error| error.pattern()),
            Some("src/[service")
        );
    }
}

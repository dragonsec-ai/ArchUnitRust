use crate::checkable::{execute_logged_check, finish_dependency_check};
use crate::common::fluentapi::{RuleRationale, pattern_phrase, subject_phrase};
use crate::{
    checkable::{CheckResult, Checkable},
    common::{
        ArchUnitError, CargoProject, CheckOptions, EmptyTarget, EmptyTestViolation, Filter,
        PatternError, PatternSyntax, ProjectLocator, RegexFactory, RuleDescription, UserError,
        extract_graph_with_options, locate_project_from, per_external_edge, project_edges,
    },
    files::gather_external_module_dependency_violations,
    violation::Violation,
};

use super::{
    DependOnExternalModuleConditionBuilder,
    file_rule_support::{empty_selection_violation, selected_nodes},
};

/// Executable rule over dependencies from project files to external crates.
#[derive(Debug, Clone)]
#[must_use = "an architecture rule has no effect until it is checked"]
pub struct DependOnExternalModuleCondition {
    builder: DependOnExternalModuleConditionBuilder,
    module_filters: Vec<Filter>,
    module_selector_error: Option<PatternError>,
    rationale: RuleRationale,
}

impl DependOnExternalModuleCondition {
    pub(super) fn new(
        builder: DependOnExternalModuleConditionBuilder,
        module_filter: Result<Filter, PatternError>,
    ) -> Self {
        let (module_filters, module_selector_error) = match module_filter {
            Ok(filter) => (vec![filter], None),
            Err(error) => (Vec::new(), Some(error)),
        };
        Self {
            builder,
            module_filters,
            module_selector_error,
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
    pub const fn builder(&self) -> &DependOnExternalModuleConditionBuilder {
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

    /// Returns the external module filters in chain order.
    ///
    /// These filters combine with OR semantics.
    #[must_use]
    pub fn module_filters(&self) -> &[Filter] {
        &self.module_filters
    }

    /// Returns whether matching crate dependencies are forbidden rather than allowed.
    #[must_use]
    pub const fn is_negated(&self) -> bool {
        self.builder.is_negated()
    }

    /// Returns the first invalid subject or module selector in sentence order.
    #[must_use]
    pub fn selector_error(&self) -> Option<&PatternError> {
        self.builder
            .selector_error()
            .or(self.module_selector_error.as_ref())
    }

    /// Adds another external module pattern using OR semantics.
    ///
    /// Like the first pattern, it matches the path it names into a crate and every path below it.
    pub fn matching(self, pattern: impl Into<crate::common::PatternSpec>) -> Self {
        let filter = RegexFactory::default().module_path_matcher(pattern);
        self.with_filter(filter)
    }

    fn with_filter(mut self, filter: Result<Filter, PatternError>) -> Self {
        if self.module_selector_error.is_some() {
            return self;
        }

        match filter {
            Ok(filter) => self.module_filters.push(filter),
            Err(error) => self.module_selector_error = Some(error),
        }
        self
    }
}

impl Checkable for DependOnExternalModuleCondition {
    fn check_with(&self, options: &CheckOptions) -> CheckResult {
        execute_logged_check("files.external-dependencies", options, |logger| {
            self.rationale.validate()?;
            if let Some(error) = self.builder.selector_error() {
                return Err(ArchUnitError::from(UserError::with_source(
                    "the file scope contains an invalid selector",
                    error.clone(),
                )));
            }
            if let Some(error) = &self.module_selector_error {
                return Err(ArchUnitError::from(UserError::with_source(
                    "the external module target contains an invalid selector",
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
            let empty_targets =
                empty_crate_violations(&project, self.module_filters(), self.is_negated(), options);
            if !empty_targets.is_empty() {
                return Ok(empty_targets);
            }

            let edges = project_edges(extraction.graph(), per_external_edge());
            logger.log_progress(format!("external dependencies={}", edges.len()))?;

            let violations = gather_external_module_dependency_violations(
                &edges,
                self.subject_filters(),
                self.module_filters(),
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
        let modules = self
            .module_filters()
            .iter()
            .map(pattern_phrase)
            .collect::<Vec<_>>()
            .join(" or ");
        let sentence = format!("{subject} {relation} external modules matching {modules}");
        let description = RuleDescription::new(sentence)
            .with_filters(self.subject_filters())
            .with_filters(self.module_filters())
            .with_reason(self.rationale.reason());
        Some(description)
    }
}

/// Reports each module pattern whose crate matches no crate that the code can name as external,
/// since a negated rule with such a target passes without checking anything.
fn empty_crate_violations(
    project: &CargoProject,
    filters: &[Filter],
    is_negated: bool,
    options: &CheckOptions,
) -> Vec<Violation> {
    if options.allows_empty_tests() {
        return Vec::new();
    }
    let external = project.external_crate_names();
    let workspace = project.workspace_crate_names();
    filters
        .iter()
        .filter_map(|filter| {
            let crate_filter = crate_filter(filter)?;
            if external.iter().any(|name| crate_filter.matches(name)) {
                return None;
            }
            let workspace_crates = workspace
                .iter()
                .filter(|name| crate_filter.matches(name))
                .cloned()
                .collect();
            Some(Violation::from(EmptyTestViolation::for_target(
                EmptyTarget::ExternalCrate { workspace_crates },
                [filter.clone()],
                is_negated,
            )))
        })
        .collect()
}

/// Returns a filter for the crate that a module glob names, the part before its first `::`, or
/// `None` when that cannot be told, as for a regular expression.
fn crate_filter(filter: &Filter) -> Option<Filter> {
    let pattern = filter.pattern();
    if pattern.syntax() != PatternSyntax::Glob {
        return None;
    }
    let source = pattern.source().trim();
    let source = source.strip_prefix("::").unwrap_or(source);
    let crate_part = source.split("::").next().unwrap_or(source);
    RegexFactory::default().module_path_matcher(crate_part).ok()
}

#[cfg(test)]
mod tests {
    use crate::files::project_files_in;

    #[test]
    fn matching_selectors_chain_immutably_with_or_semantics() {
        let std_only = project_files_in("examples/layered")
            .should_not()
            .depend_on_external_modules()
            .matching("std");
        let std_or_core = std_only.clone().matching("core");

        assert_eq!(std_only.module_filters().len(), 1);
        assert_eq!(std_or_core.module_filters().len(), 2);
        assert_eq!(std_or_core.module_filters()[0].pattern().source(), "std");
        assert_eq!(std_or_core.module_filters()[1].pattern().source(), "core");
        assert!(std_or_core.is_negated());
    }

    #[test]
    fn retains_the_first_invalid_module_selector_without_breaking_the_chain() {
        let rule = project_files_in("examples/layered")
            .should()
            .depend_on_external_modules()
            .matching("[external")
            .matching("tokio");

        assert!(rule.module_filters().is_empty());
        assert_eq!(
            rule.selector_error().map(|error| error.pattern()),
            Some("[external")
        );
    }
}

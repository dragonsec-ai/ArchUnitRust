use crate::checkable::execute_logged_check;
use crate::common::fluentapi::{
    RuleRationale, filter_phrase, mood, pattern_phrase, subject_phrase,
};
use crate::{
    checkable::{CheckResult, Checkable},
    common::{
        ArchUnitError, CheckOptions, Filter, PatternError, PatternTarget, ProjectLocator,
        RuleDescription, UserError, extract_graph_with_options, locate_project_from,
    },
    files::{MatchPatternFileConditionBuilder, gather_matching_file_violations},
};

use super::file_rule_support::{empty_selection_violation, selected_nodes};

/// Executable filename, folder, or path predicate for selected files.
#[derive(Debug, Clone)]
#[must_use = "an architecture rule has no effect until it is checked"]
pub struct MatchPatternFileCondition {
    condition: MatchPatternFileConditionBuilder,
    check_filter: Result<Filter, PatternError>,
    rationale: RuleRationale,
}

impl MatchPatternFileCondition {
    pub(super) const fn new(
        condition: MatchPatternFileConditionBuilder,
        check_filter: Result<Filter, PatternError>,
    ) -> Self {
        Self {
            condition,
            check_filter,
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

    /// Returns the selected scope and mood carried into this terminal.
    pub const fn condition(&self) -> &MatchPatternFileConditionBuilder {
        &self.condition
    }

    /// Returns the compiled predicate filter, if its pattern was valid.
    #[must_use]
    pub fn check_filter(&self) -> Option<&Filter> {
        self.check_filter.as_ref().ok()
    }

    /// Returns where Cargo project discovery begins.
    #[must_use]
    pub const fn project_locator(&self) -> &ProjectLocator {
        self.condition.project_locator()
    }

    /// Returns the file-scope filters in chain order.
    #[must_use]
    pub fn filters(&self) -> &[Filter] {
        self.condition.filters()
    }

    /// Returns whether matching the predicate is forbidden rather than required.
    #[must_use]
    pub const fn is_negated(&self) -> bool {
        self.condition.is_negated()
    }

    /// Returns the first invalid pattern in sentence order.
    #[must_use]
    pub fn selector_error(&self) -> Option<&PatternError> {
        self.condition
            .selector_error()
            .or_else(|| self.check_filter.as_ref().err())
    }
}

impl Checkable for MatchPatternFileCondition {
    fn check_with(&self, options: &CheckOptions) -> CheckResult {
        execute_logged_check("files.pattern", options, |logger| {
            self.rationale.validate()?;
            if let Some(error) = self.condition.selector_error() {
                return Err(ArchUnitError::from(UserError::with_source(
                    "the file scope contains an invalid selector",
                    error.clone(),
                )));
            }

            let check_filter = self.check_filter.as_ref().map_err(|error| {
                ArchUnitError::from(UserError::with_source(
                    "the file predicate contains an invalid pattern",
                    error.clone(),
                ))
            })?;
            logger.log_progress("extracting project graph")?;
            let project = locate_project_from(self.project_locator())?;
            let extraction = extract_graph_with_options(&project, options)?;
            let selected = selected_nodes(extraction.graph(), self.filters());
            logger.log_progress(format!("selected files={}", selected.len()))?;
            logger.log_subjects("selected file", selected.iter().map(|node| &node.label))?;
            if let Some(violation) =
                empty_selection_violation(&selected, self.filters(), self.is_negated(), options)
            {
                return Ok(vec![violation]);
            }

            Ok(gather_matching_file_violations(
                &selected,
                check_filter,
                self.is_negated(),
            ))
        })
    }

    fn rule_description(&self) -> Option<RuleDescription> {
        let check_filter = self.check_filter()?;
        let subject = subject_phrase("files", self.filters());
        let expectation = mood(self.is_negated());
        let requirement = requirement_phrase(check_filter);
        let description = RuleDescription::new(format!("{subject} {expectation} {requirement}"))
            .with_filters(self.filters())
            .with_filters([check_filter])
            .with_reason(self.rationale.reason());
        Some(description)
    }
}

/// Phrases the file predicate, such as `have name '*_service.rs'` or `be in folder 'src/**'`.
fn requirement_phrase(check_filter: &Filter) -> String {
    if check_filter.target() == PatternTarget::Filename {
        format!("have name {}", pattern_phrase(check_filter))
    } else {
        format!("be {}", filter_phrase(check_filter))
    }
}

use crate::checkable::execute_logged_check;
use crate::common::fluentapi::RuleRationale;
use crate::{
    checkable::{CheckResult, Checkable},
    common::{CheckOptions, Filter, RuleDescription, gather_empty_test_violations},
    metrics::{MetricMeasurement, MetricSubject, gather_metric_predicate_violations},
    violation::Violation,
};

use super::{
    DistanceMetricSelection, LcomMetricSelection, MetricSelection, builder::measured_subjects,
    logging::log_measurements,
};

/// Executable arbitrary predicate over one selected built-in metric.
#[derive(Debug, Clone)]
#[must_use = "an architecture rule has no effect until it is checked"]
pub struct MetricPredicateCondition<Selection, Predicate> {
    selection: Selection,
    predicate: Predicate,
    rationale: RuleRationale,
}

impl<Selection, Predicate> MetricPredicateCondition<Selection, Predicate> {
    pub(super) const fn new(selection: Selection, predicate: Predicate) -> Self {
        Self {
            selection,
            predicate,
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

    /// Returns the underlying metric selection.
    #[must_use]
    pub const fn selection(&self) -> &Selection {
        &self.selection
    }

    fn describe(
        &self,
        subject_label: &str,
        metric_name: &str,
        filters: &[Filter],
    ) -> RuleDescription {
        let subjects = measured_subjects(subject_label, filters);
        let sentence = format!("{subjects} should satisfy the given predicate on {metric_name}");
        RuleDescription::new(sentence)
            .with_filters(filters)
            .with_reason(self.rationale.reason())
    }
}

macro_rules! impl_predicate_checkable {
    ($selection:ty) => {
        impl<Predicate> Checkable for MetricPredicateCondition<$selection, Predicate>
        where
            Predicate: Fn(f64, &MetricSubject) -> bool,
        {
            fn check_with(&self, options: &CheckOptions) -> CheckResult {
                execute_logged_check("metrics.predicate", options, |logger| {
                    self.rationale.validate()?;
                    self.selection.validate_configuration()?;
                    logger.log_progress("calculating metric values")?;
                    let measurements = self.selection.measure_with(options)?;
                    logger.log_progress(format!("measurements={}", measurements.len()))?;
                    log_measurements(logger, &measurements, None)?;
                    finish_predicate_check(
                        measurements,
                        self.selection.filters(),
                        self.selection.subject_label(),
                        &self.predicate,
                        options,
                    )
                })
            }

            fn rule_description(&self) -> Option<RuleDescription> {
                Some(self.describe(
                    self.selection.subject_label(),
                    self.selection.metric_name(),
                    self.selection.filters(),
                ))
            }
        }
    };
}

impl_predicate_checkable!(MetricSelection);
impl_predicate_checkable!(LcomMetricSelection);
impl_predicate_checkable!(DistanceMetricSelection);

fn finish_predicate_check<Predicate>(
    measurements: Vec<MetricMeasurement>,
    filters: &[Filter],
    subject_label: &str,
    predicate: &Predicate,
    options: &CheckOptions,
) -> CheckResult
where
    Predicate: Fn(f64, &MetricSubject) -> bool,
{
    let empty = gather_empty_test_violations(
        &measurements,
        subject_label,
        filters,
        false,
        options.allows_empty_tests(),
    );
    if let Some(violation) = empty.into_iter().next() {
        return Ok(vec![Violation::from(violation)]);
    }

    Ok(gather_metric_predicate_violations(&measurements, predicate)
        .into_iter()
        .map(Violation::from)
        .collect())
}

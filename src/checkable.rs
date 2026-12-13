//! The execution contract shared by every terminal architecture rule.

use crate::common::error::ArchUnitError;
use crate::common::fluentapi::CheckOptions;
use crate::common::{CheckLogger, GraphExtraction, RuleDescription};
use crate::violation::Violation;

/// The complete outcome of running one architecture rule.
///
/// `Ok(Vec::new())` passes, `Ok` with violations is an architecture disagreement, and `Err` means
/// no verdict could be reached.
pub type CheckResult = Result<Vec<Violation>, ArchUnitError>;

pub(crate) fn finish_dependency_check(
    extraction: &GraphExtraction,
    violations: Vec<Violation>,
    includes_source: impl Fn(&str) -> bool,
) -> CheckResult {
    if violations.is_empty() {
        extraction.require_complete_for(includes_source)?;
    }
    Ok(violations)
}

pub(crate) fn execute_logged_check<Operation>(
    rule_name: &'static str,
    options: &CheckOptions,
    operation: Operation,
) -> CheckResult
where
    Operation: FnOnce(&CheckLogger<'_>) -> CheckResult,
{
    let logger = CheckLogger::new(options.logging());
    logger.validate()?;
    logger.start_check(rule_name)?;
    let result = operation(&logger);
    match result {
        Ok(violations) => {
            for violation in &violations {
                logger.log_violation(violation.kind().as_str())?;
                if logger.is_enabled_for(crate::common::LogLevel::Debug) {
                    logger.log_progress(format!("violation details: {violation:?}"))?;
                }
            }
            logger.end_check(rule_name, violations.len())?;
            Ok(violations)
        }
        Err(error) => {
            let _ = logger.error(format!("{rule_name}: {error}"));
            Err(error)
        }
    }
}

/// A terminal architecture rule that can judge a project.
///
/// Building a fluent rule is lazy; only these methods may touch the filesystem. Test helpers and
/// report consumers depend on this trait rather than on individual rule families.
pub trait Checkable {
    /// Runs the rule with the strict, quiet defaults from [`CheckOptions`].
    fn check(&self) -> CheckResult {
        self.check_with(&CheckOptions::default())
    }

    /// Runs the rule with an explicit immutable options bag.
    fn check_with(&self, options: &CheckOptions) -> CheckResult;

    /// Describes a built-in rule for the header of its failure message.
    ///
    /// Custom rules keep the default and print no rule statement.
    #[doc(hidden)]
    fn rule_description(&self) -> Option<RuleDescription> {
        None
    }
}

impl<T> Checkable for &T
where
    T: Checkable + ?Sized,
{
    fn check_with(&self, options: &CheckOptions) -> CheckResult {
        (**self).check_with(options)
    }

    fn rule_description(&self) -> Option<RuleDescription> {
        (**self).rule_description()
    }
}

#[cfg(test)]
mod tests {
    use super::{CheckResult, Checkable};
    use crate::common::{ArchUnitError, CheckOptions, RuleDescription, TechnicalError};

    struct OptionEchoRule;

    impl Checkable for OptionEchoRule {
        fn check_with(&self, options: &CheckOptions) -> CheckResult {
            if options.clears_cache() {
                Err(ArchUnitError::from(TechnicalError::new(
                    "fixture cache clear failed",
                )))
            } else {
                Ok(Vec::new())
            }
        }
    }

    fn run_default(rule: &dyn Checkable) -> CheckResult {
        rule.check()
    }

    #[test]
    fn default_check_uses_defaults_through_an_object_safe_contract() {
        let result = run_default(&OptionEchoRule);

        assert!(matches!(result, Ok(violations) if violations.is_empty()));
    }

    #[test]
    fn explicit_options_reach_the_terminal_by_shared_reference() {
        let options = CheckOptions::new().with_clear_cache(true);
        let result = OptionEchoRule.check_with(&options);

        assert!(matches!(result, Err(ArchUnitError::Technical(_))));
        assert!(options.clears_cache());
    }

    #[test]
    fn borrowed_rules_preserve_the_terminal_contract() {
        fn require_checkable<T: Checkable>(_: T) {}

        require_checkable(&OptionEchoRule);
        assert!(OptionEchoRule.check().is_ok());
    }

    struct DescribedRule;

    impl Checkable for DescribedRule {
        fn check_with(&self, _options: &CheckOptions) -> CheckResult {
            Ok(Vec::new())
        }

        fn rule_description(&self) -> Option<RuleDescription> {
            Some(RuleDescription::new("files should have no cycles"))
        }
    }

    #[test]
    fn custom_rules_have_no_description_and_references_forward_described_ones() {
        let custom: &dyn Checkable = &OptionEchoRule;
        let borrowed_custom = &custom;
        let described = &&DescribedRule;

        assert!(custom.rule_description().is_none());
        assert!(borrowed_custom.rule_description().is_none());
        assert_eq!(
            described
                .rule_description()
                .map(|description| description.sentence().to_owned()),
            Some("files should have no cycles".to_owned())
        );
    }
}

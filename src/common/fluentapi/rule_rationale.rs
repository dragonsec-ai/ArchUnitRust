use crate::common::{ArchUnitError, UserError};

/// The optional reason one rule terminal recorded with `because`.
///
/// The reason is trimmed when it is recorded. A blank reason is retained so that `check` reports
/// it as the usual deferred user error instead of interrupting the fluent chain.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RuleRationale {
    reason: Option<String>,
}

impl RuleRationale {
    /// Creates a rationale without a reason, for rules that never called `because`.
    pub(crate) const fn new() -> Self {
        Self { reason: None }
    }

    pub(crate) fn because(reason: impl Into<String>) -> Self {
        Self {
            reason: Some(reason.into().trim().to_owned()),
        }
    }

    pub(crate) fn validate(&self) -> Result<(), ArchUnitError> {
        if self.reason.as_deref().is_some_and(str::is_empty) {
            return Err(ArchUnitError::from(UserError::new(
                "the because reason must not be blank",
            )));
        }
        Ok(())
    }

    pub(crate) fn reason(&self) -> Option<&str> {
        self.reason.as_deref().filter(|reason| !reason.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::RuleRationale;
    use crate::common::ArchUnitError;

    #[test]
    fn records_a_trimmed_reason() {
        let rationale = RuleRationale::because("  the UI reaches data only through services \n");

        assert!(rationale.validate().is_ok());
        assert_eq!(
            rationale.reason(),
            Some("the UI reaches data only through services")
        );
    }

    #[test]
    fn rules_without_a_reason_are_valid() {
        let rationale = RuleRationale::new();

        assert!(rationale.validate().is_ok());
        assert_eq!(rationale, RuleRationale::default());
        assert_eq!(rationale.reason(), None);
    }

    #[test]
    fn blank_reasons_become_deferred_user_errors() {
        for blank in ["", "   ", "\n\t"] {
            let rationale = RuleRationale::because(blank);

            let error = rationale.validate().expect_err("blank reasons are invalid");
            assert!(matches!(error, ArchUnitError::User(_)));
            assert_eq!(
                error.to_string(),
                "archunit: the because reason must not be blank"
            );
            assert_eq!(rationale.reason(), None);
        }
    }
}

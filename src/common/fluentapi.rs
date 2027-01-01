//! The execution contract shared by every terminal architecture rule.

mod check_options;
mod rule_description;
mod rule_rationale;

pub use check_options::CheckOptions;
pub use rule_description::RuleDescription;
pub(crate) use rule_description::{
    filter_phrase, list_phrase, mood, pattern_phrase, subject_phrase, target_selector_phrase,
};
pub(crate) use rule_rationale::RuleRationale;

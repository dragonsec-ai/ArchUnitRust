use crate::common::{Filter, Pattern, PatternSyntax, PatternTarget};

/// The statement, reason and compiled globs printed above the violations of a failing rule.
///
/// Built-in rule terminals provide it through a hidden `Checkable` method. It is report data for
/// the testing layer, not documented API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleDescription {
    sentence: String,
    reason: Option<String>,
    compiled: Vec<(String, String)>,
}

impl RuleDescription {
    pub(crate) fn new(sentence: impl Into<String>) -> Self {
        Self {
            sentence: sentence.into(),
            reason: None,
            compiled: Vec::new(),
        }
    }

    pub(crate) fn with_reason(mut self, reason: Option<&str>) -> Self {
        self.reason = reason.map(str::to_owned);
        self
    }

    /// Adds every glob among the filters and their exclusions to the compiled patterns.
    pub(crate) fn with_filters<'a>(
        mut self,
        filters: impl IntoIterator<Item = &'a Filter>,
    ) -> Self {
        for filter in filters {
            self = self.with_pattern(filter.pattern());
            self = self.with_filters(filter.exclusions());
        }
        self
    }

    /// Adds one pattern when it was written as a glob; regexes and literals are shown as written.
    pub(crate) fn with_pattern(self, pattern: &Pattern) -> Self {
        if pattern.syntax() == PatternSyntax::Glob {
            self.with_compiled(pattern.source(), pattern.display_regex())
        } else {
            self
        }
    }

    pub(crate) fn with_compiled(
        mut self,
        source: impl Into<String>,
        regex: impl Into<String>,
    ) -> Self {
        let entry = (source.into(), regex.into());
        if !self.compiled.contains(&entry) {
            self.compiled.push(entry);
        }
        self
    }

    pub(crate) fn sentence(&self) -> &str {
        &self.sentence
    }

    pub(crate) fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    pub(crate) fn compiled(&self) -> &[(String, String)] {
        &self.compiled
    }
}

/// Returns `should` or `should not`.
pub(crate) const fn mood(negated: bool) -> &'static str {
    if negated { "should not" } else { "should" }
}

/// Describes a subject with its selectors, such as `files in folder 'src/**'`.
pub(crate) fn subject_phrase(noun: &str, filters: &[Filter]) -> String {
    if filters.is_empty() {
        noun.to_owned()
    } else {
        format!("{noun} {}", selector_phrase(filters))
    }
}

/// Describes selectors that must all match, such as `in folder 'src/**' and with name '*.rs'`.
fn selector_phrase(filters: &[Filter]) -> String {
    filters
        .iter()
        .map(filter_phrase)
        .collect::<Vec<_>>()
        .join(" and ")
}

/// Describes the target selectors of a dependency rule, such as
/// `in folder 'src/shared' and with name 'types.rs'`. Selectors of one kind are alternatives and
/// the kinds narrow one another, so each kind is listed with `or`, in parentheses when there are
/// several kinds, and the kinds are joined with `and`.
pub(crate) fn target_selector_phrase(filters: &[Filter]) -> String {
    let mut kinds: Vec<(PatternTarget, Vec<String>)> = Vec::new();
    for filter in filters {
        let phrase = filter_phrase(filter);
        match kinds
            .iter_mut()
            .find(|(target, _)| *target == filter.target())
        {
            Some((_, alternatives)) => alternatives.push(phrase),
            None => kinds.push((filter.target(), vec![phrase])),
        }
    }
    let several_kinds = kinds.len() > 1;
    kinds
        .into_iter()
        .map(|(_, alternatives)| {
            let phrase = list_phrase(&alternatives, "or");
            if several_kinds && alternatives.len() > 1 {
                format!("({phrase})")
            } else {
                phrase
            }
        })
        .collect::<Vec<_>>()
        .join(" and ")
}

/// Joins phrases as an English list, such as `'a', 'b' and 'c'`.
pub(crate) fn list_phrase(phrases: &[String], conjunction: &str) -> String {
    match phrases {
        [] => String::new(),
        [single] => single.clone(),
        [init @ .., last] => format!("{} {conjunction} {last}", init.join(", ")),
    }
}

/// Describes one selector and its exclusions, such as `in path 'src/**' except 'src/lib.rs'`.
pub(crate) fn filter_phrase(filter: &Filter) -> String {
    let negation = if filter.is_matching() { "" } else { "not " };
    let target = target_phrase(filter);
    let patterns = pattern_phrase(filter);
    format!("{negation}{target} {patterns}")
}

/// Quotes a selector's pattern as written, followed by its exclusions.
///
/// An exclusion on the selector's own target is quoted alone, such as
/// `'src/**' except 'src/lib.rs'`; any other exclusion names its target, such as
/// `'src/**' except in folder 'src/legacy/**'`.
pub(crate) fn pattern_phrase(filter: &Filter) -> String {
    let mut phrase = format!("'{}'", filter.pattern().source());
    for exclusion in filter.exclusions() {
        phrase.push_str(" except ");
        if exclusion.target() == filter.target() && exclusion.is_matching() {
            phrase.push_str(&pattern_phrase(exclusion));
        } else {
            phrase.push_str(&filter_phrase(exclusion));
        }
    }
    phrase
}

fn target_phrase(filter: &Filter) -> &'static str {
    match filter.target() {
        PatternTarget::Filename => "with name",
        PatternTarget::PathWithoutFilename => "in folder",
        PatternTarget::Path if filter.pattern().syntax() == PatternSyntax::Literal => "in file",
        PatternTarget::Path => "in path",
        PatternTarget::TypeName | PatternTarget::ModulePath => "matching",
    }
}

#[cfg(test)]
mod tests {
    use super::{
        RuleDescription, filter_phrase, list_phrase, mood, pattern_phrase, selector_phrase,
        subject_phrase, target_selector_phrase,
    };
    use crate::common::{Pattern, RegexFactory, pattern};

    #[test]
    fn describes_selectors_as_written_and_joined_with_and() {
        let factory = RegexFactory::default();
        let folder = factory
            .folder_matcher("src/ui/**")
            .expect("fixture glob should compile");
        let name = factory
            .filename_matcher("*_view.rs")
            .expect("fixture glob should compile");
        let file = factory
            .exact_file_matcher("src/lib.rs")
            .expect("fixture path should compile");
        let service = factory
            .type_name_matcher("*Service")
            .expect("fixture glob should compile");

        assert_eq!(
            selector_phrase(&[folder.clone(), name]),
            "in folder 'src/ui/**' and with name '*_view.rs'"
        );
        assert_eq!(filter_phrase(&file), "in file 'src/lib.rs'");
        assert_eq!(
            filter_phrase(&folder.not_matching()),
            "not in folder 'src/ui/**'"
        );
        assert_eq!(subject_phrase("files", &[]), "files");
        assert_eq!(
            subject_phrase("types", &[file, service]),
            "types in file 'src/lib.rs' and matching '*Service'"
        );
        assert_eq!(list_phrase(&[], "and"), "");
        assert_eq!(list_phrase(&["'a'".to_owned()], "and"), "'a'");
        let names = ["'a'".to_owned(), "'b'".to_owned(), "'c'".to_owned()];
        assert_eq!(list_phrase(&names, "or"), "'a', 'b' or 'c'");
        assert_eq!(mood(false), "should");
        assert_eq!(mood(true), "should not");
    }

    #[test]
    fn lists_target_selectors_of_one_kind_as_alternatives() {
        let factory = RegexFactory::default();
        let path = |glob: &str| {
            factory
                .path_matcher(glob)
                .expect("fixture glob should compile")
        };
        let folder = factory
            .folder_matcher("src/shared")
            .expect("fixture glob should compile");
        let name = factory
            .filename_matcher("types.rs")
            .expect("fixture glob should compile");

        assert_eq!(target_selector_phrase(&[]), "");
        assert_eq!(
            target_selector_phrase(&[folder.clone(), name.clone()]),
            "in folder 'src/shared' and with name 'types.rs'"
        );
        assert_eq!(
            target_selector_phrase(&[path("src/db/**"), path("src/cache/**")]),
            "in path 'src/db/**' or in path 'src/cache/**'"
        );
        assert_eq!(
            target_selector_phrase(&[path("src/db/**"), name, path("src/cache/**"), folder]),
            "(in path 'src/db/**' or in path 'src/cache/**') and with name 'types.rs' and in folder 'src/shared'"
        );
    }

    #[test]
    fn describes_exclusions_after_their_selector() {
        let factory = RegexFactory::default();
        let same_target = factory
            .path_matcher(pattern("src/**").except("src/lib.rs"))
            .expect("fixture glob should compile");
        let other_target = factory
            .path_matcher(pattern("src/**").except_in_folder("src/legacy/**"))
            .expect("fixture glob should compile");

        assert_eq!(
            filter_phrase(&same_target),
            "in path 'src/**' except 'src/lib.rs'"
        );
        assert_eq!(
            filter_phrase(&other_target),
            "in path 'src/**' except in folder 'src/legacy/**'"
        );
        assert_eq!(
            pattern_phrase(&other_target),
            "'src/**' except in folder 'src/legacy/**'"
        );
    }

    #[test]
    fn lists_each_glob_once_and_skips_regexes_and_literals() {
        let factory = RegexFactory::default();
        let glob = factory
            .path_matcher(pattern("src/**").except("src/lib.rs"))
            .expect("fixture glob should compile");
        let same_glob = factory
            .path_matcher("src/**")
            .expect("fixture glob should compile");
        let literal = factory
            .exact_file_matcher("src/main.rs")
            .expect("fixture path should compile");
        let regex = Pattern::regex("src/.*").expect("fixture regex should compile");

        let description = RuleDescription::new("files in path 'src/**' should have no cycles")
            .with_reason(Some("cycles block incremental builds"))
            .with_filters([&glob, &same_glob, &literal])
            .with_pattern(&regex);

        assert_eq!(
            description.sentence(),
            "files in path 'src/**' should have no cycles"
        );
        assert_eq!(
            description.reason(),
            Some("cycles block incremental builds")
        );
        assert_eq!(
            description.compiled(),
            [
                (
                    "src/**".to_owned(),
                    r"\A(?:src(?:/.*)?|src\.rs)\z".to_owned()
                ),
                ("src/lib.rs".to_owned(), r"\A(?:src/lib\.rs)\z".to_owned()),
            ]
        );
    }
}

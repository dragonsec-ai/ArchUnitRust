use std::error::Error;
use std::fmt;

use regex::{Regex, RegexBuilder};

/// The user-facing syntax from which a [`Pattern`] was compiled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PatternSyntax {
    /// Portable path glob syntax.
    Glob,
    /// Rust [`regex`](https://docs.rs/regex) syntax.
    Regex,
    /// Every character is matched literally.
    Literal,
}

/// Pattern compilation options.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct PatternOptions {
    /// Match ASCII and Unicode letters without regard to case.
    pub case_insensitive: bool,
}

impl PatternOptions {
    /// Creates the default case-sensitive options.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            case_insensitive: false,
        }
    }

    /// Returns options configured for case-sensitive or case-insensitive matching.
    #[must_use]
    pub const fn case_insensitive(mut self, enabled: bool) -> Self {
        self.case_insensitive = enabled;
        self
    }
}

/// A user pattern compiled to the regular-expression substrate used by every matcher.
///
/// Patterns match a complete candidate. Use `**` in a glob or `.*` in a regular expression when a
/// prefix or suffix is intentionally unconstrained.
#[derive(Debug, Clone)]
pub struct Pattern {
    source: String,
    syntax: PatternSyntax,
    regex: Regex,
    case_insensitive: bool,
}

impl Pattern {
    /// Compiles a portable, case-sensitive glob.
    ///
    /// The supported wildcards are `*`, `**`, `?`, character classes such as `[abc]` and `[a-z]`,
    /// and negated character classes such as `[!0-9]`. Backslashes are path separators rather than
    /// escapes so one glob behaves the same on every host OS, and `.` segments such as a leading
    /// `./` are dropped. Braces are rejected: `{a,b}` is no glob syntax here.
    pub fn glob(glob: impl AsRef<str>) -> Result<Self, PatternError> {
        Self::glob_with(glob, PatternOptions::default())
    }

    /// Compiles a glob with explicit options.
    pub fn glob_with(glob: impl AsRef<str>, options: PatternOptions) -> Result<Self, PatternError> {
        let source = glob.as_ref();
        let normalized = normalized_glob(source)?;
        let body =
            glob_to_regex(&normalized).map_err(|message| PatternError::new(source, message))?;
        Self::compile(source, PatternSyntax::Glob, &body, options)
    }

    /// Compiles a glob that matches complete source paths, as `in_path` does.
    ///
    /// A trailing `/` names a directory, so `src/db/` matches what `src/db/**` matches instead of
    /// nothing. A glob for everything below a directory also matches the module file next to the
    /// directory, so `src/db/**` matches `src/db.rs`: since Rust 2018, `src/db.rs` is the file of
    /// the module whose other files are in `src/db/`.
    pub(crate) fn path_glob_with(
        glob: impl AsRef<str>,
        options: PatternOptions,
    ) -> Result<Self, PatternError> {
        let source = glob.as_ref();
        let mut normalized = normalized_glob(source)?;
        if names_directory(source) && normalized != "/" && !normalized.ends_with("**") {
            normalized.push_str("/**");
        }
        let mut body =
            glob_to_regex(&normalized).map_err(|message| PatternError::new(source, message))?;
        if let Some(directory) = normalized.strip_suffix("/**") {
            if !directory.is_empty() && !directory.ends_with('/') {
                let module_file = glob_to_regex(&format!("{directory}.rs"))
                    .map_err(|message| PatternError::new(source, message))?;
                body = format!("{body}|{module_file}");
            }
        }
        Self::compile(source, PatternSyntax::Glob, &body, options)
    }

    /// Compiles a glob that matches paths into a crate, as `depend_on_external_modules` does.
    ///
    /// The glob matches the path it names and every path below it, so `std::fs` matches
    /// `std::fs::read_to_string` and `std` matches every path into `std`. A leading or trailing
    /// `::` is dropped, so `::std::fs` and `std::fs::` match what `std::fs` matches.
    pub(crate) fn module_glob_with(
        glob: impl AsRef<str>,
        options: PatternOptions,
    ) -> Result<Self, PatternError> {
        let source = glob.as_ref();
        let path = source.trim();
        let path = path.strip_prefix("::").unwrap_or(path);
        let path = path.strip_suffix("::").unwrap_or(path);
        let normalized =
            normalized_glob(path).map_err(|error| PatternError::new(source, error.message()))?;
        let body =
            glob_to_regex(&normalized).map_err(|message| PatternError::new(source, message))?;
        Self::compile(
            source,
            PatternSyntax::Glob,
            &format!("{body}(?:::.*)?"),
            options,
        )
    }

    /// Compiles a regular expression with complete-candidate matching.
    pub fn regex(expression: impl AsRef<str>) -> Result<Self, PatternError> {
        Self::regex_with(expression, PatternOptions::default())
    }

    /// Compiles a regular expression with explicit options.
    pub fn regex_with(
        expression: impl AsRef<str>,
        options: PatternOptions,
    ) -> Result<Self, PatternError> {
        let source = expression.as_ref();
        if source.trim().is_empty() {
            return Err(PatternError::new(source, "regular expression is empty"));
        }
        Self::compile(source, PatternSyntax::Regex, source, options)
    }

    /// Compiles a complete literal string, including characters meaningful to globs and regexes.
    pub fn literal(literal: impl AsRef<str>) -> Result<Self, PatternError> {
        Self::literal_with(literal, PatternOptions::default())
    }

    /// Compiles a complete literal string with explicit options.
    pub fn literal_with(
        literal: impl AsRef<str>,
        options: PatternOptions,
    ) -> Result<Self, PatternError> {
        let source = literal.as_ref();
        let normalized = normalize_separators(source);
        if normalized.is_empty() {
            return Err(PatternError::new(source, "literal is empty"));
        }
        Self::compile(
            source,
            PatternSyntax::Literal,
            &regex::escape(&normalized),
            options,
        )
    }

    /// Returns the pattern exactly as the user supplied it.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Returns whether this pattern originated as a glob or a regular expression.
    #[must_use]
    pub const fn syntax(&self) -> PatternSyntax {
        self.syntax
    }

    /// Returns whether the complete normalized candidate matches.
    #[must_use]
    pub fn matches(&self, candidate: &str) -> bool {
        self.regex.is_match(&normalize_separators(candidate))
    }

    /// Returns the compiled regular expression for failure reports.
    ///
    /// Case-insensitive matching is configured on the compiled matcher, so it is shown as the
    /// equivalent inline `(?i)` flag.
    pub(crate) fn display_regex(&self) -> String {
        if self.case_insensitive {
            format!("(?i){}", self.regex.as_str())
        } else {
            self.regex.as_str().to_owned()
        }
    }

    /// Wraps a regular expression that another pattern syntax, such as a slice capture, was
    /// compiled to, so that reports can show it like any other pattern.
    pub(crate) fn from_compiled(source: &str, syntax: PatternSyntax, regex: Regex) -> Self {
        Self {
            source: source.to_owned(),
            syntax,
            regex,
            case_insensitive: false,
        }
    }

    /// Replaces this pattern's match in a normalized candidate.
    ///
    /// Rust `regex` replacement syntax is supported, including `$1` and `${name}` captures. Because
    /// every [`Pattern`] is anchored, a matching replacement always covers the complete candidate.
    #[must_use]
    pub fn replace(&self, candidate: &str, replacement: &str) -> String {
        self.regex
            .replace(&normalize_separators(candidate), replacement)
            .into_owned()
    }

    fn compile(
        source: &str,
        syntax: PatternSyntax,
        body: &str,
        options: PatternOptions,
    ) -> Result<Self, PatternError> {
        let anchored = format!(r"\A(?:{body})\z");
        let regex = RegexBuilder::new(&anchored)
            .case_insensitive(options.case_insensitive)
            .build()
            .map_err(|error| PatternError::new(source, error.to_string()))?;

        Ok(Self {
            source: source.to_owned(),
            syntax,
            regex,
            case_insensitive: options.case_insensitive,
        })
    }
}

impl fmt::Display for Pattern {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "\"{}\"", self.source)
    }
}

/// An invalid glob or regular expression supplied by the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternError {
    pattern: String,
    message: String,
}

impl PatternError {
    fn new(pattern: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            pattern: pattern.into(),
            message: message.into(),
        }
    }

    /// Returns the pattern that could not be compiled.
    #[must_use]
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    /// Returns the compiler's useful reason without the surrounding context.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for PatternError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "invalid pattern \"{}\": {}",
            self.pattern, self.message
        )
    }
}

impl Error for PatternError {}

/// Normalizes a glob's separators and rejects braces, which users write for alternatives.
fn normalized_glob(source: &str) -> Result<String, PatternError> {
    if source.contains(['{', '}']) {
        return Err(PatternError::new(
            source,
            "braces are not glob syntax here; write each alternative as its own pattern",
        ));
    }
    let normalized = normalize_separators(source);
    if normalized.is_empty() {
        return Err(PatternError::new(source, "glob is empty"));
    }
    Ok(normalized)
}

/// Returns whether a pattern ends with a separator, as `src/db/` does.
fn names_directory(source: &str) -> bool {
    source.trim().ends_with(['/', '\\'])
}

fn normalize_separators(value: &str) -> String {
    let replaced = value.trim().replace('\\', "/");
    if replaced == "/" {
        return replaced;
    }

    let leading = replaced.starts_with('/');
    let normalized = replaced
        .split('/')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect::<Vec<_>>()
        .join("/");

    if leading && !normalized.is_empty() {
        format!("/{normalized}")
    } else {
        normalized
    }
}

fn glob_to_regex(glob: &str) -> Result<String, &'static str> {
    let characters = glob.chars().collect::<Vec<_>>();
    let mut expression = String::with_capacity(glob.len() * 2);
    let mut index = 0;

    while index < characters.len() {
        let character = characters[index];

        if character == '/'
            && characters.get(index + 1) == Some(&'*')
            && characters.get(index + 2) == Some(&'*')
        {
            if index + 3 == characters.len() {
                expression.push_str("(?:/.*)?");
                index += 3;
                continue;
            }
            if characters.get(index + 3) == Some(&'/') {
                expression.push_str("/(?:.*/)?");
                index += 4;
                continue;
            }
        }

        match character {
            '*' if characters.get(index + 1) == Some(&'*') => {
                if characters.get(index + 2) == Some(&'/') {
                    expression.push_str("(?:.*/)?");
                    index += 3;
                } else {
                    expression.push_str(".*");
                    index += 2;
                }
            }
            '*' => {
                expression.push_str("[^/]*");
                index += 1;
            }
            '?' => {
                expression.push_str("[^/]");
                index += 1;
            }
            '[' => {
                let (class, next_index) = character_class(&characters, index)?;
                expression.push_str(&class);
                index = next_index;
            }
            value => {
                push_regex_literal(&mut expression, value);
                index += 1;
            }
        }
    }

    Ok(expression)
}

fn character_class(characters: &[char], start: usize) -> Result<(String, usize), &'static str> {
    let mut end = start + 1;
    while end < characters.len() && characters[end] != ']' {
        end += 1;
    }
    if end == characters.len() {
        return Err("character class is not closed");
    }
    if end == start + 1 {
        return Err("character class is empty");
    }

    let contents = &characters[start + 1..end];
    let mut class = String::from("[");
    let mut content_index = 0;
    if contents.first() == Some(&'!') {
        class.push('^');
        content_index = 1;
    } else if contents.first() == Some(&'^') {
        class.push_str(r"\^");
        content_index = 1;
    }
    if content_index == contents.len() {
        return Err("character class has no members");
    }

    for character in &contents[content_index..] {
        match character {
            '\\' | ']' => {
                class.push('\\');
                class.push(*character);
            }
            _ => class.push(*character),
        }
    }
    class.push(']');
    Ok((class, end + 1))
}

fn push_regex_literal(expression: &mut String, character: char) {
    if matches!(
        character,
        '.' | '+' | '(' | ')' | '|' | '^' | '$' | '{' | '}' | '\\'
    ) {
        expression.push('\\');
    }
    expression.push(character);
}

#[cfg(test)]
mod tests {
    use super::{Pattern, PatternOptions, PatternSyntax};

    #[test]
    fn matches_glob_wildcards_without_crossing_segments() {
        let pattern = Pattern::glob("src/*/mod?.[rR][sS]").expect("fixture glob should compile");

        assert!(pattern.matches("src/api/mod1.rs"));
        assert!(pattern.matches(r"src\api\modx.RS"));
        assert!(!pattern.matches("src/api/internal/mod1.rs"));
        assert!(!pattern.matches("src/api/mod10.rs"));
    }

    #[test]
    fn double_star_crosses_zero_or_more_segments() {
        let between = Pattern::glob("src/**/handler.rs").expect("fixture glob should compile");
        let suffix = Pattern::glob("src/**").expect("fixture glob should compile");
        let prefix = Pattern::glob("**/handler.rs").expect("fixture glob should compile");

        for candidate in ["src/handler.rs", "src/api/handler.rs", "src/a/b/handler.rs"] {
            assert!(between.matches(candidate), "{candidate} should match");
        }
        for candidate in ["src", "src/api", "src/api/handler.rs"] {
            assert!(suffix.matches(candidate), "{candidate} should match");
        }
        assert!(prefix.matches("handler.rs"));
        assert!(prefix.matches("src/api/handler.rs"));
    }

    #[test]
    fn supports_negated_character_classes() {
        let pattern = Pattern::glob("src/[!0-9]*.rs").expect("fixture glob should compile");

        assert!(pattern.matches("src/handler.rs"));
        assert!(!pattern.matches("src/1handler.rs"));
    }

    #[test]
    fn treats_regex_metacharacters_as_glob_literals() {
        let pattern = Pattern::glob("src/file+(1).rs").expect("fixture glob should compile");

        assert!(pattern.matches("src/file+(1).rs"));
        assert!(!pattern.matches("src/file111.rs"));
    }

    #[test]
    fn anchors_globs_and_regular_expressions() {
        let glob = Pattern::glob("api").expect("fixture glob should compile");
        let regex = Pattern::regex("api").expect("fixture regex should compile");

        assert!(glob.matches("api"));
        assert!(regex.matches("api"));
        assert!(!glob.matches("src/api"));
        assert!(!regex.matches("src/api"));
    }

    #[test]
    fn literal_patterns_escape_every_metacharacter() {
        let pattern =
            Pattern::literal(r"src\handler_v[1]+.rs").expect("fixture literal should compile");

        assert!(pattern.matches("src/handler_v[1]+.rs"));
        assert!(!pattern.matches("src/handler_v1.rs"));
        assert_eq!(pattern.syntax(), PatternSyntax::Literal);
    }

    #[test]
    fn regex_is_the_escape_hatch() {
        let pattern = Pattern::regex(r"src/(api|web)/[a-z_]+\.rs")
            .expect("fixture regular expression should compile");

        assert!(pattern.matches("src/api/handler.rs"));
        assert!(pattern.matches("src/web/router.rs"));
        assert!(!pattern.matches("src/db/repository.rs"));
        assert_eq!(pattern.syntax(), PatternSyntax::Regex);
    }

    #[test]
    fn matching_is_case_sensitive_unless_requested() {
        let strict = Pattern::glob("src/API/**").expect("fixture glob should compile");
        let insensitive =
            Pattern::glob_with("src/API/**", PatternOptions::new().case_insensitive(true))
                .expect("fixture glob should compile");

        assert!(!strict.matches("src/api/handler.rs"));
        assert!(insensitive.matches("src/api/handler.rs"));
    }

    #[test]
    fn displays_the_compiled_regex_with_an_equivalent_case_flag() {
        let strict = Pattern::glob("src/ui/**").expect("fixture glob should compile");
        let insensitive =
            Pattern::glob_with("src/UI/**", PatternOptions::new().case_insensitive(true))
                .expect("fixture glob should compile");

        assert_eq!(strict.display_regex(), r"\A(?:src/ui(?:/.*)?)\z");
        assert_eq!(insensitive.display_regex(), r"(?i)\A(?:src/UI(?:/.*)?)\z");
        for pattern in [&strict, &insensitive] {
            let displayed =
                regex::Regex::new(&pattern.display_regex()).expect("displayed regex compiles");
            for candidate in [
                "src/ui",
                "src/ui/a.rs",
                "src/UI/b/c.rs",
                "src/uix",
                "lib/src/ui",
            ] {
                assert_eq!(
                    displayed.is_match(candidate),
                    pattern.matches(candidate),
                    "{candidate}"
                );
            }
        }
    }

    #[test]
    fn retains_the_user_source_for_diagnostics() {
        let pattern = Pattern::glob(r"src\api\**").expect("fixture glob should compile");

        assert_eq!(pattern.source(), r"src\api\**");
        assert_eq!(pattern.to_string(), r#""src\api\**""#);
    }

    #[test]
    fn replaces_complete_normalized_candidates_with_capture_groups() {
        let pattern = Pattern::regex(r"src/([^/]+)/.*\.rs")
            .expect("fixture regular expression should compile");

        assert_eq!(
            pattern.replace(r"src\application\service.rs", "$1"),
            "application"
        );
        assert_eq!(
            pattern.replace("tests/application/service.rs", "$1"),
            "tests/application/service.rs"
        );
    }

    #[test]
    fn drops_dot_segments_and_rejects_braces() {
        let dotted = Pattern::glob("./src/./db/**").expect("fixture glob should compile");
        let literal = Pattern::literal(r".\src\db.rs").expect("fixture literal should compile");
        let braces = Pattern::glob("src/{db,cache}/**").expect_err("braces should be rejected");

        assert!(dotted.matches("src/db/pool.rs"));
        assert_eq!(dotted.source(), "./src/./db/**");
        assert!(literal.matches("src/db.rs"));
        assert_eq!(braces.pattern(), "src/{db,cache}/**");
        assert!(braces.message().contains("each alternative"));
    }

    #[test]
    fn a_path_glob_for_a_directory_also_matches_its_module_file() {
        let directory = Pattern::path_glob_with("src/database/**", PatternOptions::new())
            .expect("fixture glob should compile");
        let wildcard = Pattern::path_glob_with("src/*/**", PatternOptions::new())
            .expect("fixture glob should compile");
        let plain = Pattern::glob("src/database/**").expect("fixture glob should compile");

        assert!(directory.matches("src/database.rs"));
        assert!(directory.matches("src/database/pool.rs"));
        assert!(!directory.matches("src/database_admin.rs"));
        assert!(wildcard.matches("src/api.rs"));
        assert!(!plain.matches("src/database.rs"));
        assert_eq!(
            directory.display_regex(),
            r"\A(?:src/database(?:/.*)?|src/database\.rs)\z"
        );
    }

    #[test]
    fn a_path_glob_with_a_trailing_separator_names_a_directory() {
        let directory = Pattern::path_glob_with("src/db/", PatternOptions::new())
            .expect("fixture glob should compile");
        let windows = Pattern::path_glob_with(r"src\db\", PatternOptions::new())
            .expect("fixture glob should compile");
        let plain = Pattern::glob("src/db/").expect("fixture glob should compile");

        for pattern in [&directory, &windows] {
            assert!(pattern.matches("src/db/pool.rs"));
            assert!(pattern.matches("src/db"));
        }
        assert_eq!(directory.source(), "src/db/");
        assert!(plain.matches("src/db"));
        assert!(!plain.matches("src/db/pool.rs"));
    }

    #[test]
    fn reports_invalid_patterns_with_context() {
        let empty = Pattern::glob(" ").expect_err("empty glob should fail");
        let unclosed = Pattern::glob("src/[api").expect_err("unclosed class should fail");
        let regex = Pattern::regex("(").expect_err("invalid regex should fail");

        assert_eq!(empty.pattern(), " ");
        assert!(empty.message().contains("empty"));
        assert!(unclosed.message().contains("not closed"));
        assert!(regex.to_string().contains("invalid pattern \"(\""));
    }
}

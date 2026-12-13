use crate::{
    common::{ArchUnitError, RuleDescription},
    testing::{
        ColorChoice, ColorUtils, TestResult, TestResultOptions, TestViolation, ViolationFactory,
    },
    violation::Violation,
};

/// The width of the `Rule:`, `Because:` and `Compiled:` labels, under which values align.
const LABEL_WIDTH: usize = 10;

const CLOSING_NOTE: &str = "Architecture rules record deliberate design decisions, so usually the right fix is to change the code. Edit, skip or loosen this rule only if your task includes that, or if you are sure the rule itself is wrong or outdated. Changing or working around a rule just to make the tests pass or to get unblocked is never the right fix.";

/// Shapes structured violations into a framework-neutral pass flag and complete message.
#[derive(Debug, Clone, Copy, Default)]
pub struct ResultFactory;

impl ResultFactory {
    /// Shapes violations using auto color detection and the expectation that the rule passes.
    pub fn from_violations(violations: &[Violation]) -> TestResult {
        Self::from_violations_with_options(violations, &TestResultOptions::default())
    }

    /// Shapes violations with explicit color and pass-expectation options.
    pub fn from_violations_with_options(
        violations: &[Violation],
        options: &TestResultOptions,
    ) -> TestResult {
        Self::from_described_violations(None, violations, options)
    }

    /// Shapes violations below the description of the rule that produced them.
    pub(crate) fn from_described_violations(
        description: Option<&RuleDescription>,
        violations: &[Violation],
        options: &TestResultOptions,
    ) -> TestResult {
        let observed_pass = violations.is_empty();
        let expected_pass = options.expects_to_pass();
        let passed = observed_pass == expected_pass;

        match (observed_pass, expected_pass) {
            (true, true) => TestResult::new(
                true,
                ColorUtils::green("No architecture violations found.", options.color()),
            ),
            (true, false) => TestResult::new(
                false,
                ColorUtils::red_bold(
                    "Expected architecture violations, but none were found.",
                    options.color(),
                ),
            ),
            (false, _) => {
                let formatted = violations
                    .iter()
                    .map(ViolationFactory::from_violation)
                    .collect::<Vec<_>>();
                let has_rule_violation = violations
                    .iter()
                    .any(|violation| violation.as_empty_test().is_none());
                let closing_note = expected_pass && has_rule_violation;
                TestResult::new(
                    passed,
                    format_violations(
                        description,
                        &formatted,
                        closing_note,
                        expected_pass,
                        options,
                    ),
                )
            }
        }
    }

    /// Shapes an architecture-check error using auto color detection.
    pub fn from_error(error: &ArchUnitError) -> TestResult {
        Self::from_error_with_options(error, &TestResultOptions::default())
    }

    /// Shapes an architecture-check error with explicit presentation options.
    ///
    /// A check error never satisfies an inverted architecture expectation because no verdict was
    /// reached.
    pub fn from_error_with_options(
        error: &ArchUnitError,
        options: &TestResultOptions,
    ) -> TestResult {
        let context = match error {
            ArchUnitError::User(_) => "Architecture rule is invalid",
            ArchUnitError::Technical(_) => "Architecture check could not run",
        };
        TestResult::new(
            false,
            ColorUtils::red_bold(format!("{context}: {error}"), options.color()),
        )
    }
}

fn format_violations(
    description: Option<&RuleDescription>,
    violations: &[TestViolation],
    closing_note: bool,
    expected_pass: bool,
    options: &TestResultOptions,
) -> String {
    let count = violations.len();
    let noun = if count == 1 {
        "violation"
    } else {
        "violations"
    };
    let title = if expected_pass {
        ColorUtils::red_bold(
            format!("Found {count} architecture {noun}:"),
            options.color(),
        )
    } else {
        ColorUtils::green_bold(
            format!("Found {count} architecture {noun}, as expected:"),
            options.color(),
        )
    };
    let mut lines = vec![title, String::new()];
    if let Some(description) = description {
        lines.extend(header_lines(description, options.color()));
        lines.push(String::new());
    }

    for (index, violation) in violations.iter().enumerate() {
        let number = format!("  {}. ", index + 1);
        let indent = " ".repeat(number.len());
        let heading = format!("{number}{}", violation.message);
        lines.push(ColorUtils::yellow(heading, options.color()));
        for line in violation.details.lines() {
            lines.push(format!("{indent}{line}"));
        }
        if index + 1 < count {
            lines.push(String::new());
        }
    }

    if closing_note {
        lines.push(String::new());
        lines.push(ColorUtils::dim(CLOSING_NOTE, options.color()));
    }

    lines.join("\n")
}

fn header_lines(description: &RuleDescription, color: ColorChoice) -> Vec<String> {
    let bold = |line: &str| ColorUtils::bold(line, color);
    let mut lines = vec![labeled("Rule:", description.sentence(), color, bold)];
    if let Some(reason) = description.reason() {
        lines.push(labeled("Because:", reason, color, str::to_owned));
    }
    for (index, (source, regex)) in description.compiled().iter().enumerate() {
        let label = if index == 0 {
            "Compiled: "
        } else {
            "          "
        };
        let line = format!("{label}'{source}' = /{regex}/");
        lines.push(ColorUtils::dim(line, color));
    }
    lines
}

/// Renders a dimmed label and its text, with continuation lines aligned under the text.
fn labeled(label: &str, text: &str, color: ColorChoice, style: impl Fn(&str) -> String) -> String {
    text.split('\n')
        .enumerate()
        .map(|(index, line)| {
            let prefix = if index == 0 {
                ColorUtils::dim(format!("{label:<LABEL_WIDTH$}"), color)
            } else {
                " ".repeat(LABEL_WIDTH)
            };
            format!("{prefix}{}", style(line))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use crate::{
        common::{
            ArchUnitError, DependencyLocation, Edge, EmptyTestViolation, ImportKind, ProjectedEdge,
            RegexFactory, RuleDescription, TechnicalError, UserError,
        },
        files::FileDependencyViolation,
        testing::{ColorChoice, ResultFactory, TestResultOptions},
        violation::Violation,
    };

    const CLOSING_NOTE: &str = "Architecture rules record deliberate design decisions, so usually the right fix is to change the code. Edit, skip or loosen this rule only if your task includes that, or if you are sure the rule itself is wrong or outdated. Changing or working around a rule just to make the tests pass or to get unblocked is never the right fix.";

    fn empty_violation(subject: &str) -> Violation {
        Violation::from(EmptyTestViolation::new(subject, []))
    }

    fn dependency_violation(line: usize) -> Violation {
        let location = DependencyLocation::new(line, 5, ImportKind::Use, "use crate::db::query");
        let edge = Edge::new("src/ui.rs", "src/db.rs", false, [ImportKind::Use])
            .with_locations([location]);
        Violation::from(FileDependencyViolation::new(
            ProjectedEdge::new("src/ui.rs", "src/db.rs", [edge]),
            true,
        ))
    }

    fn description() -> RuleDescription {
        let factory = RegexFactory::default();
        let ui = factory
            .folder_matcher("src/ui/**")
            .expect("fixture glob should compile");
        let db = factory
            .path_matcher("src/db.rs")
            .expect("fixture glob should compile");
        RuleDescription::new(
            "files in folder 'src/ui/**' should not depend on files in path 'src/db.rs'",
        )
        .with_reason(Some("the UI reaches data only through services"))
        .with_filters([&ui, &db])
    }

    fn plain_options() -> TestResultOptions {
        TestResultOptions::new().with_color(ColorChoice::Never)
    }

    #[test]
    fn empty_list_is_a_plain_success_by_default() {
        let result = ResultFactory::from_violations_with_options(&[], &plain_options());

        assert!(result.passed);
        assert_eq!(result.message, "No architecture violations found.");
    }

    #[test]
    fn an_empty_test_is_a_numbered_failure_without_the_closing_note() {
        let result = ResultFactory::from_violations_with_options(
            &[empty_violation("files")],
            &plain_options(),
        );

        assert!(!result.passed);
        assert_eq!(
            result.message,
            "Found 1 architecture violation:\n\n  1. Empty test: this rule found no files to check, so it checks nothing.\n     This check is deliberate: a rule that selects no files always passes and protects nothing.\n     Usually the pattern has a typo, or the files were moved or renamed.\n     If the selection is meant to be empty, or you have another clear reason, you can turn this check off with CheckOptions::new().with_allow_empty_tests(true)."
        );
    }

    #[test]
    fn rule_violations_end_with_one_closing_note() {
        let result = ResultFactory::from_violations_with_options(
            &[dependency_violation(3), empty_violation("files")],
            &plain_options(),
        );

        assert!(!result.passed);
        assert!(
            result
                .message
                .starts_with("Found 2 architecture violations:\n\n  1. File 'src/ui.rs'")
        );
        assert!(result.message.contains("\n\n  2. Empty test: "));
        assert!(result.message.ends_with(&format!("\n\n{CLOSING_NOTE}")));
        assert_eq!(result.message.matches(CLOSING_NOTE).count(), 1);
    }

    #[test]
    fn the_rule_header_precedes_the_violations() {
        let result = ResultFactory::from_described_violations(
            Some(&description()),
            &[dependency_violation(3)],
            &plain_options(),
        );

        assert_eq!(
            result.message,
            format!(
                "Found 1 architecture violation:\n\nRule:     files in folder 'src/ui/**' should not depend on files in path 'src/db.rs'\nBecause:  the UI reaches data only through services\nCompiled: 'src/ui/**' = /\\A(?:src/ui(?:/.*)?)\\z/\n          'src/db.rs' = /\\A(?:src/db\\.rs)\\z/\n\n  1. File 'src/ui.rs' depends on forbidden file 'src/db.rs'.\n     src/ui.rs:3:5 -> src/db.rs   use crate::db::query\n\n{CLOSING_NOTE}"
            )
        );
    }

    #[test]
    fn continuation_lines_of_a_reason_align_under_its_first_line() {
        let description = RuleDescription::new("files should have no cycles")
            .with_reason(Some("cycles block separate releases\nsee ADR 12"));

        let result = ResultFactory::from_described_violations(
            Some(&description),
            &[empty_violation("files")],
            &plain_options(),
        );

        let expected = "\n\nRule:     files should have no cycles\nBecause:  cycles block separate releases\n          see ADR 12\n\n  1. Empty test: ";
        assert!(result.message.contains(expected), "{}", result.message);
    }

    #[test]
    fn rules_without_reason_or_globs_print_only_their_statement() {
        let description = RuleDescription::new("files should have no cycles");

        let result = ResultFactory::from_described_violations(
            Some(&description),
            &[empty_violation("files")],
            &plain_options(),
        );

        let expected = "Found 1 architecture violation:\n\nRule:     files should have no cycles\n\n  1. Empty test: ";
        assert!(result.message.starts_with(expected));
    }

    #[test]
    fn continuation_lines_align_with_two_digit_numbers() {
        let violations = (1..=10).map(dependency_violation).collect::<Vec<_>>();

        let result = ResultFactory::from_violations_with_options(&violations, &plain_options());

        let ninth =
            "\n  9. File 'src/ui.rs' depends on forbidden file 'src/db.rs'.\n     src/ui.rs:9:5";
        let tenth =
            "\n  10. File 'src/ui.rs' depends on forbidden file 'src/db.rs'.\n      src/ui.rs:10:5";
        assert!(result.message.contains(ninth));
        assert!(result.message.contains(tenth));
    }

    #[test]
    fn inverted_expectation_passes_on_violations_and_fails_on_none() {
        let options = plain_options().with_expected_to_pass(false);
        let expected_failure =
            ResultFactory::from_violations_with_options(&[dependency_violation(3)], &options);
        let unexpected_pass = ResultFactory::from_violations_with_options(&[], &options);

        assert!(expected_failure.passed);
        assert!(
            expected_failure
                .message
                .starts_with("Found 1 architecture violation, as expected:")
        );
        assert!(!expected_failure.message.contains(CLOSING_NOTE));
        assert!(!unexpected_pass.passed);
        assert_eq!(
            unexpected_pass.message,
            "Expected architecture violations, but none were found."
        );
    }

    #[test]
    fn explicit_color_is_deterministic_for_success_and_failure() {
        let options = TestResultOptions::new().with_color(ColorChoice::Always);
        let success = ResultFactory::from_violations_with_options(&[], &options);
        let failure = ResultFactory::from_described_violations(
            Some(&description()),
            &[dependency_violation(3)],
            &options,
        );

        assert_eq!(
            success.message,
            "\x1b[32mNo architecture violations found.\x1b[0m"
        );
        assert!(
            failure
                .message
                .starts_with("\x1b[1;31mFound 1 architecture violation:\x1b[0m")
        );
        let header = "\n\x1b[2mRule:     \x1b[0m\x1b[1mfiles in folder 'src/ui/**' should not depend on files in path 'src/db.rs'\x1b[0m\n\x1b[2mBecause:  \x1b[0mthe UI reaches";
        let compiled = "\x1b[2mCompiled: 'src/ui/**' = /\\A(?:src/ui(?:/.*)?)\\z/\x1b[0m";
        let violation =
            "\x1b[33m  1. File 'src/ui.rs' depends on forbidden file 'src/db.rs'.\x1b[0m";
        assert!(failure.message.contains(header));
        assert!(failure.message.contains(compiled));
        assert!(failure.message.contains(violation));
        assert!(
            failure
                .message
                .ends_with(&format!("\x1b[2m{CLOSING_NOTE}\x1b[0m"))
        );
    }

    #[test]
    fn check_errors_are_failures_even_for_an_inverted_expectation() {
        let options = plain_options().with_expected_to_pass(false);
        let user = ArchUnitError::from(UserError::new("the selector is invalid"));
        let technical = ArchUnitError::from(TechnicalError::new("Cargo metadata failed"));

        let user_result = ResultFactory::from_error_with_options(&user, &options);
        let technical_result = ResultFactory::from_error_with_options(&technical, &options);

        assert!(!user_result.passed);
        assert_eq!(
            user_result.message,
            "Architecture rule is invalid: archunit: the selector is invalid"
        );
        assert!(!technical_result.passed);
        assert_eq!(
            technical_result.message,
            "Architecture check could not run: archunit: Cargo metadata failed"
        );
    }
}

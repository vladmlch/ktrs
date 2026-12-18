//! The engine's part of the `ktlint` output, as the 2.0.0 jar prints it (tools/ktlint-oracle/cli-diff.sh runs the
//! same inputs against the jar): the engine's WARN log lines with their thread, and a file `-F` cannot settle.
//! The corpus files that crashed `standard:indent` and did not converge on 2.0.0-ALPHA-4 are both formatted by 2.0.0.
// TODO: an input that crashes a rule on 2.0.0, to cover the "Internal Error" output again.

mod ktlint_support;

use ktlint_support::Project;

const INDENT_CRASH_ON_ALPHA_4: &str = include_str!("../../../tools/ktlint-oracle/cli-diff-data/example-flow-09.kt");
const CONVERGING_SINCE_2_0_0: &str = include_str!("../../../tools/ktlint-oracle/cli-diff-data/AndroidDnsTest.kt");
/// A later format run finds correctable violations and leaves the text as it is.
const NOT_CONVERGING: &str =
    "import a.*\n\nfun f(a: Boolean) {\n    if (a) {\n        g()\n    } else @Suppress(\"UnstableApiUsage\") {\n        h()\n    }\n}\n";
const TIME: &str = r"\d{2}:\d{2}:\d{2}\.\d{3}";
const WILDCARD: &str = "NotConverging.kt:1:1: Wildcard import (cannot be auto-corrected) (standard:no-wildcard-imports)\n";

fn not_converging() -> Project {
    Project::new("nc", &[(".editorconfig", "root = true\n"), ("NotConverging.kt", NOT_CONVERGING)])
}

#[test]
fn format_does_not_crash_on_the_alpha_4_indent_crash_file() {
    let run = Project::new("crash", &[("Crash.kt", INDENT_CRASH_ON_ALPHA_4)]).run(&["-F", "--relative"]);
    assert_eq!(run.exit_code, 1, "{run:#?}");
    assert_no_line!(run.out, r".*Internal Error.*");
    run.assert_error_output_is_empty();
}

#[test]
fn lint_does_not_crash_on_the_alpha_4_indent_crash_file() {
    let run = Project::new("crash", &[("Crash.kt", INDENT_CRASH_ON_ALPHA_4)]).run(&["--relative"]);
    assert_no_line!(run.out, r".*Internal Error.*");
    run.assert_error_output_is_empty();
}

#[test]
fn format_converges_on_the_alpha_4_non_converging_file() {
    let run = Project::new("converge", &[("AndroidDnsTest.kt", CONVERGING_SINCE_2_0_0)]).run(&["-F", "--relative"]);
    assert_eq!(run.exit_code, 0, "{run:#?}");
    assert_no_line!(run.out, r".*Format was not able to resolve all violations.*");
}

/// What cannot be corrected is reported by each run that finds it: twice in the output and the summary.
#[test]
fn format_which_does_not_converge_warns_and_reports_the_lint_after_the_last_run() {
    let project = not_converging();
    let run = project.run(&["-F", "--relative", "--log-level=warn"]);
    assert_eq!(run.exit_code, 1, "{run:#?}");
    let out = run.out.replace("\r\n", "\n");
    let (warning, report) = out.split_once('\n').unwrap();
    assert_line!(
        warning,
        &format!(
            r"{TIME} \[pool-1-thread-1\] WARN io\.github\.ktlint\.core\.rule\.engine\.internal\.CodeFormatter -- Format was not able to resolve all violations which \(theoretically\) can be autocorrected in file .*NotConverging\.kt"
        )
    );
    assert!(report.starts_with(&format!("{WILDCARD}{WILDCARD}\nSummary of violations")), "{report}");
    for row in [
        "  | standard:annotation          |       2       |           0          |            0            |   2   |",
        "  | standard:no-wildcard-imports |       0       |           0          |            2            |   2   |",
        "  | standard:if-else-bracing     |       1       |           0          |            0            |   1   |",
        "  | Total                        |       7       |           0          |            2            |   9   |",
    ] {
        assert!(report.lines().any(|line| line == row), "{row}\n{report}");
    }
    let formatted = "fun f(a: Boolean) {\n    if (a) {\n        g()\n    } else {\n        @Suppress(\"UnstableApiUsage\") {\n            h()\n        }\n    }\n}\n";
    assert_eq!(project.read("NotConverging.kt"), format!("import a.*\n\n{formatted}"));
}

/// One run is the maximum then: the lint after it reports what a second run would have corrected.
#[test]
fn format_without_rerun_lints_after_its_single_run() {
    let run = not_converging().run(&["-F", "--relative", "--log-level=warn", "--no-rerun-format-after-autocorrect"]);
    assert_eq!(run.exit_code, 1, "{run:#?}");
    let lines: Vec<&str> = run.out.lines().collect();
    assert!(lines[0].ends_with("NotConverging.kt in 1 consecutive runs of format."), "{}", run.out);
    assert_eq!(lines[1], WILDCARD.trim_end());
    assert_eq!(lines[2], "NotConverging.kt:7:8: Expected newline after last annotation (can be auto-corrected) (standard:annotation)");
    assert!(lines[3].ends_with("ERROR io.github.ktlint.core.cli.internal.KtlintCommandLine -- Format was not able to autocorrect all errors that theoretically can be autocorrected."));
    assert!(lines.contains(&"  | Total                        |       5       |           1          |            1            |   7   |"));
}

#[test]
fn disabling_the_suppression_rule_logs_a_warning() {
    let files = [("A.kt", "val a = 1\n"), (".editorconfig", "root = true\n\n[*]\nktlint_internal_ktlint-suppression = disabled\n")];
    let run = Project::new("suppression", &files).run(&["--relative"]);
    assert_line!(
        run.out,
        &format!(
            r"{TIME} \[pool-1-thread-1\] WARN io\.github\.ktlint\.core\.rule\.engine\.internal\.rulefilter\.RuleExecutionRuleFilter -- Rule 'internal:ktlint-suppression' can not be disabled via the '\.editorconfig'"
        )
    );
}

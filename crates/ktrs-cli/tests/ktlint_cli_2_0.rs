//! What ktlint 2.0.0's CLI changed over 2.0.0-ALPHA-4 (and 1.8.0, which `--ktlint-version=1.8` keeps): expected
//! output recorded from the 2.0.0 jar (tools/ktlint-oracle/cli-diff.sh compares the same runs).

#[path = "ktlint_support/mod.rs"]
mod ktlint_support;

use ktlint_support::{Project, contains_line};

const V18: &str = "--ktlint-version=1.8";
const A_KT: &str = "fun foo( ) {\n  val x=1;\n}\n";

fn project() -> Project {
    Project::new("ktlint20", &[(".editorconfig", "root = true\n"), ("src/A.kt", A_KT)])
}

fn without_log_lines(out: &str) -> String {
    out.lines().filter(|line| !line.contains(" [main] ")).map(|line| format!("{line}\n")).collect()
}

#[test]
fn lint_reports_in_emit_order_with_the_autocorrect_hint_and_a_summary_table() {
    let run = project().run(&["--relative", "src/A.kt"]);
    assert_eq!(run.exit_code, 1, "{run:#?}");
    assert_eq!(
        without_log_lines(&run.out),
        "src/A.kt:1:9: No whitespace expected in empty parameter list (can be auto-corrected) (standard:function-signature)\n\
         src/A.kt:1:9: Unexpected whitespace (can be auto-corrected) (standard:parameter-list-spacing)\n\
         src/A.kt:1:9: Unexpected spacing after '(' (can be auto-corrected) (standard:paren-spacing)\n\
         src/A.kt:2:8: Missing spacing around '=' (can be auto-corrected) (standard:op-spacing)\n\
         src/A.kt:2:10: Unnecessary semicolon (can be auto-corrected) (standard:semicolon)\n\
         src/A.kt:2:1: Unexpected indentation (2) (should be 4) (can be auto-corrected) (standard:indent)\n\
         \n\
         Summary of violations (descending on total) by by rule:\n\
         \x20 |---------------------------------|---------------|----------------------|-------------------------|-------|\n\
         \x20 | Category                        | Autocorrected | Can be autocorrected | Cannot be autocorrected | Total |\n\
         \x20 |---------------------------------|---------------|----------------------|-------------------------|-------|\n\
         \x20 | standard:function-signature     |       0       |           1          |            0            |   1   |\n\
         \x20 | standard:indent                 |       0       |           1          |            0            |   1   |\n\
         \x20 | standard:op-spacing             |       0       |           1          |            0            |   1   |\n\
         \x20 | standard:parameter-list-spacing |       0       |           1          |            0            |   1   |\n\
         \x20 | standard:paren-spacing          |       0       |           1          |            0            |   1   |\n\
         \x20 | standard:semicolon              |       0       |           1          |            0            |   1   |\n\
         \x20 |---------------------------------|---------------|----------------------|-------------------------|-------|\n\
         \x20 | Total                           |       0       |           6          |            0            |   6   |\n\
         \x20 |---------------------------------|---------------|----------------------|-------------------------|-------|\n"
    );
}

#[test]
fn ktlint_1_8_lint_reports_by_position_without_hint_and_counts_per_rule() {
    let run = project().run(&[V18, "--relative", "src/A.kt"]);
    assert_eq!(run.exit_code, 1, "{run:#?}");
    let out = without_log_lines(&run.out);
    assert!(
        out.contains(
            "src/A.kt:2:1: Unexpected indentation (2) (should be 4) (standard:indent)\n\
             src/A.kt:2:8: Missing spacing around \"=\" (standard:op-spacing)\n\
             src/A.kt:2:10: Unnecessary semicolon (standard:no-semi)\n\
             \n\
             Summary error count (descending) by rule:\n"
        ),
        "{out}"
    );
}

#[test]
fn format_counts_the_autocorrected_errors_in_the_summary_table() {
    let project = project();
    let run = project.run(&["-F", "--relative", "src/A.kt"]);
    assert_eq!(run.exit_code, 0, "{run:#?}");
    assert_eq!(
        run.out.replace("\r\n", "\n"),
        "\n\
         Summary of violations (descending on total) by by rule:\n\
         \x20 |-----------------------------|---------------|----------------------|-------------------------|-------|\n\
         \x20 | Category                    | Autocorrected | Can be autocorrected | Cannot be autocorrected | Total |\n\
         \x20 |-----------------------------|---------------|----------------------|-------------------------|-------|\n\
         \x20 | standard:function-signature |       1       |           0          |            0            |   1   |\n\
         \x20 | standard:indent             |       1       |           0          |            0            |   1   |\n\
         \x20 | standard:op-spacing         |       1       |           0          |            0            |   1   |\n\
         \x20 | standard:semicolon          |       1       |           0          |            0            |   1   |\n\
         \x20 |-----------------------------|---------------|----------------------|-------------------------|-------|\n\
         \x20 | Total                       |       4       |           0          |            0            |   4   |\n\
         \x20 |-----------------------------|---------------|----------------------|-------------------------|-------|\n"
    );
    assert_eq!(project.read("src/A.kt"), "fun foo() {\n    val x = 1\n}\n");
    assert!(!project.dir().join("src/A.kt.tmp").exists());
    assert_eq!(project.run(&[V18, "-F", "--relative", "src/A.kt"]).out, "");
}

#[test]
fn no_rerun_format_after_autocorrect_is_a_hidden_option_since_2_0() {
    let project = project();
    let run = project.run(&["-F", "--no-rerun-format-after-autocorrect", "--relative", "src/A.kt"]);
    assert_eq!((run.exit_code, run.err.as_str()), (0, ""), "{run:#?}");
    assert!(!project.run(&["--help"]).out.contains("--no-rerun-format-after-autocorrect"));
    let run = project.run(&[V18, "-F", "--no-rerun-format-after-autocorrect", "src/A.kt"]);
    assert_eq!(run.exit_code, 1, "{run:#?}");
    assert!(contains_line(&run.err, "Error: no such option --no-rerun-format-after-autocorrect"), "{run:?}");
}

#[test]
fn generate_editor_config_lists_the_code_styles_in_upper_case() {
    let run = project().run(&["generateEditorConfig", "--code-style=foo"]);
    assert!(contains_line(&run.err, "invalid choice: foo. (choose from ANDROID_STUDIO, INTELLIJ_IDEA, KTLINT_OFFICIAL)"), "{run:?}");
    assert!(contains_line(&project().run(&["generateEditorConfig", "-h"]).out, "--code-style=(ANDROID_STUDIO|INTELLIJ_IDEA|KTLINT_OFFICIAL)"));
    let run = project().run(&[V18, "generateEditorConfig", "--code-style=foo"]);
    assert!(contains_line(&run.err, "invalid choice: foo. (choose from android_studio, intellij_idea, ktlint_official)"), "{run:?}");
    assert!(contains_line(&project().run(&[V18, "generateEditorConfig", "-h"]).out, "--code-style=(android_studio|intellij_idea|ktlint_official)"));
}

/// The formatted text goes to `<file>.tmp` first; a directory that can't take it fails the run like the JVM's
/// `FileNotFoundException` out of the file worker, and the file keeps its content.
#[cfg(unix)]
#[test]
fn format_fails_when_the_tmp_file_cannot_be_written() {
    use std::os::unix::fs::PermissionsExt;
    let project = project();
    let src = project.dir().join("src");
    std::fs::set_permissions(&src, std::fs::Permissions::from_mode(0o555)).unwrap();
    let run = project.run(&["-F", "--relative", "src/A.kt"]);
    std::fs::set_permissions(&src, std::fs::Permissions::from_mode(0o755)).unwrap();
    let exception = format!("java.io.FileNotFoundException: {}/A.kt.tmp (Permission denied)", src.display());
    let expected = format!("Exception in thread \"main\" java.util.concurrent.ExecutionException: {exception}\nCaused by: {exception}\n");
    assert_eq!((run.exit_code, run.err, project.read("src/A.kt").as_str()), (1, expected, A_KT));
}

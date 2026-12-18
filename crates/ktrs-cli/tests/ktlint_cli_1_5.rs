//! Native opt-in ktlint 1.5.0 CLI selection and version-specific argument handling.

#[path = "ktlint_support/mod.rs"]
mod ktlint_support;

use ktlint_support::Project;
use ktrs_cli::ktlint::command_line::ExitCode;
use ktrs_cli::ktlint::version::{exit_value, package, repository, resolve_ktlint_version};
use ktrs_lint::editorconfig::KtlintVersion;

const V15: &str = "--ktlint-version=1.5.0";
const EC: &str = "root = true\n[*.{kt,kts}]\nktlint_code_style = intellij_idea\n";

#[test]
fn explicit_15_does_not_change_default_or_hand_off() {
    let p = Project::new("pick15", &[(".editorconfig", EC), ("A.kt", "val x = 1\n")]);
    for (flag, expected) in [
        (V15, "1.5.0"),
        ("--ktlint-version=1.5", "1.5.0"),
        ("--ktlint-version=1.8", "1.8.0"),
        ("--ktlint-version=2.0", "2.0.0"),
    ] {
        let run = p.run(&[flag, "--version"]);
        assert_eq!(run.out, format!("ktlint version {expected}\n"), "{run:?}");
        run.assert_normal_exit_code().assert_error_output_is_empty();
    }
    assert_eq!(p.run(&["--version"]).out, "ktlint version 2.0.0\n");
    assert_eq!(p.run(&["--ktlint-version", "1.5.0", "A.kt"]).exit_code, 0);
    assert_eq!(
        p.run(&[V15, "--ktlint-version=1.8", "--version"]).out,
        "ktlint version 1.8.0\n"
    );
    assert_eq!(p.run(&["--ktlint-version=1.5.1", "A.kt"]).exit_code, 1);
    assert!(
        p.run(&[V15, "--ignore-autocorrect-failures", "A.kt"])
            .err
            .contains("no such option")
    );
    p.write(
        ".editorconfig",
        "root = true\n[*.{kt,kts}]\nktrs_ktlint_version = 1.8\n",
    );
    assert_eq!(p.run(&[V15, "--version"]).out, "ktlint version 1.5.0\n");
}

#[test]
fn resolver_honors_the_separator_and_requires_a_value() {
    let p = Project::new("resolver15", &[(".editorconfig", EC)]);
    let args = [
        V15.to_owned(),
        "--".to_owned(),
        "--ktlint-version=2.0".to_owned(),
    ];
    assert_eq!(
        resolve_ktlint_version(&args, p.dir()),
        Ok(KtlintVersion::V1_5)
    );
    let missing = p.run(&["--ktlint-version"]);
    assert_eq!(missing.exit_code, 1);
    assert!(
        missing
            .err
            .ends_with("Error: option --ktlint-version requires a value\n"),
        "{missing:?}"
    );
}

#[test]
fn editorconfig_accepts_the_short_name_but_the_patch_alias_is_cli_only() {
    for (name, want) in [("1.5", "1.5.0"), ("1.5.0", "2.0.0"), ("1.5.1", "2.0.0")] {
        let config = format!("{EC}ktrs_ktlint_version = {name}\n");
        let p = Project::new("ec15", &[(".editorconfig", &config)]);
        assert_eq!(
            p.run(&["--version"]).out,
            format!("ktlint version {want}\n")
        );
        assert_eq!(
            p.run(&["--ktlint-version=1.8", "--version"]).out,
            "ktlint version 1.8.0\n"
        );
    }
}

#[test]
fn legacy_profile_metadata_and_exit_codes_are_distinct_from_modern() {
    let version = KtlintVersion::V1_5;
    assert!(version.is_1_5() && version.is_1_x() && !version.is_1_8());
    assert!(KtlintVersion::V1_8.is_1_x() && !KtlintVersion::V1_8.is_1_5());
    assert!(!KtlintVersion::V2_0.is_1_x());
    assert_eq!(version.quote(), "\"");
    assert_eq!(package(version), "com.pinterest.ktlint");
    assert_eq!(repository(version), "https://github.com/pinterest/ktlint");
    assert_eq!(exit_value(version, ExitCode::Ok), 0);
    assert_eq!(
        exit_value(version, ExitCode::ParseExceptionAfterFormat),
        123
    );
    assert_eq!(exit_value(version, ExitCode::IoException), 1);
    let p = Project::new(
        "errors15",
        &[(".editorconfig", EC), ("A.kt", "val x = 1\n")],
    );
    assert_eq!(p.run(&[V15, "-R", "missing.jar", "A.kt"]).exit_code, 1);
    assert_eq!(p.run(&[V15, "--reporter=nope", "A.kt"]).exit_code, 1);
}

#[test]
fn only_explicit_legacy_plugins_trigger_a_jvm_handoff() {
    let p = Project::new("jar15", &[("A.kt", "val x = 1\n")]);
    // The native service detector reads uncompressed entry names without loading any plugin.
    p.write(
        "modern.jar",
        "META-INF/services/io.github.ktlint.core.cli.ruleset.core.api.RuleSetV2Provider",
    );
    p.write(
        "legacy.jar",
        "META-INF/services/com.pinterest.ktlint.cli.ruleset.core.api.RuleSetProviderV3",
    );
    let modern = p.run(&[V15, "-R", "modern.jar", "A.kt"]);
    assert_eq!(modern.exit_code, 1);
    assert!(modern.out.contains("missing a class implementing interface 'com.pinterest.ktlint.cli.ruleset.core.api.RuleSetProviderV3'"));
    assert!(modern.err.is_empty(), "{modern:?}");
    let legacy = p.run(&[V15, "-R", "legacy.jar", "A.kt"]);
    assert_eq!(legacy.exit_code, 1);
    assert!(
        legacy
            .err
            .contains("ktlint 1.5.0 on the JVM, but no `java` was found"),
        "{legacy:?}"
    );
}

#[test]
fn help_and_code_style_errors_use_legacy_options() {
    let p = Project::new("help15", &[]);
    let help = p.run(&[V15, "--help"]);
    help.assert_normal_exit_code()
        .assert_error_output_is_empty();
    assert_eq!(
        help.out,
        include_str!("../src/ktlint/help/help-main-1-5.txt")
    );
    assert!(!help.out.contains("--ignore-autocorrect-failures"));
    assert!(
        help.out
            .contains("--code-style=(android_studio|intellij_idea|ktlint_official)")
    );
    assert!(
        p.run(&["--ktlint-version=1.8", "--help"])
            .out
            .contains("--ignore-autocorrect-failures")
    );
    for flag in [
        "--no-rerun-format-after-autocorrect",
        "--experimental",
        "--disabled_rules=x",
    ] {
        let run = p.run(&[V15, flag]);
        assert_eq!(run.exit_code, 1);
        assert!(run.err.contains("no such option"), "{run:?}");
    }
    let valid = p.run(&[V15, "--code-style=ktlint_official"]);
    assert_eq!(valid.exit_code, 1);
    assert!(
        valid
            .err
            .starts_with("Parameter '--code-style' is no longer valid."),
        "{valid:?}"
    );
    let invalid = p.run(&[V15, "--code-style=bad"]);
    assert_eq!(invalid.exit_code, 1);
    assert!(
        invalid
            .err
            .ends_with("(choose from android_studio, intellij_idea, ktlint_official)\n"),
        "{invalid:?}"
    );
}

#[test]
fn activation_15_unused_imports_and_bracket_spacing() {
    let brackets = "val a = listOf(1, 2)[ 0 ]\n";
    let imports = "import kotlin.math.abs\n\nval a = 1\n";
    let p = Project::new(
        "activation15",
        &[
            (".editorconfig", EC),
            ("A.kt", imports),
            ("B.kt", brackets),
            (
                "override/.editorconfig",
                "[*.kt]\nktlint_standard_no-unused-imports = disabled\nktlint_standard_square-brackets-spacing = enabled\n",
            ),
            ("override/A.kt", imports),
            ("override/B.kt", brackets),
        ],
    );
    let check = |file: &str| p.run(&[V15, "--log-level=none", "--reporter=json", file]);
    let unused = check("A.kt");
    assert_eq!(unused.exit_code, 1, "{unused:?}");
    assert!(
        unused.out.contains("standard:no-unused-imports"),
        "{unused:?}"
    );
    check("B.kt").assert_normal_exit_code();
    check("override/A.kt").assert_normal_exit_code();
    let active = check("override/B.kt");
    assert_eq!(
        active
            .out
            .matches("standard:square-brackets-spacing")
            .count(),
        2,
        "{active:?}"
    );
    p.run(&[V15, "-F", "B.kt", "override/B.kt"])
        .assert_normal_exit_code();
    assert_eq!(p.read("B.kt"), brackets);
    assert_eq!(p.read("override/B.kt"), "val a = listOf(1, 2)[0]\n");
}

#[test]
fn suppression_15_uses_the_loaded_ids_and_excludes_the_owner_end() {
    let p = Project::new(
        "suppression15",
        &[
            (".editorconfig", EC),
            (
                "A.kt",
                "@Suppress(\"ktlint:standard:then-spacing\")\nval a = 1\n",
            ),
            (
                "B.kt",
                "@Suppress(\"ktlint:standard:no-trailing-spaces\")\nval a = 1 \n",
            ),
            ("C.kt", "@Suppress(\"ktlint:op-spacing\")\nval a=1\n"),
        ],
    );
    let check = |file: &str| p.run(&[V15, "--log-level=none", "--reporter=json", file]);
    let unknown = check("A.kt");
    assert!(
        unknown.out.contains(
            "Ktlint rule with id 'ktlint:standard:then-spacing' is unknown or not loaded"
        ),
        "{unknown:?}"
    );
    let boundary = check("B.kt");
    assert!(
        boundary.out.contains("standard:no-trailing-spaces"),
        "{boundary:?}"
    );
    let alias = check("C.kt");
    assert!(
        alias
            .out
            .contains("Identifier to suppress ktlint rule must be fully qualified"),
        "{alias:?}"
    );
    assert!(!alias.out.contains("standard:op-spacing"), "{alias:?}");
}

#[test]
fn required_wrapping_dependency_is_enforced_in_15() {
    let ec = format!("{EC}ktlint_standard_wrapping = disabled\n");
    let p = Project::new(
        "required15",
        &[(".editorconfig", &ec), ("X.kt", "val x = 1\n")],
    );
    let run = p.run(&[V15, "X.kt"]);
    assert_eq!(run.exit_code, 1, "{run:?}");
    for site in ["call", "declaration"] {
        let detail = format!(
            "Rule with id 'RuleId(value=standard:trailing-comma-on-{site}-site)' requires rule with id 'RuleId(value=standard:wrapping)' to be loaded"
        );
        assert!(run.err.contains(&detail), "{run:?}");
    }
}

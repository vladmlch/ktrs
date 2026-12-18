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

#[test]
fn condition_15_wraps_boolean_operands_only() {
    let before = "val a = true && false ||\n    true\n";
    let p = Project::new("cond15", &[(".editorconfig", EC), ("A.kt", before)]);
    let row = p.run(&[V15, "--log-level=none", "--relative", "A.kt"]);
    assert_eq!(row.exit_code, 1, "{row:?}");
    assert!(
        row.out
            .contains("1:17: Newline expected before operand in multiline condition"),
        "{row:?}"
    );
    assert!(row.out.contains("(standard:condition-wrapping)"), "{row:?}");
    assert_eq!(p.read("A.kt"), before);
    p.run(&[V15, "-F", "A.kt"]).assert_normal_exit_code();
    assert_eq!(p.read("A.kt"), "val a = true &&\n    false ||\n    true\n");
    for clean in [
        "val a = true && false || false\n",
        "val a = 1 + 2 +\n    3\n",
    ] {
        p.write("A.kt", clean);
        p.run(&[V15, "A.kt"]).assert_normal_exit_code();
        p.run(&[V15, "-F", "A.kt"]).assert_normal_exit_code();
        assert_eq!(p.read("A.kt"), clean);
    }
}

#[test]
fn condition_15_honors_binary_ancestors_operand_leaves_and_comments() {
    let p = Project::new("cond15-ast", &[(".editorconfig", EC)]);
    for (before, pos, after) in [
        (
            "val a = true && false ==\n    true\n",
            "1:17",
            "val a = true &&\n    false ==\n    true\n",
        ),
        (
            "val a = (true &&\n    false) || false\n",
            "2:15",
            "val a = (\n    true &&\n        false\n    ) ||\n    false\n",
        ),
        (
            "val a = true && // foo\n    false\n",
            "1:17",
            "val a = true &&\n    // foo\n    false\n",
        ),
        (
            "val a = true&&false ||\n    true\n",
            "1:15",
            "val a = true &&\n    false ||\n    true\n",
        ),
    ] {
        p.write("A.kt", before);
        let row = p.run(&[V15, "--log-level=none", "--relative", "A.kt"]);
        assert_eq!(row.exit_code, 1, "{row:?}");
        assert!(
            row.out.contains(&format!(
                "{pos}: Newline expected before operand in multiline condition"
            )),
            "{row:?}"
        );
        p.run(&[V15, "-F", "A.kt"]).assert_normal_exit_code();
        assert_eq!(p.read("A.kt"), after);
    }
    // A block comment spanning two lines is not multiline whitespace in an operand.
    p.write("A.kt", "val a = true && /* foo\n    bar */ false\n");
    let row = p.run(&[V15, "--log-level=none", "A.kt"]);
    assert!(row.out.contains("standard:comment-wrapping"), "{row:?}");
    assert!(!row.out.contains("standard:condition-wrapping"), "{row:?}");
}

#[test]
fn condition_15_can_be_disabled_and_is_not_the_18_placeholder() {
    let disabled = format!("{EC}ktlint_standard_condition-wrapping = disabled\n");
    let before = "val a = true && false &&\n    true\n";
    let p = Project::new(
        "cond15-off",
        &[(".editorconfig", &disabled), ("A.kt", before)],
    );
    p.run(&[V15, "A.kt"]).assert_normal_exit_code();
    p.run(&[V15, "-F", "A.kt"]).assert_normal_exit_code();
    assert_eq!(p.read("A.kt"), before);
    let p = Project::new("cond15-on", &[(".editorconfig", EC), ("A.kt", before)]);
    for v in ["--ktlint-version=1.8", "--ktlint-version=2.0"] {
        p.run(&[v, "-F", "A.kt"]).assert_normal_exit_code();
        assert_eq!(p.read("A.kt"), before);
    }
    p.run(&[V15, "-F", "A.kt"]).assert_normal_exit_code();
    assert_eq!(p.read("A.kt"), "val a = true &&\n    false &&\n    true\n");
}

fn import_15(before: &str, expected: &[(&str, &str, &str)], after: &str) {
    let p = Project::new("imports15", &[(".editorconfig", EC)]);
    let check = p.run_with_stdin(
        &[
            V15,
            "--log-level=none",
            "--relative",
            "--stdin",
            "--stdin-path",
            "A.kt",
        ],
        before.as_bytes(),
    );
    assert_eq!(
        check.exit_code,
        i32::from(!expected.is_empty()),
        "{check:?}"
    );
    assert!(check.out.is_empty(), "{check:?}");
    if expected.is_empty() {
        check.assert_error_output_is_empty();
    }
    let errors: Vec<_> = check
        .err
        .lines()
        .filter(|s| s.starts_with("<stdin>:"))
        .collect();
    assert_eq!(errors.len(), expected.len(), "{check:?}");
    for (line, (pos, message, rule)) in errors.iter().zip(expected) {
        assert!(
            line.starts_with(&format!("<stdin>:{pos}: {message} ")),
            "{line:?}"
        );
        assert!(line.ends_with(&format!("(standard:{rule})")), "{line:?}");
    }
    let fmt = p.run_with_stdin(
        &[
            V15,
            "--log-level=none",
            "--relative",
            "-F",
            "--stdin",
            "--stdin-path",
            "A.kt",
        ],
        before.as_bytes(),
    );
    fmt.assert_normal_exit_code().assert_error_output_is_empty();
    assert_eq!(fmt.out, after, "{before:?}");
}

#[test]
fn imports_15_preserve_alias_same_package_kdoc_delegate_and_lone_static_import() {
    for clean in [
        "import kotlin.math.abs as absolute\n\nval a = absolute(-1)\n",
        "package demo\n\nimport demo.Other\n\nval a = 1\n",
        "import kotlin.math.abs\n\n/** Uses [abs]. */\nval a = 1\n",
        "import example.provideDelegate\n\nval a by lazy { 1 }\n",
        "import example.Outer.inner\n\nval a = Outer.inner()\n",
    ] {
        import_15(clean, &[], clean);
    }
}

#[test]
fn imports_15_remove_unused_and_duplicate_imports() {
    import_15(
        "import kotlin.math.abs\n\nval a = 1\n",
        &[("1:1", "Unused import", "no-unused-imports")],
        "val a = 1\n",
    );
    import_15(
        "import kotlin.math.abs\nimport kotlin.math.abs\n\nval a = abs(-1)\n",
        &[
            (
                "2:1",
                "Duplicate 'import kotlin.math.abs' found",
                "import-ordering",
            ),
            ("2:1", "Unused import", "no-unused-imports"),
        ],
        "import kotlin.math.abs\n\nval a = abs(-1)\n",
    );
}

#[test]
fn imports_15_only_remove_qualified_static_reference_with_parent() {
    let expected = &[("2:1", "Unused import", "no-unused-imports")];
    import_15(
        "import example.Outer\nimport example.Outer.inner\n\nval a = Outer.inner()\n",
        expected,
        "import example.Outer\n\nval a = Outer.inner()\n",
    );
    // JVM 1.5 removes the middle directive, leaving both surrounding newlines on this pass.
    import_15(
        "import example.Outer\nimport example.Outer.inner\nimport example.Z\n\nval a = Outer.inner() + Z\n",
        expected,
        "import example.Outer\n\nimport example.Z\n\nval a = Outer.inner() + Z\n",
    );
}

#[test]
fn imports_15_sort_and_detect_excess_whitespace() {
    let order = "Imports must be ordered in lexicographic order without any empty lines in-between with \"java\", \"javax\", \"kotlin\" and aliases in the end";
    let sorted = "import kotlin.math.abs\nimport kotlin.math.max\n\nval a = max(abs(-2), 1)\n";
    import_15(
        "import kotlin.math.max\nimport kotlin.math.abs\n\nval a = max(abs(-2), 1)\n",
        &[("1:1", order, "import-ordering")],
        sorted,
    );
    import_15(
        "import kotlin.math.abs\n    import kotlin.math.max\n\nval a = max(abs(-2), 1)\n",
        &[
            ("1:1", order, "import-ordering"),
            ("2:1", "Unexpected indentation (4) (should be 0)", "indent"),
        ],
        sorted,
    );
}

#[test]
fn imports_15_report_duplicates_even_in_commented_lists() {
    let before = "import kotlin.math.abs\n// NOTE\nimport kotlin.math.abs\n\nval a = abs(-1)\n";
    let p = Project::new("commented15", &[(".editorconfig", EC), ("A.kt", before)]);
    let row = p.run(&[V15, "--log-level=none", "--relative", "A.kt"]);
    assert_eq!(row.exit_code, 1, "{row:?}");
    assert!(
        row.out
            .contains("3:1: Duplicate 'import kotlin.math.abs' found"),
        "{row:?}"
    );
    assert!(row.out.contains("3:1: Unused import"), "{row:?}");
    assert_eq!(
        row.out.matches("(standard:import-ordering)").count(),
        2,
        "{row:?}"
    );
    let fmt = p.run(&[V15, "--log-level=none", "-F", "A.kt"]);
    assert_eq!(fmt.exit_code, 1, "{fmt:?}");
    assert!(
        fmt.out
            .contains("no autocorrection due to comments in the import list"),
        "{fmt:?}"
    );
    assert_eq!(
        p.read("A.kt"),
        "import kotlin.math.abs\n// NOTE\n\nval a = abs(-1)\n"
    );
}

#[test]
fn modifier_spacing_15_has_no_special_context_receiver_whitespace_check() {
    let p = Project::new(
        "modifier15",
        &[(".editorconfig", EC), ("A.kt", "context(A) fun f() = 1\n")],
    );
    let row = p.run(&[V15, "--log-level=none", "--relative", "A.kt"]);
    assert_eq!(row.exit_code, 1, "{row:?}");
    assert!(
        row.out
            .contains("1:12: Expected a newline after the context receiver"),
        "{row:?}"
    );
    assert!(
        !row.out.contains("standard:modifier-list-spacing"),
        "{row:?}"
    );
    for v in ["--ktlint-version=1.8", "--ktlint-version=2.0"] {
        let row = p.run(&[v, "--log-level=none", "--relative", "A.kt"]);
        assert!(
            row.out.contains("standard:modifier-list-spacing"),
            "{row:?}"
        );
    }
    p.run(&[V15, "-F", "A.kt"]).assert_normal_exit_code();
    assert_eq!(p.read("A.kt"), "context(A)\nfun f() = 1\n");
    p.run(&[V15, "A.kt"]).assert_normal_exit_code();
    p.write("A.kt", "context(A)\nprivate fun f() = 1\n");
    p.run(&[V15, "A.kt"]).assert_normal_exit_code();
    p.write("A.kt", "private\ninline fun f() = 1\n");
    let row = p.run(&[V15, "--log-level=none", "--relative", "A.kt"]);
    assert!(
        row.out
            .contains("1:8: Single whitespace expected after modifier"),
        "{row:?}"
    );
    p.run(&[V15, "-F", "A.kt"]).assert_normal_exit_code();
    assert_eq!(p.read("A.kt"), "private inline fun f() = 1\n");
}

#[test]
fn unused_imports_can_be_disabled_in_15_and_remain_opt_in_later() {
    let source = "import kotlin.math.abs\n\nval a = 1\n";
    let p = Project::new(
        "unused-versions",
        &[
            (".editorconfig", EC),
            ("A.kt", source),
            (
                "off/.editorconfig",
                "[*.kt]\nktlint_standard_no-unused-imports = disabled\n",
            ),
            ("off/A.kt", source),
            (
                "on/.editorconfig",
                "[*.kt]\nktlint_standard_no-unused-imports = enabled\n",
            ),
            ("on/A.kt", source),
        ],
    );
    for version in [V15, "--ktlint-version=1.8", "--ktlint-version=2.0"] {
        let keep = if version == V15 { "off/A.kt" } else { "A.kt" };
        p.run(&[version, "--log-level=none", keep])
            .assert_normal_exit_code();
        p.run(&[version, "--log-level=none", "-F", keep])
            .assert_normal_exit_code();
        assert_eq!(p.read(keep), source);
        p.write("on/A.kt", source);
        let check = p.run(&[version, "--log-level=none", "on/A.kt"]);
        assert_eq!(check.exit_code, 1, "{check:?}");
        assert!(
            check.out.contains("standard:no-unused-imports"),
            "{check:?}"
        );
        p.run(&[version, "--log-level=none", "-F", "on/A.kt"])
            .assert_normal_exit_code();
        assert_eq!(p.read("on/A.kt"), "val a = 1\n");
    }
}

#[test]
fn format_15_repeats_unfixed_errors_only_on_the_correcting_pass() {
    let source = "import kotlin.math.*\n\nval n=abs(-1)\n";
    let p = Project::new(
        "fmt15",
        &[(".editorconfig", "root = true\n"), ("Math.kt", source)],
    );
    let check = p.run(&[
        V15,
        "--log-level=none",
        "--relative",
        "--reporter=json",
        "Math.kt",
    ]);
    assert_eq!(check.exit_code, 1);
    assert_eq!(p.read("Math.kt"), source);
    assert_eq!(check.out.matches("standard:no-wildcard-imports").count(), 1);
    assert_eq!(check.out.matches("standard:op-spacing").count(), 1);
    for expected in [2, 1] {
        let run = p.run(&[
            V15,
            "--log-level=none",
            "--relative",
            "--reporter=json",
            "-F",
            "Math.kt",
        ]);
        assert_eq!((run.exit_code, run.err.as_str()), (1, ""));
        assert_eq!(
            run.out.matches("standard:no-wildcard-imports").count(),
            expected
        );
        assert_eq!(
            run.out
                .matches("Wildcard import (cannot be auto-corrected)")
                .count(),
            expected
        );
        assert!(!run.out.contains("standard:op-spacing"));
        assert_eq!(
            p.read("Math.kt"),
            "import kotlin.math.*\n\nval n = abs(-1)\n"
        );
    }
}

#[test]
fn format_15_grouped_plain_keeps_the_first_and_last_pass_distinct() {
    let source = "import kotlin.math.*\n\nval n=abs(-1)\n";
    let p = Project::new(
        "fmt15plain",
        &[(".editorconfig", "root = true\n"), ("Math.kt", source)],
    );
    let args = [
        V15,
        "--log-level=none",
        "--relative",
        "--reporter=plain?group_by_file",
        "Math.kt",
    ];
    let check = p.run(&args);
    assert_eq!((check.exit_code, check.err.as_str()), (1, ""));
    assert_eq!(p.read("Math.kt"), source);
    assert_eq!(
        check.out,
        concat!(
            "Math.kt\n",
            "  1:1 Wildcard import (standard:no-wildcard-imports)\n",
            "  3:6 Missing spacing around \"=\" (standard:op-spacing)\n\n",
            "Summary error count (descending) by rule:\n",
            "  standard:no-wildcard-imports: 1\n",
            "  standard:op-spacing: 1\n"
        )
    );
    for count in [2, 1] {
        let run = p.run(&[&args[..], &["-F"]].concat());
        assert_eq!((run.exit_code, run.err.as_str()), (1, ""));
        let row =
            "  1:1 Wildcard import (cannot be auto-corrected) (standard:no-wildcard-imports)\n";
        assert_eq!(
            run.out,
            format!(
                "Math.kt\n{}\nSummary error count (descending) by rule:\n  standard:no-wildcard-imports: {count}\n",
                row.repeat(count)
            )
        );
    }
}

#[test]
fn format_15_json_matches_jvm_positions_messages_and_bytes() {
    use serde_json::json;
    let config = format!("{EC}[gen/**]\nktlint = disabled\n");
    let p = Project::new("fmt15json", &[(".editorconfig", &config)]);
    let spacing = |line: u32, column: u32| json!({"line":line,"column":column,"rule":"standard:op-spacing","message":"Missing spacing around \"=\""});
    let suppressed = "@file:Suppress(\"ktlint:standard:op-spacing\")\n\nval x=1\n";
    let qualified = "@kotlin.Suppress(\"ktlint:standard:op-spacing\")\nval a=1\n";
    let cases = [
        (
            "val answer=42",
            json!([spacing(1,11),{"line":1,"column":13,"rule":"standard:final-newline","message":"File must end with a newline (\\n)"}]),
            "val answer = 42\n",
        ),
        (
            "val answer = \"😂\" +1\n",
            json!([{"line":1,"column":20,"rule":"standard:op-spacing","message":"Missing spacing after \"+\""}]),
            "val answer = \"😂\" + 1\n",
        ),
        ("\u{feff}val a = 1\r\n", json!([]), "\u{feff}val a = 1\r\n"),
        (
            "\u{feff}val a=1\r\n",
            json!([spacing(1, 6)]),
            "\u{feff}val a = 1\n",
        ),
        // The JVM's replaceFirst strips even a non-leading BOM during a correction.
        (
            "val s=\"a\u{feff}b\"\n",
            json!([spacing(1, 6)]),
            "val s = \"ab\"\n",
        ),
        (suppressed, json!([]), suppressed),
        (qualified, json!([]), qualified),
        (
            "@abc.NotSuppress(\"ktlint:standard:op-spacing\")\nval a=1\n",
            json!([spacing(2, 6)]),
            "@abc.NotSuppress(\"ktlint:standard:op-spacing\")\nval a = 1\n",
        ),
        (
            "val x =\n",
            json!([{"line":1,"column":8,"rule":"","message":"Not a valid Kotlin file (1:8 expecting an expression)"}]),
            "val x =\n",
        ),
    ];
    for ext in ["kt", "kts"] {
        let file = format!("B.{ext}");
        let disabled = format!("gen/B.{ext}");
        p.write(&disabled, "val answer=42");
        for (src, errors, expected) in &cases {
            p.write(&file, src);
            for format in [false, true, true] {
                let mut args = vec![
                    V15,
                    "--log-level=none",
                    "--relative",
                    "--reporter=json",
                    &file,
                    &disabled,
                ];
                if format {
                    args.push("-F");
                }
                let run = p.run(&args);
                let rows: serde_json::Value = serde_json::from_str(&run.out).unwrap();
                let has_errors = errors != &json!([]) && (!format || src == expected);
                let diagnostics = if has_errors {
                    json!([{"file":file,"errors":errors}])
                } else {
                    json!([])
                };
                assert_eq!(
                    (run.exit_code, run.err.as_str()),
                    (has_errors.into(), ""),
                    "{run:?}"
                );
                assert_eq!(rows, diagnostics, "{file}: {src:?}, format={format}");
                assert_eq!(p.read(&file), if format { *expected } else { *src });
                assert_eq!(p.read(&disabled), "val answer=42");
            }
        }
    }
}

#[test]
fn format_15_stdin_parse_errors_go_to_the_reporter_and_modulo_is_literal() {
    let p = Project::new("fmt15stdin", &[(".editorconfig", EC)]);
    let args = [
        V15,
        "--log-level=none",
        "--relative",
        "--reporter=json",
        "--stdin",
        "-F",
    ];
    let invalid = p.run_with_stdin(&args, b"val x =\n");
    assert_eq!((invalid.exit_code, invalid.out.as_str()), (0, ""));
    let rows: serde_json::Value = serde_json::from_str(&invalid.err).unwrap();
    assert_eq!(
        rows,
        serde_json::json!([{"file":"<stdin>","errors":[
            {"line":1,"column":8,"rule":"","message":"Not a valid Kotlin file (1:8 expecting an expression)"}
        ]}])
    );
    let check = p.run_with_stdin(&args[..args.len() - 1], b"val x =\n");
    assert_eq!(
        (check.exit_code, check.out.as_str(), check.err),
        (0, "", invalid.err)
    );
    let modulo = p.run_with_stdin(&args, b"val x = 1 % 2\n");
    assert_eq!(
        (modulo.exit_code, modulo.out.as_str(), modulo.err.as_str()),
        (0, "val x = 1 % 2\n", "[\n]\n")
    );
}

#[test]
fn format_15_stdin_path_uses_only_lexical_parents() {
    // The disabled ancestor applies only if an absolute path reaches it.
    let p = Project::new(
        "fmt15paths",
        &[
            (
                "../.editorconfig",
                "root = true\n[*.kt]\nktlint = disabled\n",
            ),
            (
                ".editorconfig",
                "[*.kt]\nktlint_code_style = intellij_idea\n",
            ),
            (
                "cond/.editorconfig",
                "[*.kt]\nktlint_standard_condition-wrapping = disabled\n",
            ),
            ("A.kt", "untouched"),
            ("cond/A.kt", "untouched"),
        ],
    );
    let src = "val a = true && false ||\n    true\n";
    for (path, expected) in [
        (
            "A.kt",
            "val a =\n    true &&\n        false ||\n        true\n",
        ),
        ("cond/A.kt", "val a =\n    true && false ||\n        true\n"),
        ("./A.kt", "val a = true &&\n    false ||\n    true\n"),
        ("./cond/A.kt", src),
        (p.dir().join("A.kt").to_str().unwrap(), src),
        (p.dir().join("cond/A.kt").to_str().unwrap(), src),
    ] {
        let run = p.run_with_stdin(
            &[
                V15,
                "--log-level=none",
                "--relative",
                "--stdin",
                "--stdin-path",
                path,
                "-F",
            ],
            src.as_bytes(),
        );
        assert_eq!(
            (run.exit_code, run.out.as_str(), run.err.as_str()),
            (0, expected, ""),
            "{path}"
        );
        assert_eq!(p.read("A.kt"), "untouched");
        assert_eq!(p.read("cond/A.kt"), "untouched");
    }
}

#[test]
fn format_15_wrapping_rules_quote_parentheses_and_keep_neighbor_files() {
    let source = "val a = true && (false ||\n    true)\n";
    let p = Project::new(
        "fmt15wrap",
        &[
            (".editorconfig", EC),
            ("A.kt", source),
            ("A.kt.tmp", "untouched"),
        ],
    );
    let args = [
        V15,
        "--log-level=none",
        "--relative",
        "--reporter=json",
        "A.kt",
    ];
    let check = p.run(&args);
    let rows: serde_json::Value = serde_json::from_str(&check.out).unwrap();
    assert_eq!((check.exit_code, check.err.as_str()), (1, ""));
    assert_eq!(p.read("A.kt"), source);
    assert_eq!(
        rows,
        serde_json::json!([{"file":"A.kt","errors":[
            {"line":1,"column":17,"rule":"standard:condition-wrapping","message":"Newline expected before operand in multiline condition"},
            {"line":1,"column":18,"rule":"standard:wrapping","message":"Missing newline after \"(\""},
            {"line":2,"column":8,"rule":"standard:wrapping","message":"Missing newline before \")\""}
        ]}])
    );
    let formatted = p.run(&[&args[..], &["-F"]].concat());
    assert_eq!(
        (
            formatted.exit_code,
            formatted.out.as_str(),
            formatted.err.as_str()
        ),
        (0, "[\n]\n", "")
    );
    assert_eq!(
        p.read("A.kt"),
        "val a = true &&\n    (\n        false ||\n            true\n        )\n"
    );
    assert_eq!(p.read("A.kt.tmp"), "untouched");
}

#[test]
fn parameter_list_parentheses_keep_version_specific_quotes_and_positions() {
    let source = "fun read\n(\n    title: String,\n    count: Int) = count\n";
    let fixed = "fun read(\n    title: String,\n    count: Int,\n) = count\n";
    let p = Project::new("parameter-quotes", &[(".editorconfig", EC)]);
    for (flag, quote, suffix) in [
        (V15, '"', ""),
        ("--ktlint-version=1.8", '"', ""),
        ("--ktlint-version=2.0", '\'', " (can be auto-corrected)"),
    ] {
        p.write("A.kt", source);
        let check = || {
            p.run(&[
                flag,
                "--log-level=none",
                "--relative",
                "--reporter=json",
                "A.kt",
            ])
        };
        let run = check();
        assert_eq!(run.exit_code, 1, "{run:?}");
        run.assert_error_output_is_empty();
        let data: serde_json::Value = serde_json::from_str(&run.out).unwrap();
        let rule = "standard:parameter-list-wrapping";
        let messages: Vec<_> = data[0]["errors"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["rule"] == rule)
            .collect();
        assert_eq!(
            messages,
            [
                &serde_json::json!({"line": 2, "column": 1, "rule": rule, "message":
                    format!("Unnecessary newline before {quote}({quote}{suffix}")}),
                &serde_json::json!({"line": 4, "column": 15, "rule": rule, "message":
                    format!("Missing newline before {quote}){quote}{suffix}")}),
            ],
            "{flag}"
        );
        assert_eq!(p.read("A.kt"), source);
        p.run(&[flag, "-F", "A.kt"]).assert_normal_exit_code();
        assert_eq!(p.read("A.kt"), fixed);
        check().assert_normal_exit_code();
        p.run(&[flag, "-F", "A.kt"]).assert_normal_exit_code();
        assert_eq!(p.read("A.kt"), fixed);
    }
}

#[test]
fn annotation_spacing_distinguishes_modifier_children_from_following_comments() {
    let internal = "@Blue\n// paint\nprivate val pot = 4\n";
    let moved = "// paint\n@Blue\nprivate val pot = 4\n";
    let sibling = "@Orange // red\n// shift\nval shape = 4\n";
    let fixed = "// shift\n@Orange // red\nval shape = 4\n";
    let p = Project::new("annotation-comments", &[(".editorconfig", EC)]);
    for flag in [V15, "--ktlint-version=1.8", "--ktlint-version=2.0"] {
        let modern = flag == "--ktlint-version=2.0";
        let args = [
            flag,
            "--log-level=none",
            "--relative",
            "--reporter=json",
            "A.kt",
            "B.kt",
        ];
        p.write("A.kt", internal);
        p.write("B.kt", sibling);
        let check = p.run(&args);
        assert_eq!((check.exit_code, check.err.as_str()), (1, ""), "{flag}");
        let rows: serde_json::Value = serde_json::from_str(&check.out).unwrap();
        let rule = "standard:annotation-spacing";
        let expected = if modern {
            let msg = "No comment(s) expected between annotation and the annotated construct (can be auto-corrected)";
            serde_json::json!([
                {"file":"A.kt","errors":[{"line":2,"column":1,"rule":rule,"message":msg}]},
                {"file":"B.kt","errors":[{"line":2,"column":1,"rule":rule,"message":msg}]}
            ])
        } else {
            serde_json::json!([{"file":"B.kt","errors":[
                {"line":1,"column":8,"rule":rule,"message":"Annotations should occur immediately before the annotated construct"}
            ]}])
        };
        assert_eq!(rows, expected, "{flag}");
        assert_eq!(p.read("A.kt"), internal);
        assert_eq!(p.read("B.kt"), sibling);
        for _ in 0..2 {
            let run = p.run(&[&args[..], &["-F"]].concat());
            run.assert_normal_exit_code().assert_error_output_is_empty();
            assert_eq!(
                p.read("A.kt"),
                if modern { moved } else { internal },
                "{flag}"
            );
            assert_eq!(p.read("B.kt"), fixed, "{flag}");
            p.run(&args)
                .assert_normal_exit_code()
                .assert_error_output_is_empty();
        }
    }
}

#[test]
fn commented_declarations_respect_intervening_comments_and_count_newlines_in_15() {
    let sibling = "fun ring() = 0\n// stage\n/** Note */\nfun hush() = 7\n";
    let moved = "fun ring() = 0\n// stage\n\n/** Note */\nfun hush() = 7\n";
    let one = "val day = 15\n// tide\nval wave = 2\n";
    let spaced = "val day = 15\n   \n// tide\nval wave = 2\n";
    let two = "val day = 15\n\n// tide\nval wave = 2\n";
    let p = Project::new("declaration-comments", &[(".editorconfig", EC)]);
    for flag in [V15, "--ktlint-version=1.8", "--ktlint-version=2.0"] {
        let args = [
            flag,
            "--log-level=none",
            "--relative",
            "--reporter=json",
            "Bell.kt",
            "Line.kt",
            "Spaces.kt",
        ];
        p.write("Bell.kt", sibling);
        p.write("Line.kt", one);
        p.write("Spaces.kt", spaced);
        let run = p.run(&args);
        assert_eq!((run.exit_code, run.err.as_str()), (1, ""), "{flag}");
        let rows: serde_json::Value = serde_json::from_str(&run.out).unwrap();
        let suffix = if flag == "--ktlint-version=2.0" {
            " (can be auto-corrected)"
        } else {
            ""
        };
        let gap = |line: usize| {
            serde_json::json!({
                "line": line, "column": 1, "rule": "standard:spacing-between-declarations-with-comments",
                "message": format!("Declarations and declarations with comments should have an empty space between.{suffix}")
            })
        };
        let trailing = serde_json::json!({
            "line": 2, "column": 1, "rule": "standard:no-trailing-spaces", "message": format!("Trailing space(s){suffix}")
        });
        let expected = if flag == V15 {
            serde_json::json!([
                {"file":"Line.kt","errors":[gap(2)]},
                {"file":"Spaces.kt","errors":[trailing]}
            ])
        } else {
            serde_json::json!([
                {"file":"Bell.kt","errors":[gap(3)]},
                {"file":"Line.kt","errors":[gap(2)]},
                {"file":"Spaces.kt","errors":[trailing, gap(3)]}
            ])
        };
        assert_eq!(rows, expected, "{flag}");
        assert_eq!(p.read("Bell.kt"), sibling);
        assert_eq!(p.read("Line.kt"), one);
        assert_eq!(p.read("Spaces.kt"), spaced);
        for _ in 0..2 {
            p.run(&[&args[..], &["-F"]].concat())
                .assert_normal_exit_code()
                .assert_error_output_is_empty();
            assert_eq!(p.read("Bell.kt"), if flag == V15 { sibling } else { moved });
            assert_eq!(p.read("Line.kt"), two);
            assert_eq!(p.read("Spaces.kt"), two);
            p.run(&args)
                .assert_normal_exit_code()
                .assert_error_output_is_empty();
        }
    }
}

#[test]
fn no_declaration_spacing_edit_without_a_whitespace_sibling_in_15() {
    let p = Project::new(
        "attached-kdoc",
        &[
            (".editorconfig", EC),
            ("A.kt", "val day = 15;/** night */ val wave = 2\n"),
        ],
    );
    let args = [
        V15,
        "--log-level=none",
        "--relative",
        "--reporter=json",
        "A.kt",
    ];
    let run = p.run(&args);
    assert_eq!((run.exit_code, run.err.as_str()), (1, ""));
    let rows: serde_json::Value = serde_json::from_str(&run.out).unwrap();
    let errors = rows[0]["errors"].as_array().unwrap();
    assert!(
        errors
            .iter()
            .all(|row| row["rule"] != "standard:spacing-between-declarations-with-comments")
    );
    let formatted = p.run(&[&args[..], &["-F"]].concat());
    assert!(!formatted.out.contains("Internal Error"), "{formatted:?}");
    assert_eq!(
        p.read("A.kt"),
        "val day = 15\n\n/** night */\nval wave = 2\n"
    );
}

#[test]
fn expression_body_conversion_uses_one_space_in_1x_before_signature_reflow() {
    // Signature reflow can mask the initial choice of whitespace after '='.
    let short = "fun chips(): Int {\n    return 5\n}\n";
    let split = "fun chips(): Int {\n    return add(\n        4,\n        5,\n    )\n}\n";
    let ready = "fun chips(): Int = 5\n";
    for reflow in ["disabled", "enabled"] {
        let config =
            format!("root = true\n[*.kt]\nktlint_standard_function-signature = {reflow}\n");
        for flag in [V15, "--ktlint-version=1.8", "--ktlint-version=2.0"] {
            let p = Project::new(
                "expression-body",
                &[
                    (".editorconfig", &config),
                    ("Short.kt", short),
                    ("Split.kt", split),
                    ("Ready.kt", ready),
                ],
            );
            let args = [
                flag,
                "--log-level=none",
                "--relative",
                "--reporter=json",
                "Short.kt",
                "Split.kt",
                "Ready.kt",
            ];
            let check = p.run(&args);
            assert_eq!((check.exit_code, check.err.as_str()), (1, ""), "{flag}");
            let rows: serde_json::Value = serde_json::from_str(&check.out).unwrap();
            let modern = flag == "--ktlint-version=2.0";
            let suffix = if modern {
                " (can be auto-corrected)"
            } else {
                ""
            };
            let diagnostic = |file: &str| {
                serde_json::json!({
                    "file": file, "errors": [{
                        "line": 1, "column": 18, "rule": "standard:function-expression-body",
                        "message": format!("Function body should be replaced with body expression{suffix}")
                    }]
                })
            };
            assert_eq!(
                rows,
                serde_json::json!([diagnostic("Short.kt"), diagnostic("Split.kt")]),
                "{flag}"
            );
            assert_eq!(p.read("Short.kt"), short);
            assert_eq!(p.read("Split.kt"), split);
            let expected_short = if modern && reflow == "disabled" {
                "fun chips(): Int =\n    5\n"
            } else {
                ready
            };
            for _ in 0..2 {
                p.run(&[&args[..], &["-F"]].concat())
                    .assert_normal_exit_code()
                    .assert_error_output_is_empty();
                assert_eq!(p.read("Short.kt"), expected_short, "{flag} {reflow}");
                assert_eq!(
                    p.read("Split.kt"),
                    "fun chips(): Int =\n    add(\n        4,\n        5,\n    )\n"
                );
                assert_eq!(p.read("Ready.kt"), ready);
                p.run(&args)
                    .assert_normal_exit_code()
                    .assert_error_output_is_empty();
            }
        }
    }
}

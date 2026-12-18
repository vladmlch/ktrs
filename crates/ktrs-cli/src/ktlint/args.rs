//! The options of `KtlintCommandLine` (`Main.kt`), parsed the way Clikt does. Its subcommands': `subcommand_args.rs`.

use std::{path::Path, sync::LazyLock};

use ktrs_lint::editorconfig::KtlintVersion;

use crate::ktlint::clikt::{Arity, Invocation, OptionSpec, expand_argument_files, parse_tokens};
pub use crate::ktlint::subcommand_args::Subcommand;
use crate::ktlint::subcommand_args::{
    CODE_STYLE_OPTION, NoSubcommand, SUBCOMMANDS, code_style_value, has_token, invalid_code_style, parse_subcommand,
    with_subcommand_hint,
};
use crate::ktlint::version::{KTLINT_VERSION_OPTION, release, resolve_ktlint_version};
use crate::ktlint::{gradle, kotlinter, logger::Level};

pub const HELP_MAIN: &str = include_str!("help/help-main.txt");

pub const USAGE_MAIN: &str = "Usage: ktlint [<options>] [<arguments>]... <command> [<args>]...";

const NO_RERUN_FORMAT_AFTER_AUTOCORRECT_OPTION: &str = "--no-rerun-format-after-autocorrect";

const fn spec(names: &'static [&'static str], arity: Arity) -> OptionSpec {
    OptionSpec { names, arity, hidden: false }
}

const fn hidden(names: &'static [&'static str], arity: Arity) -> OptionSpec {
    OptionSpec { names, arity, hidden: true }
}

static MAIN_OPTIONS: [OptionSpec; 23] = [
    spec(&["--version", "-v"], Arity::Flag),
    spec(&["--color"], Arity::Flag),
    spec(&["--color-name"], Arity::Value),
    spec(&["--format", "-F"], Arity::Flag),
    spec(&["--ignore-autocorrect-failures"], Arity::Flag),
    spec(&["--limit"], Arity::Value),
    spec(&["--relative"], Arity::Flag),
    spec(&["--reporter"], Arity::Value),
    spec(&["--ruleset", "-R"], Arity::Value),
    spec(&["--stdin"], Arity::Flag),
    spec(&["--stdin-path"], Arity::Value),
    spec(&["--patterns-from-stdin"], Arity::OptionalAttached),
    spec(&["--editorconfig"], Arity::Value),
    hidden(&["--force-lint-after-format"], Arity::Flag),
    hidden(&[NO_RERUN_FORMAT_AFTER_AUTOCORRECT_OPTION], Arity::Flag),
    spec(&["--baseline"], Arity::Value),
    spec(&["--log-level", "-l"], Arity::Value),
    spec(&["--help", "-h"], Arity::Flag),
    hidden(&[KTLINT_VERSION_OPTION], Arity::Value),
    hidden(&[gradle::EVENTS_OPTION], Arity::Value),
    hidden(&[gradle::RELATIVE_TO_OPTION], Arity::Value),
    hidden(&[gradle::EDITOR_CONFIG_OVERRIDE_OPTION], Arity::Value),
    hidden(&[kotlinter::EVENTS_OPTION], Arity::Value),
];

/// 1.8 still declares `--code-style` (deprecated, an error when used) right after `--version`, and has no
/// `--no-rerun-format-after-autocorrect` yet.
static MAIN_OPTIONS_1_8: LazyLock<Vec<OptionSpec>> = LazyLock::new(|| {
    let mut options = MAIN_OPTIONS.to_vec();
    options.retain(|o| o.names != [NO_RERUN_FORMAT_AFTER_AUTOCORRECT_OPTION]);
    options.insert(1, spec(&[CODE_STYLE_OPTION], Arity::Value));
    options
});

/// 1.5 predates the option to ignore uncorrectable violations.
static MAIN_OPTIONS_1_5: LazyLock<Vec<OptionSpec>> = LazyLock::new(|| {
    let mut options = MAIN_OPTIONS_1_8.clone();
    options.retain(|o| o.names != ["--ignore-autocorrect-failures"]);
    options
});

fn main_options(ktlint_version: KtlintVersion) -> &'static [OptionSpec] {
    match ktlint_version {
        KtlintVersion::V1_5 => &MAIN_OPTIONS_1_5,
        KtlintVersion::V1_8 => &MAIN_OPTIONS_1_8,
        KtlintVersion::V2_0 => &MAIN_OPTIONS,
    }
}

/// 1.5 has narrower option columns; 1.8 shares 2.0's layout with a different site and an extra option.
pub fn help_main(ktlint_version: KtlintVersion) -> String {
    if ktlint_version.is_1_5() {
        return include_str!("help/help-main-1-5.txt").to_owned();
    }
    if !ktlint_version.is_1_8() {
        return HELP_MAIN.to_owned();
    }
    HELP_MAIN.replace("(https://ktlint.github.io/ktlint/latest/)", "(https://pinterest.github.io/ktlint/latest/)").replace(
        "  -v, --version                  Show the version and exit\n",
        "  -v, --version                  Show the version and exit\n  \
         --code-style=(android_studio|intellij_idea|ktlint_official)\n                                 (deprecated)\n",
    )
}

/// `KtlintCommandLine`'s options.
#[derive(Clone, Debug)]
pub struct KtlintArgs {
    pub color: bool,
    pub color_name: String,
    pub format: bool,
    pub ignore_autocorrect_failures: bool,
    pub limit: usize,
    pub relative: bool,
    pub reporter_configurations: Vec<String>,
    pub ruleset_jar_paths: Vec<String>,
    pub stdin: bool,
    pub stdin_path: Option<String>,
    pub patterns_from_stdin: Option<String>,
    pub editor_config_path: Option<String>,
    pub force_lint_after_format: bool,
    pub no_rerun_format_after_autocorrect: bool,
    pub baseline_path: String,
    pub arguments: Vec<String>,
    pub min_log_level: Level,
    pub ktlint_version: KtlintVersion,
    /// ktrs-only (the Gradle plugins'): [`gradle`], [`kotlinter`].
    pub kotlinter_events: Option<String>,
    pub gradle_events: Option<String>,
    pub relative_to: Option<String>,
    pub editor_config_overrides: Vec<String>,
    pub ktrs_lint: crate::ktlint::ktrs_only::KtrsLintOptions,
}

impl Default for KtlintArgs {
    fn default() -> KtlintArgs {
        KtlintArgs {
            color: false,
            color_name: "DARK_GRAY".to_owned(),
            format: false,
            ignore_autocorrect_failures: false,
            limit: i32::MAX as usize,
            relative: false,
            reporter_configurations: Vec::new(),
            ruleset_jar_paths: Vec::new(),
            stdin: false,
            stdin_path: None,
            patterns_from_stdin: None,
            editor_config_path: None,
            force_lint_after_format: false,
            no_rerun_format_after_autocorrect: false,
            baseline_path: String::new(),
            arguments: Vec::new(),
            min_log_level: Level::Info,
            ktlint_version: KtlintVersion::default(),
            kotlinter_events: None,
            gradle_events: None,
            relative_to: None,
            editor_config_overrides: Vec::new(),
            ktrs_lint: Default::default(),
        }
    }
}

pub enum Parsed {
    Run(KtlintArgs, Option<Subcommand>),
    /// Help or version text for stdout, exit 0.
    Message(String),
    /// A usage error: the command's usage line and the message, for stderr, exit 1.
    UsageError { usage: String, message: String },
    /// A plain `CliktError`: the message alone, for stderr, exit 1.
    Error(String),
}

pub fn parse_args(tokens: &[String], working_dir: &Path) -> Parsed {
    let tokens = match expand_argument_files(tokens, working_dir) {
        Ok(tokens) => tokens,
        Err(message) => return usage_error(USAGE_MAIN, message),
    };
    let ktlint_version = match resolve_ktlint_version(&tokens, working_dir) {
        Ok(ktlint_version) => ktlint_version,
        Err(message) => return usage_error(USAGE_MAIN, message),
    };
    let parsed = match parse_tokens(&tokens, main_options(ktlint_version), &SUBCOMMANDS) {
        Ok(parsed) => parsed,
        // Clikt runs eager options (help, version) before it reports a usage error.
        Err(_) if has_token(&tokens, &["--help", "-h"]) => return Parsed::Message(help_main(ktlint_version)),
        Err(_) if has_token(&tokens, &["--version", "-v"]) => return version(ktlint_version),
        Err(message) => return usage_error(USAGE_MAIN, with_subcommand_hint(message)),
    };
    let has = |name: &str| parsed.invocations.iter().any(|i| i.name == name);
    if has("--help") {
        return Parsed::Message(help_main(ktlint_version));
    }
    if has("--version") {
        return version(ktlint_version);
    }
    if let Some(code_style) = parsed.invocations.iter().rev().find(|i| i.name == CODE_STYLE_OPTION).and_then(|i| i.value.as_deref()) {
        return if code_style_value(code_style).is_some() {
            Parsed::Error(
                "Parameter '--code-style' is no longer valid. The code style should be defined as '.editorconfig' property \
                 'ktlint_code_style='"
                    .to_owned(),
            )
        } else {
            usage_error(USAGE_MAIN, invalid_code_style(code_style, ktlint_version))
        };
    }
    let args = match to_ktlint_args(&parsed.invocations, parsed.arguments, ktlint_version) {
        Ok(args) => args,
        Err(message) => return usage_error(USAGE_MAIN, message),
    };
    let subcommand = match parsed.subcommand {
        None => None,
        Some((name, tokens)) => match parse_subcommand(name, &tokens, ktlint_version) {
            Ok(subcommand) => Some(subcommand),
            Err(NoSubcommand::Help(help)) => return Parsed::Message(help),
            Err(NoSubcommand::UsageError { usage, message }) => return Parsed::UsageError { usage, message },
        },
    };
    Parsed::Run(args, subcommand)
}

fn to_ktlint_args(invocations: &[Invocation], arguments: Vec<String>, ktlint_version: KtlintVersion) -> Result<KtlintArgs, String> {
    let mut args = KtlintArgs { arguments, ktlint_version, ..KtlintArgs::default() };
    let last = |name: &str| invocations.iter().rev().find(|i| i.name == name).and_then(|i| i.value.clone());
    let all = |name: &'static str| invocations.iter().filter(move |i| i.name == name).filter_map(|i| i.value.clone());
    let has = |name: &str| invocations.iter().any(|i| i.name == name);
    args.color = has("--color");
    if let Some(color_name) = last("--color-name") {
        args.color_name = color_name;
    }
    args.format = has("--format");
    args.ignore_autocorrect_failures = has("--ignore-autocorrect-failures");
    if let Some(limit) = last("--limit") {
        let limit: i32 =
            limit.parse().map_err(|_| format!("invalid value for --limit: {limit} is not a valid integer"))?;
        if limit <= 0 {
            return Err("invalid value for --limit: Value must be bigger than 0".to_owned());
        }
        args.limit = limit as usize;
    }
    args.relative = has("--relative");
    args.reporter_configurations = all("--reporter").collect();
    if let Some(rulesets) = last("--ruleset") {
        args.ruleset_jar_paths = rulesets.split(',').map(str::to_owned).collect();
    }
    args.stdin = has("--stdin");
    args.stdin_path = last("--stdin-path");
    args.patterns_from_stdin = last("--patterns-from-stdin");
    args.editor_config_path = last("--editorconfig");
    args.force_lint_after_format = has("--force-lint-after-format");
    args.no_rerun_format_after_autocorrect = has(NO_RERUN_FORMAT_AFTER_AUTOCORRECT_OPTION);
    if let Some(baseline) = last("--baseline") {
        args.baseline_path = baseline;
    }
    if let Some(level) = last("--log-level") {
        args.min_log_level = Level::parse(&level).map_err(|e| format!("invalid value for --log-level: {e}"))?;
    }
    args.kotlinter_events = last(kotlinter::EVENTS_OPTION);
    args.gradle_events = last(gradle::EVENTS_OPTION);
    args.relative_to = last(gradle::RELATIVE_TO_OPTION);
    args.editor_config_overrides = all(gradle::EDITOR_CONFIG_OVERRIDE_OPTION).collect();
    Ok(args)
}

fn version(ktlint_version: KtlintVersion) -> Parsed {
    Parsed::Message(format!("ktlint version {}\n", release(ktlint_version)))
}

fn usage_error(usage: &str, message: String) -> Parsed {
    Parsed::UsageError { usage: usage.to_owned(), message }
}

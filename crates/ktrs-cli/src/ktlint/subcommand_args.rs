//! The options of `KtlintCommandLine`'s subcommands (`generateEditorConfig`, the git hook installers), parsed the
//! way Clikt does.

use ktrs_editorconfig::EnumValue;
use ktrs_lint::editorconfig::{CodeStyleValue, KtlintVersion};

use crate::ktlint::clikt::{Arity, OptionSpec, parse_tokens};

const HELP_GENERATE_EDITOR_CONFIG: &str = include_str!("help/help-gen.txt");
const HELP_PRE_COMMIT: &str = include_str!("help/help-pre.txt");
const HELP_PRE_PUSH: &str = include_str!("help/help-push.txt");

pub const GENERATE_EDITOR_CONFIG: &str = "generateEditorConfig";
pub const INSTALL_GIT_PRE_COMMIT_HOOK: &str = "installGitPreCommitHook";
pub const INSTALL_GIT_PRE_PUSH_HOOK: &str = "installGitPrePushHook";
pub const SUBCOMMANDS: [&str; 3] = [GENERATE_EDITOR_CONFIG, INSTALL_GIT_PRE_COMMIT_HOOK, INSTALL_GIT_PRE_PUSH_HOOK];

pub const CODE_STYLE_OPTION: &str = "--code-style";
const CODE_STYLE_NAMES: [&str; 2] = ["ANDROID_STUDIO|INTELLIJ_IDEA|KTLINT_OFFICIAL", "ANDROID_STUDIO, INTELLIJ_IDEA, KTLINT_OFFICIAL"];

static GENERATE_EDITOR_CONFIG_OPTIONS: [OptionSpec; 2] = [
    OptionSpec { names: &[CODE_STYLE_OPTION], arity: Arity::Value, hidden: false },
    OptionSpec { names: &["--help", "-h"], arity: Arity::Flag, hidden: false },
];
static HELP_ONLY_OPTIONS: [OptionSpec; 1] = [OptionSpec { names: &["--help", "-h"], arity: Arity::Flag, hidden: false }];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subcommand {
    GenerateEditorConfig(CodeStyleValue),
    InstallGitPreCommitHook,
    InstallGitPrePushHook,
}

/// The code style enum's names as Clikt lists them: upper case since 2.0.0, lower case in 1.8.
fn in_version_case(text: &str, ktlint_version: KtlintVersion) -> String {
    if !ktlint_version.is_1_8() {
        return text.to_owned();
    }
    CODE_STYLE_NAMES.iter().fold(text.to_owned(), |text, names| text.replace(names, &names.to_lowercase()))
}

pub fn invalid_code_style(code_style: &str, ktlint_version: KtlintVersion) -> String {
    let choices = in_version_case(CODE_STYLE_NAMES[1], ktlint_version);
    format!("invalid value for {CODE_STYLE_OPTION}: invalid choice: {code_style}. (choose from {choices})")
}

/// How parsing ends without a subcommand to run.
pub enum NoSubcommand {
    Help(String),
    UsageError { usage: String, message: String },
}

pub(crate) fn has_token(tokens: &[String], names: &[&str]) -> bool {
    tokens.iter().take_while(|t| *t != "--").any(|t| names.contains(&t.as_str()))
}

pub fn parse_subcommand(name: &'static str, tokens: &[String], ktlint_version: KtlintVersion) -> Result<Subcommand, NoSubcommand> {
    let usage = format!("Usage: ktlint {name} [<options>]");
    let usage_error = |usage: &str, message: String| NoSubcommand::UsageError { usage: usage.to_owned(), message };
    let (options, help): (&'static [OptionSpec], String) = match name {
        GENERATE_EDITOR_CONFIG => (&GENERATE_EDITOR_CONFIG_OPTIONS, in_version_case(HELP_GENERATE_EDITOR_CONFIG, ktlint_version)),
        INSTALL_GIT_PRE_COMMIT_HOOK => (&HELP_ONLY_OPTIONS, HELP_PRE_COMMIT.to_owned()),
        _ => (&HELP_ONLY_OPTIONS, HELP_PRE_PUSH.to_owned()),
    };
    let parsed = match parse_tokens(tokens, options, &[]) {
        Ok(parsed) => parsed,
        Err(_) if has_token(tokens, &["--help", "-h"]) => return Err(NoSubcommand::Help(help)),
        Err(message) => return Err(usage_error(&usage, message)),
    };
    if parsed.invocations.iter().any(|i| i.name == "--help") {
        return Err(NoSubcommand::Help(help));
    }
    if let Some(argument) = parsed.arguments.first() {
        return Err(usage_error(&usage, format!("got unexpected extra argument ({argument})")));
    }
    match name {
        GENERATE_EDITOR_CONFIG => {
            let code_style = parsed.invocations.iter().rev().find_map(|i| i.value.clone());
            let code_style = code_style.ok_or_else(|| usage_error(&usage, "missing option --code-style".to_owned()))?;
            code_style_value(&code_style)
                .map(Subcommand::GenerateEditorConfig)
                .ok_or_else(|| usage_error(&usage, invalid_code_style(&code_style, ktlint_version)))
        }
        INSTALL_GIT_PRE_COMMIT_HOOK => Ok(Subcommand::InstallGitPreCommitHook),
        _ => Ok(Subcommand::InstallGitPrePushHook),
    }
}

/// Clikt's hint when an unknown option without suggestions is one of a subcommand's.
pub fn with_subcommand_hint(message: String) -> String {
    match message.strip_prefix("no such option ") {
        Some(name) if GENERATE_EDITOR_CONFIG_OPTIONS.iter().any(|o| o.names.contains(&name) && !o.names.contains(&"--help")) => {
            format!("{message}. hint: {GENERATE_EDITOR_CONFIG} has an option {name}")
        }
        _ => message,
    }
}

/// Clikt's `enum<CodeStyleValue>()`: the names, ignoring case.
pub fn code_style_value(value: &str) -> Option<CodeStyleValue> {
    CodeStyleValue::ENTRIES.iter().copied().find(|c| c.name().eq_ignore_ascii_case(value))
}

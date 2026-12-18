//! Port of ktlint-rule-engine `internal/CodeFormatter.kt` (the format loop) and `AutocorrectHandler.kt`.
//! 1.8 mode keeps what 1.8.0's `CodeFormatter` did differently: lint errors are delivered once the file is
//! done, distinct and by position, and the lint run after the last format run reports nothing.

use std::borrow::Cow;

use ktrs_ast::Ast;

use crate::editorconfig::{END_OF_LINE_PROPERTY, EndOfLineValue};
use crate::engine::code::{Code, KtLintException, LintError};
use crate::engine::ktlint_rule_engine::{KtLintRuleEngine, UTF8_BOM};
use crate::engine::lint_error_order::distinct_by_position;
use crate::engine::rule_execution_context::{RuleExecutionContext, create_rule_execution_context};
use crate::rule::AutocorrectDecision;

pub(crate) enum AutocorrectHandler<'a> {
    /// Invokes `onLint` for every [`LintError`] and returns the `NO_AUTOCORRECT` decision.
    NoAutocorrectHandler(&'a mut dyn FnMut(&LintError)),
    /// Lets the API consumer determine the [`AutocorrectDecision`] of every [`LintError`].
    CustomAutocorrectHandler(&'a mut dyn FnMut(&LintError) -> AutocorrectDecision),
}

impl AutocorrectHandler<'_> {
    fn autocorrect_decision(&mut self, lint_error: &LintError) -> AutocorrectDecision {
        match self {
            AutocorrectHandler::NoAutocorrectHandler(on_lint) => {
                on_lint(lint_error);
                AutocorrectDecision::NoAutocorrect
            }
            AutocorrectHandler::CustomAutocorrectHandler(on_autocorrect) => on_autocorrect(lint_error),
        }
    }

    fn is_no_autocorrect_handler(&self) -> bool {
        matches!(self, AutocorrectHandler::NoAutocorrectHandler(_))
    }
}

const CODE_FORMATTER_LOGGER: &str = "io.github.ktlint.core.rule.engine.internal.CodeFormatter";
const NOT_RESOLVED: &str = "Format was not able to resolve all violations which (theoretically) can be autocorrected in file";

/// `format(code, autocorrectHandler, onLintAfterMaxFormatRuns, maxFormatRunsPerFile)`: formats or lints
/// `code`. `on_lint_after_max_format_runs` gets every error still found once `max_format_runs_per_file`
/// runs have each changed the code.
pub(crate) fn format<'a>(
    engine: &KtLintRuleEngine,
    code: &'a Code,
    mut autocorrect_handler: AutocorrectHandler<'_>,
    on_lint_after_max_format_runs: &mut dyn FnMut(&LintError),
    max_format_runs_per_file: usize,
    after_pass: &mut dyn FnMut(&Ast),
) -> Result<Cow<'a, str>, KtLintException> {
    let mut context = create_rule_execution_context(engine, code)?;
    let ktlint_1_8 = context.setup.ktlint_version.is_1_8();
    let line_separator = determine_line_separator(code, context.setup.editor_config.get(&END_OF_LINE_PROPERTY));
    // NoAutocorrectHandler cannot approve a mutation, so lint never needs a text snapshot.
    let mut code_content = if autocorrect_handler.is_no_autocorrect_handler() {
        String::new()
    } else {
        formatted_code(&context, line_separator)
    };
    let mut lint_errors_1_8: Option<Vec<LintError>> = (ktlint_1_8 && autocorrect_handler.is_no_autocorrect_handler()).then(Vec::new);
    let mut format_run_count = 0;
    let mut mutated = false;
    loop {
        let any_autocorrected = format_run(&mut context, &mut autocorrect_handler, lint_errors_1_8.as_mut(), after_pass)?;
        if !any_autocorrected {
            break;
        }
        // Rule errors can cancel out, so the text decides whether the code changed.
        let updated_code_content = formatted_code(&context, line_separator);
        if updated_code_content == code_content {
            engine.warn(CODE_FORMATTER_LOGGER, || format!("{NOT_RESOLVED} {}", code.file_path_or_stdin()));
            break;
        }
        code_content = updated_code_content;
        mutated = true;
        format_run_count += 1;
        if format_run_count >= max_format_runs_per_file {
            break;
        }
    }
    if mutated && format_run_count == max_format_runs_per_file && !autocorrect_handler.is_no_autocorrect_handler() {
        // The last format run may have introduced violations: lint once more to tell the user.
        let mut not_reported = |_: &LintError| {};
        let on_lint: &mut dyn FnMut(&LintError) = if ktlint_1_8 { &mut not_reported } else { on_lint_after_max_format_runs };
        if has_lint_errors_that_can_be_autocorrected_after_format(&mut context, on_lint, after_pass)? || ktlint_1_8 {
            engine.warn(CODE_FORMATTER_LOGGER, || {
                format!("{NOT_RESOLVED} {} in {max_format_runs_per_file} consecutive runs of format.", code.file_path_or_stdin())
            });
        }
    }
    if let (Some(lint_errors), AutocorrectHandler::NoAutocorrectHandler(on_lint)) = (lint_errors_1_8, &mut autocorrect_handler) {
        distinct_by_position(lint_errors, |e| e).iter().for_each(|e| on_lint(e));
    }
    Ok(if mutated {
        Cow::Owned(prefix_if_not(formatted_code(&context, line_separator), code))
    } else {
        Cow::Borrowed(&code.content)
    })
}

/// `formattedCode(lineSeparator).prefixIfNot(code.utf8Bom())`.
fn prefix_if_not(formatted_code: String, code: &Code) -> String {
    if code.content.starts_with(UTF8_BOM) && !formatted_code.starts_with(UTF8_BOM) {
        format!("{UTF8_BOM}{formatted_code}")
    } else {
        formatted_code
    }
}

fn formatted_code(context: &RuleExecutionContext<'_>, line_separator: &str) -> String {
    context.ast.text(context.ast.root()).replace('\n', line_separator)
}

/// `RuleExecutionContext.format(autocorrectHandler, code)`: one run of all rules. Upstream returns the errors
/// with whether each was autocorrected and only asks whether any was; that answer is returned.
/// `deferred_lint_errors` (1.8 lint): collect the errors instead of calling the handler.
fn format_run(
    context: &mut RuleExecutionContext<'_>,
    autocorrect_handler: &mut AutocorrectHandler<'_>,
    mut deferred_lint_errors: Option<&mut Vec<LintError>>,
    after_pass: &mut dyn FnMut(&Ast),
) -> Result<bool, KtLintException> {
    let grouped_rules = context.setup.visitor_provider.rules();
    let mut any_autocorrected = false;
    let lint_mode = autocorrect_handler.is_no_autocorrect_handler();
    let locator = context.position_in_text_locator.clone();
    context.execute_rules(grouped_rules, lint_mode, &mut |offset, rule_id, error_message, can_be_auto_corrected| {
        let (line, col) = locator.locate(offset);
        let lint_error = LintError { line, col, rule_id, detail: error_message.to_owned(), can_be_auto_corrected };
        if let Some(lint_errors) = &mut deferred_lint_errors {
            lint_errors.push(lint_error);
            return AutocorrectDecision::NoAutocorrect;
        }
        // Always asked, even when the error can't be autocorrected, so the consumer sees every error.
        let autocorrect_decision = autocorrect_handler.autocorrect_decision(&lint_error);
        // A rule that got the approval is assumed to have fixed the error.
        any_autocorrected |= autocorrect_decision == AutocorrectDecision::AllowAutocorrect && can_be_auto_corrected;
        autocorrect_decision
    })?;
    after_pass(&context.ast);
    Ok(any_autocorrected)
}

fn has_lint_errors_that_can_be_autocorrected_after_format(
    context: &mut RuleExecutionContext<'_>,
    on_lint: &mut dyn FnMut(&LintError),
    after_pass: &mut dyn FnMut(&Ast),
) -> Result<bool, KtLintException> {
    let grouped_rules = context.setup.visitor_provider.rules();
    let mut has_lint_errors_that_can_be_autocorrected = false;
    let locator = context.position_in_text_locator.clone();
    context.execute_rules(grouped_rules, true, &mut |offset, rule_id, error_message, can_be_auto_corrected| {
        has_lint_errors_that_can_be_autocorrected |= can_be_auto_corrected;
        let (line, col) = locator.locate(offset);
        on_lint(&LintError { line, col, rule_id, detail: error_message.to_owned(), can_be_auto_corrected });
        AutocorrectDecision::NoAutocorrect
    })?;
    after_pass(&context.ast);
    Ok(has_lint_errors_that_can_be_autocorrected)
}

/// `determineLineSeparator`. Upstream's helper `doesNotContain` actually tests *contains*; ported as is.
fn determine_line_separator(code: &Code, eol_editor_config_property: EndOfLineValue) -> &'static str {
    if eol_editor_config_property == EndOfLineValue::Crlf
        || (eol_editor_config_property != EndOfLineValue::Lf && code.content.contains('\r'))
    {
        "\r\n"
    } else {
        "\n"
    }
}

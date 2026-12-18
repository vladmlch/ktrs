//! `LintAndFormatProcessor`'s exception handling: what the engine throws, as log lines, [`KtlintCliError`]s or a
//! crash of the run.

use ktrs_lint::editorconfig::KtlintVersion;
use ktrs_lint::engine::jvm_throwable_string;
use ktrs_lint::{Code, KtLintException, KtLintRuleException};

use crate::ktlint::command_line::{Exit, ExitCode};
use crate::ktlint::console::LINE_SEPARATOR;
use crate::ktlint::logger::{KTLINT_COMMAND_LINE, Level};
use crate::ktlint::process::Processor;
use crate::ktlint::reporter::{KtlintCliError, Status};
use crate::ktlint::version::{package, repository};

impl Processor<'_> {
    /// Reruns lint on the formatted code: it must still parse (`--force-lint-after-format`).
    pub(super) fn lint_after_format(&self, code: &Code, formatted_file_content: &str) -> Result<(), Exit> {
        match self.engine.lint(&Code::from_snippet(formatted_file_content, code.script), &mut |_| {}) {
            Err(KtLintException::Parse(e)) => {
                let file_path = code.file_path.as_ref().map_or("null".to_owned(), |p| p.display().to_string());
                let hint = if self.ktlint_version.is_1_x() {
                    String::new()
                } else if self.logger.is_enabled(Level::Debug) {
                    let indent = " ".repeat(32);
                    let content = format!("\n{indent}Content of file which cannot be parsed:\n{indent}---\n{indent}{formatted_file_content}\n{indent}---\n{indent}");
                    format!("\n{}", trim_indent(&content))
                } else {
                    "\nRun again with '--log-level=trace' to log the formatting result which cannot be parsed.".to_owned()
                };
                self.logger.error(KTLINT_COMMAND_LINE, || {
                    format!(
                        "After formatting code in file '{file_path}' it cannot be successfully parsed anymore.{hint}{LINE_SEPARATOR}\
                         {}.rule.engine.api.KtLintParseException: {}:{} {}",
                        package(self.ktlint_version),
                        e.line,
                        e.col,
                        e.message
                    )
                });
                Err(Exit::Code(ExitCode::ParseExceptionAfterFormat))
            }
            _ => Ok(()),
        }
    }

    /// 1.x: retry as a script, then log the error (still "as Kotlin") and report the parse error as a row;
    /// nothing goes to stdout and the exit code stays 0.
    pub(super) fn stdin_parse_exception_1_x(
        &self,
        e: &KtLintException,
        code: &Code,
        retry_as_script: impl FnOnce(&Code) -> Result<Vec<KtlintCliError>, Exit>,
    ) -> Result<Vec<KtlintCliError>, Exit> {
        if !code.script {
            self.log_stdin_retry_as_script(e, code);
            return retry_as_script(&Code::from_snippet(&code.content, true));
        }
        let detail = self.detail(e, code);
        self.logger.error(KTLINT_COMMAND_LINE, || format!("Can not parse input from <stdin> as Kotlin, due to error below:\n    {detail}"));
        Ok(vec![self.to_ktlint_cli_error(e, code)?])
    }

    pub(super) fn log_stdin_script_parse_error(&self, e: &KtLintException, code: &Code) {
        let detail = self.detail(e, code);
        self.logger.error(KTLINT_COMMAND_LINE, || {
            format!("Can not parse input from <stdin> as Kotlin script, due to error below:\n    {detail}")
        });
    }

    pub(super) fn log_stdin_retry_as_script(&self, e: &KtLintException, code: &Code) {
        let detail = self.detail(e, code);
        self.logger.warn(KTLINT_COMMAND_LINE, || {
            format!(
                "Can not parse input from <stdin> as Kotlin, due to error below:\n    {detail}\nNow, trying to read the input as Kotlin Script."
            )
        });
    }

    fn detail(&self, e: &KtLintException, code: &Code) -> String {
        self.to_ktlint_cli_error(e, code).map(|e| e.detail).unwrap_or_default()
    }

    /// `logger.error(e) {}`: the `{}` lambda's `Unit` as message, then logback's rendering of the exception.
    pub(super) fn log_exception(&self, e: &KtLintException) -> Result<(), Exit> {
        let trace = match e {
            KtLintException::Rule(r) => self.stack_trace_to_string(r),
            KtLintException::MissedTokens(missed) => {
                self.console.println_err(&missed.log());
                missed.assertion_error()
            }
            _ => return Err(crash(e)),
        };
        self.logger.error(KTLINT_COMMAND_LINE, || {
            format!("kotlin.Unit{LINE_SEPARATOR}{}", trace.strip_suffix(LINE_SEPARATOR).unwrap_or(&trace))
        });
        Ok(())
    }

    /// `e.stackTraceToString()` without the stack frames (see `mod.rs`).
    fn stack_trace_to_string(&self, r: &KtLintRuleException) -> String {
        let (v2_0, version) = (package(KtlintVersion::V2_0), package(self.ktlint_version));
        // The engine names 2.0's repository in the standard rules' `About`; 1.8's is pinterest's.
        let message = r.message.replace(repository(KtlintVersion::V2_0), repository(self.ktlint_version));
        let cause = jvm_throwable_string(&r.cause);
        let cause = cause.strip_prefix(v2_0).map_or(cause.clone(), |class| format!("{version}{class}"));
        format!("{version}.rule.engine.api.KtLintRuleException: {message}{LINE_SEPARATOR}Caused by: {cause}{LINE_SEPARATOR}")
    }

    /// `Throwable.toKtlintCliError(code)`; other exceptions are rethrown (a crash).
    pub(crate) fn to_ktlint_cli_error(&self, e: &KtLintException, code: &Code) -> Result<KtlintCliError, Exit> {
        match e {
            KtLintException::Parse(p) => Ok(KtlintCliError::new(
                p.line,
                p.col,
                "",
                &format!("Not a valid Kotlin file ({})", format!("{}:{} {}", p.line, p.col, p.message).to_lowercase()),
                Status::KotlinParseException,
            )),
            KtLintException::Rule(r) => {
                let file = code.file_name_or_stdin();
                self.logger.debug(KTLINT_COMMAND_LINE, || {
                    format!("Internal Error ({}) in {file} at position '{}:{}", r.rule_id, r.line, r.col)
                });
                let detail = format!(
                    "Internal Error (rule '{}') in {file} at position '{}:{}. Please create a ticket at \
                     {}/issues and provide the source code that triggered an error.\n{}",
                    r.rule_id,
                    r.line,
                    r.col,
                    repository(self.ktlint_version),
                    self.stack_trace_to_string(r)
                );
                Ok(KtlintCliError::new(r.line, r.col, "", &detail, Status::KtlintRuleEngineException))
            }
            KtLintException::EditorConfig(_) => Err(crash(e)),
            // Files are processed on a thread pool, whose `Future.get` wraps the exception.
            KtLintException::IllegalState(_) if !code.is_std_in => {
                Err(Exit::Crash(format!("java.util.concurrent.ExecutionException: {}", crash_text(e))))
            }
            KtLintException::IllegalState(_) => Err(crash(e)),
            KtLintException::MissedTokens(missed) => Err(self.missed_tokens(missed, code)),
        }
    }

    /// The parser's `AssertionError` (research/24, finding 4): `DefaultLogger` prints its log, then the error
    /// passes every `catch (e: Exception)` and ends the run (a file's wrapped by the thread pool's `Future.get`).
    pub(super) fn missed_tokens(&self, missed: &ktrs_syntax::MissedTokens, code: &Code) -> Exit {
        self.console.println_err(&missed.log());
        let error = missed.assertion_error();
        Exit::Crash(if code.is_std_in { error } else { format!("java.util.concurrent.ExecutionException: {error}") })
    }
}

fn crash(e: &KtLintException) -> Exit {
    Exit::Crash(crash_text(e))
}

fn crash_text(e: &KtLintException) -> String {
    match e {
        KtLintException::EditorConfig(e) => format!("org.ec4j.core.parser.ParseException: {e}"),
        KtLintException::IllegalState(message) => format!("java.lang.IllegalStateException: {message}"),
        e => e.to_string(),
    }
}

/// Kotlin's `String.trimIndent()`.
fn trim_indent(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let indent_of = |line: &str| line.len() - line.trim_start().len();
    let min_indent = lines.iter().filter(|l| !l.trim().is_empty()).map(|l| indent_of(l)).min().unwrap_or(0);
    let last = lines.len() - 1;
    lines
        .iter()
        .enumerate()
        .filter(|(i, line)| !((*i == 0 || *i == last) && line.trim().is_empty()))
        .map(|(_, line)| line.get(min_indent..).unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

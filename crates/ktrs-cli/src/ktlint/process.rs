//! Port of ktlint-cli `internal/LintAndFormatProcessor.kt`, the per-file part (`process`, `formatCode`, `lintCode`):
//! one file (or stdin) through the engine, to [`KtlintCliError`]s. The run around it: [`crate::ktlint::run`];
//! exceptions: `process_exceptions.rs`.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use ktrs_lint::editorconfig::KtlintVersion;
use ktrs_lint::{AutocorrectDecision, Code, KtLintException, KtLintRuleEngine, LintError};

use crate::ktlint::baseline::does_not_contain;
use crate::ktlint::command_line::{Exit, ExitCode};
use crate::ktlint::console::Console;
use crate::ktlint::java_printf::java_printf;
use crate::ktlint::logger::Logger;
use crate::ktlint::reporter::{KtlintCliError, Status};

pub struct Processor<'a> {
    pub engine: &'a KtLintRuleEngine,
    pub console: &'a Console,
    pub logger: &'a Logger,
    pub format: bool,
    pub ignore_autocorrect_failures: bool,
    pub force_lint_after_format: bool,
    pub rerun_format_after_autocorrect: bool,
    pub ktlint_version: KtlintVersion,
    pub contains_unfixed_lint_errors: AtomicBool,
    /// ktlint-gradle mode (`--ktrs-gradle-events`): format like ktlint-gradle ([`crate::ktlint::gradle`]).
    pub gradle: bool,
}

impl Processor<'_> {
    pub fn process(&self, code: &Code, baseline_lint_errors: &[KtlintCliError]) -> Result<Vec<KtlintCliError>, Exit> {
        match (self.format, self.gradle) {
            (true, true) if !code.is_std_in => self.gradle_format(code, baseline_lint_errors),
            (true, _) => self.format_code(code, baseline_lint_errors),
            (false, _) => self.lint_code(code, baseline_lint_errors),
        }
    }

    fn format_code(&self, code: &Code, baseline_lint_errors: &[KtlintCliError]) -> Result<Vec<KtlintCliError>, Exit> {
        let ktlint_cli_errors: RefCell<Vec<KtlintCliError>> = RefCell::new(Vec::new());
        let result = self.engine.format_with(
            code,
            self.rerun_format_after_autocorrect,
            &mut |lint_error| self.on_lint_after_max_format_runs(lint_error, baseline_lint_errors, &ktlint_cli_errors),
            &mut |lint_error| self.on_autocorrect_decision(lint_error, baseline_lint_errors, &ktlint_cli_errors),
        );
        let mut ktlint_cli_errors = ktlint_cli_errors.into_inner();
        match result {
            Ok(formatted_file_content) => self.process_format_results(code, &formatted_file_content, &ktlint_cli_errors)?,
            Err(KtLintException::MissedTokens(missed)) if self.ends_the_run(code) => return Err(self.missed_tokens(&missed, code)),
            Err(e @ KtLintException::Parse(_)) if code.is_std_in && self.ktlint_version.is_1_x() => {
                return self.stdin_parse_exception_1_x(&e, code, |code| self.format_code(code, baseline_lint_errors));
            }
            Err(e) if code.is_std_in && !self.ktlint_version.is_1_x() => {
                return match e {
                    KtLintException::Parse(_) if code.script => {
                        self.log_stdin_script_parse_error(&e, code);
                        // The original code on stdout: an integration ignoring the exit code keeps its content.
                        self.console.out(&code.content);
                        Err(Exit::Code(ExitCode::ParseExceptionStdin))
                    }
                    KtLintException::Parse(_) => {
                        self.log_stdin_retry_as_script(&e, code);
                        self.format_code(&Code::from_snippet(&code.content, true), baseline_lint_errors)
                    }
                    _ => {
                        self.console.out(&code.content);
                        self.log_exception(&e)?;
                        Err(Exit::Code(ExitCode::ExceptionStdin))
                    }
                };
            }
            Err(e) => {
                if !self.ignore_autocorrect_failures {
                    ktlint_cli_errors.push(self.to_ktlint_cli_error(&e, code)?);
                    self.contains_unfixed_lint_errors.store(true, Ordering::SeqCst);
                }
            }
        }
        Ok(ktlint_cli_errors)
    }

    fn process_format_results(&self, code: &Code, formatted_file_content: &str, ktlint_cli_errors: &[KtlintCliError]) -> Result<(), Exit> {
        if !ktlint_cli_errors.is_empty() && code.content == formatted_file_content {
            // Violations with opposite fixes can leave the file unchanged: treated as unfixable.
            self.contains_unfixed_lint_errors.store(true, Ordering::SeqCst);
        }
        if self.force_lint_after_format && code.content != formatted_file_content {
            self.lint_after_format(code, formatted_file_content)?;
        }
        if code.is_std_in && self.ktlint_version.is_1_8() {
            // 1.8 `printf`s the code: a `%` conversion in it fails (#3281); the exception escapes.
            self.console.out(&java_printf(formatted_file_content).map_err(Exit::Crash)?);
        } else if code.is_std_in {
            self.console.out(formatted_file_content);
        } else if code.content != formatted_file_content
            && let Some(path) = &code.file_path
        {
            self.replace_file(path, formatted_file_content)?;
        }
        Ok(())
    }

    fn on_autocorrect_decision(
        &self,
        lint_error: &LintError,
        baseline_lint_errors: &[KtlintCliError],
        ktlint_cli_errors: &RefCell<Vec<KtlintCliError>>,
    ) -> AutocorrectDecision {
        if self.ignore_autocorrect_failures && !lint_error.can_be_auto_corrected {
            return AutocorrectDecision::NoAutocorrect;
        }
        let ktlint_cli_error = to_format_ktlint_cli_error(lint_error);
        if !does_not_contain(baseline_lint_errors, &ktlint_cli_error) {
            return AutocorrectDecision::NoAutocorrect;
        }
        ktlint_cli_errors.borrow_mut().push(ktlint_cli_error);
        if lint_error.can_be_auto_corrected {
            AutocorrectDecision::AllowAutocorrect
        } else {
            self.contains_unfixed_lint_errors.store(true, Ordering::SeqCst);
            AutocorrectDecision::NoAutocorrect
        }
    }

    fn on_lint_after_max_format_runs(
        &self,
        lint_error: &LintError,
        baseline_lint_errors: &[KtlintCliError],
        ktlint_cli_errors: &RefCell<Vec<KtlintCliError>>,
    ) {
        if lint_error.can_be_auto_corrected {
            let ktlint_cli_error = self.to_lint_ktlint_cli_error(lint_error);
            if does_not_contain(baseline_lint_errors, &ktlint_cli_error) {
                ktlint_cli_errors.borrow_mut().push(ktlint_cli_error);
            }
        }
    }

    /// 2.0 writes a `.tmp` sibling first and moves it over the file; 1.x writes the file in place.
    fn replace_file(&self, target: &Path, formatted_file_content: &str) -> Result<(), Exit> {
        if self.ktlint_version.is_1_x() {
            return std::fs::write(target, formatted_file_content)
                .map_err(|e| Exit::Crash(format!("java.io.FileNotFoundException: {} ({e})", target.display())));
        }
        let mut tmp = target.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        let moved = std::fs::write(&tmp, formatted_file_content)
            .map_err(|e| format!("java.io.FileNotFoundException: {} ({})", tmp.display(), reason(&e)))
            .and_then(|()| {
                std::fs::rename(&tmp, target)
                    .map_err(|e| format!("java.nio.file.FileSystemException: {} -> {}: {}", tmp.display(), target.display(), reason(&e)))
            });
        moved.map_err(|exception| {
            let _ = std::fs::remove_file(&tmp);
            Exit::Crash(format!("java.util.concurrent.ExecutionException: {exception}"))
        })
    }

    fn lint_code(&self, code: &Code, baseline_lint_errors: &[KtlintCliError]) -> Result<Vec<KtlintCliError>, Exit> {
        let mut ktlint_cli_errors: Vec<KtlintCliError> = Vec::new();
        let result = self.engine.lint(code, &mut |lint_error: &LintError| {
            let ktlint_cli_error = self.to_lint_ktlint_cli_error(lint_error);
            if does_not_contain(baseline_lint_errors, &ktlint_cli_error) && !self.ignore_autocorrect_failures {
                ktlint_cli_errors.push(ktlint_cli_error);
                self.contains_unfixed_lint_errors.store(true, Ordering::SeqCst);
            }
        });
        match result {
            Ok(()) => {}
            Err(KtLintException::MissedTokens(missed)) if self.ends_the_run(code) => return Err(self.missed_tokens(&missed, code)),
            Err(e @ KtLintException::Parse(_)) if code.is_std_in && self.ktlint_version.is_1_x() => {
                return self.stdin_parse_exception_1_x(&e, code, |code| self.lint_code(code, baseline_lint_errors));
            }
            Err(e) if code.is_std_in && !self.ktlint_version.is_1_x() => {
                return match e {
                    KtLintException::Parse(_) if code.script => {
                        self.log_stdin_script_parse_error(&e, code);
                        Err(Exit::Code(ExitCode::ParseExceptionStdin))
                    }
                    KtLintException::Parse(_) => {
                        self.log_stdin_retry_as_script(&e, code);
                        self.lint_code(&Code::from_snippet(&code.content, true), baseline_lint_errors)
                    }
                    _ => {
                        self.log_exception(&e)?;
                        Err(Exit::Code(ExitCode::ExceptionStdin))
                    }
                };
            }
            Err(e) if !self.ignore_autocorrect_failures => {
                ktlint_cli_errors.push(self.to_ktlint_cli_error(&e, code)?);
                self.contains_unfixed_lint_errors.store(true, Ordering::SeqCst);
            }
            Err(_) => {}
        }
        Ok(ktlint_cli_errors)
    }

    /// Whether the parser's `AssertionError` passes the `catch`: not 2.0's `catch (t: Throwable)` around stdin.
    fn ends_the_run(&self, code: &Code) -> bool {
        !code.is_std_in || self.ktlint_version.is_1_x()
    }

    /// 1.x reports the rule's detail as is.
    fn to_lint_ktlint_cli_error(&self, lint_error: &LintError) -> KtlintCliError {
        let detail = match (self.ktlint_version.is_1_x(), lint_error.can_be_auto_corrected) {
            (true, _) => lint_error.detail.clone(),
            (false, true) => format!("{} (can be auto-corrected)", lint_error.detail),
            (false, false) => format!("{} (cannot be auto-corrected)", lint_error.detail),
        };
        let status = if lint_error.can_be_auto_corrected { Status::LintCanBeAutocorrected } else { Status::LintCanNotBeAutocorrected };
        KtlintCliError::new(lint_error.line, lint_error.col, lint_error.rule_id.value(), &detail, status)
    }
}

fn to_format_ktlint_cli_error(lint_error: &LintError) -> KtlintCliError {
    let detail = if lint_error.can_be_auto_corrected {
        lint_error.detail.clone()
    } else {
        format!("{} (cannot be auto-corrected)", lint_error.detail)
    };
    let status = if lint_error.can_be_auto_corrected { Status::FormatIsAutocorrected } else { Status::LintCanNotBeAutocorrected };
    KtlintCliError::new(lint_error.line, lint_error.col, lint_error.rule_id.value(), &detail, status)
}

/// The OS error text as the JVM shows it: Rust appends ` (os error N)`.
fn reason(e: &std::io::Error) -> String {
    let text = e.to_string();
    text.split(" (os error ").next().unwrap_or(&text).to_owned()
}

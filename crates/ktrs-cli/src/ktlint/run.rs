//! Port of ktlint-cli `internal/LintAndFormatProcessor.kt`, the run: `run`, `lintFiles`, `lintStdin`, its counters
//! and `report` (one file's errors to the reporter). The per-file part: [`crate::ktlint::process`].

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

use ktrs_lint::Code;

use crate::changed_since::ChangedFiles;
use crate::ktlint::args::KtlintArgs;
use crate::ktlint::baseline::Baseline;
use crate::ktlint::command_line::{Exit, ExitCode, KtlintCli};
use crate::ktlint::file_utils::{Discovered, expand_tilde_to_full_path, file_sequence_streaming, java_list, location};
use crate::ktlint::gradle;
use crate::ktlint::jpath::JPath;
use crate::ktlint::logger::KTLINT_COMMAND_LINE;
use crate::ktlint::parallel::{parallel, parallel_stream};
use crate::ktlint::process::Processor;
use crate::ktlint::reporter::{KtlintCliError, ReporterV2, Status};
use crate::ktlint::reporter_aggregator::AggregatedReporter;

/// The per-run state the file workers share.
pub(crate) struct Run<'a> {
    pub(crate) processor: Processor<'a>,
    pub(crate) args: &'a KtlintArgs,
    pub(crate) file_number: AtomicUsize,
    pub(crate) error_number: AtomicUsize,
    pub(crate) advise_to_use_format: AtomicBool,
}

impl Run<'_> {
    pub(crate) fn run(&self, cli: &KtlintCli, patterns: &[String], baseline: &Baseline, mut reporter: AggregatedReporter) -> Result<(), Exit> {
        let (args, logger) = (self.args, self.processor.logger);
        let start = Instant::now();
        reporter.before_all();
        if args.stdin {
            self.lint_stdin(cli, &mut reporter)?;
        } else {
            self.lint_files(cli, patterns, baseline, &mut reporter)?;
            if self.advise_to_use_format.load(Ordering::SeqCst) {
                if args.format {
                    logger.error(KTLINT_COMMAND_LINE, || {
                        "Format was not able to autocorrect all errors that theoretically can be autocorrected.".to_owned()
                    });
                } else {
                    logger.warn(KTLINT_COMMAND_LINE, || "Lint has found errors than can be autocorrected using 'ktlint --format'".to_owned());
                }
            }
        }
        reporter.after_all();
        drop(reporter);

        let (file_number, error_number) = (self.file_number.load(Ordering::SeqCst), self.error_number.load(Ordering::SeqCst));
        logger.debug(KTLINT_COMMAND_LINE, || {
            format!(
                "Finished processing in {}ms / {file_number} file(s) scanned / {error_number} error(s) found",
                start.elapsed().as_millis()
            )
        });
        if file_number == 0 && args.ktrs_lint.changed_files.is_none() {
            logger.warn(KTLINT_COMMAND_LINE, || format!("No files matched {}", java_list(patterns)));
        }
        if self.processor.contains_unfixed_lint_errors.load(Ordering::SeqCst) {
            Err(Exit::Code(ExitCode::HasUnfixedLintErrorsAfterFormat))
        } else {
            Err(Exit::Code(ExitCode::Ok))
        }
    }

    fn lint_files(&self, cli: &KtlintCli, patterns: &[String], baseline: &Baseline, reporter: &mut dyn ReporterV2) -> Result<(), Exit> {
        let root_dir = cli.working_dir.normalize();
        let sequence = file_sequence_streaming(patterns, &root_dir, &cli.user_home, self.processor.logger)
            .map_err(|e| Exit::Crash(format!("java.util.regex.PatternSyntaxException: {e}")))?;
        let failure: Mutex<Option<Exit>> = Mutex::new(None);
        let failed = AtomicBool::new(false);
        let reporter = Mutex::new(reporter);
        let relative_base = self
            .args
            .relative_to
            .as_ref()
            .and_then(|dir| cli.working_dir.resolve(dir))
            .unwrap_or_else(|| cli.working_dir.clone());
        let changed = self.args.ktrs_lint.changed_files.as_ref();
        let work = |file: &JPath, path: &Path| {
            // Baseline stores the lint violations as relative path to work dir
            let baseline_lint_errors =
                baseline
                    .lint_errors_per_file
                    .get(&location(file, true, &cli.working_dir));
            let code = Code::from_file(path)
                .map_err(|e| Exit::Crash(format!("java.io.IOException: {e}")))?;
            self.processor
                .process(&code, baseline_lint_errors.map_or(&[][..], Vec::as_slice))
        };
        let report = |file: &JPath, result: Result<Vec<KtlintCliError>, Exit>| match result {
            Ok(errors) => {
                let route = location(file, self.args.relative, &relative_base);
                let route = if self.args.gradle_events.is_some() {
                    gradle::native_separators(&route)
                } else {
                    route
                };
                self.report(&route, &errors, &mut **reporter.lock().unwrap())
            }
            Err(exit) => {
                failure.lock().unwrap().get_or_insert(exit);
                failed.store(true, Ordering::Release);
            }
        };
        let stop = || {
            self.error_number.load(Ordering::SeqCst) >= self.args.limit
                || failed.load(Ordering::Relaxed)
        };
        if !sequence.has_walk() {
            // All patterns resolved to files: the sequence is `existing` alone — no walk to overlap with.
            let mut files = sequence.existing;
            if let Some(changed) = changed {
                files.retain(|file| changed.contains(&file.to_path_buf()));
            }
            parallel(
                &files,
                stop,
                |file| work(file, &file.to_path_buf()),
                |file, result| report(file, result),
            );
        } else {
            // With `--changed-since` the walk need not descend into directories no changed file is under.
            let prune_dirs = changed.map(ChangedFiles::ancestors);
            parallel_stream(
                |tx, stop| {
                    sequence.stream_into(tx, stop, &|_file, path| {
                        changed.is_none_or(|c| c.contains(path))
                    }, prune_dirs.as_ref())
                },
                stop,
                |file: &Discovered| work(&file.file, &file.path),
                |file: &Discovered, result| report(&file.file, result),
            );
        }
        match failure.into_inner().unwrap() {
            Some(exit) => Err(exit),
            None => Ok(()),
        }
    }

    pub(crate) fn report(&self, relative_route: &str, ktlint_cli_errors: &[KtlintCliError], reporter: &mut dyn ReporterV2) {
        self.file_number.fetch_add(1, Ordering::SeqCst);
        let err_list_limit = ktlint_cli_errors.len().min(self.args.limit.saturating_sub(self.error_number.load(Ordering::SeqCst)));
        self.error_number.fetch_add(err_list_limit, Ordering::SeqCst);
        if ktlint_cli_errors.iter().any(|e| e.status == Status::LintCanBeAutocorrected && !e.corrected) {
            self.advise_to_use_format.store(true, Ordering::SeqCst);
        }
        reporter.before(relative_route);
        ktlint_cli_errors
            .iter()
            .take(err_list_limit)
            .filter(|e| !(self.args.ignore_autocorrect_failures && e.status == Status::LintCanNotBeAutocorrected))
            .for_each(|e| reporter.on_lint_error(relative_route, e));
        reporter.after(relative_route);
    }

    fn lint_stdin(&self, cli: &KtlintCli, reporter: &mut dyn ReporterV2) -> Result<(), Exit> {
        let content = String::from_utf8_lossy(&cli.console.read_stdin()).into_owned();
        let code = match &self.args.stdin_path {
            Some(path) => {
                let path = expand_tilde_to_full_path(path, &cli.user_home);
                let virtual_path = if self.args.ktlint_version.is_1_5() {
                    // Preserve lexical parents for 1.5 EditorConfig discovery.
                    path.into()
                } else {
                    cli.working_dir.resolve(&path).map(|p| p.to_path_buf()).unwrap_or_else(|| path.into())
                };
                Code::from_snippet_with_path(&content, Some(&virtual_path))
            }
            None => Code::from_snippet_with_path(&content, None),
        };
        let errors = self.processor.process(&code, &[])?;
        self.report("<stdin>", &errors, reporter);
        Ok(())
    }
}

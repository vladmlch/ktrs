//! Port of ktfmt's `cli/Main.kt` (v0.65.1): formats files in place (in parallel) or stdin to stdout.
//! Messages, exit codes and write decisions match ktfmt's (`tools/ktfmt-oracle/cli-diff.sh`).
//! Deviation: each file's messages are printed in file order, not in completion order.

use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ktrs_fmt::{FileType, FormatError, KotlinCode};
use ktrs_syntax::caught_panic::catch_quietly;

use super::editor_config_resolver;
use super::files::{expand_args_to_file_names, java_file_name, java_io_message};
use super::parsed_args::{ArgsException, ParseResult, ParsedArgs, process_args};

const EXIT_CODE_FAILURE: i32 = 1;
const EXIT_CODE_SUCCESS: i32 = 0;
const UTF8_BOM: &str = "\u{feff}";
/// Java's `println` ends lines with the platform separator.
const LINE_SEPARATOR: &str = if cfg!(windows) { "\r\n" } else { "\n" };

const USAGE: &str = "\
Usage:
  ktfmt [OPTIONS] File1.kt File2.kt ...
  ktfmt @ARGFILE

For more details see `ktfmt --help`
";

pub struct Main<R, O, E> {
    input: Mutex<R>,
    out: Mutex<O>,
    err: Mutex<E>,
}

/// One file's output, buffered so files report in order.
#[derive(Default)]
struct Report {
    out: String,
    err: String,
}

impl Report {
    fn out(&mut self, line: &str) {
        self.out.push_str(line);
        self.out.push_str(LINE_SEPARATOR);
    }

    fn err(&mut self, line: &str) {
        self.err.push_str(line);
        self.err.push_str(LINE_SEPARATOR);
    }
}

impl<R: Read + Send, O: Write + Send, E: Write + Send> Main<R, O, E> {
    pub fn new(input: R, out: O, err: E) -> Self {
        Main { input: Mutex::new(input), out: Mutex::new(out), err: Mutex::new(err) }
    }

    /// The captured streams, for tests.
    pub fn into_streams(self) -> (O, E) {
        (self.out.into_inner().unwrap(), self.err.into_inner().unwrap())
    }

    pub fn run(&self, input_args: &[String]) -> i32 {
        let mut report = Report::default();
        let code = match process_args(input_args) {
            Ok(ParseResult::Ok(parsed_args)) => return self.run_parsed(&parsed_args),
            Ok(ParseResult::ShowMessage(message)) => {
                report.out(&message);
                EXIT_CODE_SUCCESS
            }
            Ok(ParseResult::Error(error_message)) => {
                report.err(&error_message);
                EXIT_CODE_FAILURE
            }
            // Upstream's argfile read throws out of `main`: the JVM reports it and exits with 1.
            Err(ArgsException::Io(e)) => {
                let file = Path::new(&input_args[0][1..]);
                report.err(&format!("Exception in thread \"main\" java.io.FileNotFoundException: {}", java_io_message(Some(file), &e)));
                EXIT_CODE_FAILURE
            }
            Err(ArgsException::IllegalArgument(message)) => {
                report.err(&format!("Exception in thread \"main\" java.lang.IllegalArgumentException: {message}"));
                EXIT_CODE_FAILURE
            }
        };
        self.flush(&report);
        code
    }

    pub fn run_parsed(&self, parsed_args: &ParsedArgs) -> i32 {
        if parsed_args.file_names.is_empty() {
            self.flush(&Report { err: format!("{USAGE}{LINE_SEPARATOR}"), ..Report::default() });
            return EXIT_CODE_FAILURE;
        }

        if parsed_args.file_names.len() == 1 && parsed_args.file_names[0] == "-" {
            // Format code read from stdin
            let mut report = Report::default();
            let result = self.format(None, parsed_args, &mut report);
            self.flush(&report);
            return match result {
                Ok(already_formatted) if !already_formatted && parsed_args.set_exit_if_changed => EXIT_CODE_FAILURE,
                Ok(_) => EXIT_CODE_SUCCESS,
                Err(()) => EXIT_CODE_FAILURE,
            };
        }

        let files = expand_args_to_file_names(&parsed_args.file_names);
        if files.is_empty() {
            self.flush(&Report { err: format!("Error: no .kt files found{LINE_SEPARATOR}"), ..Report::default() });
            return EXIT_CODE_FAILURE;
        }

        if is_partial_format(parsed_args) && files.len() != 1 {
            let message = "partial formatting is only supported for a single file";
            self.flush(&Report { err: format!("{message}{LINE_SEPARATOR}"), ..Report::default() });
            return EXIT_CODE_FAILURE;
        }

        // `files.parallelStream().forEach`, one worker per core.
        let failed = AtomicBool::new(false);
        let next = AtomicUsize::new(0);
        let done: Mutex<(usize, Vec<Option<Report>>)> = Mutex::new((0, files.iter().map(|_| None).collect()));
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(files.len());
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(file) = files.get(i) else { break };
                        let mut report = Report::default();
                        match self.format(Some(file), parsed_args, &mut report) {
                            Ok(false) if parsed_args.set_exit_if_changed => failed.store(true, Ordering::Relaxed),
                            Ok(_) => {}
                            Err(()) => failed.store(true, Ordering::Relaxed),
                        }
                        let mut done = done.lock().unwrap();
                        let (next_to_print, reports) = &mut *done;
                        reports[i] = Some(report);
                        while let Some(report) = reports.get_mut(*next_to_print).and_then(Option::take) {
                            self.flush(&report);
                            *next_to_print += 1;
                        }
                    }
                });
            }
        });
        if failed.into_inner() { EXIT_CODE_FAILURE } else { EXIT_CODE_SUCCESS }
    }

    /// Formats `file`, or stdin when `None`; `Ok(true)` iff the input is valid and already formatted.
    /// `Err` is upstream's rethrown exception: IO, parse and formatting errors are reported first.
    fn format(&self, file: Option<&Path>, args: &ParsedArgs, report: &mut Report) -> Result<bool, ()> {
        let file_name = match file {
            Some(file) => java_file_name(file),
            None => args.stdin_name.clone().unwrap_or_else(|| "<stdin>".to_owned()),
        };
        let mut io_error = |e: io::Error| {
            report.err(&format!("Error formatting {file_name}: {}; skipping.", java_io_message(file, &e)));
        };

        let stdin_file = args.stdin_name.as_deref().filter(|it| !it.is_empty()).map(Path::new);
        let editor_config_file = file.or(stdin_file);
        let formatting_options = match editor_config_file {
            Some(editor_config_file) if args.editor_config => {
                editor_config_resolver::resolve_formatting_options(editor_config_file, &args.formatting_options)
            }
            _ => args.formatting_options,
        };
        let (bytes, file_type) = match file {
            Some(file) => (fs::read(file).map_err(&mut io_error)?, FileType::of_file(file)),
            None => {
                let mut bytes = Vec::new();
                self.input.lock().unwrap().read_to_end(&mut bytes).map_err(&mut io_error)?;
                (bytes, Ok(FileType::Script))
            }
        };
        let text = String::from_utf8_lossy(&bytes);
        let text = text.strip_prefix(UTF8_BOM).unwrap_or(&text);
        let formatted = catch_quietly(|| -> Result<(bool, String), FormatError> {
            let code = KotlinCode::from(text, file_type?)?;
            let formatted_code = if !is_partial_format(args) {
                ktrs_fmt::format_code(&formatting_options, &code, None)?
            } else {
                let mut ranges = code.utf16_ranges_to_char_ranges(&args.character_ranges);
                ranges.add_all(&code.line_ranges_to_char_ranges(&args.line_ranges));
                ktrs_fmt::format_code(&formatting_options, &code, Some(&ranges))?
            };
            Ok((code.to_string() == formatted_code, formatted_code))
        });
        let (already_formatted, formatted_code) = match formatted {
            Ok(Ok(formatted)) => formatted,
            Ok(Err(e)) => {
                report_error(report, &file_name, &e);
                return Err(());
            }
            // A formatter bug: like an unexpected JVM exception, it fails only this file.
            Err(_) => return Err(()),
        };

        if args.dry_run {
            if !already_formatted {
                report.out(&file_name);
            }
        } else if let Some(file) = file {
            if !already_formatted {
                fs::write(file, &formatted_code).map_err(&mut io_error)?;
            }
            if !args.quiet {
                report.err(&format!("Done formatting {file_name}"));
            }
        } else {
            report.out.push_str(&formatted_code);
        }
        Ok(already_formatted)
    }

    fn flush(&self, report: &Report) {
        for (stream, text) in [(&self.out as &dyn Flush, &report.out), (&self.err as &dyn Flush, &report.err)] {
            if !text.is_empty() {
                stream.write_flush(text.as_bytes());
            }
        }
    }
}

fn is_partial_format(args: &ParsedArgs) -> bool {
    !args.line_ranges.is_empty() || !args.character_ranges.is_empty()
}

trait Flush {
    fn write_flush(&self, bytes: &[u8]);
}

impl<W: Write> Flush for Mutex<W> {
    fn write_flush(&self, bytes: &[u8]) {
        let mut stream = self.lock().unwrap();
        let _ = stream.write_all(bytes).and_then(|()| stream.flush());
    }
}

/// The `catch` blocks for `ParseError` and `FormattingError`; other exceptions pass silently.
fn report_error(report: &mut Report, file_name: &str, error: &FormatError) {
    match error {
        FormatError::Parse(e) => report.err(&format!("{file_name}:{e}")),
        FormatError::Formatting(e) => {
            for diagnostic in e.diagnostics() {
                report.err(&format!("{file_name}:{diagnostic}"));
            }
            // `e.printStackTrace(err)`: its first line.
            report.err(&format!("com.google.googlejavaformat.FormattingError: {error}"));
        }
        FormatError::Formatter(_) | FormatError::Runtime(_) => {}
        // Uncaught: the JVM ends the whole run; here it fails this file only (as for the jar's
        // `FormattingError` abort, research/24 "Not findings").
        FormatError::MissedTokens(e) => {
            report.err(&e.log());
            report.err(&format!("Exception in thread \"main\" {error}"));
        }
    }
}

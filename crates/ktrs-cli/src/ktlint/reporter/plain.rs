//! Port of `ktlint-cli-reporter-plain` (`PlainReporter`, `PlainReporterProvider`).

use crate::ktlint::console::Printer;
use crate::ktlint::reporter::{
    Color, KtlintCliError, ReporterOptions, ReporterV2, Status, accumulate, caused_by, color_file_name, empty_or_true,
    java_compare, print_summary,
};

const CATEGORY_HEADER: &str = "Category";
const AUTOCORRECTED_HEADER: &str = "Autocorrected";
const CAN_BE_AUTOCORRECTED_HEADER: &str = "Can be autocorrected";
const CANNOT_BE_AUTOCORRECTED_HEADER: &str = "Cannot be autocorrected";
const TOTAL_HEADER: &str = "Total";

#[derive(Clone, Copy, Debug, Default)]
struct StatusCount {
    lint_cannot_be_autocorrected: u64,
    lint_can_be_autocorrected: u64,
    format_is_autocorrected: u64,
    not_ignored: u64,
}

/// Reports the errors which have not been autocorrected, then a summary of the violations per rule.
pub struct PlainReporter {
    out: Printer,
    group_by_file: bool,
    should_color_output: bool,
    output_color: Color,
    pad: bool,
    acc: Vec<(String, Vec<KtlintCliError>)>,
    summary_count: Vec<(String, StatusCount)>,
    ktlint_1_8: bool,
}

impl PlainReporter {
    pub fn new(out: Printer, group_by_file: bool, should_color_output: bool, output_color: Color, pad: bool) -> PlainReporter {
        PlainReporter {
            out,
            group_by_file,
            should_color_output,
            output_color,
            pad,
            acc: Vec::new(),
            summary_count: Vec::new(),
            ktlint_1_8: false,
        }
    }

    /// `PlainReporter(out)` with the defaults.
    pub fn with_defaults(out: Printer) -> PlainReporter {
        PlainReporter::new(out, false, false, Color::DarkGray, false)
    }

    /// 1.8.0's reporter: autocorrected errors are not counted, and the summary is a count per rule.
    pub fn ktlint_1_8(self) -> PlainReporter {
        PlainReporter { ktlint_1_8: true, ..self }
    }

    fn colored(&self, text: &str) -> String {
        if self.should_color_output { self.output_color.paint(text) } else { text.to_owned() }
    }

    fn color_file_name(&self, file_name: &str) -> String {
        color_file_name(file_name, |t| self.colored(t))
    }

    fn print_error(&mut self, file: &str, ktlint_cli_error: &KtlintCliError) {
        let column = if self.pad { format!("{:<4}", ktlint_cli_error.col) } else { ktlint_cli_error.col.to_string() };
        let line = format!(
            "{}{}{}{} {} {}",
            self.color_file_name(file),
            self.colored(":"),
            ktlint_cli_error.line,
            self.colored(&format!(":{column}:")),
            ktlint_cli_error.detail,
            self.colored(&format!("({})", ktlint_cli_error.rule_id)),
        );
        self.out.println(&line);
    }

    fn update_summary_count(&mut self, ktlint_cli_error: &KtlintCliError) {
        let key = caused_by(ktlint_cli_error);
        let index = self.summary_count.iter().position(|(k, _)| *k == key).unwrap_or_else(|| {
            self.summary_count.push((key, StatusCount::default()));
            self.summary_count.len() - 1
        });
        let status_count = &mut self.summary_count[index].1;
        match ktlint_cli_error.status {
            Status::BaselineIgnored => {}
            Status::LintCanNotBeAutocorrected | Status::KotlinParseException | Status::KtlintRuleEngineException => {
                status_count.lint_cannot_be_autocorrected += 1;
            }
            Status::LintCanBeAutocorrected => status_count.lint_can_be_autocorrected += 1,
            Status::FormatIsAutocorrected => status_count.format_is_autocorrected += 1,
        }
        status_count.not_ignored += 1;
    }

    fn print_summary(&mut self) {
        let sum_of = |count: fn(&StatusCount) -> u64| self.summary_count.iter().map(|(_, c)| count(c)).sum::<u64>();
        let sum_of_format_is_autocorrected = sum_of(|c| c.format_is_autocorrected);
        let sum_of_lint_can_be_autocorrected = sum_of(|c| c.lint_can_be_autocorrected);
        let sum_of_lint_cannot_be_autocorrected = sum_of(|c| c.lint_cannot_be_autocorrected);
        let sum_of_total = sum_of(|c| c.not_ignored);
        let max_category_length =
            self.summary_count.iter().map(|(k, _)| utf16_len(k)).max().unwrap_or(0).max(CATEGORY_HEADER.len());
        let dashes = |sum: u64, header: &str| "-".repeat(format_to_string(sum).len().max(header.len()));
        let separator_line = format!(
            "  |-{}-|-{}-|-{}-|-{}-|-{}-|",
            "-".repeat(max_category_length),
            dashes(sum_of_format_is_autocorrected, AUTOCORRECTED_HEADER),
            dashes(sum_of_lint_can_be_autocorrected, CAN_BE_AUTOCORRECTED_HEADER),
            dashes(sum_of_lint_cannot_be_autocorrected, CANNOT_BE_AUTOCORRECTED_HEADER),
            dashes(sum_of_total, TOTAL_HEADER),
        );
        let row = |category: &str, counts: &StatusCount| {
            format!(
                "  | {} | {} | {} | {} | {} |",
                pad_end(category, max_category_length),
                column_value(counts.format_is_autocorrected, sum_of_format_is_autocorrected, AUTOCORRECTED_HEADER),
                column_value(counts.lint_can_be_autocorrected, sum_of_lint_can_be_autocorrected, CAN_BE_AUTOCORRECTED_HEADER),
                column_value(counts.lint_cannot_be_autocorrected, sum_of_lint_cannot_be_autocorrected, CANNOT_BE_AUTOCORRECTED_HEADER),
                column_value(counts.not_ignored, sum_of_total, TOTAL_HEADER),
            )
        };
        let mut lines = vec![
            String::new(),
            "Summary of violations (descending on total) by by rule:".to_owned(),
            separator_line.clone(),
            format!(
                "  | {} | {AUTOCORRECTED_HEADER} | {CAN_BE_AUTOCORRECTED_HEADER} | {CANNOT_BE_AUTOCORRECTED_HEADER} | {:>width$} |",
                pad_end(CATEGORY_HEADER, max_category_length),
                TOTAL_HEADER,
                width = format_to_string(sum_of_total).len(),
            ),
            separator_line.clone(),
        ];
        let mut sorted = self.summary_count.clone();
        sorted.sort_by(|(ka, a), (kb, b)| b.not_ignored.cmp(&a.not_ignored).then_with(|| java_compare(ka, kb)));
        lines.extend(sorted.iter().map(|(category, counts)| row(category, counts)));
        lines.push(separator_line.clone());
        let totals = StatusCount {
            lint_cannot_be_autocorrected: sum_of_lint_cannot_be_autocorrected,
            lint_can_be_autocorrected: sum_of_lint_can_be_autocorrected,
            format_is_autocorrected: sum_of_format_is_autocorrected,
            not_ignored: sum_of_total,
        };
        lines.push(row("Total", &totals));
        lines.push(separator_line);
        lines.iter().for_each(|line| self.out.println(line));
    }
}

fn column_value(value: u64, max_value: u64, column_header: &str) -> String {
    let string_value = format_to_string(value);
    let column_width = column_header.len();
    let max_value_width = format_to_string(max_value).len();
    let pad_column_right = column_width.saturating_sub(max_value_width) / 2;
    let pad_value_left = max_value_width.saturating_sub(string_value.len());
    let pad_column_left = column_width.saturating_sub(pad_column_right + max_value_width);
    format!("{}{string_value}{}", " ".repeat(pad_column_left + pad_value_left), " ".repeat(pad_column_right))
}

/// `DecimalFormat("#,###").format(value)` in an English locale.
fn format_to_string(value: u64) -> String {
    let digits = value.to_string();
    let mut formatted = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            formatted.push(',');
        }
        formatted.push(digit);
    }
    formatted
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Kotlin's `String.padEnd(length)`.
fn pad_end(text: &str, length: usize) -> String {
    format!("{text}{}", " ".repeat(length.saturating_sub(utf16_len(text))))
}

impl ReporterV2 for PlainReporter {
    fn on_lint_error(&mut self, file: &str, ktlint_cli_error: &KtlintCliError) {
        let autocorrected = ktlint_cli_error.status == Status::FormatIsAutocorrected;
        if !autocorrected {
            if self.group_by_file {
                accumulate(&mut self.acc, file, ktlint_cli_error);
            } else {
                self.print_error(file, ktlint_cli_error);
            }
        }
        if !(autocorrected && self.ktlint_1_8) {
            self.update_summary_count(ktlint_cli_error);
        }
    }

    fn after(&mut self, file: &str) {
        if self.group_by_file {
            let Some(index) = self.acc.iter().position(|(f, _)| f == file) else { return };
            let header = self.color_file_name(file);
            self.out.println(&header);
            let errors = self.acc[index].1.clone();
            for err in errors {
                let column = if self.pad { format!("{:<3}", err.col) } else { err.col.to_string() };
                let line = format!(
                    "  {}{} {} {}",
                    err.line,
                    self.colored(&format!(":{column}")),
                    err.detail,
                    self.colored(&format!("({})", err.rule_id)),
                );
                self.out.println(&line);
            }
        }
    }

    fn after_all(&mut self) {
        if self.summary_count.is_empty() {
            return;
        }
        if self.ktlint_1_8 {
            let counts: Vec<(String, u64)> = self.summary_count.iter().map(|(k, c)| (k.clone(), c.not_ignored)).collect();
            self.out.println("");
            print_summary(&mut self.out, "Summary error count (descending) by rule:", &counts);
        } else {
            self.print_summary();
        }
    }
}

pub struct PlainReporterProvider;

impl PlainReporterProvider {
    pub const ID: &'static str = "plain";

    pub fn get(out: Printer, opt: &ReporterOptions) -> Result<PlainReporter, String> {
        let group_by_file = empty_or_true(opt.get("group_by_file"));
        let should_color_output = empty_or_true(opt.get("color"));
        let output_color = Color::from_option(opt.get("color_name"))?;
        let pad = empty_or_true(opt.get("pad"));
        Ok(PlainReporter::new(out, group_by_file, should_color_output, output_color, pad))
    }
}

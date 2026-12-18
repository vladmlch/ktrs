//! The `ktlint` CLI on fuzzer finds (research/24-fuzzing.md); expected output is the 2.0.0 jar's (1.8.0's in
//! 1.8 mode) without stack frames.

mod ktlint_support;

use ktlint_support::Project;
use ktrs_cli::ktlint::console::LINE_SEPARATOR as LS;
use ktrs_cli::ktlint::logger::KTLINT_COMMAND_LINE;

const MISSED: &str = "Tokens [RPAR] were not inserted into the tree. Language: kotlin";

fn missed_tokens_log() -> String {
    format!("ERROR: {MISSED}\nDetails:\nmissedTokensFragment.txt\n{{fun<)]<T:@( {{}}){LS}")
}

/// Finding 4: the parser's `AssertionError`, logged by IntelliJ's `DefaultLogger`, ends the run (wrapped by the
/// thread pool for a file); it beats the parse error before it.
#[test]
fn missed_tokens_end_the_run_with_the_assertion_error() {
    for text in ["{fun<)]<T:@( {})", "val a = )\nfun f() = {fun<)]<T:@( {})"] {
        let project = Project::new("fuzz", &[("t.kt", text)]);
        let run = project.run(&["t.kt"]);
        assert_eq!((run.exit_code, run.out.as_str()), (1, ""), "{run:?}");
        let error = format!("java.lang.AssertionError: {MISSED}{LS}");
        let crash = format!("Exception in thread \"main\" java.util.concurrent.ExecutionException: {error}Caused by: {error}");
        assert_eq!(run.err, format!("{}{crash}", missed_tokens_log()));

        // 2.0.0 catches `Throwable` around stdin: the code back on stdout, the error logged, exit 4.
        let run = project.run_with_stdin(&["--stdin", "-F", "--log-level=error"], text.as_bytes());
        assert_eq!((run.exit_code, run.err), (4, missed_tokens_log()), "{}", run.out);
        let (code, log) = run.out.split_at(text.len());
        assert_eq!(code, text);
        assert!(log.ends_with(&format!(" [main] ERROR {KTLINT_COMMAND_LINE} -- kotlin.Unit{LS}java.lang.AssertionError: {MISSED}{LS}")), "{log}");

        let run = project.run_with_stdin(&["--stdin", "-F", "--ktlint-version=1.8"], text.as_bytes());
        assert_eq!(run.exit_code, 1, "{run:?}");
        assert_eq!(run.err, format!("{}Exception in thread \"main\" java.lang.AssertionError: {MISSED}{LS}", missed_tokens_log()));
    }
}

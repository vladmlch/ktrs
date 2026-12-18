//! ktlint 2.0.0-ALPHA-4's `standard:indent` threw `Stack should be empty` on 64 corpus files in format mode: a rule
//! of the same traversal replaced a node the indent rule had a context open for. 2.0.0 runs the indent rule in its
//! own traversal (`RuleProviderSorter` groups), so the file formats.
//! Input: corpus kotlinx.coroutines/.../guide/example-flow-09.kt; expected: `ktlint-cli-2.0.0-all.jar -F` on it.

use ktrs_lint::rules::standard_rule_providers;
use ktrs_lint::{AutocorrectDecision, Code, KtLintRuleEngine};

const INPUT: &str = "package kotlinx.coroutines.guide.exampleFlow09

import kotlinx.coroutines.*
import kotlinx.coroutines.flow.*

fun main() = runBlocking<Unit> { \n    val nums = (1..3).asFlow() // numbers 1..3
    val strs = flowOf(\"one\", \"two\", \"three\") // strings \n    nums.zip(strs) { a, b -> \"$a -> $b\" } // compose a single string
        .collect { println(it) } // collect and print
}
";

const EXPECTED: &str = "package kotlinx.coroutines.guide.exampleFlow09

import kotlinx.coroutines.*
import kotlinx.coroutines.flow.*

fun main() =
    runBlocking<Unit> {
        val nums = (1..3).asFlow() // numbers 1..3
        val strs = flowOf(\"one\", \"two\", \"three\") // strings
        nums
            .zip(strs) { a, b -> \"$a -> $b\" } // compose a single string
            .collect { println(it) } // collect and print
    }
";

#[test]
fn format_no_longer_throws_stack_should_be_empty() {
    let engine = KtLintRuleEngine::new(standard_rule_providers());
    let code = Code::from_snippet(INPUT, false);
    let formatted = engine.format(&code, &mut |_| AutocorrectDecision::AllowAutocorrect);
    assert_eq!(formatted.as_deref().map_err(|e| format!("{e:?}")), Ok(EXPECTED));
    assert!(engine.lint(&code, &mut |_| {}).is_ok());
}

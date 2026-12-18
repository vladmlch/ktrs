//! ktlint fuzz crashes (research/24-fuzzing.md), minimized; expectations are the 2.0.0 jar's `-F`.

use ktrs_lint::rules::standard_rule_providers;
use ktrs_lint::{AutocorrectDecision, Code, KtLintException, KtLintRuleEngine};

fn format(text: &str) -> Result<String, KtLintException> {
    let engine = KtLintRuleEngine::new(standard_rule_providers());
    engine.format(&Code::from_snippet(text, false), &mut |_| AutocorrectDecision::AllowAutocorrect)
}

/// comment-spacing replaces the EOL comment leaf, then no-trailing-spaces visits the detached old leaf and emits
/// an offset in that leaf's own tree; mapping it to UTF-16 through the file's tree sliced inside the `é`.
#[test]
fn emit_from_a_replaced_node_maps_its_offset_in_the_detached_tree() {
    assert_eq!(format("// é\n//xy \n").unwrap(), "// é\n// xy\n");
}

/// Up to 2.0.0-ALPHA-4 curly-spacing's `addChildren` ran past the last sibling (NPE on the null `treeNext`); 2.0.0
/// moves the comment leaf by leaf.
#[test]
fn comment_before_lbrace_is_moved_like_the_2_0_0_jar() {
    assert_eq!(format("fun foo()/** */ {}\n").unwrap(), "fun foo() {\n    /** */\n}\n");
}

/// Parser finding 4: a lambda reparse stops before its `)`. The jar's `AssertionError` beats the parse error before it.
#[test]
fn missed_tokens_throw_before_parse_errors() {
    for text in ["{fun<)]<T:@( {})", "val a = )\nfun f() = {fun<)]<T:@( {})"] {
        let engine = KtLintRuleEngine::new(standard_rule_providers());
        match engine.lint(&Code::from_snippet(text, false), &mut |_| {}) {
            Err(KtLintException::MissedTokens(e)) => assert_eq!(e.message(), "Tokens [RPAR] were not inserted into the tree. Language: kotlin"),
            other => panic!("expected the missed tokens, got {other:?}"),
        }
        assert!(matches!(format(text), Err(KtLintException::MissedTokens(_))));
    }
}

/// Up to 2.0.0-ALPHA-4 colon-spacing anchored `addChild` on a leaf of another parent (`LOG.assertTrue` threw);
/// 2.0.0 anchors on the sibling.
#[test]
fn comment_before_colon_is_formatted_like_the_2_0_0_jar() {
    let text = "class/**    Code block at the beginning!\n * Some text\n ***    Code Block (not well-formed)\n \
                *    Code Block 2 (not well-formed)\n */vararg/**\n */:Any";
    let expected = "class/**    Code block at the beginning!\n * Some text\n ***    Code Block (not well-formed)\n \
                    *    Code Block 2 (not well-formed)\n */\nvararg : /**\n    */\n    Any\n";
    assert_eq!(format(text).unwrap(), expected);
}

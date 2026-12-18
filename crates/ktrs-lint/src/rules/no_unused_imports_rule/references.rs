//! `NoUnusedImportsRule.kt` from `ignoreProvideDelegate` to the end.

use std::borrow::Cow;

use ktrs_ast::psi::KtDotQualifiedExpression;
use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{CALL_EXPRESSION, DOT_QUALIFIED_EXPRESSION, IMPORT_DIRECTIVE};

use super::NoUnusedImportsRule;
use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::AstNodeExtension;
use crate::editorconfig::KtlintVersion;
use crate::rules::internal::kotlin_string::{substring_before, substring_before_last, trim};

impl NoUnusedImportsRule {
    pub(super) fn ignore_provide_delegate(&self, import_path: &str) -> bool {
        // Ignore provideDelegate if the `by` keyword is found anywhere in the file
        import_path.ends_with(".provideDelegate") && self.found_by_keyword
    }
}

/// Between other imports 1.x looks at the next leaf, 2.0.0 at the next sibling.
pub(super) fn remove_import_directive(ast: &mut Ast, this: NodeId, ktlint_version: KtlintVersion) {
    assert!(ast.element_type(this) == IMPORT_DIRECTIVE, "IllegalArgumentException: Failed requirement.");
    let parent = ast.parent(this);
    let neighbour = if parent.and_then(|p| ast.first_child_node(p)) == Some(this) {
        ast.next_sibling(this)
    } else if parent.and_then(|p| ast.last_child_node(p)) == Some(this) {
        ast.prev_sibling(this)
    } else if ktlint_version.is_1_x() {
        ast.next_leaf(this)
    } else {
        ast.next_sibling(this)
    };
    if let Some(whitespace) = neighbour.filter(|&it| ast.is_white_space_with_newline(it)) {
        ast.remove(whitespace);
    }
    ast.remove(this);
}

impl NoUnusedImportsRule {
    pub(super) fn is_expression_for_static_import_with_existing_parent_import(&self, ast: &Ast, node: NodeId) -> bool {
        // Without imports every path below returns false; skips building the text of every expression.
        if self.imports.is_empty() {
            return false;
        }
        // The uppercase test below sees the text's first char unless the last `(` starts the text.
        let first = ast.text_chunks(node).find(|chunk| !chunk.is_empty()).map(|chunk| chunk.as_bytes()[0]);
        if first.is_none_or(|b| b != b'(' && !b.is_ascii_uppercase()) {
            return false;
        }
        let text = ast.text(node);
        if contains_method_call(&text) {
            let method_call_expression = substring_before_last(&text, "(");
            // Not a static import when method call expression starts with uppercase which identifies a class name rather than a
            // sub-package
            !(!method_call_expression.is_empty() && !method_call_expression.as_bytes()[0].is_ascii_uppercase())
                && self.are_parent_and_static_imports_both_present(method_call_expression)
        } else {
            false
        }
    }

    /// 1.x requires a second import with the prefix of the static import; 2.0.0's `any` is satisfied by the static
    /// import itself.
    fn are_parent_and_static_imports_both_present(&self, method_call_expression: &str) -> bool {
        let paths = &self.import_paths;
        let required = if self.ktlint_version.is_1_x() { 2 } else { 1 };
        paths
            .iter()
            .filter(|it| it.ends_with(&format!(".{method_call_expression}")))
            .map(|it| substring_before(it, method_call_expression))
            .any(|import| paths.iter().filter(|it| it.starts_with(import)).take(required).count() == required)
    }

    /// Whether the import being checked is present in the filtered import list.
    pub(super) fn is_a_valid_import(&self, import_path: &str, valid_paths: &std::collections::HashSet<&str>) -> bool {
        // A qualifier may be contained in a longer path. Only an exact hit can skip this JVM check.
        valid_paths.contains(import_path) || self.import_paths.iter().any(|it| it.contains(import_path))
    }
}

fn contains_method_call(text: &str) -> bool {
    text.rsplit('.').next().unwrap_or_default().contains('(')
}

/// `COMPONENT_N_REGEX` = `^component\d+$`.
pub(super) fn is_component_n(name: &str) -> bool {
    name.strip_prefix("component").is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

pub(super) fn is_parent_dot_qualified_expression_or_null(ast: &Ast, node: NodeId) -> bool {
    let call_expression_or_this = parent_call_expression_or_null(ast, node).unwrap_or(node);
    is_dot_qualified_expression(ast, call_expression_or_this)
}

fn parent_call_expression_or_null(ast: &Ast, node: NodeId) -> Option<NodeId> {
    ast.parent(node).filter(|&it| ast.element_type(it) == CALL_EXPRESSION)
}

fn is_dot_qualified_expression(ast: &Ast, node: NodeId) -> bool {
    ast.parent(node)
        .filter(|&it| ast.element_type(it) == DOT_QUALIFIED_EXPRESSION)
        .and_then(|it| KtDotQualifiedExpression::cast(ast, it))
        .is_some_and(|it| it.selector_expression(ast) == Some(node))
}

pub(super) fn remove_backticks_and_trim(s: &str) -> Cow<'_, str> {
    if s.contains('`') { Cow::Owned(trim(&s.replace('`', "")).to_owned()) } else { Cow::Borrowed(trim(s)) }
}

/// `substring(n)`, `n` counted in chars (UTF-16 units upstream; the same cut for the callers' prefixes).
pub(super) fn skip_chars(s: &str, n: usize) -> &str {
    s.char_indices().nth(n).map_or("", |(i, _)| &s[i..])
}

pub(super) const OPERATOR_SET: &[&str] = &[
    // unary
    "unaryPlus", "unaryMinus", "not",
    // inc/dec
    "inc", "dec",
    // arithmetic
    "plus", "minus", "times", "div", "rem", "mod", "rangeTo", "rangeUntil",
    // in
    "contains",
    // indexed access
    "get", "set",
    // invoke
    "invoke",
    // (augmented) assignment
    "assign", "plusAssign", "minusAssign", "timesAssign", "divAssign", "modAssign",
    // (in)equality
    "equals",
    // comparison
    "compareTo",
    // iteration (https://github.com/shyiko/ktlint/issues/40)
    "iterator",
    // by (https://github.com/shyiko/ktlint/issues/54)
    "getValue", "setValue",
];

#[cfg(test)]
mod tests {
    use super::NoUnusedImportsRule;

    #[test]
    fn exact_path_miss_still_checks_import_qualifiers() {
        let mut rule = NoUnusedImportsRule::default();
        rule.import_paths.push("example.Owner.call".into());
        let index = rule.import_paths.iter().map(String::as_str).collect();
        assert!(rule.is_a_valid_import("example.Owner.call", &index));
        assert!(rule.is_a_valid_import("example.Owner", &index));
        assert!(!rule.is_a_valid_import("example.Other", &index));
    }
}

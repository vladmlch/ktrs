//! The 1.8.0 bodies of `IndentationRule.kt` that 2.0.0 rewrote (research/26-ktlint-18-mode.md).

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{FUN, KDOC_END, KDOC_LEADING_ASTERISK, TYPE_CONSTRAINT};

use super::new_line::substring_after_last_newline;
use super::visit_declarations::where_keyword_column_indent;
use super::{IndentationRule, KDOC_CONTINUATION_INDENT, TYPE_CONSTRAINT_CONTINUATION_INDENT};
use crate::ast_node_extension::AstNodeExtension;
use crate::rule::Emit;

impl IndentationRule {
    /// `visitFun` always aligns with the `where` column (before #3363); `visitClass` takes the default child indent
    /// (before #3381).
    pub(super) fn where_keyword_child_indent_1_8(&self, ast: &Ast, where_: NodeId, parent: NodeId) -> Option<String> {
        (ast.element_type(parent) == FUN).then(|| where_keyword_column_indent(ast, where_, parent))
    }

    /// The `TAB` branch of `normalizedIndent` before #3374.
    pub(super) fn normalized_tab_indent_1_8(&self, ast: &Ast, this: NodeId, emit_and_approve: &mut Emit<'_>) -> String {
        let text = ast.leaf_text(this);
        let node_indent = substring_after_last_newline(text);
        let acceptable_trailing_spaces = acceptable_trailing_spaces(ast, this);
        let node_indent_without_acceptable_trailing_spaces = node_indent.strip_suffix(acceptable_trailing_spaces).unwrap_or(node_indent);
        if node_indent_without_acceptable_trailing_spaces.contains(' ') {
            emit_and_approve(ast, ast.start_offset(this) + text.len() - node_indent.len(), "Unexpected space character(s)", true)
                .if_autocorrect_allowed(|| {
                    self.indent_config.to_normalized_indent(node_indent_without_acceptable_trailing_spaces) + acceptable_trailing_spaces
                })
                .unwrap_or_else(|| node_indent.to_owned())
        } else {
            node_indent.to_owned()
        }
    }
}

fn acceptable_trailing_spaces(ast: &Ast, this: NodeId) -> &'static str {
    assert!(ast.is_white_space(this), "IllegalArgumentException: Failed requirement.");
    let acceptable_trailing_spaces = match ast.next_leaf(this).map(|it| ast.element_type(it)) {
        Some(KDOC_LEADING_ASTERISK | KDOC_END) => KDOC_CONTINUATION_INDENT,
        Some(TYPE_CONSTRAINT) => TYPE_CONSTRAINT_CONTINUATION_INDENT,
        _ => "",
    };
    let node_indent = substring_after_last_newline(ast.leaf_text(this));
    if node_indent.ends_with(acceptable_trailing_spaces) { acceptable_trailing_spaces } else { "" }
}

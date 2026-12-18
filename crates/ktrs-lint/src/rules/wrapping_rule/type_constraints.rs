//! `WrappingRule.kt` from `rearrangeTypeConstraintList` to `rearrangeTypeConstraintInTypeConstraintList` (2.0.0).

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{COMMA, EOL_COMMENT, TYPE_CONSTRAINT, TYPE_CONSTRAINT_LIST, WHERE_KEYWORD};

use super::WrappingRule;
use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::{AstNodeExtension, AstNodeLines};
use crate::rule::Emit;

impl WrappingRule {
    pub(super) fn rearrange_type_constraint_list(&self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        assert!(ast.element_type(node) == WHERE_KEYWORD, "IllegalArgumentException: Failed requirement.");

        let type_constraint_list = ast.next_sibling_matching(node, |it| ast.element_type(it) == TYPE_CONSTRAINT_LIST);
        if !ast.has_new_line_in_closed_range(node, type_constraint_list.unwrap_or(node)) {
            return;
        }
        // Indent where keyword
        let prev_sibling = ast.prev_sibling_matching(node, |it| !ast.is_part_of_comment(it));
        if ast.is_white_space_without_newline(prev_sibling) {
            emit(ast, ast.start_offset(node), "A newline was expected before 'where'", true).if_autocorrect_allowed(|| {
                let indent = self.indent_config.sibling_indent_of(ast, node);
                ast.upsert_whitespace_before_me(node, &indent);
            });
        }

        // Each type projection must be preceded with a whitespace containing a newline
        let type_constraint_list = ast.next_sibling_matching(node, |it| ast.element_type(it) == TYPE_CONSTRAINT_LIST);
        // gotcha: `children` is lazy upstream, so a removed comma (no next sibling) ends the loop
        let mut next = type_constraint_list.and_then(|it| ast.first_child_node(it));
        while let Some(child) = next {
            match ast.element_type(child) {
                COMMA => self.rearrange_comma_in_type_constraint_list(ast, child, emit),
                TYPE_CONSTRAINT => self.rearrange_type_constraint_in_type_constraint_list(ast, child, emit),
                _ => {}
            }
            next = ast.next_sibling(child);
        }
    }

    fn rearrange_comma_in_type_constraint_list(&self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        assert!(
            ast.element_type(node) == COMMA
                && ast.element_type(ast.parent(node).expect("NullPointerException: parent!!")) == TYPE_CONSTRAINT_LIST,
            "IllegalArgumentException: Failed requirement."
        );
        let Some(whitespace_with_newline) = ast.prev_sibling(node).filter(|&it| ast.is_white_space_with_newline(it)) else { return };
        let message = format!("No whitespace was expected before '{}'", ast.text(node));
        emit(ast, ast.start_offset(node), &message, true).if_autocorrect_allowed(|| {
            match ast.prev_leaf(whitespace_with_newline).filter(|&it| ast.element_type(it) == EOL_COMMENT) {
                // Move the comma before the EOL comment: `where T : CharSequence // Some comment\n, T : Comparable<T>`
                Some(eol_comment_before_comma) => {
                    let insert_comma_before =
                        ast.prev_leaf(eol_comment_before_comma).filter(|&it| ast.is_white_space(it)).unwrap_or(eol_comment_before_comma);
                    let tree_parent = ast.tree_parent(eol_comment_before_comma).expect("NullPointerException: treeParent");
                    let comma = ast.new_leaf(COMMA, ",");
                    ast.add_child(tree_parent, comma, Some(insert_comma_before));
                    if let Some(whitespace) = ast.next_sibling(node).filter(|&it| ast.is_white_space(it)) {
                        ast.remove(whitespace);
                    }
                    ast.remove(node);
                }
                None => ast.remove(whitespace_with_newline),
            }
        });
    }

    fn rearrange_type_constraint_in_type_constraint_list(&self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        assert!(ast.element_type(node) == TYPE_CONSTRAINT, "IllegalArgumentException: Failed requirement.");
        let prev_sibling = ast.prev_sibling_matching(node, |it| !ast.is_part_of_comment(it));
        if ast.is_white_space_without_newline(prev_sibling) {
            let message = format!("A newline was expected before '{}'", ast.text(node));
            emit(ast, ast.start_offset(node), &message, true).if_autocorrect_allowed(|| {
                let parent = ast.parent(node).expect("NullPointerException: parent!!");
                let indent = self.indent_config.sibling_indent_of(ast, parent);
                ast.upsert_whitespace_before_me(node, &indent);
            });
        }
    }
}

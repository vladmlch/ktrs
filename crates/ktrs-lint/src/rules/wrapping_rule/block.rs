//! `WrappingRule.kt` from `beforeVisitBlock` to `isFollowedByNewline`.

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{
    self, BLOCK, CONDITION, EOL_COMMENT, FUN, FUNCTION_LITERAL, GT, LAMBDA_EXPRESSION, LBRACE, LBRACKET, LONG_STRING_TEMPLATE_ENTRY, LPAR,
    LT, OBJECT_LITERAL, RBRACE, RBRACKET, RPAR, VALUE_ARGUMENT, VALUE_PARAMETER_LIST,
};

use super::WrappingRule;
use super::helpers::{
    followed_by_newline, get_end_of_block, get_start_of_block, has_line_break, is_part_of_for_loop_condition_with_multiline_expression,
};
use crate::ast_node_extension::{AstNodeExtension, AstNodeLines, AstNodeQueries};
use crate::editorconfig::MAX_LINE_LENGTH_PROPERTY_OFF;
use crate::rule::Emit;

impl WrappingRule {
    pub(super) fn before_visit_block(&self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        assert!(ast.element_type(node) == BLOCK, "IllegalArgumentException: Failed requirement.");

        let Some(lbrace) = get_start_of_block(ast, node).filter(|&it| ast.element_type(it) == LBRACE) else { return };
        if lbrace_starts_special_block(ast, lbrace) {
            // String template inside raw string literal may exceed the maximum line length
            return;
        }

        if let Some(rbrace) = Some(node)
            .filter(|&it| ast.element_type(ast.first_child_leaf_or_self(it)) != EOL_COMMENT)
            .and_then(|it| get_end_of_block(ast, it))
            .filter(|&it| ast.element_type(it) == RBRACE)
            && ast.has_new_line_in_closed_range(lbrace, rbrace)
        {
            self.require_newline_after_leaf(ast, lbrace, emit, None);
        }

        if self.max_line_length != MAX_LINE_LENGTH_PROPERTY_OFF && ast.has_no_max_line_length_suppression_in(node, self.ktlint_version) {
            let length_until_begin_of_line: usize = ast
                .leaves(node, false)
                .take_while(|&it| !ast.is_white_space_with_newline(it))
                .map(|it| ast.text_length_utf16(it))
                .sum();
            let length_until_end_of_line: usize = ast
                .leaves_forwards_including_self(ast.first_child_leaf_or_self(node))
                .take_while(|&it| !ast.is_white_space_with_newline(it))
                .map(|it| ast.text_length_utf16(it))
                .sum();
            if (length_until_begin_of_line + length_until_end_of_line) as i64 > self.max_line_length as i64 {
                self.require_newline_after_leaf(ast, lbrace, emit, None);
            }
        }
    }

    pub(super) fn rearrange_block(&self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        let closing_element = find_matching_closing_element(ast, node);
        if should_not_rearrange_block(ast, node, closing_element) {
            return;
        }
        // Allow `if (foo(\n"bar",\n)\n) {`
        if !is_followed_by_newline(ast, node) && ast.next_sibling(node).map(|it| ast.element_type(it)) != Some(CONDITION) {
            self.require_newline_after_leaf(ast, node, emit, None);
        }
        if !ast.is_white_space_with_newline(ast.prev_leaf(closing_element)) {
            let indent = self.indent_config.parent_indent_of(ast, node);
            self.require_newline_before_leaf(ast, closing_element, emit, &indent);
        }
    }
}

fn lbrace_starts_special_block(ast: &Ast, node: NodeId) -> bool {
    followed_by_newline(ast, node)
        || followed_by_eol_comment(ast, node)
        || followed_by_function_literal_parameter_list(ast, node)
        || ast.is_part_of(node, LONG_STRING_TEMPLATE_ENTRY)
}

fn followed_by_eol_comment(ast: &Ast, node: NodeId) -> bool {
    ast.leaves(node, true)
        .take_while(|&it| ast.is_white_space_without_newline(it) || ast.element_type(it) == EOL_COMMENT)
        .any(|it| ast.element_type(it) == EOL_COMMENT)
}

fn followed_by_function_literal_parameter_list(ast: &Ast, node: NodeId) -> bool {
    Some(node)
        .filter(|&it| ast.parent(it).map(|p| ast.element_type(p)) == Some(FUNCTION_LITERAL))
        .and_then(|it| ast.next_code_sibling(it))
        .is_some_and(|it| ast.element_type(it) == VALUE_PARAMETER_LIST)
}

fn should_not_rearrange_block(ast: &Ast, node: NodeId, closing_element: NodeId) -> bool {
    has_no_disallowed_newlines(ast, node, closing_element)
        || contains_multiline_value_parameter_list(ast, node)
        || has_single_value_argument(ast, node, &[OBJECT_LITERAL, LAMBDA_EXPRESSION])
        || is_part_of_for_loop_condition_with_multiline_expression(ast, node)
}

fn find_matching_closing_element(ast: &Ast, node: NodeId) -> NodeId {
    let closing_element_type = match ast.element_type(node) {
        LPAR => RPAR,
        LBRACE => RBRACE,
        LBRACKET => RBRACKET,
        LT => GT,
        element_type => panic!("IllegalStateException: Unexpected element type {element_type:?}"),
    };
    ast.next_sibling_matching(node, |it| ast.element_type(it) == closing_element_type)
        .expect("IllegalArgumentException: Required value was null.")
}

fn has_no_disallowed_newlines(ast: &Ast, node: NodeId, closing_element: NodeId) -> bool {
    !ast.siblings(node, true).take_while(|&it| it != closing_element).any(|it| {
        if ast.element_type(it) == VALUE_ARGUMENT { has_line_break(ast, it, &[LAMBDA_EXPRESSION, FUN]) } else { has_line_break(ast, it, &[]) }
    })
}

/// keep `{ p ->\n}`
fn contains_multiline_value_parameter_list(ast: &Ast, node: NodeId) -> bool {
    ast.element_type(node) == LBRACE && ast.siblings(node, true).any(|it| ast.element_type(it) == VALUE_PARAMETER_LIST)
}

/// keep `(object : C {\n})` and `({\n})`
fn has_single_value_argument(ast: &Ast, node: NodeId, element_types: &[SyntaxKind]) -> bool {
    let mut value_arguments = ast.siblings(node, true).filter(|&it| ast.element_type(it) == VALUE_ARGUMENT);
    let first = value_arguments.next();
    first
        .filter(|_| value_arguments.next().is_none())
        .and_then(|it| ast.first_child_node(it))
        .is_some_and(|it| element_types.contains(&ast.element_type(it)))
}

fn is_followed_by_newline(ast: &Ast, node: NodeId) -> bool {
    ast.is_white_space_with_newline(ast.next_code_leaf(node).and_then(|it| {
        ast.prev_leaf_matching(it, |it| {
            // Skip comments, whitespace, and empty nodes
            !ast.is_part_of_comment(it) && !ast.is_white_space_without_newline(it) && ast.text_length(it) > 0
        })
    }))
}

//! `StringTemplateIndentRule.kt` as of ktlint 1.8.0, which visits the `STRING_TEMPLATE` once; 2.0.0 rewrote the rule
//! around its children (#3486, #3499, #3440). See research/26-ktlint-18-mode.md.

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{
    BINARY_EXPRESSION, CLOSING_QUOTE, COMMA, DOT_QUALIFIED_EXPRESSION, OPEN_QUOTE, OPERATION_REFERENCE, REGULAR_STRING_PART, STRING_TEMPLATE,
};

use super::indent::{
    contains_literal_string_template_entry_with_newline, indent_length, is_followed_by_trim_indent, is_indent_before_closing_quote,
    split_indent_at,
};
use super::{
    RAW_STRING_LITERAL_QUOTES, StringTemplateIndentRule, is_function_body_expression_on_same_line, is_preceded_by_return_keyword,
    is_preceded_by_whitespace_with_newline,
};
use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::AstNodeExtension;
use crate::engine::kotlin_text::is_kotlin_blank;
use crate::rule::Emit;

impl StringTemplateIndentRule {
    pub(super) fn before_visit_child_nodes_1_8(&self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        if ast.element_type(node) != STRING_TEMPLATE {
            return;
        }
        let string_template = node;
        if contains_literal_string_template_entry_with_newline(ast, string_template) && is_followed_by_trim_indent(ast, string_template) {
            if !is_preceded_by_whitespace_with_newline(ast, string_template)
                && !is_preceded_by_return_keyword(ast, string_template)
                && !is_function_body_expression_on_same_line(ast, string_template)
            {
                let white_space = string_template;
                emit(ast, ast.start_offset(string_template), "Expected newline before multiline string template", true)
                    .if_autocorrect_allowed(|| {
                        let indent = self.indent_config.child_indent_of(ast, ast.parent(white_space).expect("NullPointerException: parent!!"));
                        ast.upsert_whitespace_before_me(white_space, &indent);
                    });
            }
            if let Some(next_leaf) = get_first_leaf_after_trim_indent(ast, string_template)
                .filter(|&it| !ast.is_white_space_with_newline(it))
                .filter(|&it| ast.element_type(it) != COMMA)
                .filter(|&it| ast.parent(it).map(|p| ast.element_type(p)) != Some(DOT_QUALIFIED_EXPRESSION))
                .filter(|&it| {
                    !(ast.parent(it).map(|p| ast.element_type(p)) == Some(BINARY_EXPRESSION)
                        && ast.next_sibling(it).map(|s| ast.element_type(s)) == Some(OPERATION_REFERENCE))
                })
            {
                emit(ast, ast.start_offset(next_leaf), "Expected newline after multiline string template", true).if_autocorrect_allowed(
                    || {
                        let parent = ast.parent(string_template).expect("NullPointerException: parent!!");
                        let indent = self.indent_config.child_indent_of(ast, parent);
                        ast.upsert_whitespace_before_me(next_leaf, &indent);
                    },
                );
            }

            if contains_mixed_indentation_characters(ast, string_template) {
                // It can not be determined with certainty how mixed indentation characters should be interpreted. The trimIndent
                // function handles tabs and spaces equally (one tabs equals one space) while the user might expect that the tab size in
                // the indentation is more than one space.
                emit(
                    ast,
                    ast.start_offset(string_template),
                    "Indentation of multiline raw string literal should not contain both tab(s) and space(s)",
                    false,
                );
                return;
            }

            let first_child_node = ast.first_child_node(string_template).expect("NullPointerException: firstChildNode");
            let indent = self.string_template_indent(ast, first_child_node);
            self.indent_string_template(ast, node, &indent, emit);
        }
    }

    fn indent_string_template(&self, ast: &mut Ast, node: NodeId, new_indent: &str, emit: &mut Emit<'_>) {
        // Get the max prefix length that all lines in the multiline string have in common. All whitespace characters are counted as
        // one single position. Note that the way of counting should be in sync with the way this is done by the trimIndent
        // function.
        let prefix_length = ast
            .text(node)
            .split('\n')
            // For a multiline raw string literal it is very unlikely that text after the opening quotes do contain indentation
            // characters (it really looks ugly). In such a case this text should be ignored when calculating the common prefix
            // length as otherwise it is probably set to 0.
            .filter(|it| !it.starts_with(RAW_STRING_LITERAL_QUOTES))
            // Indentation before the closing quotes however is relevant to take into account
            .map(|it| it.strip_suffix(RAW_STRING_LITERAL_QUOTES).unwrap_or(it))
            .filter(|it| !is_kotlin_blank(it))
            .map(indent_length)
            .min()
            .unwrap_or(0);

        check_and_fix_new_line_after_opening_quotes(ast, node, new_indent, emit);

        // Mutations below only insert before the current child, so the children can be taken up front.
        let children: Vec<NodeId> = ast
            .children(node)
            .filter(|&it| ast.element_type(it) != OPEN_QUOTE)
            // Blank lines inside the string template should not be indented
            .filter(|&it| !ast.text_matches(it, "\n"))
            .collect();
        for it in children {
            if ast.prev_leaf(it).is_some_and(|p| ast.text_matches(p, "\n")) {
                let text = ast.text(it);
                let (current_indent, current_content) =
                    if is_indent_before_closing_quote(ast, it) { (text.as_str(), "") } else { split_indent_at(&text, prefix_length) };
                let expected_indent = if is_indent_before_closing_quote(ast, it) || prefix_length > 0 { new_indent } else { "" };
                if current_indent.contains(self.wrong_indent_char()) {
                    self.check_and_fix_wrong_indentation_char_1_8(ast, it, current_indent, expected_indent, current_content, emit);
                } else if current_indent != expected_indent {
                    check_and_fix_indent(ast, it, current_indent.len(), expected_indent, current_content, emit);
                }
            }
        }

        check_and_fix_new_line_before_closing_quotes(ast, node, new_indent, emit);
    }

    fn check_and_fix_wrong_indentation_char_1_8(
        &self,
        ast: &mut Ast,
        node: NodeId,
        old_indent: &str,
        new_indent: &str,
        new_content: &str,
        emit: &mut Emit<'_>,
    ) {
        let offset = ast.start_offset(node) + old_indent.find(self.wrong_indent_char()).unwrap_or(0);
        let message = format!("Unexpected '{}' character(s) in margin of multiline string", self.wrong_indent_description());
        emit(ast, offset, &message, true).if_autocorrect_allowed(|| {
            let first_child_node = ast.first_child_node(node).expect("NullPointerException: firstChildNode");
            ast.replace_text_with(first_child_node, &format!("{new_indent}{new_content}"));
        });
    }
}

fn get_first_leaf_after_trim_indent(ast: &Ast, this: NodeId) -> Option<NodeId> {
    Some(this)
        .filter(|&it| ast.element_type(it) == STRING_TEMPLATE)
        .filter(|&it| is_followed_by_trim_indent(ast, it))
        .and_then(|it| ast.parent(it))
        .map(|it| ast.last_child_leaf_or_self(it))
        .and_then(|it| ast.next_leaf(it))
}

fn contains_mixed_indentation_characters(ast: &Ast, this: NodeId) -> bool {
    assert!(contains_literal_string_template_entry_with_newline(ast, this), "IllegalArgumentException: Failed requirement.");
    let non_blank_lines = get_non_blank_lines(ast, this);
    let prefix_length = non_blank_lines.iter().map(|it| indent_length(it)).min().unwrap_or(0);
    let mut distinct_indent_characters: Vec<char> = Vec::new();
    for line in &non_blank_lines {
        for c in split_indent_at(line, prefix_length).0.chars() {
            if !distinct_indent_characters.contains(&c) {
                distinct_indent_characters.push(c);
            }
        }
    }
    distinct_indent_characters.len() > 1
}

fn get_non_blank_lines(ast: &Ast, this: NodeId) -> Vec<String> {
    assert!(ast.element_type(this) == STRING_TEMPLATE, "IllegalArgumentException: Failed requirement.");
    ast.text(this)
        .split('\n')
        .map(|it| it.strip_prefix(RAW_STRING_LITERAL_QUOTES).unwrap_or(it))
        .map(|it| it.strip_suffix(RAW_STRING_LITERAL_QUOTES).unwrap_or(it))
        .filter(|it| !is_kotlin_blank(it))
        .map(str::to_owned)
        .collect()
}

fn check_and_fix_new_line_after_opening_quotes(ast: &mut Ast, node: NodeId, indent: &str, emit: &mut Emit<'_>) {
    // The string template can start with an INTERPOLATION_PREFIX (multi dollar string interpolation, see
    // https://kotlinlang.org/docs/strings.html#multi-dollar-string-interpolation), which is to be skipped.
    let Some(first_node_after_opening_quotes) = ast.find_child_by_type(node, OPEN_QUOTE).and_then(|it| ast.next_leaf(it)) else {
        return;
    };
    let text = ast.text(first_node_after_opening_quotes);
    if !is_kotlin_blank(&text) {
        let offset = ast.start_offset(first_node_after_opening_quotes) + text.len();
        emit(ast, offset, "Missing newline after the opening quotes of the raw string literal", true).if_autocorrect_allowed(|| {
            let leaf = ast.new_leaf(REGULAR_STRING_PART, &format!("\n{indent}"));
            ast.raw_insert_before_me(first_node_after_opening_quotes, leaf);
        });
    }
}

fn check_and_fix_indent(ast: &mut Ast, node: NodeId, old_indent_length: usize, new_indent: &str, new_content: &str, emit: &mut Emit<'_>) {
    emit(ast, ast.start_offset(node) + old_indent_length, "Unexpected indent of raw string literal", true).if_autocorrect_allowed(|| {
        if ast.element_type(node) == CLOSING_QUOTE {
            let leaf = ast.new_leaf(REGULAR_STRING_PART, new_indent);
            ast.raw_insert_before_me(node, leaf);
        } else {
            let first_child_leaf = ast.first_child_leaf_or_self(node);
            ast.replace_text_with(first_child_leaf, &format!("{new_indent}{new_content}"));
        }
    });
}

fn check_and_fix_new_line_before_closing_quotes(ast: &mut Ast, node: NodeId, indent: &str, emit: &mut Emit<'_>) {
    let last_child_node = ast.last_child_node(node).expect("NullPointerException: lastChildNode.prevLeaf");
    let Some(last_node_before_closing_quotes) = ast.prev_leaf(last_child_node) else {
        return;
    };
    let text = ast.text(last_node_before_closing_quotes);
    if !is_kotlin_blank(&text) {
        let offset = ast.start_offset(last_node_before_closing_quotes) + text.len();
        emit(ast, offset, "Missing newline before the closing quotes of the raw string literal", true).if_autocorrect_allowed(|| {
            let leaf = ast.new_leaf(REGULAR_STRING_PART, &format!("\n{indent}"));
            ast.raw_insert_after_me(last_node_before_closing_quotes, leaf);
        });
    }
}

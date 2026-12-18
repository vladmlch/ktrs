//! `StringTemplateIndentRule.kt` (2.0.0) from `visitStringTemplate` to the end.

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{
    CALL_EXPRESSION, CLOSING_QUOTE, DOT, LITERAL_STRING_TEMPLATE_ENTRY, LONG_STRING_TEMPLATE_ENTRY, OPEN_QUOTE, PROPERTY, REGULAR_STRING_PART,
    SHORT_STRING_TEMPLATE_ENTRY, STRING_TEMPLATE,
};

use super::StringTemplateIndentRule;
use super::lines::get_non_blank_lines;
use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::{AstNodeExtension, text_or_leaf};
use crate::engine::kotlin_text::{is_kotlin_blank, is_kotlin_whitespace};
use crate::rule::Emit;

impl StringTemplateIndentRule {
    pub(super) fn visit_string_template(&self, ast: &mut Ast, this: NodeId, new_indent: &str, wrap_opening_line: bool, emit: &mut Emit<'_>) {
        assert!(ast.element_type(this) == STRING_TEMPLATE, "IllegalArgumentException: Failed requirement.");
        let prefix_length = calculate_common_prefix_length(ast, this);
        // gotcha: `children` is lazy upstream, so the next child is read after the current one is fixed
        let mut child = ast.first_child_node(this);
        while let Some(it) = child {
            // Opening quotes are indented by IndentationRule; blank lines inside the string template should not be indented
            if ast.element_type(it) != OPEN_QUOTE && !ast.text_matches(it, "\n") {
                self.visit_string_template_child(ast, it, new_indent, wrap_opening_line, prefix_length, emit);
            }
            child = ast.next_sibling(it);
        }
    }

    /// The `forEach` body of `visitStringTemplate`.
    fn visit_string_template_child(
        &self,
        ast: &mut Ast,
        it: NodeId,
        new_indent: &str,
        wrap_opening_line: bool,
        prefix_length: usize,
        emit: &mut Emit<'_>,
    ) {
        let is_wrapped_opening_line = wrap_opening_line && ast.prev_sibling(it).map(|p| ast.element_type(p)) == Some(OPEN_QUOTE);
        if !(ast.prev_leaf(it).is_some_and(|p| ast.text_matches(p, "\n")) || is_wrapped_opening_line) {
            return;
        }
        let text = ast.text(it);
        let actual_margin_indent = if is_indent_before_closing_quote(ast, it) { text.as_str() } else { split_indent_at(&text, prefix_length).0 };
        let new_margin_indent = if is_indent_before_closing_quote(ast, it) || prefix_length > 0 || wrap_opening_line { new_indent } else { "" };
        if actual_margin_indent.contains(self.wrong_indent_char()) {
            let new_content: String = text.chars().skip(prefix_length).collect();
            self.check_and_fix_wrong_indentation_char(ast, it, new_margin_indent, &new_content, emit);
        } else if actual_margin_indent != new_margin_indent || is_wrapped_opening_line {
            self.check_and_fix_indent(ast, it, wrap_opening_line, prefix_length, new_margin_indent, emit);
        }
    }

    pub(super) fn check_and_fix_new_line_after_opening_quotes(&self, ast: &mut Ast, this: NodeId, indent: &str, emit: &mut Emit<'_>) {
        assert!(ast.element_type(this) == OPEN_QUOTE, "IllegalArgumentException: Failed requirement.");
        let next_leaf = ast.next_leaf(this);
        if next_leaf.is_some_and(|it| ast.text_matches(it, "\n")) {
            return;
        }
        let content_until_end_of_line = content_until_end_of_line_or_closing_quotes(ast, this);
        let content = content_until_end_of_line.split('\n').next().unwrap_or_default();
        if is_kotlin_blank(content) {
            let next_leaf = next_leaf.expect("NullPointerException: nextLeaf!!");
            let message = format!("Unexpected spacing '{content}' after opening quotes");
            emit(ast, ast.start_offset(next_leaf), &message, true).if_autocorrect_allowed(|| ast.remove(next_leaf));
        } else {
            // Wrap content after opening quotes to new line. When this content is preceded by whitespace, then take this into
            // consideration when calculating the common indent of the entire raw string literal
            let parent = ast.parent(this).expect("NullPointerException: parent!!");
            self.visit_string_template(ast, parent, indent, true, emit);
        }
    }

    fn check_and_fix_wrong_indentation_char(&self, ast: &mut Ast, this: NodeId, new_indent: &str, new_content: &str, emit: &mut Emit<'_>) {
        assert!(ast.element_type(this) == LITERAL_STRING_TEMPLATE_ENTRY, "IllegalArgumentException: Failed requirement.");
        let regular_string_part = ast.first_child_node(this).expect("NullPointerException: firstChildNode");
        assert!(ast.element_type(regular_string_part) == REGULAR_STRING_PART, "IllegalArgumentException: Failed requirement.");
        // gotcha: `indexOf` is -1 when the wrong character is only in the entry's other children
        let index = ast.leaf_text(regular_string_part).find(self.wrong_indent_char()).map_or(-1, |it| it as i64);
        let offset = (ast.start_offset(regular_string_part) as i64 + index) as usize;
        let message = format!("Unexpected '{}' character(s) in margin of multiline string", self.wrong_indent_description());
        emit(ast, offset, &message, true)
            .if_autocorrect_allowed(|| ast.replace_text_with(regular_string_part, &format!("{new_indent}{new_content}")));
    }

    /// `new_margin_indent` is the common indent for all content lines in the string template.
    fn check_and_fix_indent(
        &self,
        ast: &mut Ast,
        this: NodeId,
        wrap_opening_line: bool,
        prefix_length: usize,
        new_margin_indent: &str,
        emit: &mut Emit<'_>,
    ) {
        let text = ast.text(this);
        let wrong_indent_char = self.wrong_indent_char().chars().next();
        let indent_end = text.find(|c: char| !(is_kotlin_whitespace(c) && Some(c) != wrong_indent_char)).unwrap_or(text.len());
        let (old_indent, content_without_indent) = text.split_at(indent_end);
        let old_indent_length = old_indent.chars().count();
        let new_indent = if ast.next_sibling(this).map(|it| ast.element_type(it)) == Some(CLOSING_QUOTE) {
            new_margin_indent.to_owned()
        } else {
            let kept: String = old_indent.chars().take(old_indent_length.saturating_sub(prefix_length)).collect();
            format!("{new_margin_indent}{kept}")
        };
        let lengths = format!("{}. Found: {old_indent_length}", new_indent.chars().count());
        let offset = ast.start_offset(this);
        if wrap_opening_line && ast.prev_sibling(this).map(|it| ast.element_type(it)) == Some(OPEN_QUOTE) {
            let message = format!("Missing newline after opening quotes. Expected indent: {lengths}");
            emit(ast, offset, &message, true).if_autocorrect_allowed(|| {
                insert_literal_string_template_entry_before_me(ast, this, "\n");
                fix_string_template_entry_indent(ast, this, new_margin_indent, &new_indent, content_without_indent);
            });
        } else if ast.element_type(this) == CLOSING_QUOTE {
            let message = format!("Unexpected indent before closing quotes of raw string literal. Expected: {lengths}");
            emit(ast, offset, &message, true).if_autocorrect_allowed(|| {
                let leaf = ast.new_leaf(REGULAR_STRING_PART, &new_indent);
                ast.raw_insert_before_me(this, leaf);
            });
        } else {
            let message = format!("Unexpected indent inside raw string literal. Expected: {lengths}");
            emit(ast, offset, &message, true)
                .if_autocorrect_allowed(|| fix_string_template_entry_indent(ast, this, new_margin_indent, &new_indent, content_without_indent));
        }
    }

    pub(super) fn check_and_fix_new_line_before_closing_quotes(&self, ast: &mut Ast, this: NodeId, emit: &mut Emit<'_>) {
        assert!(
            ast.next_sibling(this).map(|it| ast.element_type(it)) == Some(CLOSING_QUOTE),
            "IllegalArgumentException: Failed requirement."
        );
        let text = text_or_leaf(ast, this);
        if is_kotlin_blank(&text) {
            return;
        }
        let last_node_before_closing_quotes = this;
        let offset = ast.start_offset(last_node_before_closing_quotes) + text.len();
        emit(ast, offset, "Missing newline before the closing quotes of the raw string literal", true).if_autocorrect_allowed(|| {
            let template = create_empty_multiline_raw_string_template(ast);
            let mut literal_string_template_entries = ast.children(template).filter(|&it| ast.element_type(it) == LITERAL_STRING_TEMPLATE_ENTRY);
            let first = literal_string_template_entries.next().expect("NoSuchElementException: Sequence is empty.");
            let last = literal_string_template_entries.last().unwrap_or(first);
            let parent = ast.parent(this).expect("NullPointerException: parent!!");
            let anchor_before = ast.next_sibling(this);
            // gotcha: `addChildren`'s second argument is the first child NOT to add, so only the newline entry moves
            ast.add_children(parent, first, Some(last), anchor_before);
        });
    }
}

/// The max prefix length that all lines in the multiline string have in common. All whitespace characters are counted
/// as one single position, in sync with the `trimIndent` function.
fn calculate_common_prefix_length(ast: &Ast, this: NodeId) -> usize {
    get_non_blank_lines(ast, this).iter().map(|it| indent_length(it)).min().unwrap_or(0)
}

fn content_until_end_of_line_or_closing_quotes(ast: &Ast, this: NodeId) -> String {
    ast.leaves(this, true)
        .take_while(|&it| !ast.text_matches(it, "\n") && ast.element_type(it) != CLOSING_QUOTE)
        .map(|it| ast.text(it))
        .collect()
}

fn fix_string_template_entry_indent(ast: &mut Ast, this: NodeId, new_margin_indent: &str, new_indent: &str, content_without_indent: &str) {
    if matches!(ast.element_type(this), SHORT_STRING_TEMPLATE_ENTRY | LONG_STRING_TEMPLATE_ENTRY) {
        // Keep interpolation tokens intact when adding their indentation.
        if !new_margin_indent.is_empty() {
            insert_literal_string_template_entry_before_me(ast, this, new_margin_indent);
        }
    } else {
        let new_text = format!("{new_indent}{content_without_indent}");
        if ast.text(this) != new_text {
            let first_child_leaf = ast.first_child_leaf_or_self(this);
            assert!(ast.element_type(first_child_leaf) == REGULAR_STRING_PART, "IllegalArgumentException: Failed requirement.");
            ast.replace_text_with(first_child_leaf, &new_text);
        }
    }
}

fn insert_literal_string_template_entry_before_me(ast: &mut Ast, this: NodeId, text: &str) {
    // gotcha: upstream applies `trimIndent()` after interpolating `text`, which leaves this snippet as is
    let literal_string_template_entry = ast
        .create_ast_node_from_text(&format!("val foo = \"\"\"{text}\"\"\""))
        .and_then(|it| ast.find_child_by_type(it, PROPERTY))
        .and_then(|it| ast.find_child_by_type(it, STRING_TEMPLATE))
        .and_then(|it| ast.find_child_by_type(it, LITERAL_STRING_TEMPLATE_ENTRY))
        .filter(|&it| ast.text_matches(it, text))
        .unwrap_or_else(|| panic!("IllegalStateException: Can not create LITERAL_STRING_TEMPLATE_ENTRY with text '{text}'"));
    if let Some(parent) = ast.parent(this) {
        ast.add_child(parent, literal_string_template_entry, Some(this));
    }
}

fn create_empty_multiline_raw_string_template(ast: &mut Ast) -> NodeId {
    ast.create_ast_node_from_text("val foo =\n    \"\"\"\n    \"\"\"")
        .and_then(|it| ast.find_child_by_type(it, PROPERTY))
        .and_then(|it| ast.find_child_by_type(it, STRING_TEMPLATE))
        .unwrap_or_else(|| panic!("IllegalStateException: Cannot create an empty raw string template"))
}

pub(super) fn contains_literal_string_template_entry_with_newline(ast: &Ast, this: NodeId) -> bool {
    assert!(ast.element_type(this) == STRING_TEMPLATE, "IllegalArgumentException: Failed requirement.");
    ast.children(this).any(|it| ast.element_type(it) == LITERAL_STRING_TEMPLATE_ENTRY && ast.text_matches(it, "\n"))
}

pub(super) fn is_followed_by_trim_indent(ast: &Ast, this: NodeId) -> bool {
    assert!(ast.element_type(this) == STRING_TEMPLATE, "IllegalArgumentException: Failed requirement.");
    ast.next_sibling_matching(this, |it| ast.element_type(it) != DOT)
        .is_some_and(|it| ast.element_type(it) == CALL_EXPRESSION && ast.text_matches(it, "trimIndent()"))
}

/// In chars: the indent is whitespace, so chars and UTF-16 units coincide for it.
pub(super) fn indent_length(this: &str) -> usize {
    this.chars().position(|c| !is_kotlin_whitespace(c)).unwrap_or_else(|| this.encode_utf16().count())
}

/// Splits the string at the given index (in chars) or at the first non-white space character before that index. The
/// second part still can start with whitespace characters when the string starts with more of them than `index`.
pub(super) fn split_indent_at(this: &str, index: usize) -> (&str, &str) {
    let first_non_whitespace_index = this.chars().position(|c| !is_kotlin_whitespace(c)).unwrap_or(usize::MAX);
    let safe_index = first_non_whitespace_index.min(index);
    let byte_index = this.char_indices().nth(safe_index).map_or(this.len(), |(i, _)| i);
    this.split_at(byte_index)
}

pub(super) fn is_indent_before_closing_quote(ast: &Ast, this: NodeId) -> bool {
    is_kotlin_blank(&text_or_leaf(ast, this)) && ast.next_code_sibling(this).map(|it| ast.element_type(it)) == Some(CLOSING_QUOTE)
}

//! `StringTemplateIndentRule.kt` (2.0.0) from `isPartOfStringTemplateContainingMixedIndentationCharacters` to
//! `getNonBlankLines`.

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::STRING_TEMPLATE;

use super::RAW_STRING_LITERAL_QUOTES;
use super::indent::{contains_literal_string_template_entry_with_newline, indent_length, split_indent_at};
use crate::ast_node_extension::AstNodeExtension;
use crate::engine::kotlin_text::is_kotlin_blank;

pub(super) fn is_part_of_string_template_containing_mixed_indentation_characters(ast: &Ast, this: NodeId) -> bool {
    ast.parent(this).filter(|&it| ast.element_type(it) == STRING_TEMPLATE).is_some_and(|it| contains_mixed_indentation_characters(ast, it))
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

pub(super) fn get_non_blank_lines(ast: &Ast, this: NodeId) -> Vec<String> {
    assert!(ast.element_type(this) == STRING_TEMPLATE, "IllegalArgumentException: Failed requirement.");
    let text = ast.text(this);
    let after_opening_quotes = text.split_once(RAW_STRING_LITERAL_QUOTES).map_or(text.as_str(), |(_, after)| after);
    after_opening_quotes
        .strip_suffix(RAW_STRING_LITERAL_QUOTES)
        .unwrap_or(after_opening_quotes)
        .split('\n')
        .filter(|it| !is_kotlin_blank(it))
        .map(str::to_owned)
        .collect()
}

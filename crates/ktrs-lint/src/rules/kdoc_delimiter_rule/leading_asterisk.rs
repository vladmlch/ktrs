//! `KdocDelimiterRule.kt`, `visitLeadingAsterisk` through `checkConsecutiveBlankLines`.

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::KDOC_LEADING_ASTERISK;

use super::{FAILED_REQUIREMENT, kdoc_section_of};
use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::{AstNodeExtension, AstNodeLines};
use crate::element_type::KDOC;
use crate::rule::Emit;
use crate::rules::internal::kotlin_string::{is_blank, substring_after_last};

pub(super) fn visit_leading_asterisk(ast: &mut Ast, this: NodeId, emit: &mut Emit<'_>) {
    assert!(ast.element_type(this) == KDOC_LEADING_ASTERISK, "{FAILED_REQUIREMENT}");
    // The remaining checks are not relevant when the line is (to be) removed
    if check_empty_line_after_opening_delimiter(ast, this, emit) {
        return;
    }
    if check_empty_line_before_closing_delimiter(ast, this, emit) {
        return;
    }
    check_indentation_before_leading_asterisk(ast, this, emit);
    check_content_after_leading_asterisk(ast, this, emit);
    check_consecutive_blank_lines(ast, this, emit);
}

fn check_empty_line_after_opening_delimiter(ast: &mut Ast, this: NodeId, emit: &mut Emit<'_>) -> bool {
    assert!(ast.element_type(this) == KDOC_LEADING_ASTERISK, "{FAILED_REQUIREMENT}");
    let kdoc_section = kdoc_section_of(ast, this);
    let whitespace_after_leading_asterisk = Some(this)
        .filter(|&it| Some(it) == kdoc_section.map(|section| ast.first_child_leaf_or_self(section)))
        .and_then(|it| ast.next_leaf(it))
        .filter(|&it| ast.is_white_space_with_newline(it));
    let Some(whitespace_after_leading_asterisk) = whitespace_after_leading_asterisk else { return false };
    emit(ast, ast.start_offset(this), "No empty line expected after opening delimiter", true).if_autocorrect_allowed(|| {
        ast.remove(whitespace_after_leading_asterisk);
        ast.remove(this);
    });
    true
}

fn check_empty_line_before_closing_delimiter(ast: &mut Ast, this: NodeId, emit: &mut Emit<'_>) -> bool {
    assert!(ast.element_type(this) == KDOC_LEADING_ASTERISK, "{FAILED_REQUIREMENT}");
    let kdoc_section = kdoc_section_of(ast, this);
    let whitespace_after_leading_asterisk = Some(this)
        .filter(|&it| Some(it) == kdoc_section.map(|section| ast.last_child_leaf_or_self(section)))
        .and_then(|it| ast.prev_leaf(it))
        .filter(|&it| ast.is_white_space_with_newline(it));
    let Some(whitespace_after_leading_asterisk) = whitespace_after_leading_asterisk else { return false };
    emit(ast, ast.start_offset(this), "No empty line expected before closing delimiter", true).if_autocorrect_allowed(|| {
        ast.remove(whitespace_after_leading_asterisk);
        ast.remove(this);
    });
    true
}

fn check_indentation_before_leading_asterisk(ast: &mut Ast, this: NodeId, emit: &mut Emit<'_>) {
    assert!(ast.element_type(this) == KDOC_LEADING_ASTERISK, "{FAILED_REQUIREMENT}");
    let actual_indent = ast
        .prev_leaf_matching(this, |it| ast.is_white_space(it))
        .map(|it| substring_after_last(ast.leaf_text(it), "\n").to_owned())
        .unwrap_or_default();
    let expected_continuation_indent =
        ast.parent_matching(this, |it| ast.element_type(it) == KDOC).map(|it| ast.indent_without_newline_prefix(it)).unwrap_or_default() + " ";
    if actual_indent != expected_continuation_indent {
        // Not autocorrected: the misaligned asterisk can also be a nested list item
        emit(ast, ast.start_offset(this), "Leading asterisk is not properly aligned with the first asterisk of the KDoc opening '/**'", false);
    }
}

fn check_content_after_leading_asterisk(ast: &mut Ast, this: NodeId, emit: &mut Emit<'_>) {
    assert!(ast.element_type(this) == KDOC_LEADING_ASTERISK, "{FAILED_REQUIREMENT}");
    let Some(next_sibling) = ast.next_sibling(this) else { return };
    let next_sibling_text = ast.text(next_sibling);
    if is_blank(&next_sibling_text) {
        // Blank content is a violation only as the trailing whitespace of an otherwise empty line
        if ast.is_white_space_with_newline(ast.next_leaf(next_sibling).expect("NullPointerException: nextLeaf!!")) {
            emit(
                ast,
                ast.end_offset(this),
                "An empty line in a KDoc comment should not contain trailing whitespace after the leading asterisk",
                true,
            )
            .if_autocorrect_allowed(|| ast.remove(next_sibling));
        }
    } else if !next_sibling_text.starts_with(' ') {
        emit(ast, ast.end_offset(this), "A leading asterisk in a KDoc comment should be followed by a single space", true)
            .if_autocorrect_allowed(|| ast.upsert_whitespace_before_me(next_sibling, " "));
    }
}

fn check_consecutive_blank_lines(ast: &mut Ast, this: NodeId, emit: &mut Emit<'_>) {
    assert!(ast.element_type(this) == KDOC_LEADING_ASTERISK, "{FAILED_REQUIREMENT}");
    let previous = Some(this)
        .filter(|&it| ast.is_white_space_with_newline(ast.next_leaf(it)) && ast.is_white_space_with_newline(ast.prev_leaf(it)))
        .and_then(|it| ast.prev_sibling_matching(it, |sibling| !ast.is_white_space(sibling)))
        .filter(|&it| ast.element_type(it) == KDOC_LEADING_ASTERISK);
    if previous.is_some() {
        emit(ast, ast.start_offset(this), "Unexpected consecutive blank line", true).if_autocorrect_allowed(|| {
            if let Some(it) = ast.prev_sibling(this).filter(|&it| ast.is_white_space(it)) {
                ast.remove(it);
            }
            ast.remove(this);
        });
    }
}

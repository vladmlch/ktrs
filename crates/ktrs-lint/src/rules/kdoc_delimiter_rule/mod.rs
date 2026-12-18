//! Port of ktlint-ruleset-standard `KdocDelimiterRule.kt` (ktlint 2.0); the leading asterisk checks are in
//! `leading_asterisk.rs`.

mod leading_asterisk;

use ktrs_ast::{Ast, NodeId};
use leading_asterisk::visit_leading_asterisk;
use ktrs_syntax::SyntaxKind::{KDOC_END, KDOC_LEADING_ASTERISK, KDOC_SECTION, KDOC_START, KDOC_TEXT, WHITE_SPACE};

use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::{AstNodeExtension, AstNodeLines};
use crate::element_type::KDOC;
use crate::rule::{About, Emit, RuleId, RuleV2, TokenSet};
use crate::rules::STANDARD_RULE_ABOUT;
use crate::rules::internal::kotlin_string::{is_blank, substring_after_last};

const VISITED_TYPES: TokenSet = TokenSet::create(&[KDOC_START, KDOC_SECTION, KDOC_LEADING_ASTERISK, KDOC_TEXT, KDOC_END]);
const VALID_KDOC_END: &str = "*/";
const FAILED_REQUIREMENT: &str = "IllegalArgumentException: Failed requirement.";
const SINGLE_SPACE_BEFORE_END: &str = "Expected a single space before '*/' in a single-line KDoc comment";

/// Checks that a KDoc comment is delimited consistently; autocorrect only touches whitespace and delimiters.
pub struct KdocDelimiterRule;

impl RuleV2 for KdocDelimiterRule {
    fn rule_id(&self) -> RuleId {
        RuleId("standard:kdoc-delimiter")
    }

    fn visited_types(&self) -> Option<TokenSet> {
        Some(VISITED_TYPES)
    }

    fn about(&self) -> About {
        STANDARD_RULE_ABOUT
    }

    fn is_experimental(&self) -> bool {
        true
    }

    fn is_official_code_style(&self) -> bool {
        true
    }

    fn before_visit_child_nodes(&mut self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        match ast.element_type(node) {
            KDOC_START => {
                if !is_part_of_multi_line_kdoc(ast, node) {
                    visit_kdoc_start_in_single_line_kdoc(ast, node, emit);
                }
            }
            KDOC_SECTION => {
                if is_empty_or_blank(ast, node) {
                    let kdoc_start = ast
                        .tree_parent(node)
                        .and_then(|it| ast.find_child_by_type(it, KDOC_START))
                        .expect("NullPointerException: findChildByType(KDOC_START)!!");
                    emit(ast, ast.end_offset(kdoc_start), "An empty KDoc comment is not allowed", false);
                }
            }
            KDOC_LEADING_ASTERISK => {
                let kdoc_section = kdoc_section_of(ast, node).expect("NullPointerException: parent { KDOC_SECTION }!!");
                // An empty multiline KDoc is reported once, on its section
                if !is_empty_or_blank(ast, kdoc_section) {
                    visit_leading_asterisk(ast, node, emit);
                }
            }
            KDOC_TEXT => {
                if is_part_of_multi_line_kdoc(ast, node) {
                    visit_kdoc_text_in_multi_line_kdoc(ast, node, emit);
                } else {
                    visit_kdoc_text_in_single_line_kdoc(ast, node, emit);
                }
            }
            KDOC_END => {
                if is_part_of_multi_line_kdoc(ast, node) {
                    visit_kdoc_end_in_multi_line_kdoc(ast, node, emit);
                } else {
                    visit_kdoc_end_in_single_line_kdoc(ast, node, emit);
                }
            }
            _ => {}
        }
    }
}

fn kdoc_section_of(ast: &Ast, this: NodeId) -> Option<NodeId> {
    ast.parent_matching(this, |it| ast.element_type(it) == KDOC_SECTION)
}

fn is_part_of_multi_line_kdoc(ast: &Ast, this: NodeId) -> bool {
    ast.parent_matching(this, |it| ast.element_type(it) == KDOC).is_some_and(|it| ast.text_contains(it, '\n'))
}

fn visit_kdoc_start_in_single_line_kdoc(ast: &mut Ast, this: NodeId, emit: &mut Emit<'_>) {
    assert!(ast.element_type(this) == KDOC_START, "{FAILED_REQUIREMENT}");
    let Some(leaf_after_kdoc_start) = ast.next_leaf(this).filter(|&it| ast.element_type(it) != KDOC_END) else { return };
    let text = ast.leaf_text(leaf_after_kdoc_start);
    if text.len() - text.trim_start_matches(' ').len() != 1 {
        emit(ast, ast.start_offset(leaf_after_kdoc_start), "Expected a single space after '/**' in a single-line KDoc comment", true)
            .if_autocorrect_allowed(|| {
                let text = format!(" {}", ast.leaf_text(leaf_after_kdoc_start).trim_start_matches(' '));
                replace_k_doc_text(ast, leaf_after_kdoc_start, &text);
            });
    }
}

/// Whether the KDOC_SECTION contains nothing but whitespaces and leading asterisks.
fn is_empty_or_blank(ast: &Ast, this: NodeId) -> bool {
    assert!(ast.element_type(this) == KDOC_SECTION, "{FAILED_REQUIREMENT}");
    ast.children(this).all(|it| {
        ast.element_type(it) == WHITE_SPACE
            || ast.element_type(it) == KDOC_LEADING_ASTERISK
            || (ast.element_type(it) == KDOC_TEXT && is_blank(ast.leaf_text(it)))
    })
}

fn visit_kdoc_text_in_multi_line_kdoc(ast: &mut Ast, this: NodeId, emit: &mut Emit<'_>) {
    assert!(ast.element_type(this) == KDOC_TEXT, "{FAILED_REQUIREMENT}");
    if is_first_kdoc_text_in_kdoc_section(ast, this) {
        let kdoc_start = ast
            .parent_matching(this, |it| ast.element_type(it) == KDOC)
            .and_then(|it| ast.find_child_by_type(it, KDOC_START))
            .expect("NullPointerException: findChildByType(KDOC_START)!!");
        emit(
            ast,
            ast.end_offset(kdoc_start),
            "Opening '/**' of a multi-line KDoc comment should not be followed by any other text on the same line",
            false,
        );
    } else {
        // Upstream names this `hasKdocLeadingAsteriskOnSameLine`; it is true when the line has none
        let has_kdoc_leading_asterisk_on_same_line = ast.is_white_space_with_newline(ast.prev_leaf_matching(this, |it| {
            ast.is_white_space_with_newline(it) || matches!(ast.element_type(it), KDOC_LEADING_ASTERISK | KDOC_START)
        }));
        if has_kdoc_leading_asterisk_on_same_line {
            emit(ast, ast.start_offset(this), "Each line of a multi-line KDoc comment should start with a leading asterisk", false);
        }
    }
}

fn is_first_kdoc_text_in_kdoc_section(ast: &Ast, this: NodeId) -> bool {
    assert!(ast.element_type(this) == KDOC_TEXT, "{FAILED_REQUIREMENT}");
    let kdoc_section = kdoc_section_of(ast, this).expect("NullPointerException: parent { KDOC_SECTION }!!");
    Some(this) == ast.first_child_node(kdoc_section)
}

fn visit_kdoc_text_in_single_line_kdoc(ast: &mut Ast, this: NodeId, emit: &mut Emit<'_>) {
    assert!(ast.element_type(this) == KDOC_TEXT, "{FAILED_REQUIREMENT}");
    let Some(kdoc_end) = ast.next_leaf(this).filter(|&it| ast.element_type(it) == KDOC_END && ast.leaf_text(it).ends_with("**/")) else {
        return;
    };
    // The parser puts every asterisk directly before the closing `*/` into KDOC_END; ktlint treats those as content
    let kdoc_end_text = ast.leaf_text(kdoc_end);
    let extra_closing_asterisks = kdoc_end_text[..kdoc_end_text.len() - VALID_KDOC_END.len()].to_owned();
    let offset = ast.end_offset(kdoc_end) - VALID_KDOC_END.len();
    let text = ast.leaf_text(this).to_owned();
    if extra_closing_asterisks == "*" {
        if !text.ends_with(' ') && text.chars().filter(|&it| it == '*').count() % 2 == 1 {
            // An uneven number of asterisks: the extra one most likely closes a Markdown emphasis
            emit(ast, offset, SINGLE_SPACE_BEFORE_END, true)
                .if_autocorrect_allowed(|| replace_k_doc_text(ast, this, &format!("{}{extra_closing_asterisks} ", text.trim_end_matches(' '))));
        } else if does_not_end_with_single_trailing_space(&text) {
            // The additional asterisk is unneeded and is not moved to KDOC_TEXT
            emit(ast, offset, SINGLE_SPACE_BEFORE_END, true)
                .if_autocorrect_allowed(|| replace_k_doc_text(ast, this, &format!("{} ", text.trim_end_matches(' '))));
        }
    } else {
        // Several extra asterisks may mean something to the developer: only the required space is inserted
        emit(ast, offset, SINGLE_SPACE_BEFORE_END, true)
            .if_autocorrect_allowed(|| replace_k_doc_text(ast, this, &format!("{text}{extra_closing_asterisks} ")));
    }
}

fn does_not_end_with_single_trailing_space(text: &str) -> bool {
    text.len() - text.trim_end_matches(' ').len() != 1
}

fn replace_k_doc_text(ast: &mut Ast, this: NodeId, text: &str) {
    assert!(ast.element_type(this) == KDOC_TEXT, "{FAILED_REQUIREMENT}");
    let new_kdoc_text = ast
        .create_ast_node_from_text(&format!("/**{text}*/"))
        .and_then(|it| ast.find_child_by_type(it, KDOC))
        .and_then(|it| ast.find_child_by_type(it, KDOC_SECTION))
        .and_then(|it| ast.find_child_by_type(it, KDOC_TEXT))
        .expect("IllegalStateException: Cannot create Kdoc");
    let parent = ast.parent(this).expect("NullPointerException: parent!!");
    ast.replace_child(parent, this, new_kdoc_text);
}

fn visit_kdoc_end_in_multi_line_kdoc(ast: &mut Ast, this: NodeId, emit: &mut Emit<'_>) {
    assert!(ast.element_type(this) == KDOC_END, "{FAILED_REQUIREMENT}");
    let sibling_before_kdoc_end = ast.prev_sibling(this).expect("NullPointerException: prevSibling!!");
    let is_kdoc_section = ast.element_type(sibling_before_kdoc_end) == KDOC_SECTION;
    let kdoc_text = ast.last_child_leaf_or_self(sibling_before_kdoc_end);
    let leading_asterisk = ast.prev_sibling(kdoc_text).filter(|&it| ast.element_type(it) == KDOC_LEADING_ASTERISK);
    if is_kdoc_section
        && ast.element_type(kdoc_text) == KDOC_TEXT
        && is_blank(ast.leaf_text(kdoc_text))
        && let Some(leading_asterisk) = leading_asterisk
    {
        // A leading asterisk directly before the closing delimiter on the same line: ` * */`
        emit(ast, ast.start_offset(leading_asterisk), "Unexpected leading asterisk followed by Closing '*/' om same line", true)
            .if_autocorrect_allowed(|| {
                if let Some(it) = ast.prev_sibling(kdoc_text) {
                    ast.remove(it);
                }
                ast.remove(kdoc_text);
            });
    } else if is_kdoc_section && !is_blank(&ast.text(sibling_before_kdoc_end)) {
        emit(
            ast,
            ast.start_offset(this),
            "Closing '*/' of a multi-line KDoc comment should not be preceded by any other text on the same line",
            false,
        );
    } else if ast.is_white_space_with_newline(sibling_before_kdoc_end) {
        let sibling_text = ast.leaf_text(sibling_before_kdoc_end).to_owned();
        let actual_indent = substring_after_last(&sibling_text, "\n");
        let expected_indent = ast.indent_without_newline_prefix(ast.tree_parent(this).expect("NullPointerException: treeParent")) + " ";
        if actual_indent != expected_indent {
            let prefix_length = sibling_text.len() - actual_indent.len();
            emit(
                ast,
                ast.start_offset(sibling_before_kdoc_end) + prefix_length,
                "Closing '*/' should align with the leading asterisks of the KDoc comment",
                true,
            )
            .if_autocorrect_allowed(|| {
                ast.replace_text_with(sibling_before_kdoc_end, &format!("{}{expected_indent}", &sibling_text[..prefix_length]));
            });
        }
    }
}

fn visit_kdoc_end_in_single_line_kdoc(ast: &mut Ast, this: NodeId, emit: &mut Emit<'_>) {
    assert!(ast.element_type(this) == KDOC_END, "{FAILED_REQUIREMENT}");
    // Ignore empty single line KDOC: `/***/`
    if ast.prev_leaf(this).map(|it| ast.element_type(it)) == Some(KDOC_START) {
        return;
    }
    if ast.leaf_text(this) == "*/" {
        let prev_sibling = ast.prev_sibling(this).expect("NullPointerException: prevSibling!!");
        if does_not_end_with_single_trailing_space(&ast.text(prev_sibling)) {
            emit(ast, ast.start_offset(this), SINGLE_SPACE_BEFORE_END, true).if_autocorrect_allowed(|| {
                let kdoc_text = ast.last_child_leaf_or_self(prev_sibling);
                let text = format!("{} ", ast.leaf_text(kdoc_text).trim_end_matches(' '));
                replace_k_doc_text(ast, kdoc_text, &text);
            });
        }
    } else {
        emit(ast, ast.start_offset(this), "Unexpected '*' before closing delimiter '*/' in a single-line KDoc comment", true)
            .if_autocorrect_allowed(|| ast.replace_text_with(this, VALID_KDOC_END));
    }
}

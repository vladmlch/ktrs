//! Port of ktlint-ruleset-standard `SpacingAroundColonRule.kt` (id `colon-spacing`).

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{
    ANNOTATION, ANNOTATION_ENTRY, BLOCK, CLASS, COLON, EQ, FUN, OBJECT_DECLARATION, PROPERTY, SECONDARY_CONSTRUCTOR,
    TYPE_CONSTRAINT, TYPE_PARAMETER_LIST,
};

use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::AstNodeExtension;
use crate::editorconfig::{EditorConfig, KtlintVersion};
use crate::rule::{About, Emit, RuleId, RuleV2, TokenSet};
use crate::rules::STANDARD_RULE_ABOUT;

const VISITED_TYPES: TokenSet = TokenSet::create(&[COLON]);

#[derive(Default)]
pub struct SpacingAroundColonRule {
    ktlint_version: KtlintVersion,
}

impl RuleV2 for SpacingAroundColonRule {
    fn rule_id(&self) -> RuleId {
        RuleId("standard:colon-spacing")
    }

    fn visited_types(&self) -> Option<TokenSet> {
        Some(VISITED_TYPES)
    }

    fn about(&self) -> About {
        STANDARD_RULE_ABOUT
    }

    fn before_first_node(&mut self, editor_config: &EditorConfig) {
        self.ktlint_version = KtlintVersion::of(editor_config);
    }

    fn before_visit_child_nodes(&mut self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        if ast.element_type(node) == COLON {
            remove_unexpected_newline_before(ast, node, self.ktlint_version, emit);
            remove_unexpected_spacing_around(ast, node, self.ktlint_version.quote(), emit);
            add_missing_spacing_around(ast, node, self.ktlint_version.quote(), emit);
        }
    }
}

fn remove_unexpected_newline_before(ast: &mut Ast, node: NodeId, ktlint_version: KtlintVersion, emit: &mut Emit<'_>) {
    let Some(prev_leaf) = ast.prev_leaf(node).filter(|&it| ast.is_white_space_with_newline(it)) else { return };
    let q = ktlint_version.quote();
    emit(ast, ast.start_offset(prev_leaf), &format!("Unexpected newline before {q}:{q}"), true).if_autocorrect_allowed(|| {
        let parent_type = ast.parent(node).map(|p| ast.element_type(p));
        if parent_type == Some(PROPERTY) || parent_type == Some(FUN) {
            remove_unexpected_newline_before_colon_in_property_or_function_declaration(ast, node);
        } else if ast.prev_leaf(prev_leaf).is_some_and(|it| ast.is_part_of_comment(it)) {
            remove_unexpected_newline_between_comment_and_colon(ast, node, ktlint_version);
        } else {
            let text = ast.text(prev_leaf);
            if spacing_before(ast, node) {
                ast.replace_text_with(prev_leaf, " ");
            } else {
                ast.remove(prev_leaf);
            }
            ast.upsert_whitespace_after_me(node, &text);
        }
    });
}

fn remove_unexpected_newline_before_colon_in_property_or_function_declaration(ast: &mut Ast, node: NodeId) {
    let next_sibling = ast.siblings(node, true).find(|&it| ast.element_type(it) == EQ).and_then(|eq| ast.next_sibling(eq));
    if let Some(next_sibling) = next_sibling {
        for it in previous_non_code_siblings(ast, node) {
            if let Some(parent) = ast.parent(node) {
                ast.add_child(parent, it, Some(next_sibling));
            }
        }
        if ast.is_white_space(next_sibling) {
            ast.remove(next_sibling);
        }
    }
    let block_element = ast.siblings(node, true).find(|&it| ast.element_type(it) == BLOCK);
    if let Some(block_element) = block_element {
        let before = ast.first_child_node(block_element).and_then(|it| ast.next_sibling(it));
        let prev_non_code_elements = previous_non_code_siblings(ast, node);
        let first = *prev_non_code_elements.first().expect("NoSuchElementException: List is empty.");
        // Upstream discards `drop(1)`: the removed first whitespace is re-added to the block below.
        if ast.is_white_space(first) {
            ast.remove(first);
        }
        let last = *prev_non_code_elements.last().expect("NoSuchElementException: List is empty.");
        let elements = if ast.is_white_space_with_newline(last) {
            ast.remove(last);
            &prev_non_code_elements[..prev_non_code_elements.len() - 1]
        } else {
            &prev_non_code_elements[..]
        };
        for &it in elements {
            ast.add_child(block_element, it, before);
        }
    }
}

fn previous_non_code_siblings(ast: &Ast, node: NodeId) -> Vec<NodeId> {
    let mut siblings: Vec<NodeId> = ast.siblings(node, false).take_while(|&it| !ast.is_code(it)).collect();
    siblings.reverse();
    siblings
}

fn remove_unexpected_newline_between_comment_and_colon(ast: &mut Ast, node: NodeId, ktlint_version: KtlintVersion) {
    assert!(ast.element_type(node) == COLON, "IllegalArgumentException: Failed requirement.");
    // 1.8 anchors on `nextLeaf`; 2.0.0 on `nextSibling`.
    let before_anchor = if ktlint_version.is_1_8() { ast.next_leaf(node) } else { ast.next_sibling(node) };
    for it in previous_non_code_siblings(ast, node) {
        if let Some(parent) = ast.parent(node) {
            ast.add_child(parent, it, before_anchor);
        }
    }
    if let Some(before_anchor) = before_anchor.filter(|&it| ast.is_white_space(it)) {
        ast.remove(before_anchor);
    }
}

fn remove_unexpected_spacing_around(ast: &mut Ast, node: NodeId, q: &str, emit: &mut Emit<'_>) {
    if ast.is_white_space_without_newline(ast.prev_sibling(node)) && no_spacing_before(ast, node) {
        emit(ast, ast.start_offset(node), &format!("Unexpected spacing before {q}:{q}"), true).if_autocorrect_allowed(|| {
            if let Some(prev_sibling) = ast.prev_sibling(node) {
                ast.remove(prev_sibling);
            }
        });
    }
    if ast.is_white_space_without_newline(ast.next_sibling(node)) && spacing_after(ast, node) {
        emit(ast, ast.start_offset(node), &format!("Unexpected spacing after {q}:{q}"), true).if_autocorrect_allowed(|| {
            if let Some(next_sibling) = ast.next_sibling(node) {
                ast.remove(next_sibling);
            }
        });
    }
}

fn add_missing_spacing_around(ast: &mut Ast, node: NodeId, q: &str, emit: &mut Emit<'_>) {
    let missing_spacing_before = !ast.is_white_space(ast.prev_sibling(node)) && spacing_before(ast, node);
    let missing_spacing_after = !ast.is_white_space(ast.next_sibling(node)) && no_spacing_after(ast, node);
    if missing_spacing_before && missing_spacing_after {
        emit(ast, ast.start_offset(node), &format!("Missing spacing around {q}:{q}"), true).if_autocorrect_allowed(|| {
            ast.upsert_whitespace_before_me(node, " ");
            ast.upsert_whitespace_after_me(node, " ");
        });
    } else if missing_spacing_before {
        emit(ast, ast.start_offset(node), &format!("Missing spacing before {q}:{q}"), true)
            .if_autocorrect_allowed(|| ast.upsert_whitespace_before_me(node, " "));
    } else if missing_spacing_after {
        emit(ast, ast.start_offset(node) + 1, &format!("Missing spacing after {q}:{q}"), true)
            .if_autocorrect_allowed(|| ast.upsert_whitespace_after_me(node, " "));
    }
}

fn spacing_before(ast: &Ast, node: NodeId) -> bool {
    match ast.parent(node).map(|p| ast.element_type(p)) {
        Some(CLASS | OBJECT_DECLARATION) => true,
        // constructor : this/super
        Some(SECONDARY_CONSTRUCTOR) => true,
        // where T : S
        Some(TYPE_CONSTRAINT) => true,
        _ => ast.parent(node).and_then(|p| ast.parent(p)).map(|pp| ast.element_type(pp)) == Some(TYPE_PARAMETER_LIST),
    }
}

fn no_spacing_before(ast: &Ast, node: NodeId) -> bool {
    !spacing_before(ast, node)
}

fn spacing_after(ast: &Ast, node: NodeId) -> bool {
    matches!(ast.parent(node).map(|p| ast.element_type(p)), Some(ANNOTATION | ANNOTATION_ENTRY))
}

fn no_spacing_after(ast: &Ast, node: NodeId) -> bool {
    !spacing_after(ast, node)
}

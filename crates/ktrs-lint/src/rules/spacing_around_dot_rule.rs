//! Port of ktlint-ruleset-standard `SpacingAroundDotRule.kt` (id `dot-spacing`).

use ktrs_ast::{Ast, NodeId};
use ktrs_parser::token_set::TokenSet;
use ktrs_syntax::SyntaxKind::{DOT, REGULAR_STRING_PART};

use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::AstNodeExtension;
use crate::editorconfig::{EditorConfig, KtlintVersion};
use crate::rule::{About, Emit, RuleId, RuleV2};
use crate::rules::STANDARD_RULE_ABOUT;

#[derive(Default)]
pub struct SpacingAroundDotRule {
    ktlint_version: KtlintVersion,
}

impl RuleV2 for SpacingAroundDotRule {
    fn rule_id(&self) -> RuleId {
        RuleId("standard:dot-spacing")
    }

    fn visited_types(&self) -> Option<TokenSet> {
        Some(TokenSet::create(&[DOT, REGULAR_STRING_PART]))
    }

    fn about(&self) -> About {
        STANDARD_RULE_ABOUT
    }

    fn before_first_node(&mut self, editor_config: &EditorConfig) {
        self.ktlint_version = KtlintVersion::of(editor_config);
    }

    fn before_visit_child_nodes(&mut self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        if !(ast.is_leaf_element(node) && ast.is_code(node) && ast.text_matches(node, ".")) {
            return;
        }
        let q = self.ktlint_version.quote();
        if let Some(prev_leaf) = ast.prev_leaf(node).filter(|&it| ast.is_white_space_without_newline(it)) {
            let message = format!("Unexpected spacing before {q}{}{q}", ast.leaf_text(node));
            emit(ast, ast.start_offset(prev_leaf), &message, true).if_autocorrect_allowed(|| ast.remove(prev_leaf));
        }
        if let Some(next_leaf) = ast.next_leaf(node).filter(|&it| ast.is_white_space(it)) {
            let message = format!("Unexpected spacing after {q}{}{q}", ast.leaf_text(node));
            emit(ast, ast.start_offset(next_leaf), &message, true).if_autocorrect_allowed(|| ast.remove(next_leaf));
        }
    }
}

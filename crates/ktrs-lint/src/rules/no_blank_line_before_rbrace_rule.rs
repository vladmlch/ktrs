//! Port of ktlint-ruleset-standard `NoBlankLineBeforeRbraceRule.kt`.

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{RBRACE, WHITE_SPACE};

use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::AstNodeExtension;
use crate::editorconfig::{EditorConfig, KtlintVersion};
use crate::rule::{About, Emit, RuleId, RuleV2, TokenSet};
use crate::rules::STANDARD_RULE_ABOUT;

const VISITED_TYPES: TokenSet = TokenSet::create(&[WHITE_SPACE]);

#[derive(Default)]
pub struct NoBlankLineBeforeRbraceRule {
    ktlint_version: KtlintVersion,
}

impl RuleV2 for NoBlankLineBeforeRbraceRule {
    fn rule_id(&self) -> RuleId {
        RuleId("standard:no-blank-line-before-rbrace")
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
        if ast.is_white_space(node) && ast.newline_count(node) > 1 && ast.next_leaf(node).map(|it| ast.element_type(it)) == Some(RBRACE) {
            let mut lines = ast.leaf_text(node).split('\n');
            let first = lines.next().unwrap();
            let offset = ast.start_offset(node) + first.len() + lines.next().unwrap().len() + 1;
            let q = self.ktlint_version.quote();
            let message = format!("Unexpected blank line(s) before {q}}}{q}");
            if emit(ast, offset, &message, true) == crate::rule::AutocorrectDecision::AllowAutocorrect {
                let updated = format!("{first}\n{}", lines.next_back().unwrap());
                ast.replace_text_with(node, &updated);
            }
        }
    }
}

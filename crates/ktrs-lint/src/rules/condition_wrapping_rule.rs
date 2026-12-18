//! `condition-wrapping` wraps boolean operands in 1.5, is a deprecated placeholder in 1.8
//! (still known to suppressions and `.editorconfig`), and was removed in 2.0 (#3237).

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{ANDAND, BINARY_EXPRESSION, OPERATION_REFERENCE, OROR};

use super::expression_operand_wrapping_rule::has_multiline_operand;
use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::AstNodeExtension;
use crate::editorconfig::{INDENT_SIZE_PROPERTY, INDENT_STYLE_PROPERTY, PropertyRef};
use crate::indent_config::IndentConfig;
use crate::rule::{About, EditorConfig, Emit, RuleId, RuleV2, TokenSet};
use crate::rules::STANDARD_RULE_ABOUT;

pub struct ConditionWrappingRule;

impl RuleV2 for ConditionWrappingRule {
    fn rule_id(&self) -> RuleId {
        RuleId("standard:condition-wrapping")
    }

    fn visited_types(&self) -> Option<TokenSet> {
        Some(TokenSet::EMPTY)
    }

    fn about(&self) -> About {
        STANDARD_RULE_ABOUT
    }
}

/// The first of the two ktlint 1.5 registrations with this id. Unlike the later
/// expression rule, it never wraps arithmetic operators and does move line comments.
pub(super) struct ConditionWrapping15Rule {
    indent_config: IndentConfig,
}

impl ConditionWrapping15Rule {
    pub(super) fn new() -> Self {
        Self { indent_config: IndentConfig::default_indent_config() }
    }
}

impl RuleV2 for ConditionWrapping15Rule {
    fn rule_id(&self) -> RuleId {
        RuleId("standard:condition-wrapping")
    }

    fn visited_types(&self) -> Option<TokenSet> {
        Some(TokenSet::create(&[BINARY_EXPRESSION]))
    }

    fn about(&self) -> About {
        STANDARD_RULE_ABOUT
    }

    fn uses_editor_config_properties(&self) -> Vec<PropertyRef> {
        vec![PropertyRef::from(&*INDENT_SIZE_PROPERTY), PropertyRef::from(&*INDENT_STYLE_PROPERTY)]
    }

    fn before_first_node(&mut self, editor_config: &EditorConfig) {
        self.indent_config = IndentConfig::new(editor_config.get(&INDENT_STYLE_PROPERTY), editor_config.get(&INDENT_SIZE_PROPERTY));
    }

    fn before_visit_child_nodes(&mut self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        if ast.element_type(node) != BINARY_EXPRESSION {
            return;
        }
        let Some(op) = ast.find_child_by_type(node, OPERATION_REFERENCE) else { return };
        if !ast.first_child_node(op).is_some_and(|it| matches!(ast.element_type(it), ANDAND | OROR)) {
            return;
        }
        let next = ast.next_sibling(op);
        if ast.is_white_space_with_newline(next) {
            return;
        }

        // Kotlin 1.5 looks at the current expression and *all* contiguous binary
        // parents, not just parents with an operator this rule would wrap.
        if !has_multiline_operand(ast, node)
            && !ast.parents_with_self(node)
                .take_while(|&it| ast.element_type(it) == BINARY_EXPRESSION)
                .any(|it| ast.children(it).any(|child| ast.is_white_space_with_newline(child)))
        {
            return;
        }
        let offset = ast.end_offset(op) + next.filter(|&it| ast.is_white_space(it)).map_or(0, |it| ast.text_length(it));
        emit(ast, offset, "Newline expected before operand in multiline condition", true).if_autocorrect_allowed(|| {
            let indent = self.indent_config.sibling_indent_of(ast, node);
            ast.upsert_whitespace_after_me(op, &indent);
        });
    }
}

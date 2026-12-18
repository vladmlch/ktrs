//! Port of ktlint-ruleset-standard `PropertyWrappingRule.kt` (id `property-wrapping`).

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{
    self, CALL_EXPRESSION, COLON, DOT_QUALIFIED_EXPRESSION, EQ, IDENTIFIER, PROPERTY, REGULAR_STRING_PART, TYPE_REFERENCE, WHITE_SPACE,
};

use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::{AstNodeExtension, AstNodeLines, AstNodeQueries};
use crate::editorconfig::{INDENT_SIZE_PROPERTY, INDENT_STYLE_PROPERTY, KtlintVersion, MAX_LINE_LENGTH_PROPERTY, PropertyRef};
use crate::indent_config::IndentConfig;
use crate::rule::{About, EditorConfig, Emit, RuleId, RuleV2, TokenSet};
use crate::rules::STANDARD_RULE_ABOUT;
use crate::rules::max_line_length_rule::max_line_length;

const VISITED_TYPES: TokenSet = TokenSet::create(&[PROPERTY]);

/// Inserts missing newlines inside a property, indented relative to the parent (a best effort for when the
/// indentation rule does not run). Like `ParameterWrappingRule`, with subtle differences.
pub struct PropertyWrappingRule {
    indent_config: IndentConfig,
    max_line_length: i32,
    ktlint_version: KtlintVersion,
}

impl PropertyWrappingRule {
    pub fn new() -> PropertyWrappingRule {
        PropertyWrappingRule {
            indent_config: IndentConfig::default_indent_config(),
            max_line_length: MAX_LINE_LENGTH_PROPERTY.default_value,
            ktlint_version: KtlintVersion::default(),
        }
    }
}

impl Default for PropertyWrappingRule {
    fn default() -> Self {
        Self::new()
    }
}

impl RuleV2 for PropertyWrappingRule {
    fn rule_id(&self) -> RuleId {
        RuleId("standard:property-wrapping")
    }

    fn visited_types(&self) -> Option<TokenSet> {
        Some(VISITED_TYPES)
    }

    fn about(&self) -> About {
        STANDARD_RULE_ABOUT
    }

    fn uses_editor_config_properties(&self) -> Vec<PropertyRef> {
        vec![
            PropertyRef::from(&*INDENT_SIZE_PROPERTY),
            PropertyRef::from(&*INDENT_STYLE_PROPERTY),
            PropertyRef::from(&*MAX_LINE_LENGTH_PROPERTY),
        ]
    }

    // Upstream's `line` counter only feeds trace logging, which is not ported.
    fn before_first_node(&mut self, editor_config: &EditorConfig) {
        self.indent_config = IndentConfig::new(editor_config.get(&INDENT_STYLE_PROPERTY), editor_config.get(&INDENT_SIZE_PROPERTY));
        self.max_line_length = max_line_length(editor_config);
        self.ktlint_version = KtlintVersion::of(editor_config);
    }

    fn before_visit_child_nodes(&mut self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        if ast.element_type(node) == PROPERTY {
            self.rearrange_property(ast, node, emit);
        }
    }
}

impl PropertyWrappingRule {
    fn rearrange_property(&self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        assert!(ast.element_type(node) == PROPERTY, "IllegalArgumentException: Failed requirement.");

        let from_node = find_first_node_after_indent_on_same_line_as_the_identifier(ast, node);

        // Only fix the first child that does not fit
        let _ = self.fix_child_if_does_not_fit(ast, node, COLON, from_node, emit, Self::require_newline_after_leaf)
            || self.fix_child_if_does_not_fit(ast, node, TYPE_REFERENCE, from_node, emit, Self::require_newline_before_leaf)
            || self.fix_child_if_does_not_fit(ast, node, EQ, from_node, emit, Self::require_newline_after_leaf)
            // 2.0.0 added the dot qualified expression
            || (!self.ktlint_version.is_1_8()
                && self.fix_child_if_does_not_fit(
                    ast,
                    node,
                    DOT_QUALIFIED_EXPRESSION,
                    from_node,
                    emit,
                    Self::require_newline_before_leaf,
                ))
            || self.fix_child_if_does_not_fit(ast, node, CALL_EXPRESSION, from_node, emit, Self::require_newline_before_leaf);
    }

    fn fix_child_if_does_not_fit(
        &self,
        ast: &mut Ast,
        node: NodeId,
        element_type: SyntaxKind,
        from_node: NodeId,
        emit: &mut Emit<'_>,
        fix: fn(&Self, &mut Ast, NodeId, &mut Emit<'_>),
    ) -> bool {
        let Some(child) = ast.find_child_by_type(node, element_type).filter(|&it| self.does_not_fit_on_same_line_as(ast, it, from_node))
        else {
            return false;
        };
        fix(self, ast, child, emit);
        true
    }

    fn does_not_fit_on_same_line_as(&self, ast: &Ast, node: NodeId, from_node: NodeId) -> bool {
        ast.has_no_max_line_length_suppression_in(node, self.ktlint_version) && {
            let parent = ast.parent(node).expect("NullPointerException: parent!!");
            let base_indent_length = ast.indent_without_newline_prefix(parent).encode_utf16().count() as i64;
            base_indent_length + self.sum_of_text_length_until(ast, from_node, node) > self.max_line_length as i64
        }
    }

    fn sum_of_text_length_until(&self, ast: &Ast, from: NodeId, ast_node: NodeId) -> i64 {
        if self.ktlint_version.is_1_8() {
            return sum_of_text_length_until(ast, from, ast_node);
        }
        let stop_at_leaf = ast.last_child_leaf_or_self(ast_node);
        ast.leaves_forwards_including_self(from)
            .take_while(|&it| !is_newline(ast, it) && ast.prev_leaf(it) != Some(stop_at_leaf))
            .map(|it| ast.text_length_utf16(it) as i64)
            .sum()
    }

    fn require_newline_before_leaf(&self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        let q = self.ktlint_version.quote();
        let message = format!("Missing newline before {q}{}{q}", ast.text(node));
        emit(ast, ast.start_offset(node) - 1, &message, true).if_autocorrect_allowed(|| {
            let indent = self.indent_config.child_indent_of(ast, node);
            ast.upsert_whitespace_before_me(node, &indent);
        });
    }

    fn require_newline_after_leaf(&self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        let q = self.ktlint_version.quote();
        let message = format!("Missing newline after {q}{}{q}", ast.text(node));
        emit(ast, ast.start_offset(node) + 1, &message, true).if_autocorrect_allowed(|| {
            let indent = self.indent_config.child_indent_of(ast, node);
            ast.upsert_whitespace_after_me(node, &indent);
        });
    }
}

fn find_first_node_after_indent_on_same_line_as_the_identifier(ast: &Ast, node: NodeId) -> NodeId {
    let node_first_child_leaf_or_self = ast.first_child_leaf_or_self(node);
    ast.find_child_by_type(node, IDENTIFIER)
        .and_then(|it| {
            ast.leaves_backwards_including_self(it)
                .find(|&it| ast.is_white_space_with_newline(ast.prev_leaf(it)) || it == node_first_child_leaf_or_self)
        })
        .unwrap_or(node)
}

/// A raw string's newline counts like whitespace: the opening `"""` line is the last of the declaration's line.
fn is_newline(ast: &Ast, node: NodeId) -> bool {
    matches!(ast.element_type(node), WHITE_SPACE | REGULAR_STRING_PART) && ast.text_contains(node, '\n')
}

/// `ASTNode.sumOfTextLengthUntil` of `ParameterWrappingRule` (and of this rule up to 1.8), in UTF-16 units.
pub(super) fn sum_of_text_length_until(ast: &Ast, from: NodeId, ast_node: NodeId) -> i64 {
    let stop_at_leaf = ast.last_child_leaf_or_self(ast_node);
    ast.leaves_forwards_including_self(from)
        .take_while(|&it| !ast.is_white_space_with_newline(it) && ast.prev_leaf(it) != Some(stop_at_leaf))
        .map(|it| ast.text_length_utf16(it) as i64)
        .sum()
}

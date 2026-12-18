//! Port of ktlint-ruleset-standard `SemicolonRule.kt` (ktlint 2.0; 1.8 has `no_semicolons_rule.rs`).

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{
    ANNOTATED_EXPRESSION, BLOCK, BODY, CLASS, CLASS_BODY, ENUM_KEYWORD, EOL_COMMENT, FILE, FOR, FUN, FUNCTION_LITERAL, IF,
    IMPORT_DIRECTIVE, LAMBDA_EXPRESSION, LBRACE, OBJECT_KEYWORD, PROPERTY, RBRACE, SEMICOLON, THEN, WHILE,
};

use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::AstNodeExtension;
use crate::rule::{About, Emit, RuleId, RuleV2, TokenSet};
use crate::rules::STANDARD_RULE_ABOUT;
use crate::rules::internal::kotlin_string::substring_after_last;

const VISITED_TYPES: TokenSet = TokenSet::create(&[SEMICOLON]);
const FAILED_REQUIREMENT: &str = "IllegalArgumentException: Failed requirement.";

pub struct SemicolonRule;

impl RuleV2 for SemicolonRule {
    fn rule_id(&self) -> RuleId {
        RuleId("standard:semicolon")
    }

    fn visited_types(&self) -> Option<TokenSet> {
        Some(VISITED_TYPES)
    }

    fn about(&self) -> About {
        STANDARD_RULE_ABOUT
    }

    fn before_visit_child_nodes(&mut self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        if ast.element_type(node) == SEMICOLON {
            visit_semicolon(ast, node, emit);
        }
    }
}

fn visit_semicolon(ast: &mut Ast, this: NodeId, emit: &mut Emit<'_>) {
    if is_redundant_semicolon(ast, this) {
        if is_unnecessary_semicolon(ast, this) {
            emit(ast, ast.start_offset(this), "Unnecessary semicolon", true).if_autocorrect_allowed(|| {
                let prev_leaf = ast.prev_leaf(this);
                let next_leaf = ast.next_leaf(this);
                if let Some(it) = prev_leaf.filter(|&it| ast.is_white_space_without_newline(it)) {
                    ast.remove(it);
                }
                if let (Some(prev_leaf), Some(next_leaf)) = (prev_leaf, next_leaf)
                    && ast.is_white_space(prev_leaf)
                    && ast.is_white_space(next_leaf)
                {
                    if ast.is_white_space_with_newline(prev_leaf) && ast.is_white_space_without_newline(next_leaf) {
                        // Keep the newline before the semicolon
                        ast.remove(next_leaf);
                    } else {
                        ast.remove(prev_leaf);
                    }
                }
                if let Some(it) = next_leaf.filter(|&it| ast.is_white_space_with_newline(it) && ast.leaf_text(it).starts_with(' ')) {
                    let text = format!("\n{}", substring_after_last(ast.leaf_text(it), "\n"));
                    ast.replace_text_with(it, &text);
                }
                ast.remove(this);
            });
        } else if ast.is_white_space_without_newline(ast.next_leaf(this)) || !ast.is_white_space(ast.next_leaf(this)) {
            emit(ast, ast.start_offset(this), "Replace ';' with newline", true).if_autocorrect_allowed(|| {
                if let Some(it) = ast.prev_leaf(this).filter(|&it| ast.is_white_space_without_newline(it)) {
                    ast.remove(it);
                }
                let indent = ast.indent(ast.prev_code_leaf(this).expect("NullPointerException: prevCodeLeaf!!"));
                ast.upsert_whitespace_after_me(this, &indent);
                ast.remove(this);
            });
        }
    } else if (ast.is_white_space_without_newline(ast.next_leaf(this)) || !ast.is_white_space(ast.next_leaf(this)))
        && !ast.is_white_space_with_newline(ast.prev_leaf(this))
    {
        emit(ast, ast.start_offset(this) + 1, "Missing newline after ';'", true).if_autocorrect_allowed(|| {
            let indent = ast.indent(this);
            ast.upsert_whitespace_after_me(this, &indent);
        });
    }
}

fn is_redundant_semicolon(ast: &Ast, this: NodeId) -> bool {
    assert!(ast.element_type(this) == SEMICOLON, "{FAILED_REQUIREMENT}");
    let prev_code_leaf = ast.prev_code_leaf(this);
    let prev_code_leaf_parent = prev_code_leaf.and_then(|it| ast.parent(it));
    let parent_type = ast.parent(this).map(|it| ast.element_type(it));
    if prev_code_leaf.map(|it| ast.element_type(it)) == Some(OBJECT_KEYWORD) {
        // https://github.com/ktlint/ktlint/issues/281
        false
    } else if prev_code_leaf_parent.is_some_and(|it| is_loop_without_body(ast, it)) {
        // https://github.com/ktlint/ktlint/issues/955
        false
    } else if prev_code_leaf_parent.is_some_and(|it| is_if_expression_without_then(ast, it)) {
        false
    } else if is_enum_class_without_values(ast, Some(this)) {
        false
    } else if is_followed_by_function_literal(ast, this) {
        false
    } else if is_last_leaf_or_followed_by_rbrace(ast, this) {
        true
    } else if matches!(parent_type, Some(IMPORT_DIRECTIVE | PROPERTY | FUN)) && ast.next_code_sibling(this).is_none() {
        // Disallow multiple imports, top level properties or functions on the same line
        true
    } else if matches!(parent_type, Some(CLASS_BODY | FILE)) {
        // Disallow multiple declarations on same line
        true
    } else {
        parent_type == Some(BLOCK)
            && (ast.next_code_leaf(this).map(|it| ast.element_type(it)) != Some(LBRACE)
                || ast.next_leaf(this).is_some_and(|it| ast.is_white_space_with_newline(it)))
    }
}

fn is_loop_without_body(ast: &Ast, this: NodeId) -> bool {
    matches!(ast.element_type(this), WHILE | FOR) && ast.find_child_by_type(this, BODY).and_then(|b| ast.first_child_node(b)).is_none()
}

fn is_if_expression_without_then(ast: &Ast, this: NodeId) -> bool {
    ast.element_type(this) == IF && ast.find_child_by_type(this, THEN).and_then(|t| ast.first_child_node(t)).is_none()
}

fn is_enum_class_without_values(ast: &Ast, this: Option<NodeId>) -> bool {
    this.filter(|&it| !is_last_leaf_or_followed_by_rbrace(ast, it))
        .and_then(|it| ast.find_parent_by_type(it, CLASS_BODY))
        .filter(|&it| this == ast.next_code_sibling(ast.first_child_node(it).expect("NullPointerException: firstChildNode")))
        .and_then(|it| ast.find_parent_by_type(it, CLASS))
        .is_some_and(|it| ast.has_modifier(it, ENUM_KEYWORD))
}

fn is_followed_by_function_literal(ast: &Ast, this: NodeId) -> bool {
    assert!(ast.element_type(this) == SEMICOLON, "{FAILED_REQUIREMENT}");
    let next_code_sibling = ast.next_code_sibling(this);
    if next_code_sibling.map(|it| ast.element_type(it)) == Some(ANNOTATED_EXPRESSION) {
        next_code_sibling
            .and_then(|it| ast.find_child_by_type(it, LAMBDA_EXPRESSION))
            .and_then(|it| ast.find_child_by_type(it, FUNCTION_LITERAL))
            .and_then(|it| ast.find_child_by_type(it, LBRACE))
            .is_some()
    } else {
        ast.next_code_leaf(this)
            .is_some_and(|it| ast.element_type(it) == LBRACE && ast.parent(it).map(|p| ast.element_type(p)) == Some(FUNCTION_LITERAL))
    }
}

fn is_last_leaf_or_followed_by_rbrace(ast: &Ast, this: NodeId) -> bool {
    assert!(ast.element_type(this) == SEMICOLON, "{FAILED_REQUIREMENT}");
    ast.next_leaf(this).is_none() || ast.next_code_leaf(this).map(|it| ast.element_type(it)) == Some(RBRACE)
}

fn is_unnecessary_semicolon(ast: &Ast, this: NodeId) -> bool {
    assert!(ast.element_type(this) == SEMICOLON, "{FAILED_REQUIREMENT}");
    let next_leaf = ast.next_leaf(this);
    is_last_leaf_or_followed_by_rbrace(ast, this)
        || (ast.is_white_space_without_newline(next_leaf)
            && next_leaf.and_then(|it| ast.next_leaf(it)).map(|it| ast.element_type(it)) == Some(EOL_COMMENT))
        || ast.prev_code_leaf(this).is_none()
        || ast.prev_code_sibling(this).map(|it| ast.element_type(it)) == Some(LBRACE)
        || ast.is_white_space_with_newline(ast.prev_sibling(this))
        || ast.is_white_space_with_newline(ast.next_sibling(this))
}

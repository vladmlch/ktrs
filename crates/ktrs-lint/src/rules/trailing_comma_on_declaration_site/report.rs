//! `TrailingCommaOnDeclarationSiteRule.kt` from `reportAndCorrectTrailingCommaNodeBefore` to the end.

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{
    ARROW, COLLECTION_LITERAL_EXPRESSION, COMMA, DESTRUCTURING_DECLARATION, DESTRUCTURING_DECLARATION_ENTRY, ENUM_ENTRY,
    FUNCTION_LITERAL, LBRACKET, LPAR, RBRACKET, RPAR, SEMICOLON, VALUE_ARGUMENT, VALUE_ARGUMENT_LIST, VALUE_PARAMETER,
    VALUE_PARAMETER_LIST, WHEN_ENTRY, WHEN_ENTRY_GUARD, WHITE_SPACE,
};

use super::TrailingCommaOnDeclarationSiteRule;
use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::{AstNodeExtension, AstNodeLines, text_or_leaf};
use crate::rule::Emit;

const FAILED_REQUIREMENT: &str = "IllegalArgumentException: Failed requirement.";

impl TrailingCommaOnDeclarationSiteRule {
    pub(super) fn report_and_correct_trailing_comma_node_before(
        &self,
        ast: &mut Ast,
        this: NodeId,
        inspect_node: NodeId,
        is_trailing_comma_allowed: bool,
        emit: &mut Emit<'_>,
    ) {
        let q = self.ktlint_version.quote();
        let prev_leaf = ast.prev_leaf(inspect_node);
        let trailing_comma_node = prev_leaf.and_then(|it| find_previous_trailing_comma_node_or_null(ast, it));
        let trailing_comma_state = if has_when_entry_guard(ast, this) {
            // The compiler won't allow any comma in the when-entry in case it contains a guard clause
            TrailingCommaState::NotExists
        } else if is_multiline(ast, this) {
            if trailing_comma_node.is_some() { TrailingCommaState::Exists } else { TrailingCommaState::Missing }
        } else if trailing_comma_node.is_some() {
            TrailingCommaState::Redundant
        } else {
            TrailingCommaState::NotExists
        };
        match trailing_comma_state {
            TrailingCommaState::Exists => {
                let trailing_comma_node = trailing_comma_node.unwrap();
                if is_trailing_comma_allowed {
                    let last_node_before_arrow = ast
                        .parent(inspect_node)
                        .filter(|&it| ast.element_type(it) == WHEN_ENTRY)
                        .and_then(|it| ast.find_child_by_type(it, ARROW))
                        .and_then(|it| ast.prev_leaf(it));
                    if let Some(last_node_before_arrow) = last_node_before_arrow
                        && !ast.is_white_space_with_newline(last_node_before_arrow)
                    {
                        let message = format!("Expected a newline between the trailing comma and  {q}{}{q}", text_or_leaf(ast, inspect_node));
                        emit(ast, ast.start_offset(trailing_comma_node), &message, true).if_autocorrect_allowed(|| {
                            let indent = ast.indent(ast.parent(inspect_node).expect("NullPointerException: parent!!"));
                            ast.upsert_whitespace_after_me(last_node_before_arrow, &indent);
                        });
                    }
                } else {
                    self.remove_redundant_trailing_comma(ast, trailing_comma_node, inspect_node, emit);
                }
            }
            TrailingCommaState::Missing => {
                if is_trailing_comma_allowed {
                    self.add_trailing_comma(ast, this, inspect_node, emit);
                }
            }
            TrailingCommaState::Redundant => {
                if let Some(trailing_comma_node) = trailing_comma_node {
                    self.remove_redundant_trailing_comma(ast, trailing_comma_node, inspect_node, emit);
                }
            }
            TrailingCommaState::NotExists => {}
        }
    }

    fn add_trailing_comma(&self, ast: &mut Ast, this: NodeId, inspect_node: NodeId, emit: &mut Emit<'_>) {
        let q = self.ktlint_version.quote();
        let leaf_before_arrow_or_null = leaf_before_arrow_or_null(ast, this);
        let add_new_line = !leaf_before_arrow_or_null.is_none_or(|it| ast.is_white_space_with_newline(it));
        let prev_node = ast.prev_code_leaf(inspect_node).expect("NullPointerException: prevCodeLeaf!!");
        let violation_message = if add_new_line {
            format!("Missing trailing comma and newline before {q}{}{q}", text_or_leaf(ast, inspect_node))
        } else {
            format!("Missing trailing comma before {q}{}{q}", text_or_leaf(ast, inspect_node))
        };
        let offset = ast.start_offset(prev_node) + ast.text_length(prev_node);
        emit(ast, offset, &violation_message, true).if_autocorrect_allowed(|| {
            if add_new_line {
                self.add_new_line_child(ast, inspect_node, leaf_before_arrow_or_null.unwrap(), prev_node);
            }

            self.add_trailing_comma_child(ast, inspect_node, prev_node);
        });
    }

    /// `prev_node` is only used by the 1.8 indents (2.0.0 derives them from `indentConfig`).
    fn add_new_line_child(&self, ast: &mut Ast, inspect_node: NodeId, leaf_before_arrow_or_null: NodeId, prev_node: NodeId) {
        let indent_1_8 =
            self.ktlint_version.is_1_8().then(|| ast.indent(ast.parent(prev_node).expect("NullPointerException: parent!!")));
        if ast.is_white_space(leaf_before_arrow_or_null) {
            let indent = indent_1_8.unwrap_or_else(|| {
                if ast.parent(inspect_node).map(|it| ast.element_type(it)) == Some(FUNCTION_LITERAL) {
                    self.indent_config.sibling_indent_of(ast, inspect_node)
                } else {
                    self.indent_config.parent_indent_of(ast, inspect_node)
                }
            });
            ast.replace_text_with(leaf_before_arrow_or_null, &indent);
        } else if let Some(before) = ast.prev_code_leaf(inspect_node).and_then(|it| ast.next_leaf(it))
            && let Some(parent) = ast.parent(before)
        {
            let indent = indent_1_8.unwrap_or_else(|| {
                self.indent_config.sibling_indent_of(ast, ast.parent(inspect_node).expect("NullPointerException: parent!!"))
            });
            let white_space = ast.new_leaf(WHITE_SPACE, &indent);
            ast.add_child(parent, white_space, Some(before));
        }
    }

    fn add_trailing_comma_child(&self, ast: &mut Ast, this: NodeId, prev_node: NodeId) {
        if ast.parent(this).map(|it| ast.element_type(it)) == Some(ENUM_ENTRY) {
            let parent_indent_1_8 = self.ktlint_version.is_1_8().then(|| {
                ast.parent(prev_node)
                    .and_then(|it| ast.prev_leaf(it))
                    .filter(|&it| ast.is_white_space(it))
                    .map_or_else(|| ast.indent(prev_node), |it| ast.text(it))
            });
            if let Some(parent) = ast.parent(this) {
                let comma = ast.new_leaf(COMMA, ",");
                ast.add_child(parent, comma, Some(this));
                let indent = parent_indent_1_8.unwrap_or_else(|| self.indent_config.sibling_indent_of(ast, parent));
                let white_space = ast.new_leaf(WHITE_SPACE, &indent);
                ast.add_child(parent, white_space, None);
                let semicolon = ast.new_leaf(SEMICOLON, ";");
                ast.add_child(parent, semicolon, None);
            }
            ast.remove(this);
        } else if let Some(before) = ast.prev_code_leaf(this).and_then(|it| ast.next_leaf(it))
            && let Some(parent) = ast.parent(before)
        {
            let comma = ast.new_leaf(COMMA, ",");
            ast.add_child(parent, comma, Some(before));
        }
    }

    fn remove_redundant_trailing_comma(&self, ast: &mut Ast, this: NodeId, inspect_node: NodeId, emit: &mut Emit<'_>) {
        let q = self.ktlint_version.quote();
        let message = format!("Unnecessary trailing comma before {q}{}{q}", text_or_leaf(ast, inspect_node));
        emit(ast, ast.start_offset(this), &message, true).if_autocorrect_allowed(|| ast.remove(this));
    }
}

fn is_multiline(ast: &Ast, n: NodeId) -> bool {
    let child = |t| ast.find_child_by_type(n, t).expect("NullPointerException: findChildByType!!");
    if ast.parent(n).map(|it| ast.element_type(it)) == Some(FUNCTION_LITERAL) {
        is_multiline(ast, ast.parent(n).unwrap())
    } else if ast.element_type(n) == FUNCTION_LITERAL {
        ast.has_new_line_in_closed_range(child(VALUE_PARAMETER_LIST), child(ARROW))
    } else if ast.element_type(n) == WHEN_ENTRY {
        ast.has_new_line_in_closed_range(ast.first_child_node(n).unwrap(), child(ARROW))
    } else if ast.element_type(n) == DESTRUCTURING_DECLARATION {
        ast.has_new_line_in_closed_range(
            // Get the LPAR or LBRACKET before the first entry
            opening_element_destructuring_declaration_entries(ast, n),
            // Get the RPAR or RBRACKET after the last entry
            closing_element_destructuring_declaration_entries(ast, n),
        )
    } else if ast.element_type(n) == VALUE_ARGUMENT_LIST
        && ast.children(n).filter(|&it| ast.element_type(it) == VALUE_ARGUMENT).count() == 1
        && ast.element_type(child(VALUE_ARGUMENT_LIST)) == COLLECTION_LITERAL_EXPRESSION
    {
        // special handling for collection literal
        // @Annotation([
        //    "something",
        // ])
        ast.has_new_line_in_closed_range(child(RBRACKET), child(RPAR))
    } else if ast.element_type(n) == VALUE_PARAMETER_LIST && ast.find_child_by_type(n, VALUE_PARAMETER).is_none() {
        false
    } else {
        ast.text_contains(n, '\n')
    }
}

fn opening_element_destructuring_declaration_entries(ast: &Ast, n: NodeId) -> NodeId {
    assert!(ast.element_type(n) == DESTRUCTURING_DECLARATION, "{FAILED_REQUIREMENT}");
    let entry = ast.find_child_by_type(n, DESTRUCTURING_DECLARATION_ENTRY).expect("NullPointerException: findChildByType!!");
    let it = ast.prev_code_sibling(entry).expect("NullPointerException: prevCodeSibling!!");
    assert!(matches!(ast.element_type(it), LPAR | LBRACKET), "{FAILED_REQUIREMENT}");
    it
}

pub(super) fn closing_element_destructuring_declaration_entries(ast: &Ast, n: NodeId) -> NodeId {
    assert!(ast.element_type(n) == DESTRUCTURING_DECLARATION, "{FAILED_REQUIREMENT}");
    let last_entry = ast
        .children(n)
        .filter(|&it| ast.element_type(it) == DESTRUCTURING_DECLARATION_ENTRY)
        .last()
        .expect(super::NO_MATCHING_ELEMENT);
    let it = ast
        .next_sibling_matching(last_entry, |it| ast.is_code(it) && ast.element_type(it) != COMMA)
        .expect("NullPointerException: nextSibling!!");
    assert!(matches!(ast.element_type(it), RPAR | RBRACKET), "{FAILED_REQUIREMENT}");
    it
}

fn leaf_before_arrow_or_null(ast: &Ast, n: NodeId) -> Option<NodeId> {
    Some(n)
        .filter(|&it| matches!(ast.element_type(it), WHEN_ENTRY | FUNCTION_LITERAL))
        .and_then(|it| ast.find_child_by_type(it, ARROW))
        .and_then(|it| ast.prev_leaf(it))
}

fn find_previous_trailing_comma_node_or_null(ast: &Ast, n: NodeId) -> Option<NodeId> {
    let code_leaf = if ast.is_code(n) { Some(n) } else { ast.prev_code_leaf(n) };
    code_leaf.filter(|&it| ast.element_type(it) == COMMA)
}

fn has_when_entry_guard(ast: &Ast, n: NodeId) -> bool {
    ast.element_type(n) == WHEN_ENTRY && has_when_entry_guard_kotlin21(ast, n)
}

fn has_when_entry_guard_kotlin21(ast: &Ast, n: NodeId) -> bool {
    ast.children(n).any(|it| ast.element_type(it) == WHEN_ENTRY_GUARD)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TrailingCommaState {
    /// The trailing comma is needed and exists
    Exists,
    /// The trailing comma is needed and doesn't exist
    Missing,
    /// The trailing comma isn't needed and doesn't exist
    NotExists,
    /// The trailing comma isn't needed, but exists
    Redundant,
}

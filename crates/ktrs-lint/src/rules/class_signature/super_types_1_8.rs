//! ktlint 1.8.0's `ClassSignatureRule.fixWhitespacesInSuperTypeList` (2.0.0 split it up and changed what it visits:
//! see `super_types.rs`).

use ktrs_ast::{Ast, NodeId};

use super::super_types::has_multiline_primary_constructor;
use super::{ClassSignatureRule, has_multiline_super_type_list};
use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::AstNodeExtension;
use crate::element_type::{COMMA, EOL_COMMENT, SUPER_TYPE_CALL_ENTRY, SUPER_TYPE_LIST, WHITE_SPACE};
use crate::rule::{AutocorrectDecision, Emit};

/// The lazy `Sequence` 1.8 returns: seeded with the list's first child when created, then re-walked over the live
/// `nextSibling` chain at every use, so after the reorder in `fixWhitespacesInSuperTypeList` it misses the moved call entry.
struct SuperTypes(Option<NodeId>);

impl SuperTypes {
    fn list(&self, ast: &Ast) -> Vec<NodeId> {
        std::iter::successors(self.0, |&it| ast.next_sibling(it)).filter(|&it| ast.is_code(it) && ast.element_type(it) != COMMA).collect()
    }
}

fn super_types(ast: &Ast, node: NodeId) -> Option<SuperTypes> {
    ast.find_child_by_type(node, SUPER_TYPE_LIST).map(|list| SuperTypes(ast.first_child_node(list)))
}

impl ClassSignatureRule {
    pub(super) fn fix_whitespaces_in_super_type_list_1_8(
        &self,
        ast: &mut Ast,
        node: NodeId,
        emit: &mut Emit<'_>,
        wrapped_primary_constructor: bool,
    ) {
        let Some(super_types) = super_types(ast, node) else { return };
        let first = |ast: &Ast| *super_types.list(ast).first().expect("NoSuchElementException: Sequence is empty.");

        if ast.element_type(first(ast)) != SUPER_TYPE_CALL_ENTRY
            && let Some(super_type_call_entry) = super_types.list(ast).into_iter().find(|&it| ast.element_type(it) == SUPER_TYPE_CALL_ENTRY)
        {
            let decision = emit(ast, ast.start_offset(super_type_call_entry), "Super type call must be first super type", true);
            if decision == AutocorrectDecision::AllowAutocorrect {
                let Some(super_type_list) = ast.find_child_by_type(node, SUPER_TYPE_LIST) else { return };
                let original_first_super_type = first(ast);
                let comma_before_super_type_call = ast
                    .prev_sibling_matching(super_type_call_entry, |it| ast.element_type(it) == COMMA)
                    .expect("IllegalArgumentException: Required value was null.");

                // Remove the whitespace before the super type call and do not insert a new whitespace as it will be fixed later
                if let Some(it) = ast.prev_sibling(super_type_call_entry).filter(|&it| ast.is_white_space(it)) {
                    ast.remove(it);
                }

                let anchor = first(ast);
                ast.add_child(super_type_list, super_type_call_entry, Some(anchor));
                ast.add_child(super_type_list, comma_before_super_type_call, Some(original_first_super_type));
            }
        }

        if super_types.list(ast).len() == 1 {
            let first_super_type = first(ast);
            if wrapped_primary_constructor {
                if let Some(white_space_before_super_type) = ast
                    .prev_leaf(first_super_type)
                    .filter(|&it| ast.is_white_space_with_newline(it))
                    .filter(|&it| ast.prev_sibling(it).map(|p| ast.element_type(p)) != Some(EOL_COMMENT))
                {
                    let expected_whitespace = " ";
                    if !ast.text_matches(white_space_before_super_type, expected_whitespace) {
                        emit(ast, ast.start_offset(first_super_type), "Expected single space before the super type", true)
                            .if_autocorrect_allowed(|| ast.upsert_whitespace_before_me(first_super_type, expected_whitespace));
                    }
                }
            } else if let Some(super_type_first_child_node) = ast.first_child_node(first_super_type) {
                let white_space_before_identifier = ast.prev_leaf(super_type_first_child_node).filter(|&it| ast.is_white_space(it));
                if has_multiline_super_type_list(ast, node)
                    || self.class_signatures_including_first_super_type_exceeds_max_line_length(ast, node, emit)
                {
                    if ast.is_white_space_without_newline_or_null(white_space_before_identifier) {
                        emit(ast, ast.start_offset(super_type_first_child_node), "Super type should start on a newline", true)
                            .if_autocorrect_allowed(|| {
                                let indent = self.indent_config.child_indent_of(ast, node);
                                ast.upsert_whitespace_before_me(super_type_first_child_node, &indent)
                            });
                    }
                } else {
                    // 1.8 joins the supertype even after an EOL comment (#3312)
                    let expected_whitespace = " ";
                    if white_space_before_identifier.is_none_or(|it| !ast.text_matches(it, expected_whitespace)) {
                        emit(ast, ast.start_offset(super_type_first_child_node), "Expected single space before the super type", true)
                            .if_autocorrect_allowed(|| ast.upsert_whitespace_before_me(super_type_first_child_node, expected_whitespace));
                    }
                }
            }
        } else {
            for (index, super_type) in super_types.list(ast).into_iter().enumerate() {
                let first_child_node_in_super_type = ast.first_child_node(super_type);
                let white_space_before_identifier =
                    first_child_node_in_super_type.and_then(|it| ast.prev_leaf(it)).filter(|&it| ast.is_white_space(it));
                let first_child = || first_child_node_in_super_type.expect("NullPointerException: firstChildNode");
                if index == 0 && has_multiline_primary_constructor(ast, node) {
                    let expected_whitespace = " ";
                    if white_space_before_identifier.and_then(|it| ast.prev_leaf(it)).map(|it| ast.element_type(it)) != Some(EOL_COMMENT)
                        && white_space_before_identifier.is_none_or(|it| !ast.text_matches(it, expected_whitespace))
                    {
                        let first = first_child();
                        emit(ast, ast.start_offset(first), "Expected single space before the first super type", true)
                            .if_autocorrect_allowed(|| ast.upsert_whitespace_before_me(first, expected_whitespace));
                    }
                } else if ast.is_white_space_without_newline_or_null(white_space_before_identifier) {
                    let first = first_child();
                    emit(ast, ast.start_offset(first), "Super type should start on a newline", true).if_autocorrect_allowed(|| {
                        let indent = self.indent_config.child_indent_of(ast, node);
                        ast.upsert_whitespace_before_me(first, &indent)
                    });
                }
            }
        }

        // Disallow:
        //    class Foo : Bar<String> ("foobar")
        let super_type_call_entries: Vec<NodeId> =
            super_types.list(ast).into_iter().filter(|&it| ast.element_type(it) == SUPER_TYPE_CALL_ENTRY).collect();
        for super_type_call_entry in super_type_call_entries {
            if let Some(whitespace) = ast.find_child_by_type(super_type_call_entry, WHITE_SPACE) {
                emit(ast, ast.start_offset(whitespace), "No whitespace expected", true).if_autocorrect_allowed(|| ast.remove(whitespace));
            }
        }
    }
}

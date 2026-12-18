//! `ClassSignatureRule.kt` from `fixWhitespacesInSuperTypeList` to `getPrimaryConstructorParameterListOrNull`.

use ktrs_ast::{Ast, NodeId};

use super::{ClassSignatureRule, get_class_signature_length, has_multiline_super_type_list};
use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::{AstNodeExtension, AstNodeQueries};
use crate::editorconfig::MAX_LINE_LENGTH_PROPERTY_OFF;
use crate::element_type::{
    CLASS_BODY, COMMA, EOL_COMMENT, PRIMARY_CONSTRUCTOR, RPAR, SUPER_TYPE_CALL_ENTRY, SUPER_TYPE_LIST, VALUE_PARAMETER, VALUE_PARAMETER_LIST,
    WHITE_SPACE,
};
use crate::rule::Emit;

impl ClassSignatureRule {
    pub(super) fn fix_whitespaces_in_super_type_list(&self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>, wrap_primary_constructor: bool) {
        match count_super_types(ast, node) {
            0 => {}
            1 => {
                fix_whitespace_in_super_type_call_entry(ast, node, emit);
                if wrap_primary_constructor {
                    // Format
                    //     class ClassWithPrimaryConstructorWhichWillBeWrapped(...) :
                    //         SomeSuperTypeEntry
                    // to
                    //     class ClassWithPrimaryConstructorWhichWillBeWrapped(
                    //         ...
                    //     ) : SomeSuperTypeEntry
                    fix_white_spaces_in_super_type_list_with_single_entry_and_wrapped_primary_constructor(ast, node, emit);
                } else {
                    self.fix_white_spaces_in_super_type_list_with_single_entry_and_unwrapped_primary_constructor(ast, node, emit);
                }
            }
            _ => {
                reorder_super_type_call_entry(ast, node, emit);
                self.fix_whitespaces_in_super_type_list_with_multiple_entries(ast, node, emit);
            }
        }
    }
}

fn super_types(ast: &Ast, node: NodeId) -> Vec<NodeId> {
    ast.find_child_by_type(node, SUPER_TYPE_LIST)
        .map(|list| ast.children(list).filter(|&it| ast.is_code(it) && ast.element_type(it) != COMMA).collect())
        .unwrap_or_default()
}

fn count_super_types(ast: &Ast, node: NodeId) -> usize {
    super_types(ast, node).len()
}

fn reorder_super_type_call_entry(ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
    let first_super_type = find_first_super_type(ast, node);
    let super_type_list = ast.find_child_by_type(node, SUPER_TYPE_LIST).expect("NullPointerException: findChildByType(SUPER_TYPE_LIST)!!");
    if let Some(super_type_call_entry) = ast.find_child_by_type(super_type_list, SUPER_TYPE_CALL_ENTRY)
        && super_type_call_entry != first_super_type
    {
        emit(ast, ast.start_offset(super_type_call_entry), "Super type call must be first super type", true).if_autocorrect_allowed(|| {
            let super_type_list = ast.parent(super_type_call_entry).expect("NullPointerException: parent!!");
            let comma_before_super_type_call = ast
                .prev_sibling_matching(super_type_call_entry, |it| ast.element_type(it) == COMMA)
                .expect("IllegalArgumentException: Required value was null.");

            // Remove the whitespace before the super type call and do not insert a new whitespace as it will be fixed later
            if let Some(it) = ast.prev_sibling(super_type_call_entry).filter(|&it| ast.is_white_space(it)) {
                ast.remove(it);
            }

            let anchor = ast.first_child_node(super_type_list);
            ast.add_child(super_type_list, comma_before_super_type_call, anchor);
            let anchor = ast.first_child_node(super_type_list);
            ast.add_child(super_type_list, super_type_call_entry, anchor);
        });
    }
}

fn fix_whitespace_in_super_type_call_entry(ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
    if let Some(whitespace) = ast
        .find_child_by_type(node, SUPER_TYPE_LIST)
        .and_then(|it| ast.find_child_by_type(it, SUPER_TYPE_CALL_ENTRY))
        .and_then(|it| ast.find_child_by_type(it, WHITE_SPACE))
    {
        // Disallow:
        //    class Foo : Bar<String> ("foobar")
        emit(ast, ast.start_offset(whitespace), "No whitespace expected", true).if_autocorrect_allowed(|| ast.remove(whitespace));
    }
}

fn fix_white_spaces_in_super_type_list_with_single_entry_and_wrapped_primary_constructor(ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
    let first_super_type = find_first_super_type(ast, node);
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
}

fn find_first_super_type(ast: &Ast, node: NodeId) -> NodeId {
    *super_types(ast, node).first().expect("NoSuchElementException: Sequence contains no element matching the predicate.")
}

impl ClassSignatureRule {
    fn fix_white_spaces_in_super_type_list_with_single_entry_and_unwrapped_primary_constructor(
        &self,
        ast: &mut Ast,
        node: NodeId,
        emit: &mut Emit<'_>,
    ) {
        let super_type_first_child_node = ast.first_child_node(find_first_super_type(ast, node));
        let white_space_before_identifier =
            super_type_first_child_node.and_then(|it| ast.prev_leaf(it)).filter(|&it| ast.is_white_space(it));
        let first_child = || super_type_first_child_node.expect("NullPointerException: superTypeFirstChildNode");

        if has_multiline_super_type_list(ast, node) || self.class_signatures_including_first_super_type_exceeds_max_line_length(ast, node, emit)
        {
            if ast.is_white_space_without_newline_or_null(white_space_before_identifier) {
                let first = first_child();
                emit(ast, ast.start_offset(first), "Super type should start on a newline", true).if_autocorrect_allowed(|| {
                    // Let IndentationRule determine the exact indent
                    let indent = self.indent_config.child_indent_of(ast, node);
                    ast.upsert_whitespace_before_me(first, &indent)
                });
            }
        } else if ast.prev_leaf(first_child()).and_then(|it| ast.prev_sibling(it)).map(|it| ast.element_type(it)) != Some(EOL_COMMENT) {
            let expected_whitespace = " ";
            if white_space_before_identifier.is_none_or(|it| !ast.text_matches(it, expected_whitespace)) {
                let first = first_child();
                emit(ast, ast.start_offset(first), "Expected single space before the super type", true)
                    .if_autocorrect_allowed(|| ast.upsert_whitespace_before_me(first, expected_whitespace));
            }
        }
    }

    fn fix_whitespaces_in_super_type_list_with_multiple_entries(&self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        if ast.find_child_by_type(node, SUPER_TYPE_LIST).is_none() {
            return;
        }
        let super_types = super_types(ast, node);
        assert!(
            super_types.len() > 1,
            "IllegalArgumentException: Expected multiple super types in list. Found {}",
            super_types.len()
        );
        for (index, super_type) in super_types.into_iter().enumerate() {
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
                    // Let IndentationRule determine the exact indent
                    let indent = self.indent_config.child_indent_of(ast, node);
                    ast.upsert_whitespace_before_me(first, &indent)
                });
            }
        }
    }

    pub(super) fn class_signatures_including_first_super_type_exceeds_max_line_length(
        &self,
        ast: &mut Ast,
        node: NodeId,
        emit: &mut Emit<'_>,
    ) -> bool {
        let actual_class_signature_length = get_class_signature_length(ast, node, false);
        // Calculate the length of the class signature in case it, including the super types, would be rewritten as single
        // line (and without a maximum line length). The white space correction will be calculated via a dry run of the
        // actual fix.
        let length = actual_class_signature_length
            // Calculate the white space correction in case the signature would be rewritten to a single line
            + self.fix_white_spaces_in_value_parameter_list(ast, node, emit, false, true);
        ast.has_no_max_line_length_suppression_in(node, self.ktlint_version) && length > self.max_line_length
    }
}

pub(super) fn has_multiline_primary_constructor(ast: &Ast, node: NodeId) -> bool {
    ast.is_white_space_with_newline(
        ast.find_child_by_type(node, PRIMARY_CONSTRUCTOR)
            .and_then(|it| ast.find_child_by_type(it, VALUE_PARAMETER_LIST))
            .and_then(|it| ast.find_child_by_type(it, RPAR))
            .and_then(|it| ast.prev_leaf_matching(it, |l| !ast.is_part_of_comment(l))),
    )
}

pub(super) fn fix_class_body(ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>, dry_run: bool) -> i32 {
    let mut white_space_correction = 0;

    if let Some(class_body) = ast.find_child_by_type(node, CLASS_BODY)
        && !ast.prev_leaf(class_body).is_some_and(|it| ast.text_matches(it, " "))
    {
        if dry_run {
            white_space_correction += 1;
        } else {
            emit(ast, ast.start_offset(class_body), "Expected a single space before class body", true).if_autocorrect_allowed(|| {
                if let Some(prev_leaf) = ast.prev_leaf(class_body) {
                    ast.upsert_whitespace_after_me(prev_leaf, " ");
                }
            });
        }
    }

    white_space_correction
}

impl ClassSignatureRule {
    pub(super) fn is_max_line_length_set(&self) -> bool {
        self.max_line_length != MAX_LINE_LENGTH_PROPERTY_OFF
    }

    pub(super) fn has_too_many_parameters(&self, ast: &Ast, node: NodeId) -> bool {
        count_parameters(ast, node) >= self.class_signature_wrapping_minimum_parameters
    }
}

fn count_parameters(ast: &Ast, node: NodeId) -> i32 {
    get_primary_constructor_parameter_list_or_null(ast, node)
        .map_or(0, |list| ast.children(list).filter(|&it| ast.element_type(it) == VALUE_PARAMETER).count() as i32)
}

pub(super) fn get_primary_constructor_parameter_list_or_null(ast: &Ast, node: NodeId) -> Option<NodeId> {
    ast.find_child_by_type(node, PRIMARY_CONSTRUCTOR).and_then(|it| ast.find_child_by_type(it, VALUE_PARAMETER_LIST))
}

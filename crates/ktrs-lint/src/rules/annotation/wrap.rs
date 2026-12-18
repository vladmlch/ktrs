//! `AnnotationRule.kt` from `visitAnnotationList` to `visitAnnotatedExpression`.

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{ANNOTATED_EXPRESSION, ANNOTATION_ENTRY, OPERATION_REFERENCE};

use super::{ANNOTATION_CONTAINER, AnnotationRule, FAILED_REQUIREMENT, entries};
use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::AstNodeExtension;
use crate::editorconfig::CodeStyleValue;
use crate::rule::Emit;

impl AnnotationRule {
    pub(super) fn visit_annotation_list(&self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        assert!(ANNOTATION_CONTAINER.contains(&ast.element_type(node)), "{FAILED_REQUIREMENT}");

        if self.should_wrap_annotations(ast, node) {
            self.wrap_annotation_entries(ast, node, emit);
            if ast.element_type(node) == ANNOTATED_EXPRESSION {
                visit_annotated_expression(ast, node, emit);
            }
        }
    }

    fn wrap_annotation_entries(&self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        assert!(ANNOTATION_CONTAINER.contains(&ast.element_type(node)), "{FAILED_REQUIREMENT}");
        let expected_indent = if ast.element_type(node) == ANNOTATED_EXPRESSION {
            self.indent_config.sibling_indent_of(ast, node)
        } else if self.has_annotation_before_constructor(ast, node) {
            self.indent_config.sibling_indent_of(ast, ast.parent(node).expect("NullPointerException: parent!!"))
        } else {
            self.indent_config.parent_indent_of(ast, node)
        };
        self.wrap_before_annotation_entries(ast, node, &expected_indent, emit);
        wrap_after_last_annotation_entry(ast, node, &expected_indent, emit);
    }

    /// 1.8 wraps the entries with a value argument list and those not preceded on their line by an entry without
    /// parameters; 2.0.0 the first entry, and all of them as soon as one has a value argument list to wrap.
    fn wrap_before_annotation_entries(&self, ast: &mut Ast, node: NodeId, expected_indent: &str, emit: &mut Emit<'_>) {
        assert!(ANNOTATION_CONTAINER.contains(&ast.element_type(node)), "{FAILED_REQUIREMENT}");
        let is_1_8 = self.ktlint_version.is_1_8();
        let wrap_all_entries = !is_1_8
            && ast
                .children(node)
                .filter(|&it| ast.element_type(it) == ANNOTATION_ENTRY)
                .any(|it| self.is_annotation_entry_with_value_argument_list_that_should_be_wrapped(ast, it));
        // A lazy walk of the live children, as upstream's `children.filter { }.forEachIndexed { }`.
        let mut index = 0;
        let mut child = ast.first_child_node(node);
        while let Some(annotation_entry) = child {
            let is_visited = ast.element_type(annotation_entry) == ANNOTATION_ENTRY
                && (!is_1_8
                    || self.is_annotation_entry_with_value_argument_list_that_should_be_wrapped(ast, annotation_entry)
                    || !self.is_preceded_by_other_annotation_entry_without_parameters_on_the_same_line(ast, annotation_entry));
            if is_visited {
                let prev_leaf = ast.prev_leaf(annotation_entry).filter(|_| is_1_8 || index == 0 || wrap_all_entries);
                // Allow in ktlint_official code style:
                //     class Foo(
                //         bar: Bar,
                //     ) : @Suppress("DEPRECATION")
                //         FooBar()
                let allowed = index == 0
                    && self.code_style == CodeStyleValue::KtlintOfficial
                    && entries::annotation_on_same_line_as_closing_parenthesis_of_class_parameter_list(ast, prev_leaf);
                if let Some(prev_leaf) = prev_leaf.filter(|&it| !allowed && !ast.is_white_space_with_newline(it)) {
                    emit(ast, ast.start_offset(prev_leaf), "Expected newline before annotation", true).if_autocorrect_allowed(|| {
                        // Let the indentation rule determine the exact indentation and only report and fix when the line needs
                        // to be wrapped
                        let text = ast.text(prev_leaf);
                        let before_last_newline = text.rfind('\n').map_or("", |i| &text[..i]);
                        ast.upsert_whitespace_before_me(prev_leaf, &format!("{before_last_newline}{expected_indent}"));
                    });
                }
                index += 1;
            }
            child = ast.next_sibling(annotation_entry);
        }
    }
}

fn wrap_after_last_annotation_entry(ast: &mut Ast, node: NodeId, expected_indent: &str, emit: &mut Emit<'_>) {
    assert!(ANNOTATION_CONTAINER.contains(&ast.element_type(node)), "{FAILED_REQUIREMENT}");
    if let Some(prev_leaf) = ast
        .children(node)
        .filter(|&it| ast.element_type(it) == ANNOTATION_ENTRY)
        .last()
        .map(|it| ast.last_child_leaf_or_self(it))
        .and_then(|it| ast.next_code_leaf(it))
        .and_then(|it| ast.prev_leaf(it))
        .filter(|&it| !ast.is_white_space_with_newline(it))
    {
        // Let the indentation rule determine the exact indentation and only report and fix when the line needs to be wrapped
        emit(ast, ast.start_offset(prev_leaf), "Expected newline after last annotation", true)
            .if_autocorrect_allowed(|| ast.upsert_whitespace_after_me(prev_leaf, expected_indent));
    }
}

fn visit_annotated_expression(ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
    assert!(ast.element_type(node) == ANNOTATED_EXPRESSION, "{FAILED_REQUIREMENT}");
    if let Some(leaf) = Some(node)
        .filter(|&it| ast.next_code_sibling(it).map(|s| ast.element_type(s)) != Some(OPERATION_REFERENCE))
        .map(|it| ast.last_child_leaf_or_self(it))
        .and_then(|it| ast.next_code_leaf(it))
        .and_then(|it| ast.prev_leaf(it))
        .filter(|&it| !ast.is_white_space_with_newline(it))
    {
        // Let the indentation rule determine the exact indentation and only report and fix when the line needs to be wrapped
        emit(ast, ast.start_offset(leaf), "Expected newline", true).if_autocorrect_allowed(|| {
            let indent = ast.indent(node);
            ast.upsert_whitespace_before_me(leaf, &indent);
        });
    }
}

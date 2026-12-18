//! `IndentationRule.kt` from `visitNode` to `isPartOfClassWithAMultilinePrimaryConstructor`, plus the file-level
//! `isDotQualifiedExpressionInArrayAccessCall`.

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{
    ANNOTATED_EXPRESSION, ARRAY_ACCESS_EXPRESSION, BINARY_EXPRESSION, BINARY_WITH_TYPE, CALL_EXPRESSION, CLASS, CLOSING_QUOTE, CONDITION,
    CONTEXT_PARAMETER_LIST, DELEGATED_SUPER_TYPE_ENTRY, DESTRUCTURING_DECLARATION, DOT_QUALIFIED_EXPRESSION, FOR, FUN, FUNCTION_LITERAL,
    IDENTIFIER, IF, IS_EXPRESSION, LBRACE, LBRACKET, LITERAL_STRING_TEMPLATE_ENTRY, LONG_STRING_TEMPLATE_ENTRY, LPAR, NULLABLE_TYPE,
    OBJECT_DECLARATION, PARENTHESIZED, POSTFIX_EXPRESSION, PREFIX_EXPRESSION, PRIMARY_CONSTRUCTOR, PROPERTY, PROPERTY_ACCESSOR,
    SECONDARY_CONSTRUCTOR, STRING_TEMPLATE, SUPER_TYPE_LIST, TRY, TYPE_ARGUMENT_LIST, TYPE_CONSTRAINT_LIST, TYPE_PARAMETER_LIST,
    TYPE_REFERENCE, USER_TYPE, VALUE_ARGUMENT, VALUE_ARGUMENT_LIST, VALUE_PARAMETER, VALUE_PARAMETER_LIST, WHEN, WHEN_ENTRY, WHERE_KEYWORD,
    WHILE,
};

use super::new_line::{is_elvis_operator, is_preceded_by_comment};
use super::{Args, CHAINABLE_EXPRESSION, IndentationRule};
use crate::ast_node_extension::AstNodeExtension;
use crate::element_type::{KDOC, TYPEALIAS};
use crate::rule::Emit;

impl IndentationRule {
    pub(super) fn visit_node(&mut self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        let element_type = ast.element_type(node);
        let parent_type = || ast.parent(node).map(|it| ast.element_type(it));
        let next_code_sibling_type = || ast.next_code_sibling(node).map(|it| ast.element_type(it));
        let ast_ref: &Ast = ast;
        if ast.is_white_space_with_newline(node) {
            self.visit_new_line_indentation(ast, node, emit);
        } else if matches!(element_type, CONTEXT_PARAMETER_LIST | LONG_STRING_TEMPLATE_ENTRY | STRING_TEMPLATE | VALUE_ARGUMENT_LIST) {
            self.start_indent_context(ast_ref, node, Args::default().last_child_indent(""));
        } else if (element_type == SUPER_TYPE_LIST && !is_preceded_by_comment(ast_ref, node))
            || (ast.is_part_of_comment(node) && next_code_sibling_type() == Some(SUPER_TYPE_LIST))
        {
            self.visit_super_type_list(ast_ref, node);
        } else if element_type == VALUE_ARGUMENT {
            self.visit_value_argument(ast_ref, node);
        } else if element_type == SECONDARY_CONSTRUCTOR {
            self.visit_secondary_constructor(ast_ref, node);
        } else if element_type == PARENTHESIZED {
            self.visit_parenthesized(ast_ref, node);
        } else if matches!(element_type, TYPE_ARGUMENT_LIST | TYPE_PARAMETER_LIST) {
            self.visit_type_list(ast_ref, node);
        } else if matches!(element_type, BINARY_WITH_TYPE | USER_TYPE) {
            self.start_indent_context(ast_ref, node, Args::default());
        } else if matches!(element_type, IS_EXPRESSION | PREFIX_EXPRESSION | POSTFIX_EXPRESSION) {
            self.start_indent_context(ast_ref, node, Args::default());
        } else if matches!(element_type, DELEGATED_SUPER_TYPE_ENTRY | ANNOTATED_EXPRESSION | TYPE_REFERENCE) {
            self.start_indent_context(ast_ref, node, Args::default().child_indent(""));
        } else if element_type == IF {
            self.visit_if(ast_ref, node);
        } else if element_type == LBRACE {
            self.visit_lbrace(ast_ref, node);
        } else if element_type == VALUE_PARAMETER_LIST && parent_type() != Some(FUNCTION_LITERAL) {
            self.start_indent_context(ast_ref, node, Args::default().last_child_indent(""));
        } else if element_type == LPAR && next_code_sibling_type() == Some(CONDITION) {
            self.visit_lpar_before_condition(ast_ref, node);
        } else if element_type == VALUE_PARAMETER {
            self.visit_value_parameter(ast_ref, node);
        } else if element_type == FUN {
            self.visit_fun(ast_ref, node);
        } else if element_type == CLASS {
            self.visit_class(ast_ref, node);
        } else if element_type == OBJECT_DECLARATION {
            self.visit_object_declaration(ast_ref, node);
        } else if element_type == BINARY_EXPRESSION {
            self.visit_binary_expression(ast_ref, node);
        } else if CHAINABLE_EXPRESSION.contains(&element_type) {
            self.visit_chainable_expression(ast_ref, node);
        } else if element_type == IDENTIFIER && parent_type() == Some(PROPERTY) {
            self.visit_identifier_in_property(ast_ref, node);
        } else if element_type == LITERAL_STRING_TEMPLATE_ENTRY && next_code_sibling_type() == Some(CLOSING_QUOTE) {
            self.visit_white_space_before_closing_quote(ast, node, emit);
        } else if element_type == WHEN {
            self.visit_when(ast_ref, node);
        } else if element_type == WHEN_ENTRY {
            self.visit_when_entry(ast_ref, node);
        } else if element_type == WHERE_KEYWORD && next_code_sibling_type() == Some(TYPE_CONSTRAINT_LIST) {
            self.visit_where_keyword_before_type_constraint_list(ast_ref, node);
        } else if element_type == KDOC {
            self.visit_kdoc(ast_ref, node);
        } else if matches!(element_type, PROPERTY_ACCESSOR | TYPEALIAS) {
            self.visit_property_accessor(ast_ref, node);
        } else if matches!(element_type, FOR | WHILE) {
            self.visit_conditional_loop(ast_ref, node);
        } else if element_type == LBRACKET {
            self.visit_l_bracket(ast_ref, node);
        } else if element_type == NULLABLE_TYPE {
            self.visit_nullable_type(ast_ref, node);
        } else if element_type == DESTRUCTURING_DECLARATION {
            self.visit_destructuring_declaration(ast_ref, node);
        } else if element_type == TRY {
            self.visit_try_catch_finally(ast_ref, node);
        }
    }

    fn visit_super_type_list(&mut self, ast: &Ast, node: NodeId) {
        if self.is_official() {
            let super_type_list =
                if ast.is_part_of_comment(node) { ast.next_code_leaf(node).expect("NullPointerException: nextCodeLeaf!!") } else { node };
            if is_part_of_class_with_a_multiline_primary_constructor(ast, super_type_list) {
                // Contrary to the default IntelliJ IDEA formatter, indent the super type call entry so that it looks better in case it
                // is followed by another super type:
                //      class Foo(
                //          val bar1: Bar,
                //          val bar2: Bar,
                //      ) : FooBar(
                //              bar1,
                //              bar2
                //          ),
                //          BarFoo,
                self.start_indent_context(ast, node, Args::default().activated());
            }
        }
    }

    fn visit_parenthesized(&mut self, ast: &Ast, node: NodeId) {
        if self.is_official() {
            // Contrary to the IntelliJ IDEA default formatter, do not indent the closing RPAR
            self.start_indent_context(ast, node, Args::default().last_child_indent(""));
        } else if ast.parent(node).and_then(|it| ast.parent(it)).map(|it| ast.element_type(it)) != Some(IF) {
            self.start_indent_context(ast, node, Args::default());
        }
    }

    fn visit_type_list(&mut self, ast: &Ast, node: NodeId) {
        if self.is_official() {
            // Contrary to the IntelliJ IDEA default formatter, do not indent the closing angle bracket
            self.start_indent_context(ast, node, Args::default().last_child_indent(""));
        } else {
            self.start_indent_context(ast, node, Args::default());
        }
    }

    fn visit_chainable_expression(&mut self, ast: &Ast, node: NodeId) {
        if self.is_official() && is_dot_qualified_expression_in_array_access_call(ast, node) {
            // Issue 1540: Deviate and fix from incorrect formatting in IntelliJ IDEA formatting and produce following:
            // val fooBar2 = foo
            //    .bar[0] {
            //        "foobar"
            //    }
            let parent = ast.parent(node).expect("NullPointerException: parent!!");
            let grand_parent = ast.parent(parent).expect("NullPointerException: parent!!.parent!!");
            self.start_indent_context(ast, parent, Args::default().to(ast.last_child_leaf_or_self(grand_parent)));
        } else if is_elvis_operator(ast, ast.prev_code_sibling(node)) {
            self.start_indent_context(ast, node, Args::default());
        } else if ast.parent(node).is_some_and(|it| CHAINABLE_EXPRESSION.contains(&ast.element_type(it))) {
            // Multiple dot qualified expressions and/or safe expression on the same line should not increase the indent level
        } else {
            self.start_indent_context(ast, node, Args::default());
        }
    }
}

fn is_part_of_class_with_a_multiline_primary_constructor(ast: &Ast, node: NodeId) -> bool {
    ast.parent(node)
        .filter(|&it| ast.element_type(it) == CLASS)
        .and_then(|it| ast.find_child_by_type(it, PRIMARY_CONSTRUCTOR))
        .is_some_and(|it| ast.text_contains(it, '\n'))
}

fn is_dot_qualified_expression_in_array_access_call(ast: &Ast, node: NodeId) -> bool {
    let parent = ast.parent(node);
    ast.element_type(node) == DOT_QUALIFIED_EXPRESSION
        && parent.map(|it| ast.element_type(it)) == Some(ARRAY_ACCESS_EXPRESSION)
        && parent.and_then(|it| ast.parent(it)).map(|it| ast.element_type(it)) == Some(CALL_EXPRESSION)
}

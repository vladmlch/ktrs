//! Port of ktlint-ruleset-standard `StringTemplateIndentRule.kt` (2.0.0): this file up to `getNonBlankLines`,
//! `lines.rs` the mixed-indentation check, `indent.rs` from `visitStringTemplate` to the end; `ktlint_1_8.rs` is the
//! rule as 1.8 mode runs it.

mod indent;
mod ktlint_1_8;
mod lines;

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{
    BINARY_EXPRESSION, CALL_EXPRESSION, CLOSING_QUOTE, COMMA, DOT_QUALIFIED_EXPRESSION, EQ, ESCAPE_STRING_TEMPLATE_ENTRY, FUN,
    LITERAL_STRING_TEMPLATE_ENTRY, LONG_STRING_TEMPLATE_ENTRY, OPEN_QUOTE, OPERATION_REFERENCE, REFERENCE_EXPRESSION, RETURN_KEYWORD, RPAR,
    SHORT_STRING_TEMPLATE_ENTRY, STRING_TEMPLATE,
};

use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::AstNodeExtension;
use crate::editorconfig::{INDENT_SIZE_PROPERTY, INDENT_STYLE_PROPERTY, KtlintVersion, PropertyRef};
use crate::indent_config::IndentConfig;
use crate::rule::{About, EditorConfig, Emit, IndentStyle, RuleId, RuleV2, TokenSet, VisitorModifier};
use crate::rules::STANDARD_RULE_ABOUT;

use indent::{contains_literal_string_template_entry_with_newline, is_followed_by_trim_indent};
use lines::is_part_of_string_template_containing_mixed_indentation_characters;

const RAW_STRING_LITERAL_QUOTES: &str = "\"\"\"";
/// `STRING_TEMPLATE` for 1.8 mode; 2.0.0 acts on the children of a string template and on `trimIndent`.
const VISITED_TYPES: TokenSet = TokenSet::create(&[
    STRING_TEMPLATE,
    OPEN_QUOTE,
    CLOSING_QUOTE,
    LITERAL_STRING_TEMPLATE_ENTRY,
    SHORT_STRING_TEMPLATE_ENTRY,
    LONG_STRING_TEMPLATE_ENTRY,
    ESCAPE_STRING_TEMPLATE_ENTRY,
    REFERENCE_EXPRESSION,
]);

/// The `lateinit` properties are `None` until `beforeFirstNode` sets them (it skips them when indenting is disabled).
pub struct StringTemplateIndentRule {
    indent_config: IndentConfig,
    next_indent: Option<String>,
    wrong_indent_char: Option<&'static str>,
    wrong_indent_description: Option<&'static str>,
    ktlint_version: KtlintVersion,
}

impl StringTemplateIndentRule {
    pub fn new() -> StringTemplateIndentRule {
        StringTemplateIndentRule {
            indent_config: IndentConfig::default_indent_config(),
            next_indent: None,
            wrong_indent_char: None,
            wrong_indent_description: None,
            ktlint_version: KtlintVersion::default(),
        }
    }

    fn next_indent(&self) -> &str {
        self.next_indent.as_deref().expect("UninitializedPropertyAccessException: lateinit property nextIndent has not been initialized")
    }

    fn wrong_indent_char(&self) -> &'static str {
        self.wrong_indent_char
            .expect("UninitializedPropertyAccessException: lateinit property wrongIndentChar has not been initialized")
    }

    fn wrong_indent_description(&self) -> &'static str {
        self.wrong_indent_description
            .expect("UninitializedPropertyAccessException: lateinit property wrongIndentDescription has not been initialized")
    }
}

impl Default for StringTemplateIndentRule {
    fn default() -> Self {
        Self::new()
    }
}

impl RuleV2 for StringTemplateIndentRule {
    fn rule_id(&self) -> RuleId {
        RuleId("standard:string-template-indent")
    }

    fn visitor_modifiers(&self) -> &'static [VisitorModifier] {
        const MODIFIERS: &[VisitorModifier] = &[VisitorModifier::run_after_loaded_and_enabled("standard:indent")];
        MODIFIERS
    }

    fn visited_types(&self) -> Option<TokenSet> {
        Some(VISITED_TYPES)
    }

    fn about(&self) -> About {
        STANDARD_RULE_ABOUT
    }

    fn uses_editor_config_properties(&self) -> Vec<PropertyRef> {
        vec![PropertyRef::from(&*INDENT_SIZE_PROPERTY), PropertyRef::from(&*INDENT_STYLE_PROPERTY)]
    }

    fn is_official_code_style(&self) -> bool {
        true
    }

    fn before_first_node(&mut self, editor_config: &EditorConfig) {
        self.ktlint_version = KtlintVersion::of(editor_config);
        self.indent_config = IndentConfig::new(editor_config.get(&INDENT_STYLE_PROPERTY), editor_config.get(&INDENT_SIZE_PROPERTY));
        if self.indent_config.disabled() {
            return;
        }

        self.next_indent = Some(self.indent_config.indent.clone());
        match self.indent_config.indent_style {
            IndentStyle::Space => {
                self.wrong_indent_char = Some("\t");
                self.wrong_indent_description = Some("tab");
            }
            IndentStyle::Tab => {
                self.wrong_indent_char = Some(" ");
                self.wrong_indent_description = Some("space");
            }
        }
    }

    fn before_visit_child_nodes(&mut self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        if self.ktlint_version.is_1_8() {
            return self.before_visit_child_nodes_1_8(ast, node, emit);
        }
        if is_multiline_string_template_followed_by_trim_indent(ast, node) {
            let string_template_contains_mixed_indentation_characters =
                is_part_of_string_template_containing_mixed_indentation_characters(ast, node);
            let new_indent = self.string_template_indent(ast, node);
            if ast.element_type(node) == OPEN_QUOTE {
                self.visit_opening_quote(ast, node, emit);
                if !string_template_contains_mixed_indentation_characters {
                    self.check_and_fix_new_line_after_opening_quotes(ast, node, &new_indent, emit);
                }
            } else if ast.next_sibling(node).map(|it| ast.element_type(it)) == Some(CLOSING_QUOTE) {
                if !string_template_contains_mixed_indentation_characters {
                    self.check_and_fix_new_line_before_closing_quotes(ast, node, emit);
                }
            } else if let Some(string_template) = ast.parent(node) {
                assert!(ast.element_type(string_template) == STRING_TEMPLATE, "IllegalArgumentException: Failed requirement.");
                if string_template_contains_mixed_indentation_characters {
                    // It can not be determined with certainty how mixed indentation characters should be interpreted. The trimIndent
                    // function handles tabs and spaces equally (one tabs equals one space) while the user might expect that the tab
                    // size in the indentation is more than one space.
                    emit(
                        ast,
                        ast.start_offset(string_template),
                        "Indentation of multiline raw string literal should not contain both tab(s) and space(s)",
                        false,
                    );
                } else {
                    self.visit_string_template(ast, string_template, &new_indent, false, emit);
                }
            }
        }
        if is_trim_indent_after_multiline_string_template(ast, node) {
            self.visit_trim_indent_after_multiline_string_literal(ast, node, emit);
        }
    }
}

fn is_multiline_string_template_followed_by_trim_indent(ast: &Ast, this: NodeId) -> bool {
    Some(this)
        // A multi-dollar interpolation prefix precedes the opening quotes and must not normalize the margin first.
        .filter(|&it| {
            ast.element_type(it) == OPEN_QUOTE || ast.prev_sibling_matching(it, |s| ast.element_type(s) == OPEN_QUOTE).is_some()
        })
        .and_then(|it| ast.parent(it))
        .filter(|&it| ast.element_type(it) == STRING_TEMPLATE)
        .is_some_and(|it| contains_literal_string_template_entry_with_newline(ast, it) && is_followed_by_trim_indent(ast, it))
}

impl StringTemplateIndentRule {
    fn visit_opening_quote(&self, ast: &mut Ast, this: NodeId, emit: &mut Emit<'_>) {
        assert!(ast.element_type(this) == OPEN_QUOTE, "IllegalArgumentException: Failed requirement.");
        let string_template = ast.parent(this).expect("NullPointerException: parent!!");
        if !is_preceded_by_whitespace_with_newline(ast, string_template)
            && !is_preceded_by_return_keyword(ast, string_template)
            && !is_function_body_expression_on_same_line(ast, string_template)
        {
            emit(ast, ast.start_offset(this), "Expected newline before multiline string template", true).if_autocorrect_allowed(|| {
                let indent = self.indent_config.child_indent_of(ast, ast.parent(string_template).expect("NullPointerException: parent!!"));
                ast.upsert_whitespace_before_me(string_template, &indent);
            });
        }
    }
}

fn is_trim_indent_after_multiline_string_template(ast: &Ast, node: NodeId) -> bool {
    Some(node)
        .filter(|&it| ast.element_type(it) == REFERENCE_EXPRESSION && ast.text_matches(it, "trimIndent"))
        .and_then(|it| ast.parent(it))
        .and_then(|it| ast.prev_sibling_matching(it, |s| ast.element_type(s) == STRING_TEMPLATE))
        .is_some_and(|it| contains_literal_string_template_entry_with_newline(ast, it))
}

impl StringTemplateIndentRule {
    fn visit_trim_indent_after_multiline_string_literal(&self, ast: &mut Ast, this: NodeId, emit: &mut Emit<'_>) {
        assert!(ast.element_type(this) == REFERENCE_EXPRESSION, "IllegalArgumentException: Failed requirement.");
        if let Some(next_leaf) = ast
            .parent(this)
            .filter(|&it| ast.element_type(it) == CALL_EXPRESSION)
            .map(|it| ast.last_child_leaf_or_self(it))
            .and_then(|it| ast.next_leaf(it))
            .filter(|&it| !ast.is_white_space_with_newline(it))
            .filter(|&it| ast.element_type(it) != COMMA)
            .filter(|&it| ast.parent(it).map(|p| ast.element_type(p)) != Some(DOT_QUALIFIED_EXPRESSION))
            .filter(|&it| {
                !(ast.parent(it).map(|p| ast.element_type(p)) == Some(BINARY_EXPRESSION)
                    && ast.next_sibling(it).map(|s| ast.element_type(s)) == Some(OPERATION_REFERENCE))
            })
        {
            let message = "Expected newline after 'trimIndent' in a multiline string template";
            emit(ast, ast.start_offset(next_leaf), message, true).if_autocorrect_allowed(|| {
                let indent = self.indent_config.parent_indent_of(ast, next_leaf);
                ast.upsert_whitespace_before_me(next_leaf, &indent);
            });
        }
    }
}

fn is_preceded_by_whitespace_with_newline(ast: &Ast, this: NodeId) -> bool {
    ast.is_white_space_with_newline(ast.prev_leaf(this))
}

// Allow below as otherwise it results in compilation failure:
//   return """
//       some string
//       """
fn is_preceded_by_return_keyword(ast: &Ast, this: NodeId) -> bool {
    ast.prev_code_leaf(this).map(|it| ast.element_type(it)) == Some(RETURN_KEYWORD)
}

fn is_function_body_expression_on_same_line(ast: &Ast, this: NodeId) -> bool {
    ast.prev_code_leaf(this)
        .filter(|&it| ast.element_type(it) == EQ)
        .and_then(|it| closing_parenthesis_of_function_or_null(ast, it))
        .and_then(|it| ast.prev_leaf(it))
        .is_some_and(|it| ast.is_white_space_with_newline(it))
}

fn closing_parenthesis_of_function_or_null(ast: &Ast, this: NodeId) -> Option<NodeId> {
    Some(this)
        .filter(|&it| ast.parent(it).map(|p| ast.element_type(p)) == Some(FUN))
        .and_then(|it| ast.prev_code_leaf(it))
        .filter(|&it| ast.element_type(it) == RPAR)
}

impl StringTemplateIndentRule {
    // When executing this rule, the indentation rule may not have run yet. The functionality to determine the correct indentation level
    // is out of scope of this rule as it is owned by the indentation rule. Therefore, the indentation of the line at which the
    // string template is found, is assumed to be correct and is used to indent all lines of the string template. The indent will be
    // fixed once the indent rule is run as well.
    fn string_template_indent(&self, ast: &Ast, this: NodeId) -> String {
        let parent = ast.parent(this).expect("NullPointerException: parent!!");
        assert!(ast.element_type(parent) == STRING_TEMPLATE, "IllegalArgumentException: Failed requirement.");
        let first_white_space_leaf_on_same_line = ast.prev_leaf_matching(parent, |it| ast.is_white_space_with_newline(it));
        if ast.prev_leaf(parent) == first_white_space_leaf_on_same_line {
            // The string template already is on a separate new line. Keep the current indent.
            get_text_after_last_newline(ast, first_white_space_leaf_on_same_line)
        } else {
            // String template is forced to a new line. So indent must be increased
            get_text_after_last_newline(ast, first_white_space_leaf_on_same_line) + self.next_indent()
        }
    }
}

fn get_text_after_last_newline(ast: &Ast, this: Option<NodeId>) -> String {
    this.map(|it| {
        let text = ast.text(it);
        text.rsplit('\n').next().unwrap_or("").to_owned()
    })
    .unwrap_or_default()
}


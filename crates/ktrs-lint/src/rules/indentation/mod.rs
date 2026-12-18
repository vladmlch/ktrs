//! Port of ktlint-ruleset-standard `IndentationRule.kt` (2.0.0), split in upstream order: this file (the rule, its
//! `IndentContext` and companion, `beforeVisitChildNodes`), `visit_node.rs` (`visitNode` ..
//! `isPartOfClassWithAMultilinePrimaryConstructor`), `visit_declarations.rs` (`visitValueArgument` ..
//! `visitObjectDeclaration`), `visit_expressions.rs` (`visitBinaryExpression` .. `visitTryCatchFinally`),
//! `context.rs` (`skipLeadingWhitespaceCommentsAndAnnotations` .. `afterLastNode`), `new_line.rs`
//! (`visitNewLineIndentation` .. `isPrecededByComment`) and `string_template_indenter.rs`. Trace logging is dropped.
//! `ktlint_1_8.rs` holds the bodies 1.8 mode keeps (research/26-ktlint-18-mode.md).

mod context;
mod ktlint_1_8;
mod new_line;
mod string_template_indenter;
mod visit_declarations;
mod visit_expressions;
mod visit_node;

use std::sync::{Arc, LazyLock};

use ktrs_ast::{Ast, NodeId};
use ktrs_editorconfig::PropertyType;
use ktrs_editorconfig::property_type::boolean_value_parser;
use ktrs_syntax::SyntaxKind::{self, DOT_QUALIFIED_EXPRESSION, SAFE_ACCESS_EXPRESSION};

use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::AstNodeExtension;
use crate::editorconfig::{
    CODE_STYLE_PROPERTY, CodeStyleValue, EditorConfigProperty, INDENT_SIZE_PROPERTY, INDENT_STYLE_PROPERTY, KtlintVersion, PropertyRef,
};
use crate::indent_config::IndentConfig;
use crate::rule::{About, EditorConfig, Emit, RuleId, RuleV2, TraversalState, VisitorModifier};
use crate::rules::STANDARD_RULE_ABOUT;

use string_template_indenter::StringTemplateIndenter;

const RAW_STRING_LITERAL_QUOTES: &str = "\"\"\"";
const KDOC_CONTINUATION_INDENT: &str = " ";
const TYPE_CONSTRAINT_CONTINUATION_INDENT: &str = "      "; // Length of keyword "where" plus separating space
const CHAINABLE_EXPRESSION: [SyntaxKind; 2] = [DOT_QUALIFIED_EXPRESSION, SAFE_ACCESS_EXPRESSION];

static INDENT_WHEN_ARROW_ON_NEW_LINE_TYPE: PropertyType<bool> = PropertyType {
    name: "ij_kotlin_indent_before_arrow_on_new_line",
    description: "Indent the arrow in a when-entry if the arrow starts on a new line.",
    parser: boolean_value_parser,
    possible_values: &["true", "false"],
    lower_casing: true,
};

// Up until (and including) IntelliJ IDEA version `2024.1.6` the arrow on a newline was not indented. In version `2024.2`
// the default behavior was changed to true. Disable by default to keep backward compatibility with older ktlint and IDEA
// versions.
pub static INDENT_WHEN_ARROW_ON_NEW_LINE: LazyLock<EditorConfigProperty<bool>> =
    LazyLock::new(|| EditorConfigProperty::new(&INDENT_WHEN_ARROW_ON_NEW_LINE_TYPE, false));

static INDENT_EXPLICIT_CONSTRUCTOR_PROPERTY_TYPE: PropertyType<bool> = PropertyType {
    name: "ktlint_indent_explicit_constructor",
    description: "Indent an explicit constructor of a class. As side effect the entire class body will also be indented.",
    parser: boolean_value_parser,
    possible_values: &["true", "false"],
    lower_casing: true,
};

pub static INDENT_EXPLICIT_CONSTRUCTOR_PROPERTY: LazyLock<EditorConfigProperty<bool>> = LazyLock::new(|| EditorConfigProperty {
    android_studio_code_style_default_value: false,
    intellij_idea_code_style_default_value: false,
    ktlint_official_code_style_default_value: true,
    ..EditorConfigProperty::new(&INDENT_EXPLICIT_CONSTRUCTOR_PROPERTY_TYPE, true)
});

pub struct IndentationRule {
    code_style: CodeStyleValue,
    indent_config: IndentConfig,
    cached_indent: Arc<str>,
    indent_when_arrow_on_new_line: bool,
    ident_explicit_constructor: bool,
    indent_context_stack: Vec<IndentContext>,
    string_template_indenter: Option<StringTemplateIndenter>,
    traversal: TraversalState,
    ktlint_version: KtlintVersion,
}

impl IndentationRule {
    pub fn new() -> IndentationRule {
        IndentationRule {
            code_style: CODE_STYLE_PROPERTY.default_value,
            indent_config: IndentConfig::default_indent_config(),
            cached_indent: Arc::from(""),
            indent_when_arrow_on_new_line: INDENT_WHEN_ARROW_ON_NEW_LINE.default_value,
            ident_explicit_constructor: INDENT_EXPLICIT_CONSTRUCTOR_PROPERTY.default_value,
            indent_context_stack: Vec::new(),
            string_template_indenter: None,
            traversal: TraversalState::default(),
            ktlint_version: KtlintVersion::default(),
        }
    }

    fn is_official(&self) -> bool {
        self.code_style == CodeStyleValue::KtlintOfficial
    }
}

impl Default for IndentationRule {
    fn default() -> Self {
        Self::new()
    }
}

impl RuleV2 for IndentationRule {
    fn rule_id(&self) -> RuleId {
        RuleId("standard:indent")
    }

    fn visitor_modifiers(&self) -> &'static [VisitorModifier] {
        const MODIFIERS: &[VisitorModifier] = &[
            VisitorModifier::RunAsLateAsPossible,
            VisitorModifier::run_after("standard:class-signature"),
            VisitorModifier::run_after("standard:function-signature"),
            VisitorModifier::run_after("standard:trailing-comma-on-call-site"),
            VisitorModifier::run_after("standard:trailing-comma-on-declaration-site"),
        ];
        MODIFIERS
    }

    fn about(&self) -> About {
        STANDARD_RULE_ABOUT
    }

    // gotcha: not version-aware, so 1.8 mode also lists `ktlint_indent_explicit_constructor` (ignored there)
    fn uses_editor_config_properties(&self) -> Vec<PropertyRef> {
        vec![
            PropertyRef::from(&*CODE_STYLE_PROPERTY),
            PropertyRef::from(&*INDENT_SIZE_PROPERTY),
            PropertyRef::from(&*INDENT_STYLE_PROPERTY),
            PropertyRef::from(&*INDENT_WHEN_ARROW_ON_NEW_LINE),
            PropertyRef::from(&*INDENT_EXPLICIT_CONSTRUCTOR_PROPERTY),
        ]
    }

    fn traversal_state(&self) -> Option<TraversalState> {
        Some(self.traversal)
    }

    fn before_first_node(&mut self, editor_config: &EditorConfig) {
        self.code_style = editor_config.get(&CODE_STYLE_PROPERTY);
        self.indent_config = IndentConfig::new(editor_config.get(&INDENT_STYLE_PROPERTY), editor_config.get(&INDENT_SIZE_PROPERTY));
        self.cached_indent = Arc::from(self.indent_config.indent.as_str());
        if self.indent_config.disabled() {
            self.traversal.stop_traversal_of_ast();
        }
        self.indent_when_arrow_on_new_line = editor_config.get(&INDENT_WHEN_ARROW_ON_NEW_LINE);
        self.ktlint_version = KtlintVersion::of(editor_config);
        // 1.8 has no `ktlint_indent_explicit_constructor` (#3392): ktlint_official indents, the others do not
        self.ident_explicit_constructor =
            if self.ktlint_version.is_1_8() { self.is_official() } else { editor_config.get(&INDENT_EXPLICIT_CONSTRUCTOR_PROPERTY) };
    }

    fn before_visit_child_nodes(&mut self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        if ast.is_root(node) {
            // File should not start with a whitespace
            if let Some(whitespace_without_newline) = ast.next_leaf(node).filter(|&it| ast.is_white_space_without_newline(it)) {
                emit(ast, ast.start_offset(node), "Unexpected indentation", true).if_autocorrect_allowed(|| ast.remove(whitespace_without_newline));
            }
            let to_ast_node = ast.last_child_leaf_or_self(node);
            self.indent_context_stack.push(IndentContext {
                from_ast_node: node,
                to_ast_node,
                node_indent: Arc::from(""),
                first_child_indent: Arc::from(""),
                child_indent: Arc::from(""),
                last_child_indent: Arc::from(""),
                activated: true,
                node_types: IndentContext::node_types(ast, node, to_ast_node),
            });
        }

        self.visit_node(ast, node, emit);
    }

    fn after_visit_child_nodes(&mut self, ast: &mut Ast, node: NodeId, _emit: &mut Emit<'_>) {
        self.after_visit_child_nodes_impl(ast, node);
    }

    fn visits_after_child_nodes(&self) -> bool {
        true
    }

    fn after_last_node(&mut self) {
        self.after_last_node_impl();
    }
}

/// `IndentContext`.
#[derive(Clone, Debug)]
struct IndentContext {
    /// The node on which the indent context starts.
    from_ast_node: NodeId,
    /// The node at which the indent context ends.
    to_ast_node: NodeId,
    /// Cumulative indentation for the node.
    node_indent: Arc<str>,
    /// Additional indentation for the first child node.
    first_child_indent: Arc<str>,
    /// Additional indentation for child nodes.
    child_indent: Arc<str>,
    /// Additional indentation for the last child node.
    last_child_indent: Arc<str>,
    /// True when the indentation level of this context is activated
    activated: bool,
    /// (element type, is leaf) of `from_ast_node` and `to_ast_node`: `afterLastNode`'s exception prints them via
    /// `ASTNode.toString()` but gets no arena.
    node_types: [(SyntaxKind, bool); 2],
}

/// The data class's `toString()`, for the `Stack should be empty` exception.
impl std::fmt::Display for IndentContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [from, to] = self.node_types.map(|(kind, is_leaf)| ktrs_ast::psi::element_to_string(kind, is_leaf));
        write!(
            f,
            "IndentContext(fromASTNode={from}, toASTNode={to}, nodeIndent={}, firstChildIndent={}, childIndent={}, \
             lastChildIndent={}, activated={})",
            self.node_indent, self.first_child_indent, self.child_indent, self.last_child_indent, self.activated
        )
    }
}

impl IndentContext {
    fn node_types(ast: &Ast, from_ast_node: NodeId, to_ast_node: NodeId) -> [(SyntaxKind, bool); 2] {
        [from_ast_node, to_ast_node].map(|it| (ast.element_type(it), ast.is_leaf_element(it)))
    }

    #[allow(dead_code)]
    fn indent(&self) -> String {
        if self.activated { format!("{}{}", self.node_indent, self.child_indent) } else { self.node_indent.to_string() }
    }

    pub(crate) fn indent_arc(&self) -> Arc<str> {
        if self.activated { format!("{}{}", self.node_indent, self.child_indent).into() } else { self.node_indent.clone() }
    }
}

/// What `startIndentContext` returns, as far as callers use it (`fromASTNode`, `prevCodeLeaf()`).
#[derive(Clone, Copy)]
struct StartedIndentContext {
    from_ast_node: NodeId,
}

impl StartedIndentContext {
    fn prev_code_leaf(self, ast: &Ast) -> NodeId {
        ast.prev_code_leaf(self.from_ast_node).expect("NullPointerException: fromASTNode.prevCodeLeaf!!")
    }
}

/// The named arguments of `startIndentContext`; `None` takes the upstream default.
#[derive(Default)]
struct Args {
    to_ast_node: Option<NodeId>,
    node_indent: Option<Arc<str>>,
    child_indent: Option<Arc<str>>,
    first_child_indent: Option<Arc<str>>,
    last_child_indent: Option<Arc<str>>,
    activated: bool,
}

impl Args {
    fn to(mut self, to_ast_node: NodeId) -> Args {
        self.to_ast_node = Some(to_ast_node);
        self
    }

    fn node_indent(mut self, node_indent: impl Into<Arc<str>>) -> Args {
        self.node_indent = Some(node_indent.into());
        self
    }

    fn child_indent(mut self, child_indent: impl Into<Arc<str>>) -> Args {
        self.child_indent = Some(child_indent.into());
        self
    }

    fn first_child_indent(mut self, first_child_indent: impl Into<Arc<str>>) -> Args {
        self.first_child_indent = Some(first_child_indent.into());
        self
    }

    fn last_child_indent(mut self, last_child_indent: impl Into<Arc<str>>) -> Args {
        self.last_child_indent = Some(last_child_indent.into());
        self
    }

    fn activated(mut self) -> Args {
        self.activated = true;
        self
    }
}

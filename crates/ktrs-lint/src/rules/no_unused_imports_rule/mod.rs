//! Port of ktlint-ruleset-standard `NoUnusedImportsRule.kt`. Opt-in since 1.8 (`OnlyWhenEnabledInEditorconfig`), as an
//! import is occasionally falsely marked as unused (ktlint#3038); it ignores ktlint suppressions, so imports only
//! used in suppressed code are not reported. Split in upstream order: this file (up to `isUnusedImport`) and
//! `references.rs` (`ignoreProvideDelegate` to the end).
//!
//! 2.0.0 collects imports and references in one walk of the file when the FILE node is left, as other rules may
//! have refactored the code by then; 1.x collects them in `beforeVisitChildNodes` and reports a repeated import there.

mod references;

use std::collections::HashSet;

use ktrs_ast::psi::{self, ImportPath, KtImportDirective, KtPackageDirective};
use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{
    BY_KEYWORD, DOT_QUALIFIED_EXPRESSION, FILE, IDENTIFIER, IMPORT_DIRECTIVE, KDOC_MARKDOWN_LINK, OPERATION_REFERENCE,
    PACKAGE_DIRECTIVE, REFERENCE_EXPRESSION,
};

use self::references::{
    OPERATOR_SET, is_component_n, is_parent_dot_qualified_expression_or_null, remove_backticks_and_trim, remove_import_directive,
    skip_chars,
};
use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::AstNodeExtension;
use crate::editorconfig::{EditorConfig, KtlintVersion};
use crate::rule::{About, Emit, RuleId, RuleV2, TokenSet};
use crate::rules::STANDARD_RULE_ABOUT;
use crate::rules::internal::kotlin_string::{is_blank, remove_surrounding, substring_after, substring_before, substring_before_last};

/// What 1.x's `beforeVisitChildNodes` acts on (2.0.0 has no such hook).
const VISITED_TYPES: TokenSet = TokenSet::create(&[
    PACKAGE_DIRECTIVE,
    IMPORT_DIRECTIVE,
    DOT_QUALIFIED_EXPRESSION,
    KDOC_MARKDOWN_LINK,
    REFERENCE_EXPRESSION,
    OPERATION_REFERENCE,
    BY_KEYWORD,
]);

pub struct NoUnusedImportsRule {
    /// The set of `Reference(text, inDotQualifiedExpression)`, split by the flag: `[false]`, `[true]`.
    r#ref: [HashSet<String>; 2],
    /// A `LinkedHashSet`: its order is the emit order.
    parent_expressions: Vec<String>,
    /// A `LinkedHashMap`.
    imports: Vec<(ImportPath, NodeId)>,
    /// `importPath.pathStr.removeBackticksAndTrim()` of each of `imports`, rendered once.
    import_paths: Vec<String>,
    duplicate_imports: Vec<NodeId>,
    package_name: String,
    found_by_keyword: bool,
    ktlint_version: KtlintVersion,
}

impl NoUnusedImportsRule {
    pub fn new() -> NoUnusedImportsRule {
        NoUnusedImportsRule {
            r#ref: [HashSet::from(["*".to_owned()]), HashSet::new()],
            parent_expressions: Vec::new(),
            imports: Vec::new(),
            import_paths: Vec::new(),
            duplicate_imports: Vec::new(),
            package_name: String::new(),
            found_by_keyword: false,
            ktlint_version: KtlintVersion::default(),
        }
    }
}

impl Default for NoUnusedImportsRule {
    fn default() -> Self {
        Self::new()
    }
}

impl RuleV2 for NoUnusedImportsRule {
    fn rule_id(&self) -> RuleId {
        RuleId("standard:no-unused-imports")
    }

    fn visited_types(&self) -> Option<TokenSet> {
        Some(VISITED_TYPES)
    }

    fn visited_after_types(&self) -> Option<TokenSet> {
        Some(TokenSet::create(&[FILE]))
    }

    fn about(&self) -> About {
        STANDARD_RULE_ABOUT
    }

    fn is_only_when_enabled_in_editorconfig(&self) -> bool {
        true
    }

    fn ignores_ktlint_suppressions(&self) -> bool {
        true
    }

    fn before_first_node(&mut self, editor_config: &EditorConfig) {
        self.ktlint_version = KtlintVersion::of(editor_config);
    }

    fn before_visit_child_nodes(&mut self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        if !self.ktlint_version.is_1_x() {
            return;
        }
        self.find_import_or_reference_or_parent_expression(ast, node);
        // Emit directly when same import occurs more than once
        if self.duplicate_imports.pop().is_some() {
            emit(ast, ast.start_offset(node), "Unused import", true).if_autocorrect_allowed(|| psi::delete(ast, node));
        }
    }

    fn visits_after_child_nodes(&self) -> bool {
        true
    }

    fn after_visit_child_nodes(&mut self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        if ast.element_type(node) == FILE {
            if !self.ktlint_version.is_1_x() {
                self.find_imports_and_references_and_parent_expressions(ast, node);
            }
            self.find_unused_imports(ast, emit);
        }
    }
}

impl NoUnusedImportsRule {
    /// Upstream recurses into `children`; this walks the same preorder without the call stack.
    fn find_imports_and_references_and_parent_expressions(&mut self, ast: &Ast, root: NodeId) {
        let mut current = Some(root);
        while let Some(node) = current {
            self.find_import_or_reference_or_parent_expression(ast, node);
            current = ast.first_child_node(node).or_else(|| {
                let mut up = node;
                loop {
                    if up == root {
                        return None;
                    }
                    if let Some(next_sibling) = ast.next_sibling(up) {
                        return Some(next_sibling);
                    }
                    up = ast.parent(up)?;
                }
            });
        }
    }

    /// The `when (elementType)` of `findImportsAndReferencesAndParentExpressions`, for one node.
    fn find_import_or_reference_or_parent_expression(&mut self, ast: &Ast, node: NodeId) {
        match ast.element_type(node) {
            PACKAGE_DIRECTIVE => {
                let package_directive = KtPackageDirective::of(ast, node);
                self.package_name = package_directive.qualified_name(ast);
            }

            IMPORT_DIRECTIVE => {
                let import_path = KtImportDirective::of(ast, node).import_path(ast).expect("NullPointerException: importPath");
                if self.imports.iter().any(|(it, _)| *it == import_path) {
                    self.duplicate_imports.push(node);
                } else {
                    self.import_paths.push(remove_backticks_and_trim(&import_path.path_str()).into_owned());
                    self.imports.push((import_path, node));
                }
            }

            DOT_QUALIFIED_EXPRESSION => {
                if self.is_expression_for_static_import_with_existing_parent_import(ast, node) {
                    let parent = substring_before_last(&ast.text(node), "(").to_owned();
                    if !self.parent_expressions.contains(&parent) {
                        self.parent_expressions.push(parent);
                    }
                }
            }

            KDOC_MARKDOWN_LINK => {
                let text = ast.text(node);
                let link_text = remove_backticks_and_trim(remove_surrounding(&text, "[", "]"));
                self.add_reference(substring_before(&link_text, "."), false);
                self.add_reference(link_text.rsplit('.').next().unwrap_or_default(), false);
            }

            REFERENCE_EXPRESSION | OPERATION_REFERENCE => {
                if !ast.is_part_of(node, IMPORT_DIRECTIVE) {
                    let identifier = if !ast.is_leaf_element(node) { ast.find_child_by_type(node, IDENTIFIER) } else { Some(node) };
                    if let Some(text) = identifier.map(|it| ast.leaf_text(it)).filter(|it| !is_blank(it)) {
                        self.add_reference(&remove_backticks_and_trim(text), is_parent_dot_qualified_expression_or_null(ast, node));
                    }
                }
            }

            BY_KEYWORD => {
                self.found_by_keyword = true;
            }

            _ => {}
        }
    }

    fn find_unused_imports(&mut self, ast: &mut Ast, emit: &mut Emit<'_>) {
        let ktlint_version = self.ktlint_version;
        let direct_calls: Vec<String> = self.r#ref[0].iter().cloned().collect();
        for parent in self.parent_expressions.clone() {
            let matching: Vec<(ImportPath, NodeId)> = self
                .imports
                .iter()
                .zip(&self.import_paths)
                .filter(|(_, import_path)| {
                    import_path.ends_with(&format!(".{parent}")) && !direct_calls.iter().any(|it| import_path.ends_with(&format!(".{it}")))
                })
                .map(|(import, _)| import.clone())
                .collect();
            for (import_path, import_node) in matching {
                emit(ast, ast.start_offset(import_node), "Unused import", true).if_autocorrect_allowed(|| {
                    // Keys are unique: a repeated import is never added.
                    if let Some(i) = self.imports.iter().position(|(p, n)| *p == import_path && *n == import_node) {
                        self.imports.remove(i);
                        self.import_paths.remove(i);
                    }
                    remove_import_directive(ast, import_node, ktlint_version);
                });
            }
        }

        // Index only the paths remaining after parent-import removals.
        let valid_paths: HashSet<&str> = self.import_paths.iter().map(String::as_str).collect();
        let referenced: HashSet<&str> = self.r#ref.iter().flatten().map(String::as_str).collect();
        for &(_, node) in &self.imports {
            self.visit_import(ast, node, &referenced, &valid_paths, emit);
        }
        for &it in &self.duplicate_imports {
            emit(ast, ast.start_offset(it), "Unused import", true).if_autocorrect_allowed(|| remove_import_directive(ast, it, ktlint_version));
        }
    }

    fn visit_import(&self, ast: &mut Ast, node: NodeId, referenced: &HashSet<&str>, valid_paths: &HashSet<&str>, emit: &mut Emit<'_>) {
        let import_directive = KtImportDirective::of(ast, node);
        if self.is_unaliased_import_from_same_package(ast, import_directive) {
            // Allow imports without alias for which the fully qualified path is equal to the package name
            // (ktlint#2821: marking an import from the same package led to compile failure).
        } else if self.is_unused_import(ast, import_directive, referenced, valid_paths) {
            emit(ast, ast.start_offset(node), "Unused import", true).if_autocorrect_allowed(|| {
                match ast.next_sibling(node) {
                    None => {
                        // Last import
                        let whitespace =
                            ast.next_leaf(ast.last_child_leaf_or_self(node)).filter(|&it| ast.is_white_space_with_newline(it));
                        if let Some(whitespace) = whitespace {
                            if ast.prev_leaf(node).is_none() {
                                // Also the first import, not preceded by any text: all whitespace until the next is redundant
                                ast.remove(whitespace);
                            } else {
                                let text = ast.text(whitespace);
                                let text_after_first_newline = substring_after(&text, "\n");
                                if !is_blank(text_after_first_newline) {
                                    ast.replace_text_with(whitespace, text_after_first_newline);
                                }
                            }
                        }
                    }
                    Some(next_sibling) => {
                        if ast.is_white_space_with_newline(next_sibling) {
                            ast.remove(next_sibling);
                        }
                    }
                }
                psi::delete(ast, import_directive.node());
            });
        }
    }

    fn is_unaliased_import_from_same_package(&self, ast: &Ast, import_directive: KtImportDirective) -> bool {
        let import_path = import_directive.import_path(ast).expect("NullPointerException: importPath").path_str();
        let import_path = remove_backticks_and_trim(&import_path);
        let package_name = &self.package_name;
        import_directive.alias_name(ast).is_none()
            && (package_name.is_empty() || import_path.starts_with(&format!("{package_name}.")))
            && !skip_chars(&import_path, package_name.chars().count() + 1).contains('.')
    }

    fn is_unused_import(&self, ast: &Ast, import_directive: KtImportDirective, referenced: &HashSet<&str>, valid_paths: &HashSet<&str>) -> bool {
        let path = import_directive.import_path(ast);
        let imported_name = path.as_ref().and_then(ImportPath::imported_name).map(|it| remove_backticks_and_trim(&it).into_owned());
        let path_str = path.expect("NullPointerException: importPath").path_str();
        let import_path = remove_backticks_and_trim(&path_str);
        imported_name.is_some_and(|imported_name| {
            (!referenced.contains(imported_name.as_str()) || !self.is_a_valid_import(&import_path, valid_paths))
                && !OPERATOR_SET.contains(&imported_name.as_str())
                && !is_component_n(&imported_name)
                && !self.ignore_provide_delegate(&import_path)
        })
    }

    /// `ref.add(Reference(text, inDotQualifiedExpression))`; allocates only for a new text.
    fn add_reference(&mut self, text: &str, in_dot_qualified_expression: bool) {
        let set = &mut self.r#ref[usize::from(in_dot_qualified_expression)];
        if !set.contains(text) {
            set.insert(text.to_owned());
        }
    }
}

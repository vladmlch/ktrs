//! Typed PSI over the mutable AST: the `Kt*` classes and accessors ktlint's standard rules, its engine and
//! compose-rules (`ktrs-compose`) reach through `node.psi`, with the compiler's semantics on the AST (non-stub) path:
//! Kotlin 2.2.21 (ktlint 1.8.0) and 2.5.0 (ktlint 2.0.0), the same there except where noted; `tests/psi*.rs`
//! check them. Membership tables and value types (`FqName`, `ImportPath`) come from `ktrs_psi`, which has the same
//! classes over the immutable tree.
//!
//! # Porting conventions
//! - A class is a `Copy` newtype over [`NodeId`]: `node.psi is KtFoo` -> `KtFoo::is(ast, node)`,
//!   `node.psi as? KtFoo` -> `KtFoo::cast(ast, node)`, `node.psi as KtFoo` -> `KtFoo::of(ast, node)`
//!   (panics `ClassCastException`), `psi.node` -> `.node()`.
//! - Accessors take the arena: `(node.psi as KtImportDirective).importPath` ->
//!   `KtImportDirective::of(ast, node).import_path(ast)`. Getters drop `get`, as in `ktrs_psi`.
//! - `psi.delete()` -> [`delete`]; `KtElement.rawDelete()` (ktlint master) -> [`raw_delete`].
//! - `new KtBlockExpression(null)` -> `ast.new_composite(BLOCK)`; `PsiWhiteSpaceImpl(t)` / `LeafPsiElement(k, t)` /
//!   `PsiCommentImpl(k, t)` -> `ast.new_leaf(k, t)`.
//! - Interface methods are stamped on every implementing class (`KtModifierListOwner.isPublic` ->
//!   `function.is_public(ast)` on `KtFunction`, `KtClass`, `KtParameter`, ...) and dispatch on the element type to the
//!   upstream override. An accessor returns the class upstream declares (`Option<KtTypeReference>`), or a bare
//!   [`NodeId`] for `KtExpression`/`PsiElement` results (`callee_expression`, `body_expression`, `then`).
//! - `psi.name`/`nameIdentifier`/`nameAsSafeName.asString()` -> `name`/`name_identifier`/`name_as_safe_name`; a
//!   non-named element's `getName()` is `PsiElementBase`'s null (`KtValueArgument::name`).
//! - `PsiElement.getChildren()` -> [`children`]; psiUtil `parents`/`parentsWithSelf`/`siblings(forward, withItself)`
//!   -> `ast.parents(n)`/`ast.parents_with_self(n)`/`ast.siblings_with_itself(n, forward, with_itself)`;
//!   `startOffset`/`endOffset` -> `ast.start_offset(n)`/`ast.end_offset(n)`; `firstChild`/`nextSibling` ->
//!   `ast.first_child_node(n)`/`ast.tree_next(n)` (PSI and AST siblings coincide here).
//! - `KtPsiFactory.contextual(e).createX(text)` -> [`kt_psi_factory`]`::create_x(ast, text)`; `LeafPsiElement
//!   .rawReplaceWithText(t)` -> `ast.raw_replace_with_text(leaf, t)`; `node.replaceChild(old, new)` ->
//!   `ast.replace_child(node, old, new)`.
//! - Where the Kotlin embedded by ktlint 1.8.0 (2.2.21) and 2.0.0 (2.5.0) differ, the accessor takes an
//!   [`EmbeddedKotlin`], or reads the arena's ([`Ast::embedded_kotlin`]).

mod annotated;
mod callables;
mod calls;
mod class_or_object;
mod classes;
mod delete;
mod directives;
mod elements;
mod expressions;
pub mod kt_psi_factory;
mod kt_psi_util;
mod local;
mod named;
mod types;

pub use calls::unpack_function_literal;
pub use class_or_object::containing_kt_file;
pub use classes::*;
pub use delete::{delete, raw_delete};
pub use kt_psi_util::{
    deparenthesize, deparenthesize_once, is_dot_selector, is_identifier, quote_if_needed, reference_expression,
};
pub use local::{get_enclosing_element_for_local_declaration, is_local};
pub use named::{
    ANONYMOUS_STRING, NO_NAME_PROVIDED, is_name_identifier_owner, name, name_as_safe_name, name_identifier, set_name,
};
/// Value types, token tables and helpers shared with `ktrs_psi` (`KtTokenSets.DECLARATION_TYPES`,
/// `KtSingleValueToken.value`, `KtPsiUtil.unquoteIdentifier`, `AnnotationUseSiteTarget.renderName`).
pub use ktrs_psi::{
    AnnotationUseSiteTarget, DECLARATION_TYPES, FqName, ImportPath, KtSingleValueToken, render_name, single_value,
    unquote_identifier,
};

use ktrs_syntax::SyntaxKind::{self, *};

use crate::arena::{Ast, NodeId};

/// ktlint `ASTNode.isKtAnnotated`: `dummyPsiElement() is KtAnnotated`, decided by the element type alone.
pub fn is_kt_annotated(ast: &Ast, node: NodeId) -> bool {
    let kind = dummy_psi_element_type(ast, node);
    is_modifier_list_owner(kind, ast.embedded_kotlin()) || matches!(kind, ANNOTATED_EXPRESSION | TYPE_CONSTRAINT | FILE)
}

/// The element type `dummyPsiElement()` builds its cached PSI from. Panics `NotImplementedError` for types with no
/// branch in its `when`, as upstream (`tests/data/extension.jvm.txt` of ktrs-lint has the 2.0.0 jar's answers).
// Gotcha: ktlint 2.0.0 (#3510) added `is ILazyParseableElementTypeBase -> this as PsiElement`: BLOCK, LAMBDA_EXPRESSION
// and KDoc answer (never annotated), but a KDOC_MARKDOWN_LINK node is no PsiElement and the cast throws. Before it
// every lazy-parseable type threw NotImplementedError.
fn dummy_psi_element_type(ast: &Ast, node: NodeId) -> SyntaxKind {
    let kind = ast.element_type(node);
    let lazy_parseable = matches!(kind, BLOCK | LAMBDA_EXPRESSION | DOC_COMMENT | KDOC_MARKDOWN_LINK);
    if ast.embedded_kotlin() == EmbeddedKotlin::V2_5_0 {
        assert!(kind != KDOC_MARKDOWN_LINK, "ClassCastException: {kind:?} cannot be cast to PsiElement");
    }
    assert!(
        !matches!(kind, WHITE_SPACE | ERROR_ELEMENT | BAD_CHARACTER | DUMMY_HOLDER | KDOC_SECTION | KDOC_TAG | KDOC_NAME)
            && (!lazy_parseable || ast.embedded_kotlin() == EmbeddedKotlin::V2_5_0),
        "NotImplementedError: Cannot create dummy psi for {kind:?}"
    );
    kind
}

/// `ASTNode.toString()` as the jar prints it (it shows in rule exception messages): `TreeElement`'s `Element(<type>)`
/// for composites, but the PSI's own `toString` where node and PSI are one object — the lazy-parseable `BLOCK`,
/// `LAMBDA_EXPRESSION` and `DOC_COMMENT` (their Kt classes print the bare type) and the leaves.
pub fn ast_node_to_string(ast: &Ast, node: NodeId) -> String {
    element_to_string(ast.element_type(node), ast.is_leaf_element(node))
}

/// [`ast_node_to_string`] from what it depends on, for callers that must render a node after losing the arena.
pub fn element_to_string(kind: SyntaxKind, is_leaf: bool) -> String {
    let name = kind.debug_name();
    match kind {
        WHITE_SPACE => "PsiWhiteSpace".to_owned(),
        EOL_COMMENT | BLOCK_COMMENT | SHEBANG_COMMENT => format!("PsiComment({name})"),
        BLOCK | LAMBDA_EXPRESSION | DOC_COMMENT => name.to_owned(),
        _ if is_leaf => format!("PsiElement({name})"),
        _ => format!("Element({name})"),
    }
}

/// The Kotlin compiler a ktlint release embeds, where its PSI behaves differently. An [`Ast`] carries one
/// ([`Ast::embedded_kotlin`]) for the differences that sit below a rule's code (`delete`, `KtAnnotated`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum EmbeddedKotlin {
    /// ktlint 1.8.0.
    V2_2_21,
    /// ktlint 2.0.0.
    #[default]
    V2_5_0,
}

impl Ast {
    /// The `psiFileName` of `createPsiFileFromText(psiFileName, text)`: the file's path, or `File.kt`/`File.kts`.
    /// It is the root's `LightVirtualFile` name ([`KtFile::virtual_file_path`]).
    pub fn psi_file_name(&self) -> &str {
        &self.psi_file_name
    }

    pub fn set_psi_file_name(&mut self, psi_file_name: &str) {
        psi_file_name.clone_into(&mut self.psi_file_name);
    }

    /// The Kotlin whose PSI semantics this tree follows (the newest unless set).
    pub fn embedded_kotlin(&self) -> EmbeddedKotlin {
        self.embedded_kotlin
    }

    pub fn set_embedded_kotlin(&mut self, embedded_kotlin: EmbeddedKotlin) {
        self.embedded_kotlin = embedded_kotlin;
    }
}

/// `PsiElement.getChildren()`: the composite children, except that a file and the lazy-parseable classes
/// (`BLOCK`, `LAMBDA_EXPRESSION`, KDoc, error elements: `CompositePsiElement`s in both embedded compilers) also list
/// their leaves.
pub fn children(ast: &Ast, element: NodeId) -> Vec<NodeId> {
    let all = ast.is_file_element(element)
        || matches!(ast.element_type(element), BLOCK | LAMBDA_EXPRESSION | DOC_COMMENT | ERROR_ELEMENT);
    ast.children(element).filter(|&c| all || !ast.is_leaf_element(c)).collect()
}

/// `PsiElement.getParent()`: the tree parent (`SharedImplUtil.getParent`); `None` for the file root.
pub fn psi_parent(ast: &Ast, node: NodeId) -> Option<NodeId> {
    ast.tree_parent(node)
}

/// `element instanceof PsiFile`: the file root or a dummy holder.
pub fn is_psi_file(ast: &Ast, node: NodeId) -> bool {
    ast.is_file_element(node)
}

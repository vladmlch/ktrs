//! Port of ktlint-ruleset-standard `AnnotationOrderRule.kt` (ktlint 2.0). This file: the rule and its
//! sorting, up to `isIdenticallySorted`; `reorder.rs`: `reorderAnnotationLines` and what follows it; `property.rs`.

mod property;
mod reorder;

use std::cmp::Ordering;

use ktrs_ast::{Ast, NodeId};
pub use property::KTLINT_ANNOTATION_ORDERING_PROPERTY;
use ktrs_syntax::SyntaxKind::{
    self, ANNOTATED_EXPRESSION, ANNOTATION, ANNOTATION_ENTRY, ANNOTATION_TARGET, CONSTRUCTOR_CALLEE, FILE_ANNOTATION_LIST, IDENTIFIER,
    MODIFIER_LIST, REFERENCE_EXPRESSION, TYPE_REFERENCE, USER_TYPE,
};

use crate::ast_node_extension::AstNodeExtension;
use crate::editorconfig::PropertyRef;
use crate::rule::{About, EditorConfig, Emit, RuleId, RuleV2, TokenSet};
use crate::rules::STANDARD_RULE_ABOUT;

const VISITED_TYPES: TokenSet = TokenSet::create(&ANNOTATION_CONTAINER);
const ANNOTATION_CONTAINER: [SyntaxKind; 3] = [ANNOTATED_EXPRESSION, FILE_ANNOTATION_LIST, MODIFIER_LIST];
const FAILED_REQUIREMENT: &str = "IllegalArgumentException: Failed requirement.";

type AnnotationLines = Vec<Vec<NodeId>>;

/// `AnnotationOrderRule.AnnotationGroup`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AnnotationGroup {
    AnnotationEntryNoUseSiteTarget,
    GroupedAnnotationNoUseSiteTarget,
    AnnotationWithUseSiteTarget,
    NoAnnotation,
}

impl AnnotationGroup {
    fn group_index(self) -> usize {
        match self {
            AnnotationGroup::AnnotationEntryNoUseSiteTarget => 1,
            AnnotationGroup::GroupedAnnotationNoUseSiteTarget => 2,
            AnnotationGroup::AnnotationWithUseSiteTarget => 3,
            AnnotationGroup::NoAnnotation => 4,
        }
    }

    fn name(self) -> &'static str {
        match self {
            AnnotationGroup::AnnotationEntryNoUseSiteTarget => "ANNOTATION_ENTRY_NO_USE_SITE_TARGET",
            AnnotationGroup::GroupedAnnotationNoUseSiteTarget => "GROUPED_ANNOTATION_NO_USE_SITE_TARGET",
            AnnotationGroup::AnnotationWithUseSiteTarget => "ANNOTATION_WITH_USE_SITE_TARGET",
            AnnotationGroup::NoAnnotation => "NO_ANNOTATION",
        }
    }
}

/// Sorts the annotations above a target alphabetically, the ones pinned by
/// [`KTLINT_ANNOTATION_ORDERING_PROPERTY`] first.
pub struct AnnotationOrderRule {
    custom_annotation_order: Vec<String>,
}

impl AnnotationOrderRule {
    pub fn new() -> AnnotationOrderRule {
        AnnotationOrderRule { custom_annotation_order: Vec::new() }
    }
}

impl Default for AnnotationOrderRule {
    fn default() -> Self {
        Self::new()
    }
}

impl RuleV2 for AnnotationOrderRule {
    fn rule_id(&self) -> RuleId {
        RuleId("standard:annotation-ordering")
    }

    fn visited_types(&self) -> Option<TokenSet> {
        Some(VISITED_TYPES)
    }

    fn about(&self) -> About {
        STANDARD_RULE_ABOUT
    }

    fn uses_editor_config_properties(&self) -> Vec<PropertyRef> {
        vec![PropertyRef::from(&*KTLINT_ANNOTATION_ORDERING_PROPERTY)]
    }

    fn is_experimental(&self) -> bool {
        true
    }

    fn before_first_node(&mut self, editor_config: &EditorConfig) {
        self.custom_annotation_order = editor_config.get(&KTLINT_ANNOTATION_ORDERING_PROPERTY);
    }

    fn before_visit_child_nodes(&mut self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        if ANNOTATION_CONTAINER.contains(&ast.element_type(node)) {
            self.visit_annotation_container(ast, node, emit);
        }
    }
}

/// `String.compareTo`: by UTF-16 code unit.
fn compare_to(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

fn is_annotation_or_entry(ast: &Ast, node: NodeId) -> bool {
    matches!(ast.element_type(node), ANNOTATION_ENTRY | ANNOTATION)
}

impl AnnotationOrderRule {
    /// `annotationComparator`; a later selector is evaluated only when the earlier ones are equal (the last two
    /// throw on a node that is not an annotation).
    fn annotation_comparator(&self, ast: &Ast, a: NodeId, b: NodeId) -> Ordering {
        let target = |it: NodeId| ast.find_child_by_type(it, ANNOTATION_TARGET).map(|target| ast.text(target));
        annotation_group(ast, a)
            .group_index()
            .cmp(&annotation_group(ast, b).group_index())
            // Within the targeted group, sort alphabetically by target (e.g. "get:" before "set:")
            .then_with(|| match (target(a), target(b)) {
                (Some(a), Some(b)) => compare_to(&a, &b),
                (a, b) => a.is_some().cmp(&b.is_some()),
            })
            // Within the non-targeted groups, honour the pinned ordering first, then sort alphabetically by name
            .then_with(|| self.custom_annotation_order_index(ast, a).cmp(&self.custom_annotation_order_index(ast, b)))
            .then_with(|| compare_to(&annotation_description(ast, a), &annotation_description(ast, b)))
    }

    fn visit_annotation_container(&self, ast: &mut Ast, this: NodeId, emit: &mut Emit<'_>) {
        let annotation_lines = group_nodes_by_line_including_trailing_elements(ast, this);
        if !self.need_to_be_sorted(ast, &annotation_lines) {
            return;
        }
        let sorted_annotation_lines = self.sort_annotations_within_lines(ast, self.sort_annotation_lines(ast, &annotation_lines));
        if !self.has_identical_sorting_as(ast, &sorted_annotation_lines, &annotation_lines) {
            self.reorder_annotation_lines(ast, this, &annotation_lines, &sorted_annotation_lines, emit);
        }
    }

    fn need_to_be_sorted(&self, ast: &Ast, lines: &AnnotationLines) -> bool {
        lines.len() > 1
            || lines.iter().any(|line| has_multiple_annotations(ast, line))
            || lines.iter().any(|line| line.iter().any(|&it| self.is_grouped_annotation_with_unsorted_annotation_entries(ast, it)))
    }

    fn is_grouped_annotation_with_unsorted_annotation_entries(&self, ast: &Ast, this: NodeId) -> bool {
        self.find_first_unsorted_annotation_entry_in_annotation(ast, this).is_some()
    }

    fn find_first_unsorted_annotation_entry_in_annotation(&self, ast: &Ast, this: NodeId) -> Option<(NodeId, NodeId)> {
        if ast.element_type(this) != ANNOTATION {
            return None;
        }
        let entries: Vec<NodeId> = ast.children(this).filter(|&it| ast.element_type(it) == ANNOTATION_ENTRY).collect();
        if entries.len() <= 1 {
            return None;
        }
        let mut sorted = entries.clone();
        sorted.sort_by(|&a, &b| self.annotation_comparator(ast, a, b));
        entries.into_iter().zip(sorted).find(|&(first, second)| ast.text(first) != ast.text(second))
    }

    /// `sortAnnotationLines` with `annotationLinesComparator`: by the group of the line's first node (a line that
    /// does not start with an annotation keeps its relative position), then by that node.
    fn sort_annotation_lines(&self, ast: &Ast, lines: &AnnotationLines) -> AnnotationLines {
        let max_group_index = AnnotationGroup::NoAnnotation.group_index();
        let keys: Vec<usize> = lines
            .iter()
            .enumerate()
            .map(|(index, line)| match annotation_group(ast, line[0]) {
                // Prevent overlap with any existing group index
                AnnotationGroup::NoAnnotation => max_group_index + index,
                annotation_group => annotation_group.group_index(),
            })
            .collect();
        let mut order: Vec<usize> = (0..lines.len()).collect();
        order.sort_by(|&a, &b| keys[a].cmp(&keys[b]).then_with(|| self.annotation_comparator(ast, lines[a][0], lines[b][0])));
        order.into_iter().map(|index| lines[index].clone()).collect()
    }

    fn custom_annotation_order_index(&self, ast: &Ast, this: NodeId) -> usize {
        let annotation_name = annotation_description(ast, this);
        self.custom_annotation_order.iter().position(|it| *it == annotation_name).unwrap_or(i32::MAX as usize)
    }

    fn sort_annotations_within_lines(&self, ast: &Ast, lines: AnnotationLines) -> AnnotationLines {
        lines
            .into_iter()
            .map(|line| {
                let annotation_indices: Vec<usize> = (0..line.len()).filter(|&it| is_annotation_or_entry(ast, line[it])).collect();
                if annotation_indices.len() <= 1 {
                    return line;
                }
                let mut sorted_annotations: Vec<NodeId> = annotation_indices.iter().map(|&it| line[it]).collect();
                sorted_annotations.sort_by(|&a, &b| self.annotation_comparator(ast, a, b));
                let mut result = line;
                for (i, &pos) in annotation_indices.iter().enumerate() {
                    result[pos] = sorted_annotations[i];
                }
                result
            })
            .collect()
    }

    fn has_identical_sorting_as(&self, ast: &Ast, this: &AnnotationLines, annotation_lines: &AnnotationLines) -> bool {
        let texts = |line: &Vec<NodeId>| line.iter().map(|&it| ast.text(it)).collect::<Vec<_>>();
        is_identically_sorted(annotation_lines, this, texts)
            && !annotation_lines
                .iter()
                .any(|line| line.iter().any(|&it| self.is_grouped_annotation_with_unsorted_annotation_entries(ast, it)))
    }
}

fn group_nodes_by_line_including_trailing_elements(ast: &Ast, this: NodeId) -> AnnotationLines {
    let mut lines = Vec::new();
    let mut node = ast.first_child_node(this);
    while node.is_some() {
        let mut line = Vec::new();
        while let Some(it) = node.filter(|&it| !ast.is_white_space_with_newline(it)) {
            line.push(it);
            node = ast.tree_next(it);
        }
        if let Some(it) = node {
            line.push(it);
            node = ast.tree_next(it);
        } else {
            // The parser leaves whitespace and comments after the container's last code element outside of it;
            // the ones on the line of the last annotation move with that annotation.
            let mut current = ast.tree_next(this);
            while let Some(it) = current.filter(|&it| !ast.is_code(it)) {
                line.push(it);
                if ast.is_white_space_with_newline(it) {
                    break;
                }
                current = ast.tree_next(it);
            }
        }
        lines.push(line);
    }
    lines
}

fn has_multiple_annotations(ast: &Ast, line: &[NodeId]) -> bool {
    line.iter().filter(|&&it| is_annotation_or_entry(ast, it)).count() > 1
}

fn annotation_group(ast: &Ast, this: NodeId) -> AnnotationGroup {
    let has_target = ast.find_child_by_type(this, ANNOTATION_TARGET).is_some();
    match ast.element_type(this) {
        // `@Foo`
        ANNOTATION_ENTRY if !has_target => AnnotationGroup::AnnotationEntryNoUseSiteTarget,
        // `@[Foo Bar]`
        ANNOTATION if !has_target => AnnotationGroup::GroupedAnnotationNoUseSiteTarget,
        // `@field:Foo`, `@field:[Foo Bar]`
        ANNOTATION_ENTRY | ANNOTATION => AnnotationGroup::AnnotationWithUseSiteTarget,
        _ => AnnotationGroup::NoAnnotation,
    }
}

fn annotation_description(ast: &Ast, this: NodeId) -> String {
    if ast.element_type(this) == ANNOTATION_ENTRY {
        ast.find_child_by_type(this, CONSTRUCTOR_CALLEE)
            .and_then(|it| ast.find_child_by_type(it, TYPE_REFERENCE))
            .and_then(|it| ast.find_child_by_type(it, USER_TYPE))
            .and_then(|it| ast.find_child_by_type(it, REFERENCE_EXPRESSION))
            .and_then(|it| ast.find_child_by_type(it, IDENTIFIER))
            .map(|it| ast.text(it))
            .unwrap_or_else(|| panic!("IllegalStateException: Cannot determine name of annotation '{}'", ast.text(this)))
    } else {
        assert!(ast.element_type(this) == ANNOTATION, "{FAILED_REQUIREMENT}");
        ast.text(this)
    }
}

fn is_identically_sorted<T, R: PartialEq>(left_hand_side: &[T], right_hand_side: &[T], transform: impl Fn(&T) -> R) -> bool {
    left_hand_side.iter().map(&transform).eq(right_hand_side.iter().map(&transform))
}

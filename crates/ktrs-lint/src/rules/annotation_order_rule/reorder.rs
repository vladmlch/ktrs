//! `AnnotationOrderRule.kt` from `reorderAnnotationLines` on: the violation, its message and the autocorrect.

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{ANNOTATION, ANNOTATION_ENTRY};

use super::AnnotationGroup::{
    AnnotationEntryNoUseSiteTarget, AnnotationWithUseSiteTarget, GroupedAnnotationNoUseSiteTarget, NoAnnotation,
};
use super::{
    ANNOTATION_CONTAINER, AnnotationLines, AnnotationOrderRule, FAILED_REQUIREMENT, annotation_description, annotation_group,
    has_multiple_annotations, is_identically_sorted,
};
use crate::ast_node_extension::AstNodeExtension;
use crate::rule::Emit;

const CUT_OFF: &str = "...]";
const MAX_LENGTH_SHORTENED_TEXT: usize = 15;

struct ViolationDetails {
    start_offset: usize,
    message: String,
    can_be_autocorrected: bool,
}

impl ViolationDetails {
    fn new(start_offset: usize, message: String) -> ViolationDetails {
        ViolationDetails { start_offset, message, can_be_autocorrected: true }
    }
}

impl AnnotationOrderRule {
    pub(super) fn reorder_annotation_lines(
        &self,
        ast: &mut Ast,
        this: NodeId,
        annotation_lines: &AnnotationLines,
        sorted_annotation_lines: &AnnotationLines,
        emit: &mut Emit<'_>,
    ) {
        assert!(ANNOTATION_CONTAINER.contains(&ast.element_type(this)), "{FAILED_REQUIREMENT}");
        let ViolationDetails { start_offset, message, can_be_autocorrected } =
            self.violation_offset_and_message(ast, annotation_lines, sorted_annotation_lines);
        if !can_be_autocorrected || should_not_autocorrect_ordering(ast, annotation_lines, this) {
            // An annotation on the line of the annotated code, or a line of annotations with a comment, stays as is
            emit(ast, start_offset, &message, false);
            return;
        }
        emit(ast, start_offset, &message, true).if_autocorrect_allowed(|| {
            for line in sorted_annotation_lines {
                for &entry in line {
                    // Only what was inside the container moves, plus the whitespace and comment collected after it
                    if ast.parent(entry).is_some_and(|it| ANNOTATION_CONTAINER.contains(&ast.element_type(it)))
                        || ast.is_white_space(entry)
                        || ast.is_part_of_comment(entry)
                    {
                        ast.add_child(this, entry, None);
                    }
                }
            }
            // Each sorted entry of a bracketed ANNOTATION takes the place before the old next sibling of the entry at its index
            let annotations: Vec<NodeId> = ast.children(this).filter(|&it| ast.element_type(it) == ANNOTATION).collect();
            for annotation in annotations {
                let entries: Vec<NodeId> = ast.children(annotation).filter(|&it| ast.element_type(it) == ANNOTATION_ENTRY).collect();
                if entries.len() > 1 {
                    let mut sorted_entries = entries.clone();
                    sorted_entries.sort_by(|&a, &b| self.annotation_comparator(ast, a, b));
                    if !is_identically_sorted(&entries, &sorted_entries, |&it| ast.text(it)) {
                        let anchors: Vec<Option<NodeId>> = entries.iter().map(|&it| ast.tree_next(it)).collect();
                        for (entry, anchor) in sorted_entries.into_iter().zip(anchors) {
                            ast.add_child(annotation, entry, anchor);
                        }
                    }
                }
            }
            // Whitespace and comments that ended up at the end of the container go back behind it, as the parser has them
            let children: Vec<NodeId> = ast.children(this).collect();
            let trailing = children.iter().rev().take_while(|&&it| ast.is_white_space(it) || ast.is_part_of_comment(it)).count();
            for &it in children[children.len() - trailing..].iter().rev() {
                let parent = ast.parent(this).expect("NullPointerException: parent!!");
                let next_sibling = ast.next_sibling(this);
                ast.add_child(parent, it, next_sibling);
            }
        });
    }

    fn violation_offset_and_message(
        &self,
        ast: &Ast,
        annotation_lines: &AnnotationLines,
        sorted_annotation_lines: &AnnotationLines,
    ) -> ViolationDetails {
        let Some((current_first_annotation, sorted_first_annotation)) =
            first_unmatched_annotations(ast, annotation_lines, sorted_annotation_lines)
        else {
            return self.violation_offset_and_message_for_grouped_annotation_with_incorrect_sort_order(ast, annotation_lines);
        };
        let current_annotation_group = annotation_group(ast, current_first_annotation);
        let sorted_annotation_group = annotation_group(ast, sorted_first_annotation);
        let start_offset = ast.start_offset(current_first_annotation);
        let current_type = ast.element_type(current_first_annotation);
        let sorted_type = ast.element_type(sorted_first_annotation);
        let current_shortened_text = shortened_text(ast, current_first_annotation);
        match (current_annotation_group, sorted_annotation_group) {
            (GroupedAnnotationNoUseSiteTarget, AnnotationEntryNoUseSiteTarget) => ViolationDetails::new(
                start_offset,
                format!("Grouped annotation '{current_shortened_text}' should be sorted after all annotations without use-site target"),
            ),
            (AnnotationWithUseSiteTarget, AnnotationEntryNoUseSiteTarget) => ViolationDetails::new(
                start_offset,
                format!(
                    "Annotation with use-site target '{current_shortened_text}' should be sorted after all annotations without use-site target"
                ),
            ),
            (AnnotationWithUseSiteTarget, GroupedAnnotationNoUseSiteTarget) => ViolationDetails::new(
                start_offset,
                format!(
                    "Annotation with use-site target '{current_shortened_text}' should be sorted after all grouped annotations without use-site target"
                ),
            ),
            (NoAnnotation, sorted) if sorted != NoAnnotation => ViolationDetails {
                start_offset,
                message: format!(
                    "Unexpected {} '{current_shortened_text}' found before annotation '{}'",
                    current_type.debug_name(),
                    shortened_text(ast, sorted_first_annotation)
                ),
                can_be_autocorrected: false,
            },
            _ if current_type == ANNOTATION && sorted_type == ANNOTATION => {
                if !self.is_grouped_annotation_with_unsorted_annotation_entries(ast, current_first_annotation)
                    && !self.is_grouped_annotation_with_unsorted_annotation_entries(ast, sorted_first_annotation)
                {
                    ViolationDetails::new(
                        start_offset,
                        format!(
                            "Grouped annotation '{current_shortened_text}' should be sorted after {}",
                            shortened_text(ast, sorted_first_annotation)
                        ),
                    )
                } else {
                    self.violation_offset_and_message_for_grouped_annotation_with_incorrect_sort_order(ast, annotation_lines)
                }
            }
            _ if current_type == ANNOTATION_ENTRY && sorted_type == ANNOTATION_ENTRY => ViolationDetails::new(
                start_offset,
                format!(
                    "Annotation '{}' should be sorted after '{}'{}",
                    ast.text(current_first_annotation),
                    ast.text(sorted_first_annotation),
                    self.custom_annotation_order_appendix(ast, current_first_annotation, sorted_first_annotation)
                ),
            ),
            _ => panic!(
                "IllegalStateException: Unexpected combination of current annotation group {} and sorted annotation group {}",
                current_annotation_group.name(),
                sorted_annotation_group.name()
            ),
        }
    }

    /// The lines are in order but a grouped annotation is not: reports its first entry that is out of place.
    fn violation_offset_and_message_for_grouped_annotation_with_incorrect_sort_order(
        &self,
        ast: &Ast,
        annotation_lines: &AnnotationLines,
    ) -> ViolationDetails {
        let (first_annotation_with_unsorted_annotation_entry, first_unsorted_annotation_entry, first_sorted_annotation_entry) =
            annotation_lines
                .iter()
                .flatten()
                .find_map(|&node| self.find_first_unsorted_annotation_entry_in_annotation(ast, node).map(|it| (node, it.0, it.1)))
                .expect("NoSuchElementException: No element of the sequence was transformed to a non-null value.");
        ViolationDetails::new(
            ast.start_offset(first_unsorted_annotation_entry),
            format!(
                "Annotation '{}' in the annotation group '{}' should be sorted alphabetically{}",
                annotation_description(ast, first_unsorted_annotation_entry),
                shortened_text(ast, first_annotation_with_unsorted_annotation_entry),
                self.custom_annotation_order_appendix(ast, first_unsorted_annotation_entry, first_sorted_annotation_entry)
            ),
        )
    }

    fn custom_annotation_order_appendix(&self, ast: &Ast, current_first_annotation: NodeId, sorted_first_annotation: NodeId) -> String {
        if self.is_in_custom_annotation_order(ast, current_first_annotation) || self.is_in_custom_annotation_order(ast, sorted_first_annotation)
        {
            format!(" according to the configured annotation order '{}, *'", self.custom_annotation_order.join(", "))
        } else {
            String::new()
        }
    }

    fn is_in_custom_annotation_order(&self, ast: &Ast, this: NodeId) -> bool {
        self.custom_annotation_order_index(ast, this) < i32::MAX as usize
    }
}

fn first_unmatched_annotations(
    ast: &Ast,
    annotation_lines: &AnnotationLines,
    sorted_annotation_lines: &AnnotationLines,
) -> Option<(NodeId, NodeId)> {
    annotation_lines
        .iter()
        .flatten()
        .copied()
        .zip(sorted_annotation_lines.iter().flatten().copied())
        .find(|&(first, second)| ast.text(first) != ast.text(second))
}

fn shortened_text(ast: &Ast, this: NodeId) -> String {
    let text = ast.text(this);
    let mut collapsed = String::with_capacity(text.len());
    let mut in_whitespace = false;
    for c in text.chars() {
        // Java's `\s`
        let is_whitespace = matches!(c, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r');
        if !is_whitespace {
            collapsed.push(c);
        } else if !in_whitespace {
            collapsed.push(' ');
        }
        in_whitespace = is_whitespace;
    }
    let it = collapsed.replace("[ ", "[").replace(" ]", "]");
    let units: Vec<u16> = it.encode_utf16().collect();
    if units.len() > MAX_LENGTH_SHORTENED_TEXT {
        String::from_utf16_lossy(&units[..MAX_LENGTH_SHORTENED_TEXT - CUT_OFF.len()]) + CUT_OFF
    } else {
        it
    }
}

fn should_not_autocorrect_ordering(ast: &Ast, annotation_lines: &AnnotationLines, annotation_container_node: NodeId) -> bool {
    last_annotation_followed_by_code_ast_node_on_same_line(ast, annotation_lines, siblings_on_same_line(ast, annotation_container_node))
        || has_line_with_multiple_annotations_and_at_least_one_comment(ast, annotation_lines)
}

fn last_annotation_followed_by_code_ast_node_on_same_line(
    ast: &Ast,
    annotation_lines: &AnnotationLines,
    mut siblings_on_same_line: impl Iterator<Item = NodeId>,
) -> bool {
    annotation_lines.len() > 1
        && annotation_lines.last().is_some_and(|line| line.iter().any(|&it| ast.element_type(it) == ANNOTATION_ENTRY))
        && siblings_on_same_line.any(|it| ast.is_code(it))
}

fn siblings_on_same_line(ast: &Ast, this: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    ast.siblings(this, true).take_while(|&it| !ast.is_white_space_with_newline(it))
}

fn has_line_with_multiple_annotations_and_at_least_one_comment(ast: &Ast, annotation_lines: &AnnotationLines) -> bool {
    annotation_lines.iter().any(|line| has_multiple_annotations(ast, line) && line.iter().any(|&it| ast.is_part_of_comment(it)))
}

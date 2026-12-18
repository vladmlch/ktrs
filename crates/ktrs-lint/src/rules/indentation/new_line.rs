//! `IndentationRule.kt` from `visitNewLineIndentation` to `isPrecededByComment`: checking one newline whitespace.

use std::borrow::Cow;

use ktrs_ast::{Ast, NodeId};
use ktrs_parser::kt_tokens::COMMENTS;
use ktrs_syntax::SyntaxKind::{BLOCK_COMMENT, ELVIS, KDOC_END, KDOC_LEADING_ASTERISK, OPEN_QUOTE, OPERATION_REFERENCE, TYPE_CONSTRAINT_LIST};

use super::string_template_indenter::StringTemplateIndenter;
use super::{IndentationRule, KDOC_CONTINUATION_INDENT, RAW_STRING_LITERAL_QUOTES, TYPE_CONSTRAINT_CONTINUATION_INDENT};
use crate::ast_node_edit::AstNodeEdit;
use crate::ast_node_extension::AstNodeExtension;
use crate::engine::kotlin_text::is_kotlin_whitespace;
use crate::rule::{AutocorrectDecision, Emit, IndentStyle};

#[inline]
fn indent_matches(slice: &str, prefix: &str, suffix: &str) -> bool {
    slice.len() == prefix.len() + suffix.len()
        && slice.starts_with(prefix)
        && &slice[prefix.len()..] == suffix
}

impl IndentationRule {
    pub(super) fn visit_new_line_indentation(&mut self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        if let Some(last) = self.indent_context_stack.last_mut().filter(|it| !it.activated) {
            last.activated = true;
        }

        if ignore_indent(ast, node) {
            return;
        }

        let (expected_prefix, expected_suffix) = self.expected_indent_parts(ast, node);
        let expected_len = expected_prefix.len() + expected_suffix.len();
        let normalized_node_indent = self.normalized_indent(ast, node, emit);
        let text = ast.leaf_text(node);
        let node_indent = substring_after_last_newline(text);
        if indent_matches(&normalized_node_indent, expected_prefix, expected_suffix) {
            if node_indent == normalized_node_indent {
                return;
            }
            // Invalid characters at the right level were already approved by normalized_indent.
        } else {
            let message = format!("Unexpected indentation ({}) (should be {})", normalized_node_indent.len(), expected_len);
            if emit(ast, ast.start_offset(node) + text.len() - node_indent.len(), &message, true) != AutocorrectDecision::AllowAutocorrect {
                return;
            }
        }
        let before = &text[..text.rfind('\n').unwrap_or(text.len())];
        let updated = format!("{before}\n{expected_prefix}{expected_suffix}");
        ast.replace_text_with(node, &updated);
    }

    fn expected_indent_parts<'a>(&'a self, ast: &Ast, this: NodeId) -> (&'a str, &'a str) {
        let last_index_context = self.indent_context_stack.last().expect("NullPointerException: peekLast()");
        let next_leaf = ast.next_leaf(this);
        let from_first_leaf = ast.first_child_leaf_or_self(last_index_context.from_ast_node);
        let adjusted_child_indent = if this == from_first_leaf || next_leaf == Some(from_first_leaf) {
            &last_index_context.first_child_indent
        } else if this == last_index_context.to_ast_node || next_leaf == Some(last_index_context.to_ast_node) {
            &last_index_context.last_child_indent
        } else {
            &last_index_context.child_indent
        };
        (&last_index_context.node_indent, adjusted_child_indent)
    }

    fn normalized_indent<'a>(&self, ast: &'a Ast, this: NodeId, emit: &mut Emit<'_>) -> Cow<'a, str> {
        let text = ast.leaf_text(this);
        let mut node_indent = Cow::Borrowed(substring_after_last_newline(text));
        match self.indent_config.indent_style {
            IndentStyle::Space => {
                if node_indent.contains('\t') {
                    let offset = ast.start_offset(this) + text.len() - node_indent.len();
                    emit(ast, offset, "Unexpected tab character(s)", true)
                        .if_autocorrect_allowed(|| node_indent = Cow::Owned(self.indent_config.to_normalized_indent(&node_indent)));
                }
            }
            IndentStyle::Tab if self.ktlint_version.is_1_8() => return Cow::Owned(self.normalized_tab_indent_1_8(ast, this, emit)),
            IndentStyle::Tab => {
                let expected_trailing_spaces = expected_trailing_spaces(ast, this);
                let expected_indent = format!("{}{expected_trailing_spaces}", text.trim_end_matches(is_kotlin_whitespace));
                let after_last_tab = node_indent.rsplit('\t').next().unwrap_or_default();
                // Actual indentation contains more spaces than expected
                if after_last_tab > expected_indent.as_str() {
                    let node_indent_without_expected_trailing_spaces =
                        node_indent.strip_suffix(expected_trailing_spaces).unwrap_or(&node_indent);
                    // Remaining indentation contains unexpected space(s)
                    if node_indent_without_expected_trailing_spaces.contains(' ') {
                        let offset = ast.start_offset(this) + text.len() - after_last_tab.len() + expected_indent.len();
                        let normalized = emit(ast, offset, "Unexpected space character(s)", true).if_autocorrect_allowed(|| {
                            self.indent_config.to_normalized_indent(node_indent_without_expected_trailing_spaces) + expected_trailing_spaces
                        });
                        if let Some(normalized) = normalized {
                            node_indent = Cow::Owned(normalized);
                        }
                    }
                }
            }
        }
        node_indent
    }

    pub(super) fn visit_white_space_before_closing_quote(&mut self, ast: &mut Ast, node: NodeId, emit: &mut Emit<'_>) {
        if self.string_template_indenter.is_none() {
            self.string_template_indenter =
                Some(StringTemplateIndenter::new(self.code_style, self.indent_config.clone(), self.ktlint_version));
        }
        let current_indent = self.current_indent();
        let parent = ast.parent(node).expect("NullPointerException: parent!!");
        self.string_template_indenter.as_ref().unwrap().visit_closing_quotes(&current_indent, ast, parent, emit);
    }
}

pub(super) fn substring_after_last_newline(text: &str) -> &str {
    text.rfind('\n').map_or(text, |i| &text[i + 1..])
}

fn ignore_indent(ast: &Ast, this: NodeId) -> bool {
    is_raw_string_literal_starting_at_position_0(ast, this) || is_comment_starting_at_position_0(ast, this)
}

fn is_comment_starting_at_position_0(ast: &Ast, this: NodeId) -> bool {
    ast.next_leaf(this).filter(|&it| ast.is_part_of_set(it, COMMENTS)).is_some_and(|comment| {
        // comments are allowed at column 0
        ast.leaf_text(this).ends_with('\n')
            // FIXME: while we cannot assume any kind of layout inside a block comment,
            // `/*` and `*/` can still be indented
            || (ast.text_contains(comment, '\n') && ast.element_type(comment) == BLOCK_COMMENT)
    })
}

/// raw strings (""") are allowed at column 0
fn is_raw_string_literal_starting_at_position_0(ast: &Ast, this: NodeId) -> bool {
    ast.leaf_text(this).ends_with('\n') && is_start_of_raw_string_literal(ast, ast.next_leaf(this))
}

fn is_start_of_raw_string_literal(ast: &Ast, this: Option<NodeId>) -> bool {
    this.is_some_and(|it| ast.element_type(it) == OPEN_QUOTE && ast.text_matches(it, RAW_STRING_LITERAL_QUOTES))
}

pub(super) fn is_elvis_operator(ast: &Ast, this: Option<NodeId>) -> bool {
    this.is_some_and(|it| {
        ast.element_type(it) == OPERATION_REFERENCE && ast.first_child_node(it).map(|c| ast.element_type(c)) == Some(ELVIS)
    })
}

fn expected_trailing_spaces(ast: &Ast, this: NodeId) -> &'static str {
    assert!(ast.is_white_space(this), "IllegalArgumentException: Failed requirement.");
    if matches!(ast.next_leaf(this).map(|it| ast.element_type(it)), Some(KDOC_LEADING_ASTERISK | KDOC_END)) {
        // The indentation of a KDoc comment contains a space as the last character regardless of the indentation
        // style (tabs or spaces) except for the starting line of the KDoc comment
        KDOC_CONTINUATION_INDENT
    } else if ast.element_type(ast.tree_parent(this).expect("NullPointerException: treeParent")) == TYPE_CONSTRAINT_LIST {
        // 6 spaces (length of "where" keyword plus a separator space) to indent type constraints as below:
        //    where A1 : RecyclerView.Adapter<V1>,
        //          A1 : ComposableAdapter.ViewTypeProvider,
        TYPE_CONSTRAINT_CONTINUATION_INDENT
    } else {
        ""
    }
}

pub(super) fn is_preceded_by_comment(ast: &Ast, this: NodeId) -> bool {
    ast.prev_sibling_matching(this, |it| !ast.is_white_space(it)).is_some_and(|it| ast.is_part_of_comment(it))
}

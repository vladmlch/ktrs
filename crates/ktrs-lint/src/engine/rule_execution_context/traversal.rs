//! `RuleExecutionContext.executeRulesOnAST` and below: one traversal of the tree by one group of rules, every
//! rule at a node, then the children, then every rule's `after` at that node. A node replaced by a rule stops
//! the walk of its branch, and the `after` hooks of its ancestors and `afterLastNode` with it.

use std::cell::Cell;
use std::ops::Deref;
use std::sync::atomic::Ordering;

use ktrs_ast::{Ast, NodeId};
use ktrs_syntax::SyntaxKind::{DUMMY_HOLDER, FILE};

use super::{EmitAndApprove, RuleExecutionException, VERIFY_VISITED_TYPES, execute, panic_message};
use crate::editorconfig::EditorConfig;
use crate::engine::position_in_text_locator::PositionInTextLocator;
use crate::engine::rule_dispatch::RuleDispatch;
use crate::engine::rule_panic::catch_rule_panic;
use crate::engine::suppression_locator::SuppressionLocator;
use crate::rule::{RuleId, RuleV2, TokenSet};

/// A rule of one traversal. `stopped_at` is the node sequence number current when the rule stopped:
/// it still sees the `after` hooks of nodes entered up to then, and no node entered later.
struct RuleInstance {
    rule: Box<dyn RuleV2>,
    stopped_at: Option<u64>,
    /// The rule's constant answers, asked once instead of at every visit.
    rule_id: RuleId,
    ignores_suppressions: bool,
    can_stop: bool,
    visited_types: Option<TokenSet>,
    visited_after_types: Option<TokenSet>,
}

impl RuleInstance {
    fn new(rule: Box<dyn RuleV2>) -> RuleInstance {
        RuleInstance {
            rule_id: rule.rule_id(),
            ignores_suppressions: rule.ignores_ktlint_suppressions(),
            can_stop: rule.traversal_state().is_some(),
            visited_types: rule.visited_types(),
            visited_after_types: rule.visited_after_types(),
            rule,
            stopped_at: None,
        }
    }

    fn visits(&self, entry_seq: u64) -> bool {
        self.stopped_at.is_none_or(|s| s >= entry_seq)
    }

    fn note_stop(&mut self, seq: u64) {
        if self.can_stop && self.stopped_at.is_none() && self.rule.traversal_state().is_some_and(|t| t.is_stopped()) {
            self.stopped_at = Some(seq);
        }
    }
}

pub(super) struct TraversalParts<'a, 't> {
    pub(super) ast: &'a mut Ast,
    pub(super) suppression_locator: &'a mut SuppressionLocator,
    pub(super) position_in_text_locator: &'a PositionInTextLocator<'t>,
    pub(super) lint_mode: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VisitChildNodesResult {
    Stop,
    Continue,
}

use VisitChildNodesResult::{Continue, Stop};

/// `executeRulesOnAST`: `beforeFirstNode` for all rules, the node walk, and `afterLastNode` for all rules
/// unless the walk was stopped.
pub(super) fn traverse<'a, 't, C: Deref<Target = EditorConfig>>(
    parts: TraversalParts<'a, 't>,
    rules: Vec<Box<dyn RuleV2>>,
    dispatch: &'a RuleDispatch,
    rule_editor_config: &dyn Fn(&dyn RuleV2) -> C,
    emit_and_approve: &mut EmitAndApprove<'_>,
) -> Result<(), RuleExecutionException> {
    let mut rules: Vec<RuleInstance> = rules.into_iter().map(RuleInstance::new).collect();
    for r in &mut rules {
        execute(&mut *r.rule, |rule| {
            let editor_config = rule_editor_config(&*rule);
            rule.before_first_node(&editor_config)
        })?;
        r.note_stop(0);
    }
    parts.suppression_locator.refresh_may_have_hints(parts.ast);
    let root = parts.ast.root();
    let mut traversal = Traversal {
        ast: parts.ast,
        suppression_locator: parts.suppression_locator,
        position_in_text_locator: parts.position_in_text_locator,
        lint_mode: parts.lint_mode,
        emit_and_approve,
        children: Vec::new(),
        seq: 0,
        dispatch,
        current_rule: Cell::new(NO_RULE),
        current_node: Cell::new(root),
    };
    let visit_child_nodes_result = catch_rule_panic(std::panic::AssertUnwindSafe(|| {
        traversal.execute_rules_on_node_recursively(root, &mut rules)
    })).map_err(|payload| {
        let index = traversal.current_rule.get();
        if index == NO_RULE {
            std::panic::resume_unwind(payload);
        }
        let node = traversal.current_node.get();
        let r = &rules[index];
        let (line, col) = if traversal.lint_mode {
            traversal.position_in_text_locator.locate(traversal.ast.utf16_offset(node, traversal.ast.start_offset(node)))
        } else {
            (0, 0)
        };
        RuleExecutionException { rule_id: r.rule_id, about: r.rule.about(), line, col, cause: panic_message(payload) }
    })?;
    if visit_child_nodes_result == Continue {
        for r in &mut rules {
            execute(&mut *r.rule, |rule| rule.after_last_node())?;
        }
    }
    Ok(())
}

const NO_RULE: usize = usize::MAX;

struct Traversal<'a, 't, 'e> {
    ast: &'a mut Ast,
    suppression_locator: &'a mut SuppressionLocator,
    position_in_text_locator: &'a PositionInTextLocator<'t>,
    lint_mode: bool,
    emit_and_approve: &'a mut EmitAndApprove<'e>,
    /// One stack of `getChildren(null)` snapshots for the whole walk, so it allocates nothing per node.
    children: Vec<NodeId>,
    seq: u64,
    dispatch: &'a RuleDispatch,
    current_rule: Cell<usize>,
    current_node: Cell<NodeId>,
}

impl Traversal<'_, '_, '_> {
    /// The rules of the call are those with `visits(entry_seq)`: upstream's `rules.filter { shouldContinue… }`.
    fn execute_rules_on_node_recursively(
        &mut self,
        node: NodeId,
        rules: &mut [RuleInstance],
    ) -> VisitChildNodesResult {
        self.seq += 1;
        let entry_seq = self.seq;
        if self.visit_before_child_nodes_for_all_rules(rules, node, entry_seq) == Continue
            && self.visit_children_recursively(node, rules) == Continue
            && self.visit_after_child_nodes_for_all_rules(rules, node, entry_seq) == Continue
        {
            Continue
        } else {
            Stop
        }
    }

    /// A node is not replaced when its visit starts and a skipped or suppressed hook changes nothing, so
    /// upstream's check after every rule is only needed after a hook that ran.
    fn visit_before_child_nodes_for_all_rules(
        &mut self,
        rules: &mut [RuleInstance],
        node: NodeId,
        entry_seq: u64,
    ) -> VisitChildNodesResult {
        let kind = self.ast.element_type(node);
        if VERIFY_VISITED_TYPES.load(Ordering::Relaxed) {
            // Validate skipped visits at the same point in rule order as the unfiltered walk.
            for (index, r) in rules.iter_mut().enumerate() {
                if !r.visits(entry_seq) {
                    continue;
                }
                if r.visited_types.is_some_and(|types| !types.contains(kind)) {
                    self.verify_skipped_visit(node, r);
                } else {
                    self.visit(node, index, r, true);
                    if has_been_replaced(self.ast, node) {
                        return Stop;
                    }
                }
            }
            return Continue;
        }
        for &idx in self.dispatch.rules_for(kind) {
            let index = usize::from(idx);
            let r = &mut rules[index];
            if !r.visits(entry_seq) {
                continue;
            }
            self.visit(node, index, r, true);
            if has_been_replaced(self.ast, node) {
                return Stop;
            }
        }
        Continue
    }

    /// A stopped child does not keep its siblings from being visited.
    fn visit_children_recursively(
        &mut self,
        node: NodeId,
        rules: &mut [RuleInstance],
    ) -> VisitChildNodesResult {
        let mut child_nodes_result = Continue;
        let start = self.children.len();
        self.ast.get_children(node, &mut self.children);
        let end = self.children.len();
        for i in start..end {
            let child_node = self.children[i];
            // Replaced while an earlier child was visited.
            if has_been_replaced(self.ast, child_node) || self.execute_rules_on_node_recursively(child_node, rules) == Stop {
                child_nodes_result = Stop;
            }
        }
        self.children.truncate(start);
        child_nodes_result
    }

    /// The children's visit may have replaced the node: upstream notices after the first rule's hook, which
    /// the engine skips for a rule without one.
    fn visit_after_child_nodes_for_all_rules(
        &mut self,
        rules: &mut [RuleInstance],
        node: NodeId,
        entry_seq: u64,
    ) -> VisitChildNodesResult {
        for position in 0..self.dispatch.after.len() {
            let index = usize::from(self.dispatch.after[position]);
            if !rules[index].visits(entry_seq) {
                continue;
            }
            if has_been_replaced(self.ast, node) && rules[..index].iter().any(|r| r.visits(entry_seq)) {
                return Stop;
            }
            if rules[index].visited_after_types.is_some_and(|types| !types.contains(self.ast.element_type(node))) {
                continue;
            }
            self.visit(node, index, &mut rules[index], false);
            if has_been_replaced(self.ast, node) {
                return Stop;
            }
        }
        if has_been_replaced(self.ast, node) && rules.iter().any(|r| r.visits(entry_seq)) {
            return Stop;
        }
        Continue
    }

    /// Runs a hook that `visited_types` excludes and panics if it emits or edits the tree.
    fn verify_skipped_visit(&mut self, node: NodeId, r: &mut RuleInstance) {
        let (rule_id, kind) = (r.rule_id, self.ast.element_type(node));
        let modification_count = self.ast.modification_count();
        r.rule.before_visit_child_nodes(self.ast, node, &mut |_, _, message, _| {
            panic!("{rule_id}: visited_types misses {kind:?} (emitted {message:?})")
        });
        assert_eq!(
            self.ast.modification_count(),
            modification_count,
            "{rule_id}: visited_types misses {kind:?} (edited the tree)"
        );
    }

    /// `visitChildNodes(node, rule, autocorrectHandler, childNodesVisitor)`.
    #[inline]
    fn visit(&mut self, node: NodeId, index: usize, r: &mut RuleInstance, before: bool) {
        self.current_rule.set(index);
        self.current_node.set(node);
        let root = self.ast.root();
        let rule_id = r.rule_id;
        if !self.suppression_locator.suppress(self.ast, root, node, rule_id, r.ignores_suppressions) {
            let emit_and_approve = &mut *self.emit_and_approve;
            let mut emit = |ast: &Ast, offset: usize, message: &str, can_be_auto_corrected: bool| {
                emit_and_approve(ast.utf16_offset(ast.tree_root(node), offset), rule_id, message, can_be_auto_corrected)
            };
            if before {
                r.rule.before_visit_child_nodes(self.ast, node, &mut emit);
            } else {
                r.rule.after_visit_child_nodes(self.ast, node, &mut emit);
            }
        }
        self.current_rule.set(NO_RULE);
        r.note_stop(self.seq);
    }
}

/// `ASTNode.hasBeenReplaced()`: without siblings and parent (or alone in a dummy holder), the node of the
/// original AST was replaced with a new one.
fn has_been_replaced(ast: &Ast, node: NodeId) -> bool {
    ast.element_type(node) != FILE
        && ast.tree_next(node).is_none()
        && ast.tree_prev(node).is_none()
        && ast.tree_parent(node).is_none_or(|parent| ast.element_type(parent) == DUMMY_HOLDER)
}

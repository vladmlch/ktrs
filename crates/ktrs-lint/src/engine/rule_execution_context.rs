//! Port of ktlint-rule-engine `internal/RuleExecutionContext.kt`: the parsed file, its `.editorconfig`
//! and enabled rules. Each group of rules (`RuleProviderSorter`) traverses the whole tree before the next
//! (`traversal.rs`); in 1.x mode each rule does (`rule_major.rs`).

use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};

use ktrs_ast::Ast;

use crate::editorconfig::{
    CODE_STYLE_PROPERTY, EditorConfig, EditorConfigProperty, PropertyRef, RuleExecution,
    create_rule_execution_editor_config_property,
};
use crate::engine::code::KtLintRuleException;
use crate::engine::internal_rules::KTLINT_SUPPRESSION_RULE_ID;
use crate::engine::position_in_text_locator::PositionInTextLocator;
use crate::engine::rule_dispatch::RuleDispatch;
use crate::engine::rule_panic::catch_rule_panic;
use crate::engine::rule_setup::RuleSetup;
use crate::engine::suppression_locator::SuppressionLocator;
use crate::rule::{About, AutocorrectDecision, RuleId, RuleV2};
use crate::rule_provider::RuleV2Provider;

mod create;
mod rule_major;
mod traversal;

pub(crate) use create::create_rule_execution_context;
use traversal::{TraversalParts, traverse};

static VERIFY_VISITED_TYPES: AtomicBool = AtomicBool::new(false);

/// Test hook: also run the `before_visit_child_nodes` calls that `visited_types` lets the engine skip,
/// panicking if one emits or edits (`GOLDEN_VERIFY_VISITED_TYPES=1` in `tests/golden`), and check the other
/// exact shortcuts against the full computation ([`verifying_shortcuts`]).
#[doc(hidden)]
pub fn set_verify_visited_types(enabled: bool) {
    VERIFY_VISITED_TYPES.store(enabled, Ordering::Relaxed);
}

/// Whether a shortcut must also compute the full answer and assert they agree (see [`set_verify_visited_types`]).
pub(crate) fn verifying_shortcuts() -> bool {
    VERIFY_VISITED_TYPES.load(Ordering::Relaxed)
}

/// `emitAndApprove(offset, ruleId, errorMessage, canBeAutoCorrected)`; `offset` in UTF-16 units.
pub type EmitAndApprove<'a> = dyn FnMut(usize, RuleId, &str, bool) -> AutocorrectDecision + 'a;

pub(crate) struct RuleExecutionContext<'a> {
    file_path_or_stdin: String,
    pub(crate) ast: Ast,
    /// The `.editorconfig` and the rules it enables.
    pub(crate) setup: Arc<RuleSetup>,
    /// Built from the original text and kept for every pass (so later positions are stale, as upstream).
    pub(crate) position_in_text_locator: Rc<PositionInTextLocator<'a>>,
    suppression_locator: SuppressionLocator,
}

struct RuleExecutionException {
    rule_id: RuleId,
    about: About,
    line: usize,
    col: usize,
    cause: String,
}

static MAX_LINE_LENGTH_RULE_ENABLED: LazyLock<EditorConfigProperty<RuleExecution>> =
    LazyLock::new(|| create_rule_execution_editor_config_property("standard:max-line-length", RuleExecution::Enabled));
static MAX_LINE_LENGTH_RULE_DISABLED: LazyLock<EditorConfigProperty<RuleExecution>> =
    LazyLock::new(|| create_rule_execution_editor_config_property("standard:max-line-length", RuleExecution::Disabled));

impl RuleExecutionContext<'_> {
    /// `executeRules(groupedRules, autocorrectHandler, emitAndApprove)`: each group of rules runs on the
    /// entire AST. `lint_mode`: the handler is a `NoAutocorrectHandler`.
    pub(crate) fn execute_rules(
        &mut self,
        grouped_rules: Vec<Vec<Box<dyn RuleV2>>>,
        lint_mode: bool,
        emit_and_approve: &mut EmitAndApprove<'_>,
    ) -> Result<(), KtLintRuleException> {
        if self.setup.ktlint_version.is_1_x() {
            for rule in grouped_rules.into_iter().flatten() {
                self.execute_rule_1_8(rule, lint_mode, emit_and_approve)?;
            }
            return Ok(());
        }
        debug_assert_eq!(grouped_rules.len(), self.setup.dispatch.len());
        for (index, rules) in grouped_rules.into_iter().enumerate() {
            // The suppression-only group rewrites ktlint directives. Never skip a mixed group.
            if rules.len() == 1 && rules[0].rule_id() == KTLINT_SUPPRESSION_RULE_ID && !self.ast.allocated_leaf_text_contains("ktlint") {
                continue;
            }
            self.execute_rules_on_ast(index, rules, lint_mode, emit_and_approve)?;
        }
        Ok(())
    }

    fn execute_rules_on_ast(
        &mut self,
        group: usize,
        rules: Vec<Box<dyn RuleV2>>,
        lint_mode: bool,
        emit_and_approve: &mut EmitAndApprove<'_>,
    ) -> Result<(), KtLintRuleException> {
        let setup = &self.setup;
        let parts = TraversalParts {
            ast: &mut self.ast,
            suppression_locator: &mut self.suppression_locator,
            position_in_text_locator: &self.position_in_text_locator,
            lint_mode,
        };
        let rule_editor_config = |rule: &dyn RuleV2| setup.rule_editor_config(rule);
        traverse(parts, rules, &setup.dispatch[group], &rule_editor_config, emit_and_approve).map_err(|e| self.to_ktlint_rule_exception(e))
    }

    fn to_ktlint_rule_exception(&self, e: RuleExecutionException) -> KtLintRuleException {
        KtLintRuleException {
            line: e.line,
            col: e.col,
            rule_id: e.rule_id.value().to_owned(),
            message: format!(
                "Rule '{}' throws exception in file '{}' at position ({}:{})\n   Rule maintainer: {}\n   Issue tracker  : {}\n   Repository     : {}",
                e.rule_id.value(),
                self.file_path_or_stdin,
                e.line,
                e.col,
                e.about.maintainer,
                e.about.issue_tracker_url,
                e.about.repository_url
            ),
            cause: e.cause,
        }
    }
}

/// The rule's view of the `.editorconfig`: its declared properties, the code style (needed for the
/// defaults) and whether `standard:max-line-length` runs (whether `max_line_length` applies at all).
pub(crate) fn rule_editor_config(
    editor_config: &EditorConfig,
    rule_providers: &[RuleV2Provider],
    rule: &dyn RuleV2,
) -> EditorConfig {
    let max_line_length_rule_loaded = rule_providers.iter().any(|p| p.rule_id().value() == "standard:max-line-length");
    let mut properties = rule.uses_editor_config_properties();
    properties.push(PropertyRef::from(&*CODE_STYLE_PROPERTY));
    properties.push(PropertyRef::from(if max_line_length_rule_loaded {
        &*MAX_LINE_LENGTH_RULE_ENABLED
    } else {
        &*MAX_LINE_LENGTH_RULE_DISABLED
    }));
    editor_config.filter_by(&properties)
}

/// One traversal of `rules` over `ast` with a fixed `editor_config` for every rule, in format mode;
/// public for measurements (the engine's traversal minus the per-rule `.editorconfig` view).
pub fn execute_rules(
    ast: &mut Ast,
    rules: Vec<Box<dyn RuleV2>>,
    editor_config: &EditorConfig,
    suppression_locator: &mut SuppressionLocator,
    emit_and_approve: &mut EmitAndApprove<'_>,
) -> Result<(), String> {
    let position_in_text_locator = PositionInTextLocator::new("");
    let parts = TraversalParts { ast, suppression_locator, position_in_text_locator: &position_in_text_locator, lint_mode: false };
    let dispatch = RuleDispatch::build(rules.iter().map(|r| (r.visited_types(), r.visits_after_child_nodes())));
    traverse(parts, rules, &dispatch, &|_| editor_config, emit_and_approve).map_err(|e| e.cause)
}

/// `rule.execute { }`: an exception outside a node visit has no position.
fn execute(rule: &mut dyn RuleV2, action: impl FnOnce(&mut dyn RuleV2)) -> Result<(), RuleExecutionException> {
    let (rule_id, about) = (rule.rule_id(), rule.about());
    catch_rule_panic(|| action(rule)).map_err(|payload| RuleExecutionException {
        rule_id,
        about,
        line: 0,
        col: 0,
        cause: panic_message(payload),
    })
}

pub(crate) fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_default()
}

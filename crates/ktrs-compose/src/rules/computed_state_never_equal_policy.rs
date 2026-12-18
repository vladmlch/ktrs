//! Port of `rules/ComputedStateNeverEqualPolicy.kt`.

use ktrs_ast::psi::{KtCallExpression, KtFile, KtParenthesizedExpression, KtQualifiedExpression};
use ktrs_ast::{Ast, NodeId};

use crate::core::compose_kt_config::ComposeKtConfig;
use crate::core::compose_kt_visitor::ComposeKtVisitor;
use crate::core::emitter::Emitter;
use crate::core::util::psi_elements::find_all_children;

pub struct ComputedStateNeverEqualPolicy;

impl ComposeKtVisitor for ComputedStateNeverEqualPolicy {
    // computedStateOf is also valid outside of composables (e.g. state holders), so we look at the whole file
    fn visit_file(&self, ast: &mut Ast, file: KtFile, emitter: &mut dyn Emitter, _config: &dyn ComposeKtConfig) {
        let never_equal_policies: Vec<NodeId> = find_all_children::<KtCallExpression>(ast, file.node())
            .into_iter()
            .filter(|it| callee_text(ast, *it).as_deref() == Some("computedStateOf"))
            .flat_map(|it| it.value_arguments(ast))
            .filter_map(|it| it.argument_expression(ast))
            .filter(|it| is_never_equal_policy_call(ast, *it))
            .collect();
        for expression in never_equal_policies {
            emitter.report(ast, expression, NEVER_EQUAL_POLICY_IN_COMPUTED_STATE, None);
        }
    }
}

fn callee_text(ast: &Ast, call: KtCallExpression) -> Option<String> {
    call.callee_expression(ast).map(|c| ast.text(c))
}

fn is_never_equal_policy_call(ast: &Ast, expression: NodeId) -> bool {
    if let Some(it) = KtParenthesizedExpression::cast(ast, expression) {
        it.expression(ast).is_some_and(|e| is_never_equal_policy_call(ast, e))
    } else if let Some(it) = KtQualifiedExpression::cast(ast, expression) {
        it.selector_expression(ast).is_some_and(|e| is_never_equal_policy_call(ast, e))
    } else if let Some(it) = KtCallExpression::cast(ast, expression) {
        callee_text(ast, it).as_deref() == Some("neverEqualPolicy")
    } else {
        false
    }
}

pub const NEVER_EQUAL_POLICY_IN_COMPUTED_STATE: &str = "\
Using `neverEqualPolicy()` with `computedStateOf` defeats all the skipping behavior it provides, as every change in the states it reads will invalidate its readers.
Use the default policy (or `referentialEqualityPolicy()`), or read the state directly instead.
See https://mrmans0n.github.io/compose-rules/rules/#do-not-use-neverequalpolicy-with-computedstateof for more information.";

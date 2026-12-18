//! Port of `ktlint/ComputedStateNeverEqualPolicyCheck.kt`.

use crate::ktlint::ktlint_rule::KtlintRule;
use crate::rules::computed_state_never_equal_policy::ComputedStateNeverEqualPolicy;

pub const CHECK: Option<fn() -> KtlintRule> = Some(computed_state_never_equal_policy_check);

pub fn computed_state_never_equal_policy_check() -> KtlintRule {
    KtlintRule::new("compose:computed-state-never-equal-policy-check", vec![], Box::new(ComputedStateNeverEqualPolicy))
}

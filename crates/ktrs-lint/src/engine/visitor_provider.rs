//! Ports of ktlint-rule-engine `internal/VisitorProvider.kt` and `internal/RuleProviderSorter.kt`.

use crate::editorconfig::KtlintVersion;
use crate::engine::internal_rules::KTLINT_SUPPRESSION_RULE_ID;
use crate::engine::rule_provider_sorter_1_8::get_sorted_rule_providers_1_8;
use crate::rule::{RuleId, RuleSetId, RuleV2};
use crate::rule_provider::RuleV2Provider;

/// `InternalRule.INTERNAL_RULESET_ID`.
const INTERNAL_RULESET_ID: RuleSetId = RuleSetId("internal");

/// `RuleProviderSorter.INDENT_GROUP`.
const INDENT_GROUP: [&str; 2] = ["standard:indent", "standard:string-template-indent"];

/// `RuleProviderSorter.getGroupedAndSortedRuleProviders`: sorted by group, then rule id; one list per group.
/// Each group runs on the whole AST before the next (`RuleExecutionContext.executeRules`).
pub fn get_grouped_and_sorted_rule_providers(rule_providers: &[RuleV2Provider]) -> Vec<Vec<RuleV2Provider>> {
    let mut sorted = rule_providers.to_vec();
    sorted.sort_by_key(|p| (group_id(p.rule_id()), p.rule_id().value()));
    let mut groups: Vec<Vec<RuleV2Provider>> = Vec::new();
    for provider in sorted {
        match groups.last_mut() {
            Some(group) if group_id(group[0].rule_id()) == group_id(provider.rule_id()) => group.push(provider),
            _ => groups.push(vec![provider]),
        }
    }
    groups
}

/// `RuleId.groupId()`: the index of the first `RuleGroup` whose predicate holds, -1 without one (an internal
/// rule other than the suppression rule).
pub fn group_id(rule_id: RuleId) -> i32 {
    let rule_set_id = rule_id.rule_set_id();
    let in_indent_group = INDENT_GROUP.contains(&rule_id.value());
    // INTERNAL_SUPPRESSION_RULE: its `ktlint-disable` migration climbs the tree to add annotations.
    if rule_id == KTLINT_SUPPRESSION_RULE_ID {
        0
    // STANDARD_EXCEPT_INDENT
    } else if rule_set_id == RuleSetId::STANDARD && !in_indent_group {
        1
    // CUSTOM
    } else if rule_set_id != INTERNAL_RULESET_ID && rule_set_id != RuleSetId::STANDARD {
        2
    // STANDARD_INDENT: wrapping rules change the lines whose indent the whitespace before them holds.
    } else if in_indent_group {
        3
    } else {
        -1
    }
}

/// `VisitorProvider(ruleProviders).rules`: fresh instances in execution order, one list per group.
pub struct VisitorProvider {
    rule_providers_grouped_and_sorted: Vec<Vec<RuleV2Provider>>,
}

impl VisitorProvider {
    pub fn new(rule_providers: &[RuleV2Provider]) -> VisitorProvider {
        VisitorProvider::for_version(rule_providers, KtlintVersion::V2_0)
    }

    /// With that release's sorter: 1.8 honours the rules' `VisitorModifier`s and has no groups (one list).
    pub fn for_version(rule_providers: &[RuleV2Provider], ktlint_version: KtlintVersion) -> VisitorProvider {
        VisitorProvider {
            rule_providers_grouped_and_sorted: if !ktlint_version.is_1_8() {
                get_grouped_and_sorted_rule_providers(rule_providers)
            } else if rule_providers.is_empty() {
                Vec::new()
            } else {
                vec![get_sorted_rule_providers_1_8(rule_providers)]
            },
        }
    }

    pub fn rules(&self) -> Vec<Vec<Box<dyn RuleV2>>> {
        self.rule_providers_grouped_and_sorted
            .iter()
            .map(|group| group.iter().map(RuleV2Provider::create_new_rule_instance).collect())
            .collect()
    }

    pub fn rule_ids(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.rule_providers_grouped_and_sorted.iter().flatten().map(|p| p.rule_id().value())
    }
}

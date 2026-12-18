//! Port of ktlint-rule-engine-core `RuleV2Provider.kt`.

use std::fmt;
use std::sync::Arc;

use ktrs_editorconfig::AnyPropertyType;

use crate::editorconfig::{KtlintVersion, PropertyRef};
use crate::rule::{RuleId, RuleV2, RunAfterRuleMode, VisitorModifier};

/// Creates a fresh [`RuleV2`] per traversal, so rules can keep state and files can be processed in parallel.
#[derive(Clone)]
pub struct RuleV2Provider {
    provider: Arc<dyn Fn() -> Box<dyn RuleV2> + Send + Sync>,
    rule_id: RuleId,
    uses_editor_config_properties: Vec<PropertyRef>,
    visitor_modifiers: &'static [VisitorModifier],
    /// One bit per KtlintVersion; unrestricted providers have all bits set.
    versions: u8,
    modifiers_since_1_8: bool,
}

fn version_bit(version: KtlintVersion) -> u8 {
    1 << version as u8
}

impl RuleV2Provider {
    /// `RuleV2Provider { ... }`: instantiates the rule once to learn its id and properties.
    pub fn new(provider: impl Fn() -> Box<dyn RuleV2> + Send + Sync + 'static) -> RuleV2Provider {
        let rule = provider();
        RuleV2Provider {
            rule_id: rule.rule_id(),
            uses_editor_config_properties: rule.uses_editor_config_properties(),
            visitor_modifiers: rule.visitor_modifiers(),
            provider: Arc::new(provider),
            versions: u8::MAX,
            modifiers_since_1_8: false,
        }
    }

    /// The rule exists only in `version`'s rule set (added, removed or redefined between releases).
    pub fn only_in(self, version: KtlintVersion) -> RuleV2Provider {
        RuleV2Provider { versions: version_bit(version), ..self }
    }

    pub(crate) fn only_in_versions(self, versions: &'static [KtlintVersion]) -> Self {
        let versions = versions.iter().fold(0, |mask, &v| mask | version_bit(v));
        Self { versions, ..self }
    }

    pub(crate) fn with_modifiers_since_1_8(self) -> Self {
        Self { modifiers_since_1_8: true, ..self }
    }

    pub fn runs_in(&self, version: KtlintVersion) -> bool {
        self.versions & version_bit(version) != 0
    }

    pub fn create_new_rule_instance(&self) -> Box<dyn RuleV2> {
        (self.provider)()
    }

    pub fn rule_id(&self) -> RuleId {
        self.rule_id
    }

    pub fn uses_editor_config_properties(&self) -> &[PropertyRef] {
        &self.uses_editor_config_properties
    }

    /// `RuleProvider.runAfterRules` (1.8).
    pub fn run_after_rules(&self) -> impl Iterator<Item = (RuleId, RunAfterRuleMode)> + '_ {
        self.visitor_modifiers.iter().filter_map(|m| match *m {
            VisitorModifier::RunAfterRule(rule_id, mode) => Some((rule_id, mode)),
            VisitorModifier::RunAsLateAsPossible => None,
        })
    }

    /// `RuleProvider.runAsLateAsPossible` (1.8).
    pub fn run_as_late_as_possible(&self) -> bool {
        self.visitor_modifiers.contains(&VisitorModifier::RunAsLateAsPossible)
    }
}

impl fmt::Debug for RuleV2Provider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RuleV2Provider({})", self.rule_id)
    }
}

/// The providers registered in `version`'s rule set.
pub fn rule_providers_in(rule_providers: &[RuleV2Provider], version: KtlintVersion) -> Vec<RuleV2Provider> {
    rule_providers
        .iter()
        .filter(|p| p.runs_in(version))
        .cloned()
        .map(|mut p| {
            if version.is_1_5() && p.modifiers_since_1_8 {
                p.visitor_modifiers = &[];
            }
            p
        })
        .collect()
}

/// `Collection<RuleV2Provider>.propertyTypes()`: the types of all properties the rules use.
pub fn property_types(rule_providers: &[RuleV2Provider]) -> Vec<&'static dyn AnyPropertyType> {
    let mut types: Vec<&'static dyn AnyPropertyType> = Vec::new();
    for t in rule_providers.iter().flat_map(|p| {
        p.uses_editor_config_properties
            .iter()
            .map(|u| u.property_type())
    }) {
        if !types.iter().any(|e| e.name() == t.name()) {
            types.push(t);
        }
    }
    types
}

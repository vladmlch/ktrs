use std::collections::BTreeSet;

use ktrs_lint::editorconfig::KtlintVersion;
use ktrs_lint::rule_provider::rule_providers_in;
use ktrs_lint::rules::standard_rule_providers;

fn rule_ids(version: KtlintVersion) -> Vec<String> {
    rule_providers_in(&standard_rule_providers(), version).iter().map(|p| p.rule_id().value().to_owned()).collect()
}

// StandardRuleSetProvider registers 107 rules in ktlint 2.0.0 and 101 in 1.8.0; a duplicate would run a
// rule twice per file.
#[test]
fn standard_rules_are_registered_once_each_per_version() {
    for (version, count) in [(KtlintVersion::V2_0, 107), (KtlintVersion::V1_8, 101)] {
        let ids = rule_ids(version);
        let unique: BTreeSet<&String> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len(), "duplicate rule ids registered for {version:?}");
        assert_eq!(ids.len(), count, "{version:?}");
    }
}

#[test]
fn rule_set_membership_differs_as_between_the_releases() {
    let (v1, v2): (BTreeSet<String>, BTreeSet<String>) =
        (rule_ids(KtlintVersion::V1_8).into_iter().collect(), rule_ids(KtlintVersion::V2_0).into_iter().collect());
    let only_1_8: Vec<&str> = v1.difference(&v2).map(String::as_str).collect();
    let only_2_0: Vec<&str> = v2.difference(&v1).map(String::as_str).collect();
    assert_eq!(
        only_1_8,
        [
            "standard:condition-wrapping",
            "standard:context-receiver-list-wrapping",
            "standard:discouraged-comment-location",
            "standard:no-semi",
        ]
    );
    assert_eq!(
        only_2_0,
        [
            "standard:annotation-ordering",
            "standard:blank-line-before-file-annotation",
            "standard:blank-line-before-imports",
            "standard:blank-line-before-package",
            "standard:call-expression-wrapping",
            "standard:context-parameter-list-wrapping",
            "standard:kdoc-delimiter",
            "standard:lambda-return",
            "standard:no-blank-line-at-start-of-file",
            "standard:semicolon",
        ]
    );
}

#[test]
fn standard_rule_provider_lookup() {
    use ktrs_lint::rules::standard_rule_provider;

    // With prefix
    let p1 = standard_rule_provider("standard:annotation-spacing");
    assert!(p1.is_some());
    assert_eq!(p1.unwrap().rule_id().value(), "standard:annotation-spacing");

    // Without prefix
    let p2 = standard_rule_provider("annotation-spacing");
    assert!(p2.is_some());
    assert_eq!(p2.unwrap().rule_id().value(), "standard:annotation-spacing");

    // Non-existent rule
    assert!(standard_rule_provider("nonexistent-rule").is_none());
    assert!(standard_rule_provider("standard:nonexistent-rule").is_none());
    assert!(standard_rule_provider("custom:annotation-spacing").is_none());
    assert!(standard_rule_provider("").is_none());
    assert!(standard_rule_provider("standard:").is_none());
    assert!(standard_rule_provider(":").is_none());
    assert!(standard_rule_provider("standard:standard:annotation-spacing").is_none());
    assert!(standard_rule_provider("annotation-spacing:extra").is_none());
}

#[test]
fn registration_15_matches_effective_jvm_ids() {
    let old: BTreeSet<_> = rule_ids(KtlintVersion::V1_8).into_iter().collect();
    for _ in 0..2 {
        let v = rule_ids(KtlintVersion::V1_5);
        let got: BTreeSet<_> = v.iter().cloned().collect();
        assert_eq!((v.len(), got.len()), (97, 97));
        assert!(got.is_subset(&old));
        assert_eq!(
            old.difference(&got).map(String::as_str).collect::<Vec<_>>(),
            [
                "standard:context-receiver-list-wrapping",
                "standard:expression-operand-wrapping",
                "standard:mixed-condition-operators",
                "standard:then-spacing",
            ]
        );
        assert_eq!(rule_ids(KtlintVersion::V2_0).len(), 107);
        assert_eq!(rule_ids(KtlintVersion::V1_8).len(), 101);
    }
}

#[test]
fn legacy_sorter_matches_15_execution_order_with_experimental_rules_enabled() {
    use ktrs_lint::engine::rule_provider_sorter_1_8::run_after_rule_filter;
    use ktrs_lint::engine::visitor_provider::VisitorProvider;

    // ktlint 1.5.0 --log-level=debug: 82 alphabetically sorted rules and 15 deferred
    // rules. In particular modifier-list-spacing doesn't yet depend on annotation.
    let version = KtlintVersion::V1_5;
    let providers = rule_providers_in(&standard_rule_providers(), version);
    let providers = run_after_rule_filter(providers).unwrap();
    let visitor = VisitorProvider::for_version(&providers, version);
    let ids = visitor.rule_ids().collect::<Vec<_>>();
    assert_eq!(visitor.rules().len(), 1);
    assert_eq!(ids.len(), 97);
    assert!(ids[..82].is_sorted());
    assert_eq!(
        ids[82..],
        [
            "standard:annotation",
            "standard:no-single-line-block-comment",
            "standard:wrapping",
            "standard:no-semi",
            "standard:class-signature",
            "standard:function-signature",
            "standard:argument-list-wrapping",
            "standard:chain-method-continuation",
            "standard:function-literal",
            "standard:trailing-comma-on-call-site",
            "standard:trailing-comma-on-declaration-site",
            "standard:indent",
            "standard:block-comment-initial-star-alignment",
            "standard:string-template-indent",
            "standard:max-line-length",
        ]
    );
}

#[test]
fn public_only_in_replaces_any_prior_version_restriction() {
    use ktrs_lint::editorconfig::KtlintVersion::{V1_5, V1_8, V2_0};
    use ktrs_lint::rules::standard_rule_provider;

    let provider = standard_rule_provider("no-semi").unwrap();
    assert!(provider.runs_in(V1_5) && provider.runs_in(V1_8));
    let restricted = provider.only_in(V2_0).only_in(V1_5);
    assert!(restricted.runs_in(V1_5));
    assert!(!restricted.runs_in(V1_8) && !restricted.runs_in(V2_0));
}

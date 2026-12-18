//! compose-rules' own rule tests as goldens: every `testdata/compose-rules/<rule-dir>/<case>` (format of
//! `crates/ktrs-lint/tests/golden/case.rs`, recorded on ktlint 2.0.0 with the compose-rules JAR) is linted and
//! formatted in 2.0 mode; ktlint 1.8.0 can't load the pinned release (research/27 "ktlint 1.8"). Rule ids resolve
//! over the standard and compose providers; cases of unported rules are skipped and counted.
//! Ratchet: the cases of `tests/golden-passing.txt` must pass; `UPDATE_PASSING=1 cargo test -p ktrs-compose --release
//! --test golden` rewrites it. `GOLDEN_FILTER=<substring>` runs a subset (no ratchet).

#[path = "../../../ktrs-lint/tests/golden/case.rs"]
mod case;
#[path = "../../../ktrs-lint/tests/golden/engine.rs"]
mod engine;
#[path = "../../../ktrs-lint/tests/golden/runner.rs"]
mod runner;

use std::env;
use std::path::Path;

use case::Case;
use ktrs_lint::RuleV2Provider;
use ktrs_lint::editorconfig::KtlintVersion;
use ktrs_lint::rules::standard_rule_provider;

#[test]
fn compose_rules_goldens() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = crate_dir.join("../../testdata/compose-rules");
    if !root.is_dir() {
        println!("no goldens under {}: nothing to check until the compose-rules goldens land", root.display());
        return;
    }
    let filter = env::var("GOLDEN_FILTER").ok();
    let cases: Vec<Case> = case::collect(&root)
        .iter()
        .map(|base| case::load(&root, base))
        .filter(|c| filter.as_ref().is_none_or(|f| c.name.contains(f.as_str())))
        .collect();

    let compose = ktrs_compose::compose_rule_providers();
    let resolve = |id: &str| -> Option<RuleV2Provider> {
        standard_rule_provider(id).or_else(|| compose.iter().find(|p| p.rule_id().value() == id).cloned())
    };
    let outcomes = runner::run_all(&cases, |case| {
        runner::run_case(case, || engine::setup(&case.options, &case.input, &resolve, &compose, Some(KtlintVersion::V2_0)))
    });
    let results: Vec<_> = cases.iter().map(|c| c.name.as_str()).zip(outcomes).collect();
    runner::print_summary(&results);
    runner::ratchet(&results, &crate_dir.join("tests/golden-passing.txt"), filter.is_some());
}

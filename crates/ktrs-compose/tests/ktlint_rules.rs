//! The `KtlintRule` adapter end to end through the engine (dispatch, emit offsets, `.editorconfig` gating, fixes),
//! and `KtlintComposeKtConfig`'s lookups. Parity with the jar: `tests/golden`.

use ktrs_compose::core::compose_kt_config::ComposeKtConfig;
use ktrs_compose::core::util::kotlin_utils::{to_camel_case, to_snake_case};
use ktrs_compose::ktlint::editor_config_properties::{
    CONTENT_EMITTERS_PROPERTY, CUSTOM_MODIFIERS, COMPOSE_PREVIEW_NAMING_ENABLED, ComposeProperty,
};
use ktrs_compose::ktlint::ktlint_compose_kt_config::KtlintComposeKtConfig;
use ktrs_ast::psi::EmbeddedKotlin;
use ktrs_editorconfig::Property;
use ktrs_lint::editorconfig::{KTLINT_VERSION_PROPERTY, KtlintVersion, PropertyRef};
use ktrs_lint::{AutocorrectDecision, Code, EditorConfig, EditorConfigDefaults, EditorConfigOverride, KtLintRuleEngine};

fn engine(overrides: Vec<(PropertyRef, Option<String>)>) -> KtLintRuleEngine {
    let editor_config_override = if overrides.is_empty() { EditorConfigOverride::empty() } else { EditorConfigOverride::from(overrides) };
    let editor_config_override = editor_config_override.with(&KTLINT_VERSION_PROPERTY, KtlintVersion::V2_0);
    KtLintRuleEngine::with_editor_config(ktrs_compose::compose_rule_providers(), EditorConfigDefaults::empty(), editor_config_override)
}

fn lint(engine: &KtLintRuleEngine, text: &str) -> Vec<String> {
    let mut rows = Vec::new();
    engine.lint(&Code::from_snippet(text, false), &mut |e| rows.push(format!("{}:{} {}", e.line, e.col, e.rule_id))).unwrap();
    rows
}

fn format(engine: &KtLintRuleEngine, text: &str) -> String {
    engine.format(&Code::from_snippet(text, false), &mut |_| AutocorrectDecision::AllowAutocorrect).unwrap()
}

fn preview_naming_enabled() -> Vec<(PropertyRef, Option<String>)> {
    vec![(PropertyRef::from(&*COMPOSE_PREVIEW_NAMING_ENABLED), Some("true".to_owned()))]
}

#[test]
fn reports_at_the_name_identifier_and_fixes_through_the_psi_factory() {
    // ModifierWithoutDefault reports the parameter (a PsiNameIdentifierOwner: its name's offset) and replaces it
    // with `KtPsiFactory.createParameter("<text> = Modifier")`.
    let engine = engine(Vec::new());
    let code = "@Composable\nfun Foo(@Ann modifier: Modifier) {}\n";
    assert_eq!(lint(&engine, code), ["2:14 compose:modifier-without-default-check"]);
    assert_eq!(format(&engine, code), "@Composable\nfun Foo(@Ann modifier: Modifier = Modifier) {}\n");
}

#[test]
fn a_declined_fix_leaves_the_code() {
    let engine = engine(Vec::new());
    let code = "@Composable\nfun Foo(@Ann modifier: Modifier) {}\n";
    let formatted = engine.format(&Code::from_snippet(code, false), &mut |_| AutocorrectDecision::NoAutocorrect).unwrap();
    assert_eq!(formatted, code);
}

#[test]
fn opt_in_rules_need_their_editorconfig_property() {
    let code = "@Preview\n@Composable\nprivate fun Foo() {}\n";
    assert!(lint(&engine(Vec::new()), code).is_empty());
    let engine = engine(preview_naming_enabled());
    assert_eq!(lint(&engine, code), ["3:13 compose:preview-naming"]);
    assert_eq!(format(&engine, code), "@Preview\n@Composable\nprivate fun FooPreview() {}\n");
}

#[test]
fn rename_preview_quotes_only_what_kotlin_2_5_0_does() {
    // As `ktlint-cli-2.0.0-all.jar -R ktlint-compose-0.7.0-all.jar -F`: `é` is an identifier letter, a space is not.
    let engine = engine(preview_naming_enabled());
    assert_eq!(format(&engine, "@Preview\n@Composable\nprivate fun Café() {}\n"), "@Preview\n@Composable\nprivate fun CaféPreview() {}\n");
    assert_eq!(
        format(&engine, "@Preview\n@Composable\nprivate fun `Screen example`() {}\n"),
        "@Preview\n@Composable\nprivate fun `Screen examplePreview`() {}\n"
    );
}

fn property(p: ComposeProperty, value: &str) -> Property {
    let ComposeProperty::String(lazy) = p else { panic!("a string property") };
    Property::new(p.name(), Some(std::sync::LazyLock::force(lazy).type_), Some(value))
}

#[test]
fn config_keys_values_and_the_memoization_quirk() {
    // ktlintKey = "compose_" + toSnakeCase(key); getList splits on ',' and ';' and trims; the cache is keyed by key
    // alone, so a getList after a getSet of the same key reads a Set `as? List` (null) and yields the default.
    assert_eq!(to_snake_case("contentEmittersDenylist"), "content_emitters_denylist");
    assert_eq!(to_camel_case("content_emitters"), "ContentEmitters");
    let editor_config = EditorConfig::new(vec![property(ComposeProperty::String(&CUSTOM_MODIFIERS), "A; B ,A")]);
    let config = KtlintComposeKtConfig::new(
        editor_config,
        vec![ComposeProperty::String(&CUSTOM_MODIFIERS), ComposeProperty::String(&CONTENT_EMITTERS_PROPERTY)],
        EmbeddedKotlin::V2_5_0,
    );
    assert_eq!(config.get_set("customModifiers", &[]), ["A", "B"]);
    assert_eq!(config.get_list("customModifiers", &["d".to_owned()]), ["d"]);
    assert_eq!(config.get_set("notMine", &["x".to_owned()]), ["x"]);
    assert!(config.get_boolean("customModifiers", true));
}

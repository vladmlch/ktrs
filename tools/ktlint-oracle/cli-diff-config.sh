# Sourced by cli-diff.sh: baseline, .editorconfig defaults, rule sets.

scenario baseline_create "" "" --relative --baseline=bl.xml src
scenario baseline_create_abs "" "" --baseline=out/bl.xml src
scenario baseline_valid "" "$baseline_xml" --relative --baseline=bl.xml src
scenario baseline_valid_abs "" "$baseline_xml" --baseline=bl.xml src
scenario baseline_format "" "$baseline_xml" -F --relative --baseline=bl.xml src
scenario baseline_garbage "" "printf 'garbage<' > bl.xml" --relative --baseline=bl.xml src
scenario baseline_truncated "" "printf '<baseline><file name=\"a\">' > bl.xml" --relative --baseline=bl.xml src
scenario baseline_empty "" ": > bl.xml" --relative --baseline=bl.xml src
scenario baseline_bad_line "" "printf '<baseline><file name=\"src/A.kt\"><error line=\"x\" column=\"1\" source=\"s\"/></file></baseline>' > bl.xml" --relative --baseline=bl.xml src
# 2.0.0 disallows a DOCTYPE (and exits 8 on any baseline it cannot parse); 1.8 skips it.
scenario baseline_doctype "" "printf '<?xml version=\"1.0\"?>\n<!DOCTYPE baseline>\n<baseline version=\"1.0\"></baseline>\n' > bl.xml" --relative --baseline=bl.xml src
scenario baseline_garbage_format "" "printf 'garbage<' > bl.xml" -F --relative --baseline=bl.xml src
scenario editorconfig_missing "" "" --relative --editorconfig=nothere src/A.kt
scenario editorconfig_file "" "" --relative --editorconfig=alt-editorconfig src/A.kt
scenario editorconfig_dir "" "" --relative --editorconfig=ec src/A.kt
scenario ruleset_missing "" "" -R nothere.jar src
scenario ruleset_not_jar "" "" -R src/A.kt src
scenario ruleset_debug "" "" -R src/A.kt --log-level=debug src
scenario ruleset_two "" "" --ruleset=src/A.kt,nothere.jar src
# 2.0.0 loads the baseline before the rule sets and the reporters.
scenario baseline_garbage_ruleset_missing "" "printf 'garbage<' > bl.xml" -R nothere.jar --baseline=bl.xml src
scenario baseline_garbage_rep_unknown "" "printf 'garbage<' > bl.xml" --reporter=nope --baseline=bl.xml src
scenario ruleset_missing_rep_unknown "" "" -R nothere.jar --reporter=nope --editorconfig=nothere src
# A real rule set JAR (RULESET_JAR=<path>): a compose-rules release ktrs runs natively, or any other, which ktrs
# hands to the ktlint jar (this script's $jar, through KTRS_KTLINT_JAR).
if [[ -n ${RULESET_JAR:-} ]]; then
  rs=$RULESET_JAR; command -v cygpath >/dev/null && rs=$(cygpath -m "$rs")
  export KTRS_KTLINT_JAR="$jar"
  [[ -n $bundled ]] && export JAVA_HOME="${bundled%/bin}"
  compose_kt='printf "@Composable\nfun Screen(modifier: Modifier, text: String) {\n    Text(text)\n    Text(text)\n}\n\n@Preview\n@Composable\nfun ScreenPreview(m: Modifier = Modifier) {\n    Row(modifier = m) {}\n}\n" > src/Compose.kt'
  scenario ruleset_jar_lint "" "$compose_kt" -R "$rs" --relative src
  scenario ruleset_jar_format "" "$compose_kt" -R "$rs" -F --relative src
  scenario ruleset_jar_json "" "$compose_kt" -R "$rs" --reporter=json src
  scenario ruleset_jar_stdin src/Compose.kt "$compose_kt" -R "$rs" --stdin
  scenario ruleset_jar_stdin_format src/Compose.kt "$compose_kt" -R "$rs" --stdin -F
  scenario ruleset_jar_ale src/Compose.kt "$compose_kt" --ruleset "$rs" --stdin
  scenario ruleset_jar_ale_fix src/Compose.kt "$compose_kt" --ruleset "$rs" --stdin --format
  scenario ruleset_jar_disabled "" "$compose_kt && printf 'ktlint_compose = disabled\n' >> .editorconfig" -R "$rs" --relative src
  scenario ruleset_jar_gen "" "" -R "$rs" generateEditorConfig --code-style=ktlint_official
fi

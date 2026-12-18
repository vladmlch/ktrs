#!/usr/bin/env bash
# Regenerates testdata/compose-rules/<rule-dir>/ (rule-dir = rule id with ':' -> '_', e.g. compose_modifier-missing-check), the
# parity goldens of crates/ktrs-compose, from compose-rules' own ktlint rule tests run on the real engine. Slow (JVM): run it
# in the background. Needs tools/sync-compose-rules.sh and tools/sync-ktlint.sh.
#   extract-goldens.sh [--no-copy]    # --no-copy leaves the cases in target/compose-rules-extract/cases
#
# The rule tests (rules/ktlint/src/test/.../ktlint/*CheckTest.kt) are compiled against the pinned ktlint's ktlint-test sources
# (third_party/ktlint) patched with the recording hook of tools/ktlint-tests/extract-goldens.sh (same CaseRecorder.kt, same
# case format: see there), and run with JUnit on the pinned ktlint-cli-<KTLINT_TAG>-all.jar plus the compose-rules -R jar.
# Tests that build a KtLintRuleEngine themselves get extract/RecordingKtLintRuleEngine.kt instead. Not recorded:
# ComposeRuleSetProviderTest (reflection checks of the rule set) and KtlintComposeKtConfigTest (unit test of the config
# reader): neither lints code.
#
# ktlint 2.0 only: ktlint 1.8.0 can't load this release (a RuleSetV2Provider JAR; research/27 "ktlint 1.8"), so there is
# nothing to record on it.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
compose="$root/third_party/compose-rules"
ktlint="$root/third_party/ktlint"
shared="$root/tools/ktlint-tests/extract"
lib="$root/tools/compose-rules/lib"
work="$root/target/compose-rules-extract"
maven=https://repo1.maven.org/maven2

pin=$(sed -n 's/^COMPOSE_RULES_TAG=v//p' "$root/tools/sync-compose-rules.sh")
compose_jar="$lib/ktlint-compose-$pin-all.jar"
[[ -f $compose_jar && -d $compose ]] || { echo "no compose-rules $pin jar or checkout; run tools/sync-compose-rules.sh" >&2; exit 1; }
jar="$root/tools/ktlint-oracle/lib/ktlint-cli-$(sed -n 's/^KTLINT_TAG=//p' "$root/tools/sync-ktlint.sh")-all.jar"
[[ -f $jar && -d $ktlint ]] || { echo "no ktlint jar or checkout; run tools/sync-ktlint.sh" >&2; exit 1; }
bin=$(ls -d "$root"/tools/jdk/*/bin 2>/dev/null | head -1 || true)
java=${bin:+$bin/}java

sep=: ; to_host() { echo "$1"; }
if command -v cygpath >/dev/null; then sep=';'; to_host() { cygpath -m "$1"; }; fi
cp_of() { local out="" f; for f in "$@"; do out+="$(to_host "$f")$sep"; done; echo "${out%$sep}"; }

fetch() { [[ -f $lib/$(basename "$1") ]] || curl -sfL -o "$lib/$(basename "$1")" "$maven/$1"; }
fetch org/junit/platform/junit-platform-console-standalone/6.1.3/junit-platform-console-standalone-6.1.3.jar
fetch org/assertj/assertj-core/3.27.7/assertj-core-3.27.7.jar
fetch net/bytebuddy/byte-buddy/1.18.3/byte-buddy-1.18.3.jar
fetch com/google/jimfs/jimfs/1.3.1/jimfs-1.3.1.jar
fetch com/google/guava/guava/33.4.8-jre/guava-33.4.8-jre.jar
fetch com/google/guava/failureaccess/1.0.3/failureaccess-1.0.3.jar
deps=("$jar" "$lib"/junit-platform-console-standalone-*.jar "$lib"/assertj-core-*.jar "$lib"/byte-buddy-*.jar
  "$lib"/jimfs-*.jar "$lib"/guava-*.jar "$lib"/failureaccess-*.jar "$compose_jar")

rm -rf "$work"; mkdir -p "$work/src/test" "$work/src/rules" "$work/classes" "$work/cases"
testsrc="$ktlint/ktlint-test/src/main/kotlin/io/github/ktlint/core/test"
for f in "$testsrc"/*.kt; do [[ $(basename "$f") == RuleSetProviderTest.kt ]] || cp "$f" "$work/src/test/"; done
cp "$shared/CaseRecorder.kt" "$shared/CaseNaming.kt" "$here/extract/RecordingKtLintRuleEngine.kt" "$work/src/test/"
cp -r "$shared/META-INF" "$work/classes/"
cp "$compose"/rules/ktlint/src/test/kotlin/io/nlopez/compose/rules/ktlint/*CheckTest.kt "$work/src/rules/"

# The recording hook, and @Poko (a compiler plugin) replaced by a data class; fail if upstream moved either anchor.
assert_that="$work/src/test/KtLintAssertThat.kt"
sed -i -e '/^import dev.drewhamilton.poko.Poko$/d' -e '/^@Poko$/d' -e 's/^public class LintViolation$/public data class LintViolation/' \
  -e '/^) : AbstractAssert<KtLintAssertThatAssertable, String>(code.content, KtLintAssertThatAssertable::class.java) {$/a\
    init {\
        CaseRecorder.record(\
            ruleProvider,\
            additionalRuleProviders,\
            code,\
            editorConfigOverride.enableExperimentalRules().extendWithRuleSetRuleExecutionsFor(setOf(ruleProvider).plus(additionalRuleProviders)),\
            KTLINT_TEST_FILE_SYSTEM.fileSystem,\
        )\
    }' "$assert_that"
grep -q 'CaseRecorder.record' "$assert_that" && grep -q '^public data class LintViolation' "$assert_that" \
  || { echo "KtLintAssertThat.kt anchors not found; update the sed patch" >&2; exit 1; }
direct=$(grep -l '^import io.github.ktlint.core.rule.engine.api.KtLintRuleEngine$' "$work"/src/rules/*.kt || true)
for f in $direct; do sed -i 's/\bKtLintRuleEngine(/io.github.ktlint.core.test.RecordingKtLintRuleEngine(/' "$f"; done

echo "compiling compose-rules tests..."
"$java" -Xmx4g -cp "$(to_host "$jar")" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler -no-stdlib -no-reflect -nowarn \
  -jvm-target 17 -Xfriend-paths="$(to_host "$compose_jar")" \
  -cp "$(cp_of "${deps[@]}")" -d "$(to_host "$work/classes")" "$(to_host "$work/src")"

echo "running compose-rules tests with the recorder..."
# One class path, not `-jar ... --class-path`: JUnit's Kotlin assertAll must see kotlin-stdlib (in the fat jar).
"$java" -Xss64m -Xmx4g -Dgolden.out="$(to_host "$work/cases")" -Djunit.jupiter.extensions.autodetection.enabled=true \
  -Dlogback.configurationFile="$(to_host "$root/tools/ktlint-oracle/logback.xml")" \
  -cp "$(cp_of "$work/classes" "${deps[@]}")" org.junit.platform.console.ConsoleLauncher execute \
  --select-package io.nlopez.compose.rules.ktlint \
  --details=summary --disable-banner > "$work/junit.log" 2>&1 || true
grep -aE '^\[ +[0-9]+ (tests|containers) (successful|failed|aborted|skipped)' "$work/junit.log" || tail -20 "$work/junit.log"

cases=$(find "$work/cases" -name '*.options' | wc -l)
echo "recorded $cases cases in $(find "$work/cases" -mindepth 1 -maxdepth 1 -type d | wc -l) rule dirs"
[[ ${1:-} == --no-copy ]] && exit
rm -rf "$root/testdata/compose-rules"; mkdir -p "$root/testdata/compose-rules"
find "$work/cases" -mindepth 1 -maxdepth 1 -type d -exec cp -r {} "$root/testdata/compose-rules/" \;

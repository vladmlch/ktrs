#!/usr/bin/env bash
# Differential test of the `ktlint` drop-in (crates/ktrs-cli/src/ktlint) against the ktlint CLI jar sync-ktlint.sh pins.
#   cli-diff.sh [path/to/ktlint-binary]   (default: target/release/ktlint, else target/debug/ktlint)
# Each scenario runs both tools on a fresh copy of the same fixture tree, from inside it, and compares
# stdout, stderr (log timestamps, the fixture's path and JVM stack frames masked), the exit code and the
# tree left behind. The fixture's root .editorconfig disables the standard rules ktrs hasn't ported
# (`ktrs lint --list-rules` vs the jar's RuleIds.java), so rule differences don't hide CLI ones.
# ONLY=<regex> selects scenarios, KEEP=1 keeps outputs, VERBOSE=1 prints diffs. Exit 1 on any mismatch not in KNOWN.
# KTLINT_VERSION=1.8: against the 1.8.0 jar (JAR=<path>, default lib/ktlint-cli-1.8.0-all.jar, fetched), ktrs in
# 1.8 mode through the fixture's `ktrs_ktlint_version = 1.8` (research/26-ktlint-18-mode.md). RULESET_JAR=<jar> adds
# the `ruleset_jar_*` scenarios (research/27-custom-rulesets-impl.md). KNOWN=<file> (default
# tools/parity/known-diffs/ktlint-cli.tsv): accepted mismatches as `<version><TAB><scenario>` lines, `#` comments for the
# reasons; a listed scenario that matches again fails as stale.
set -uo pipefail
# Known gap: under TERM_PROGRAM=vscode Mordant colours the jar's Clikt usage errors even when piped; ktrs never does.
unset TERM_PROGRAM
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
version=${KTLINT_VERSION:-2.0}
if [[ $version == 1.8 ]]; then
  jar=${JAR:-$here/lib/ktlint-cli-1.8.0-all.jar}
  [[ -f $jar ]] || curl -sfL --create-dirs -o "$jar" \
    https://repo1.maven.org/maven2/com/pinterest/ktlint/ktlint-cli/1.8.0/ktlint-cli-1.8.0-all.jar
  provider=com.pinterest.ktlint.ruleset.standard.StandardRuleSetProvider
else
  tag=$(sed -n 's/^KTLINT_TAG=//p' "$repo/tools/sync-ktlint.sh")
  jar=${JAR:-$here/lib/ktlint-cli-$tag-all.jar}
  [[ -f $jar ]] || "$repo/tools/sync-ktlint.sh" >&2
  provider=io.github.ktlint.core.ruleset.standard.StandardRuleSetProvider
fi
java=java
bundled=$(ls -d "$here"/../jdk/*/bin 2>/dev/null | head -1 || true)
if [[ -n $bundled ]]; then java="$bundled/java"; fi
ours=${1:-$(ls "$repo"/target/release/ktlint "$repo"/target/release/ktlint.exe "$repo"/target/debug/ktlint \
  "$repo"/target/debug/ktlint.exe 2>/dev/null | head -1)}
ours="$(cd "$(dirname "$ours")" && pwd)/$(basename "$ours")"
ktrs="$(dirname "$ours")/ktrs"
[[ -x $ktrs ]] || ktrs="$ktrs.exe"
command -v cygpath >/dev/null && jar=$(cygpath -m "$jar")
scratch=$(mktemp -d)
if [[ -n ${KEEP:-} ]]; then echo "outputs in $scratch"; else trap 'rm -rf "$scratch"' EXIT; fi

"$java" -cp "$jar" "$here/RuleIds.java" "$provider" 2>/dev/null | grep -a '^standard:' | sort > "$scratch/jar-rules"
"$ktrs" lint --list-rules --ktlint-version="$version" | tr -d '\r' | sort > "$scratch/our-rules"
unported=$(comm -23 "$scratch/jar-rules" "$scratch/our-rules")
echo "rules: $(wc -l < "$scratch/our-rules") ported, $(echo "$unported" | grep -c .) disabled on both sides"

fixture() {
  local w=$1
  mkdir -p "$w/src/sub" "$w/build" "$w/.hidden" "$w/ec/sub"
  {
    # `[*]`: an explicitly named non-Kotlin file is linted too.
    printf 'root = true\n\n[*]\n'
    [[ $version == 1.8 ]] && printf 'ktrs_ktlint_version = 1.8\n'
    for id in $unported; do printf 'ktlint_%s = disabled\n' "${id/:/_}"; done
  } > "$w/.editorconfig"
  printf 'fun foo( ) {\n  val x=1;\n}\n' > "$w/src/A.kt"
  printf 'import java.util.*\n\nval y = "a\\tb<&>" // \xc2\xa7 %%d\n' > "$w/src/sub/B.kt"
  printf 'val z = 1\n' > "$w/src/sub/CTest.kt"
  printf 'fun bad( {\n' > "$w/src/Bad.kt"
  printf 'plugins {\n  id("x")\n}\n' > "$w/src/build.gradle.kts"
  printf 'fun crlf( ) {\r\n  val a=1\r\n}\r\n' > "$w/src/Crlf.kt"
  printf 'fun foo( ) = 1\n' > "$w/build/C.kt"
  printf 'fun foo( ) = 1\n' > "$w/.hidden/D.kt"
  printf 'class Other {}\n' > "$w/src/Other.java"
  printf 'fun f() {\n    val a = 1\n}\n' > "$w/ec/sub/E.kt"
  printf '[*.kt]\nindent_size = 2\n' > "$w/ec/.editorconfig"
  printf '[*.kt]\nktlint_standard_no-semi = disabled\n' > "$w/alt-editorconfig"
  printf -- '--relative\nsrc/A.kt\n' > "$w/args.txt"
  printf 'fun a( ) = 1\n' > "$w/stdin.kt"
}

pass=0 fail=0 known=0
known_file=${KNOWN:-$repo/tools/parity/known-diffs/ktlint-cli.tsv}
is_known() { grep -v '^#' "$known_file" 2>/dev/null | grep -qxF "$version"$'\t'"$1"; }
# scenario <name> <stdin-file-or-empty> <setup-snippet-or-empty> <args...>
scenario() {
  local name=$1 stdin=$2 setup=$3; shift 3
  [[ -z ${ONLY:-} || $name =~ $ONLY ]] || return 0
  local tool dir
  for tool in jar ours; do
    dir="$scratch/$name/$tool"
    mkdir -p "$dir"
    fixture "$dir/w"
    [[ -n $setup ]] && (cd "$dir/w" && eval "$setup")
    local cmd=("$ours")
    [[ $tool == jar ]] && cmd=("$java" -jar "$jar")
    local input=/dev/null
    [[ -n $stdin ]] && input="$dir/w/$stdin"
    (cd "$dir/w" && "${cmd[@]}" "$@" < "$input" > "$dir/out.raw" 2> "$dir/err.raw"; echo $? > "$dir/code")
    local w_abs w_win; w_abs="$(cd "$dir/w" && pwd)"; w_win=$w_abs
    command -v cygpath >/dev/null && w_win=$(cygpath -m "$w_abs")
    for s in out err; do
      # JVM lambda identities (`RuleKt$$Lambda/0x…@1a2b`) differ per run; on Windows the tree shows as C:/… and C:\….
      # Stack frames also inside reporter strings (json escapes them as \n\tat ...); the JVM's pool thread
      # that takes a file is scheduling-dependent.
      grep -av $'^\tat \|^\t\.\.\. [0-9]* \\(more\\|common frames omitted\\)$' "$dir/$s.raw" \
        | sed -E -e 's/^[0-9]{2}:[0-9]{2}:[0-9]{2}\.[0-9]{3} /HH:MM:SS.mmm /' -e "s#$w_abs#<W>#g" -e "s#$w_win#<W>#g" \
        -e "s#${w_win//\//\\\\}#<W>#g" -e 's/\$\$Lambda\/0x[0-9a-f]+@[0-9a-f]+/$$Lambda@<id>/g' \
        -e 's/ktlint-backup\.[-0-9a-f]+/ktlint-backup.<hash>/' -e 's/\[pool-1-thread-[0-9]+\]/[pool-1-thread-N]/' \
        -e 's/\\n\\tat [^\\"]*//g' -e 's/\\n\\t\.\.\. [0-9]+ more//g' > "$dir/$s"
    done
    # Reports written into the tree can hold absolute paths too.
    grep -rlaF --exclude-dir=.git "$w_abs" "$dir/w" | while read -r f; do sed -i "s#$w_abs#<W>#g" "$f"; done
  done
  local a="$scratch/$name/jar" b="$scratch/$name/ours" bad=()
  cmp -s "$a/code" "$b/code" || bad+=("exit $(cat "$a/code") vs $(cat "$b/code")")
  cmp -s "$a/out" "$b/out" || bad+=(stdout)
  cmp -s "$a/err" "$b/err" || bad+=(stderr)
  diff -rq -x .git "$a/w" "$b/w" > /dev/null || bad+=("tree: $(diff -rq -x .git "$a/w" "$b/w" | head -3 | tr '\n' ';')")
  if ((${#bad[@]})) && is_known "$name"; then
    known=$((known + 1)); echo "KNOWN $name: ${bad[*]}"
  elif ((${#bad[@]})); then
    fail=$((fail + 1)); echo "MISMATCH $name: ${bad[*]}"
    if [[ -n ${VERBOSE:-} ]]; then diff "$a/out" "$b/out" | head -20; diff "$a/err" "$b/err" | head -20; fi
  elif is_known "$name"; then
    fail=$((fail + 1)); echo "STALE $name: identical now, remove it from $known_file"
  else
    pass=$((pass + 1))
  fi
}

git_repo='git init -q . && git config user.email t@t && git config user.name t'
baseline_xml='printf "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<baseline version=\"1.0\">\n    <file name=\"src/A.kt\">\n        <error line=\"1\" column=\"9\" source=\"standard:function-signature\" />\n        <error line=\"2\" column=\"10\" source=\"standard:no-semi\" />\n    </file>\n</baseline>\n" > bl.xml'

# Clikt: help, version, usage errors.
scenario help "" "" --help
scenario help_short "" "" -h
scenario version "" "" --version
scenario version_short "" "" -v
scenario help_gen "" "" generateEditorConfig --help
scenario help_pre_commit "" "" installGitPreCommitHook -h
scenario help_pre_push "" "" installGitPrePushHook --help
scenario unknown "" "" --bogus src
scenario typo "" "" --formt src
scenario typo_relative "" "" --relativ src
scenario short_group_unknown "" "" -Fz src
scenario flag_with_value "" "" --color=yes src
scenario missing_value "" "" --limit
scenario limit_zero "" "" --limit=0 src
scenario limit_not_int "" "" --limit=abc src
scenario limit_separate "" "" --limit 3 --relative src
scenario log_level_bad "" "" --log-level=foo src
scenario log_level_none "" "" --log-level=none src
scenario log_level_warn "" "" -l warn src
scenario log_level_attached "" "" -lerror src
scenario double_dash "" "" -- --relative
scenario argfile "" "" @args.txt
scenario argfile_missing "" "" @nope.txt
scenario interspersed "" "" src --relative
scenario help_wins "" "" --bogus --help
scenario version_wins "" "" --bogus -v
scenario help_wins_sub "" "" generateEditorConfig --bogus -h
# Options 2.0 removed: 1.8 still declares --code-style (an error when used); the other two were never registered.
scenario code_style "" "" --code-style=ktlint_official src
scenario code_style_bad "" "" --code-style=foo src
scenario code_style_help "" "" --code-style=foo --help
scenario code_style_typo "" "" --codestyle src
scenario disabled_rules_option "" "" --disabled_rules=no-semi src
scenario experimental_option "" "" --experimental src

# Patterns and file selection.
scenario no_args "" ""
scenario dot "" "" .
scenario dir "" "" src
scenario dir_relative "" "" --relative src
scenario dir_trailing_slash "" "" --relative src/
scenario file "" "" src/A.kt
scenario file_dot "" "" ./src/A.kt
scenario file_dot_relative "" "" --relative ./src/A.kt
scenario files_two "" "" --relative src/A.kt src/sub/B.kt
scenario file_and_missing "" "" --relative src/A.kt src/nope.kt
scenario missing "" "" nope.kt
scenario missing_dir "" "" nope/
scenario java_file "" "" src/Other.java
scenario glob "" "" --relative 'src/**/*.kt'
scenario glob_star "" "" --relative 'src/*.kt'
scenario glob_braces "" "" --relative 'src/**/*.{kt,kts}'
scenario glob_question "" "" --relative '?rc/*.kt'
scenario glob_class "" "" --relative 'src/[AB]*.kt'
scenario glob_negation "" "" --relative 'src/**/*.kt' '!src/**/*Test.kt'
scenario glob_negation_dir "" "" --relative 'src/**/*.kt' '!src/sub/**'
scenario negation_only "" "" --relative '!src/sub/**'
scenario parent_path "" "" --relative ../w/src/A.kt
scenario parent_glob "" "" --relative '../w/src/*.kt'
scenario hidden_explicit "" "" --relative .hidden/D.kt
scenario hidden_dir "" "" --relative .hidden
scenario build_dir "" "" --relative build
scenario kts "" "" --relative src/build.gradle.kts
scenario crlf "" "" --relative src/Crlf.kt
scenario editorconfig_nested "" "" --relative ec
# 2.0.0 walks for existing files too once there is a glob: walk order, no duplicates, hidden directories skipped.
scenario file_and_glob "" "" --relative src/sub/B.kt 'src/*.kt'
scenario file_twice_and_glob "" "" --relative src/A.kt src/A.kt 'src/sub/*.kt'
scenario hidden_file_and_glob "" "" --relative .hidden/D.kt 'src/*.kt'
scenario file_and_negation "" "" --relative src/A.kt '!src/sub/**'

# Lint and format.
scenario format "" "" -F src
scenario format_relative "" "" --format --relative src
scenario format_file "" "" -F src/A.kt
scenario format_crlf "" "" -F --relative src/Crlf.kt
scenario format_ignore "" "" -F --ignore-autocorrect-failures --relative src
scenario lint_ignore "" "" --ignore-autocorrect-failures --relative src
scenario format_force_lint "" "" -F --force-lint-after-format --relative src
scenario format_limit "" "" -F --limit=1 --relative src/A.kt
scenario limit "" "" --limit=2 --relative src
scenario format_no_rerun "" "" -F --no-rerun-format-after-autocorrect --relative src
scenario typo_no_rerun "" "" --no-rerun-format src

# Engine output: a rule crash (indent's "Stack should be empty", format only), a file that doesn't converge in
# 3 format runs, the engine's own warnings. Inputs: corpus files in cli-diff-data/ (Apache-2.0).
crash='mkdir -p crash && cp "$here/cli-diff-data/example-flow-09.kt" crash/'
converge='mkdir -p converge && cp "$here/cli-diff-data/AndroidDnsTest.kt" converge/'
scenario crash_format "" "$crash" -F crash
scenario crash_format_relative "" "$crash" -F --relative crash
scenario crash_lint "" "$crash" --relative crash
scenario crash_json "" "$crash" -F --relative --reporter=json crash
scenario crash_plain_group "" "$crash" -F --relative '--reporter=plain?group_by_file' crash
scenario crash_stdin crash/example-flow-09.kt "$crash" --stdin -F
scenario converge_format "" "$converge" -F --relative converge
scenario converge_stdin converge/AndroidDnsTest.kt "$converge" --stdin -F
scenario converge_lint "" "$converge" --relative converge
# Does not settle on 2.0.0 (a format run finds violations and leaves the text as is); wildcard import is reported twice.
not_converging='mkdir -p nc && printf '\''import a.*\n\nfun f(a: Boolean) {\n    if (a) {\n        g()\n    } else @Suppress("UnstableApiUsage") {\n        h()\n    }\n}\n'\'' > nc/NotConverging.kt'
scenario not_converging_format "" "$not_converging" -F --relative nc
scenario not_converging_format_abs "" "$not_converging" -F nc
scenario not_converging_no_rerun "" "$not_converging" -F --no-rerun-format-after-autocorrect --relative nc
scenario not_converging_json "" "$not_converging" -F --relative --reporter=json nc
scenario not_converging_stdin nc/NotConverging.kt "$not_converging" --stdin -F
scenario suppression_disabled "" "printf 'ktlint_internal_ktlint-suppression = disabled\n' >> .editorconfig" --relative src/A.kt

# Reporters.
scenario rep_plain "" "" --reporter=plain --relative src
scenario rep_group "" "" '--reporter=plain?group_by_file' --relative src
scenario rep_pad "" "" '--reporter=plain?pad' --relative src
scenario rep_group_pad "" "" '--reporter=plain?group_by_file&pad' --relative src
scenario rep_summary "" "" --reporter=plain-summary --relative src
scenario rep_summary_format "" "" --reporter=plain-summary -F --relative src
scenario rep_json "" "" --reporter=json --relative src
scenario rep_json_abs "" "" --reporter=json src
scenario rep_checkstyle "" "" --reporter=checkstyle --relative src
scenario rep_sarif "" "" --reporter=sarif --relative src
scenario rep_sarif_abs "" "" --reporter=sarif src
scenario rep_html "" "" --reporter=html --relative src
scenario rep_html_format "" "" --reporter=html -F --relative src
scenario rep_format "" "" --reporter=format --relative src
scenario rep_format_F "" "" --reporter=format -F --relative src
scenario rep_format_color "" "" --reporter=format --color --relative src
scenario rep_baseline "" "" --reporter=baseline --relative src
scenario rep_multiple "" "" --reporter=plain --reporter=json,output=out/r.json --reporter=checkstyle,output=cs.xml --relative src
scenario rep_output_abs "" "" --reporter=json,output=r.json src
scenario rep_duplicate "" "" --reporter=json --reporter=json --relative src/A.kt
scenario rep_unknown "" "" --reporter=nope src
scenario rep_unknown_after_output "" "" --reporter=json,output=first.json --reporter=nope src
scenario rep_artifact_missing "" "" --reporter=custom,artifact=nope.jar src
scenario rep_artifact_not_jar "" "" --reporter=custom,artifact=src/A.kt src
scenario rep_query_decode "" "" '--reporter=plain?group_by_file=true&x=a%20b' --relative src/A.kt
scenario color "" "" --color --relative src
scenario color_name "" "" --color --color-name=RED --relative src
scenario color_name_bad "" "" --color-name=FOO --relative src
scenario color_group "" "" --color '--reporter=plain?group_by_file' --relative src

# Stdin, patterns from stdin, editor integrations.
source "$here/cli-diff-stdin.sh"

# Baseline, .editorconfig defaults, rule sets (RULESET_JAR).
source "$here/cli-diff-config.sh"

# Subcommands.
scenario gen_missing "" "" generateEditorConfig
scenario gen_bad "" "" generateEditorConfig --code-style=foo
scenario gen_extra "" "" generateEditorConfig --code-style=ktlint_official extra
scenario gen_ktlint "" "" generateEditorConfig --code-style=ktlint_official
scenario gen_android "" "" generateEditorConfig --code-style android_studio
scenario gen_intellij "" "" generateEditorConfig --code-style=INTELLIJ_IDEA
scenario gen_after_args "" "" src generateEditorConfig --code-style=ktlint_official
scenario hook_no_git "" "" installGitPreCommitHook
scenario hook_pre_commit "" "$git_repo" installGitPreCommitHook
scenario hook_pre_push "" "$git_repo" installGitPrePushHook
scenario hook_backup "" "$git_repo && printf 'old hook' > .git/hooks/pre-commit" installGitPreCommitHook
scenario hook_hooks_path "" "$git_repo && git config core.hooksPath myhooks" installGitPrePushHook

echo "cli-diff: $pass identical, $known known, $fail mismatched of $((pass + known + fail)) scenarios"
((fail == 0))

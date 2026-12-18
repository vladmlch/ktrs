# 27 — Custom rule sets: jar hand-off and native compose-rules (2026-10-03)

Implements research/25's decision (memory `custom-ruleset-decision`): compose-rules runs natively, every other
custom JAR goes to the real ktlint jar. The hand-off works in both ktlint modes (2.0.0 default, 1.8.0; research/26);
the native port is a ktlint 2.0 rule set since compose-rules 0.7.0 (section B, "ktlint 1.8").

## A. Jar hand-off (`crates/ktrs-cli/src/ktlint/ktlint_jar.rs`, `jar_providers.rs`)

- Trigger, decided right after argument parsing and before stdin is read (`jvm_only_jar`): a `-R` JAR that
  declares a rule set provider the active version loads (1.8: `RuleSetProviderV3`; 2.0: `RuleSetV2Provider` or
  `RuleSetProviderV3`) and is not a native compose-rules release, or a `--reporter=…,artifact=` JAR declaring
  `ReporterProviderV2`. Not for the git-hook subcommands (they load no JARs). A missing path or a JAR without a
  provider stays native, with upstream's exact error (no JVM needed for those).
- Run: `java [Java 24+: --sun-misc-unsafe-memory-access=allow --enable-native-access=ALL-UNNAMED] -Xmx512m -jar
  <jar> <argv minus --ktlint-version>` in the same working directory; stdin/stdout/stderr inherited (Unix: `exec`),
  the exit code returned. Same flags as the release launcher script. An `@argfile` whose expansion holds
  `--ktlint-version` (`ktlint/hand_off_args.rs`) is replaced by a temporary argfile with the rest of its tokens
  (Clikt-quoted; still read by the jar's Clikt, so no launcher wildcard expansion applies), deleted after the run
  (no `exec` then); other argfiles pass through untouched. The jar's tokenizer was checked on quotes, `\`, spaces
  and `@@`.
- `ktrs lint -R <jar>[,<jar>]` (repeatable, unlike the drop-in's last-wins `-R`; `ktrs_lint.rs`): same loading code
  and trigger (`-R` and `--reporter=…,artifact=` JARs). A hand-off is meaningful because `ktrs lint` is the ktlint
  command with other flag names: it runs the jar with the equivalent ktlint argv (`ktlint_argv`: `--relative`,
  `--reporter=`, `--ruleset=a,b`, `--baseline=`, `--editorconfig=`, `--limit=`, `--stdin[-path]`, `--format`,
  patterns with a leading `@` doubled), so the output is what `ktrs lint` would print natively. `--list-rules`
  lists the native compose rules too and is a usage error with a JVM-only JAR. On Windows the hand-off's patterns
  go through the `java` launcher's wildcard expansion, which native `ktrs lint` doesn't do (same files in practice).
- The jar: the `ktlint` release asset (self-executing fat jar) of 1.8.0 or 2.0.0, picked by the run's
  `KtlintVersion`, downloaded with `curl` on first use to `%LOCALAPPDATA%\ktrs`, `~/Library/Caches/ktrs` or
  `$XDG_CACHE_HOME/ktrs` (`~/.cache/ktrs`) as `ktlint-<version>.jar`, SHA-256 pinned in source, via a per-process
  temp file and rename. `KTRS_KTLINT_JAR=<path>` overrides it (not checked; the user picks the version).
- `java`: `$JAVA_HOME/bin/java`, else `PATH`. Missing java, a failed download or a bad digest: one `ktrs: …` line on
  stderr naming the JAR that needed the JVM and what to do, exit 1. The first-run download prints one
  `ktrs: downloading ktlint … (once)` line on stderr — the only output the hand-off adds.

### Build tools

| Path | Covered? |
|---|---|
| `ktlint -R x.jar` (CLI, scripts, CI) | yes |
| pre-commit `ktlint` hook with `-R` in `args` | yes (it runs the binary) |
| Spotless `ktlint(v).customRuleSets(...)` | no: Spotless runs ktlint in-process on the JVM; nothing reaches the binary. The `java/` wrapper only provides a ktfmt step (`KtrsStep`) |
| ktlint-gradle `ktlintRuleset(...)`, kotlinter | no: in-process JVM (Gradle workers); `java/gradle-plugin` is a ktfmt-gradle drop-in, no ktlint tasks |
| Maven antrun `com.pinterest.ktlint.Main`, gantsign plugin | no: in-process JVM |

Those integrations keep working as before (they use real ktlint); covering them needs a ktrs ktlint step in
Spotless/Gradle first (research/08 B2/B3), which would then reuse this hand-off.

### Verified

`tools/ktlint-oracle/cli-diff.sh` with `RULESET_JAR=<jar>` adds 7 `ruleset_jar_*` scenarios (lint, -F, json,
stdin, stdin -F, `ktlint_compose = disabled`, generateEditorConfig). With compose-rules **0.6.6** (not native →
hand-off): `ruleset*` scenarios 11/11 identical vs ktlint 2.0.0-ALPHA-4 and 11/11 vs 1.8.0, on Windows and on
testbox (Linux, `exec` path). Unit tests cover argv filtering, launcher options, the missing-java error; CLI tests
the hand-off attempt for rule set and reporter JARs.

## B. Native compose-rules (`crates/ktrs-compose`)

- Pin: compose-rules **v0.7.0** (the first release built for ktlint 2.0.0; 0.6.10 is the last for ktlint 1.x),
  `tools/sync-compose-rules.sh` (`third_party/compose-rules` + `tools/compose-rules/lib/ktlint-compose-0.7.0-all.jar`
  and the Maven `ktlint-0.7.0.jar`); `upstream.yml` opens an issue when a newer release ships. 0.6.10 -> 0.7.0
  (2026-12-16): no rule logic change; `RuleV2`/`RuleSetV2Provider` (`io.github.ktlint.core.*`), the `Emitter` takes a
  nullable `autoCorrect` lambda instead of returning a `Decision` (`core/emitter.rs`), PreviewNaming renames through
  the name identifier leaf. 0.6.7 -> 0.6.8 (2026-10-22): new rule
  `modifier-should-be-forwarded-to-every-branch`, `KtPsiUtil.deparenthesize` on modifier arguments (Modifiers.kt,
  KtCallExpressions.kt, ModifierNotUsedAtRoot). 0.6.8 -> 0.6.10 (2026-12-15): new rule
  `computed-state-never-equal-policy-check` (36 rules), ParameterOrder is lenient only when the defaults are already
  sorted and the last parameter has none, `computedStateOf` needs `remember`.
- **ktlint 1.8** (checked 2026-12-16 with the real jars): the pinned release declares only a `RuleSetV2Provider`.
  - CLI: `ktlint-cli-1.8.0-all.jar -R ktlint-compose-0.7.0-all.jar` (lint, `-F`, `--stdin`, `generateEditorConfig`; the
    Maven and `-slim` jars too) prints one `ERROR … KtlintServiceLoader -- JAR file '<path>' is missing a class
    implementing interface '…RuleSetProviderV3' (run in debug mode for more information)` on stdout and exits 1 without
    linting. `--ktlint-version=1.8` does the same (`jar_providers.rs`: any `-R` JAR goes through `load_from_jar_file`
    with the V3 interface; test `ktlint_cli_1_8.rs`), so there is no 1.8 engine path into the port and no 1.8 goldens.
  - ktlint-gradle 14.2.0 on ktlint 1.8.0 (`tools/ktlint-gradle/parity.sh compose-maven compose-all`): the build lints
    with the standard rules only, no compose row and no message; the ktrs plugin does the same (`KtlintJars.ruleSetJars`
    finds no V3 provider and passes no `-R`).
  - Spotless `ktlint("1.8.0")` with the Maven artifact in `customRuleSets`: every file fails with an
    `ExceptionInInitializerError` (the artifact's ktlint 2.0 dependencies on ktlint 1.8.0's class path). `ktrs serve`
    answers `status=error` with its own message (`serve_ktlint.rs`; `SpotlessKtlintParityTest`). The LSP warns and
    lints without the JAR (`ktrs-lsp/src/ktlint.rs`).
  - compose-rules <= 0.6.10 is not native any more: both modes hand it to the real ktlint jar. The real 2.0.0 CLI
    loads such a 1.x JAR with the `RuleSetProviderV3` deprecation WARN and reports no compose row (its `ASTNode`
    moved to `com.intellij`, so the 1.x rules' visit overrides no longer match).
- Detection (`ktrs-compose/src/jar/`): SHA-256 of the sorted `name\tcrc32\tsize` lines of the JAR's
  `io/nlopez/compose/` file entries (directories excluded since 2026-10-03), read from the zip central directory (no
  inflating), matched against `ktrs_compose::NATIVE_JARS`. That identifies rule set id and release by content; renamed
  files still match. 0.7.0 has one fingerprint: the `-all.jar`, the `-slim.jar` and the Maven `ktlint` artifact hold
  the same classes (no `common-ktlint` artifact any more).
- Loading mirrors the jar: standard rules then the 36 compose rules (provider order), with `LoadRuleProviders`'
  debug lines for a `RuleSetV2Provider`.
- Port layout mirrors upstream, one Rust file per Kotlin file (`core/`, `core/util/`, `rules/`, `ktlint/` with the
  `KtlintRule` adapter, config, `.editorconfig` properties, the 36 `*Check`s); conventions in its `lib.rs`. PSI
  added to `crates/ktrs-ast/src/psi/` (KtAnnotated, KtCallExpression, KtParameter, KtPsiFactory subset, `getChildren`
  semantics, visibility, …; tests `crates/ktrs-ast/tests/psi_accessors.rs`). Two Kotlin 2.2.21 (1.8 jar) vs 2.4.10
  (2.0 jar) PSI differences are switched on the run's version (`EmbeddedKotlin`): `isIdentifier` on Latin-1
  letters (PreviewNaming's `setName` quoting) and `getContextParameters`.
- Engine fixes found on the way (apply to any rule set): CodeFormatter's "Format was not able to resolve all
  violations…" warnings (both cases) are now logged; 1.8 orders a custom rule set after the standard rules and
  before the `VisitorModifier` ones (now from the merged 1.8 `RuleProviderSorter`).

## Parity

Goldens: `tools/compose-rules-tests/extract-goldens.sh` records compose-rules' own ktlint tests on ktlint 2.0.0 (the
2.0 `CaseRecorder` of `tools/ktlint-tests/extract`), one variant per case: every rule dir of the 36 has cases, and
`cargo test -p ktrs-compose --release --test golden` passes all of them (count: its summary line).

Real code at 0.7.0 (2026-12-16, `tools/compose-rules/parity.sh`, now 2.0 only, ktlint 2.0.0 jar vs the `ci` build, dev
corpus 6,123 files): compose only 99 rows, with standard 236,327 rows; 0 rows on one side only, 0 `-F` files differing,
exit codes equal. The held-out tree was not rerun. The table below is the 0.6.7 run, testbox (ktlint-compare.sh, `-R ktlint-compose-0.6.7-all.jar` on both sides, style ktlint_official, lint
rows + `-F` trees; branch at 6c76ea2's code), when the port also ran in 1.8 mode:

| tree | mode | lint rows (jar) | only jar | only ktrs | `-F` files differing |
|---|---|--:|--:|--:|--:|
| dev corpus (6,123 files) | 1.8, compose only | 99 | 0 | 0 | 0 |
| | 1.8, with standard | 214,378 | 1 | 0 | 0 |
| | 2.0, compose only | 99 | 0 | 0 | 0 |
| | 2.0, with standard | 213,106 | 0 | 0 | 0 |
| held-out (15,287 files: compose-samples, accompanist, circuit, mosaic, …) | 1.8, compose only | 586 | 0 | 0 | 0 |
| | 1.8, with standard | 828,982 | 3 | 0 | 1 |
| | 2.0, compose only | 586 | 0 | 0 | 0 |
| | 2.0, with standard | 822,375 | 0 | 0 | 0 |

Exit codes equal everywhere. The 1.8 differences are the known KDoc-lexer rows of research/26 (standard
no-multi-spaces / no-trailing-spaces; Json.kt's ` * ` lines in `-F`), not compose. Held-out compose rows cover 25 of
the 34 rules (preview-public 120, parameter-naming 114, modifier-missing 83, … , 4 vm-injection).
cli-diff with 0.6.7 (native): identical, `ruleset_jar_format` included since ktrs names its file workers
`pool-1-thread-N` too (cli-diff masks N: thread assignment is nondeterministic upstream).

## How to run

- `tools/sync-compose-rules.sh`; `cargo test -p ktrs-compose --release` (goldens, `GOLDEN_FILTER`, `UPDATE_PASSING=1`).
- Goldens (JVM, ~10 min on testbox, background): `tools/sync-ktlint.sh && tools/compose-rules-tests/extract-goldens.sh`.
- Real code (testbox, background, ~1 h): `tools/compose-rules/parity.sh ~/work/ktlint-bench/bin/ktlint-1.8.0
  ~/work/ktlint-bench/bin/ktlint-2.0.0-ALPHA-4 target/release/ktlint <out> ~/work/ktlint-bench/corpus ~/work/holdout/tree`.
- CLI: `RULESET_JAR=<jar> [KTLINT_VERSION=1.8 JAR=…] tools/ktlint-oracle/cli-diff.sh` (a non-pinned compose release
  exercises the hand-off).
- Bumping the pin: change `COMPOSE_RULES_TAG`, port the upstream diff, regenerate goldens, replace the fingerprint in
  `NATIVE_JARS` (the `jar` unit tests check the `-all.jar` and the Maven artifact), rerun parity.sh.

## Remaining

- Build tools (Spotless, ktlint-gradle, kotlinter, Maven) can't reach either path until ktrs has a ktlint step there.
- Only the pinned release is native; older 0.4/0.5/0.6 releases hand off (could be added per release if their rule
  code is unchanged, by fingerprint + goldens).
- Fixed 2026-10-03: `ktrs lint` has `-R` (native compose-rules or hand-off, section A); a `--ktlint-version` inside
  an `@argfile` no longer reaches the jar. Tests: `crates/ktrs-cli/tests/ktrs_lint.rs`,
  `ktlint/hand_off_args/tests.rs`.
- Spotless Maven parity (`tools/spotless-maven/parity.sh`) has no compose scenario since 0.7.0: stock Spotless can only
  run ktlint 1.x, which fails on that jar. Add them back once Spotless runs ktlint 2.0.0.
- Absolute Windows glob outside the working directory (`C:/x/src/*.kt` run from `C:/y`): the jar lints the files, the
  `ktlint` binary says "No files matched". Not ktlint logic: the Windows `java` launcher expands `*`/`?` in arguments
  before `main` (the jar logs no `walkFileTree`; it gets `C:/x/src/A.kt` and takes the existing-file shortcut).
  ktlint's own `fileSequence` (same in ktrs) walks from the working directory, since a glob makes `Path.resolve` throw
  on Windows. Fixed 2026-10-03: both drop-ins expand arguments like the launcher (`ktrs-cli/src/java_launcher.rs`,
  JDK 21 `cmdtoargs.c` + `LauncherHelper.expandArgs`); 14 wildcard cases (abs/relative, `\`, `?`, no match, `**`)
  match the ktlint 2.0 and ktfmt 0.64 jars on Windows.

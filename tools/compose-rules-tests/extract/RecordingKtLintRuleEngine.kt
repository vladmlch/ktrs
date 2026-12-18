package io.github.ktlint.core.test

import io.github.ktlint.core.rule.engine.api.Code
import io.github.ktlint.core.rule.engine.api.EditorConfigOverride
import io.github.ktlint.core.rule.engine.api.EditorConfigOverride.Companion.EMPTY_EDITOR_CONFIG_OVERRIDE
import io.github.ktlint.core.rule.engine.api.KtLintRuleEngine
import io.github.ktlint.core.rule.engine.api.LintError
import io.github.ktlint.core.rule.engine.core.api.AutocorrectDecision
import io.github.ktlint.core.rule.engine.core.api.RuleV2Provider
import java.nio.file.FileSystems

/**
 * Stands in for `KtLintRuleEngine(...)` in tests that drive the engine directly instead of through KtLintAssertThat
 * (tools/compose-rules-tests/extract-goldens.sh rewrites the constructor call): records each linted/formatted [Code]
 * with tools/ktlint-tests/extract/CaseRecorder.kt (the first provider names the case directory), then delegates.
 */
public class RecordingKtLintRuleEngine(
    private val ruleProviders: Set<RuleV2Provider>,
    private val editorConfigOverride: EditorConfigOverride = EMPTY_EDITOR_CONFIG_OVERRIDE,
) {
    private val engine = KtLintRuleEngine(ruleProviders = ruleProviders, editorConfigOverride = editorConfigOverride)

    public fun lint(
        code: Code,
        callback: (LintError) -> Unit = { },
    ) {
        record(code)
        engine.lint(code, callback)
    }

    public fun format(
        code: Code,
        callback: (LintError) -> AutocorrectDecision,
    ): String {
        record(code)
        return engine.format(code, onAutocorrectDecision = callback)
    }

    private fun record(code: Code) =
        CaseRecorder.record(ruleProviders.first(), ruleProviders.drop(1).toSet(), code, editorConfigOverride, FileSystems.getDefault())
}

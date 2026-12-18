package io.github.hexay.ktrs.spotless;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

import com.diffplug.spotless.FileSignature;
import com.diffplug.spotless.FormatterStep;
import com.diffplug.spotless.Lint;
import com.diffplug.spotless.Provisioner;
import com.diffplug.spotless.kotlin.KtLintStep;
import io.github.hexay.ktrs.KtlintOptions;
import io.github.hexay.ktrs.KtlintSamples;
import io.github.hexay.ktrs.KtrsException;
import java.io.File;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/**
 * {@link KtrsKtlintStep} vs Spotless's own {@code ktlint("1.8.0")} step (real ktlint, in this JVM) on the same files
 * and options: the same formatted code, or the same lints, or the same exception message. Needs Gradle's
 * {@code spotless.ktlint.classpath}; inputs: {@link KtlintSamples}.
 */
class SpotlessKtlintParityTest {
    private static final String COMPOSE_RULES = "io.nlopez.compose.rules:ktlint:0.7.0";

    @TempDir
    Path dir;

    @Test
    void defaults() throws Exception {
        compare(Map.of(), null);
    }

    @Test
    void overridesSwitchToIntellijIdea() throws Exception {
        compare(Map.of("indent_size", 2, "ktlint_standard_no-wildcard-imports", "disabled", "not_a_property", 1), null);
    }

    @Test
    void overriddenCodeStyle() throws Exception {
        compare(Map.of("ktlint_code_style", "ktlint_official", "max_line_length", 80), null);
    }

    @Test
    void codeStyleFromTheEditorConfigPath() throws Exception {
        Path defaults = dir.resolve("defaults.editorconfig");
        Files.writeString(defaults, "[*.{kt,kts}]\nktlint_code_style = android_studio\nmax_line_length = 90\n");
        compare(Map.of("indent_size", 4), defaults.toFile());
    }

    /**
     * compose-rules 0.7.0 is a ktlint 2.0.0 rule set, which Spotless can't run: resolved into {@code customRuleSets}, its
     * dependencies break ktlint 1.8.0's class initializers on the first file. ktrs refuses the rule set there.
     */
    @Test
    void composeRulesForKtlint2FailOnKtlint18() throws Exception {
        assumeTrue(Files.isRegularFile(KtrsKtlintStepTest.COMPOSE_JAR), "needs tools/sync-compose-rules.sh");
        Provisioner provisioner = provisioner("spotless.ktlintCompose.classpath");
        KtlintOptions options = KtlintOptions.defaults().withCustomRuleSets(List.of(KtrsKtlintStepTest.COMPOSE_JAR.toFile()));
        File file = dir.resolve("A.kt").toFile();
        try (FormatterStep spotless = KtLintStep.create("1.8.0", provisioner, null, new TreeMap<>(), List.of(COMPOSE_RULES));
                FormatterStep ktrs = KtrsKtlintStep.create(options)) {
            assertThrows(LinkageError.class, () -> spotless.format("val x = 1\n", file));
            KtrsException e = assertThrows(KtrsException.class, () -> ktrs.format("val x = 1\n", file));
            assertTrue(e.getMessage().contains("which ktlint 1.8.0 can't load"), e.getMessage());
        }
    }

    private void compare(Map<String, Object> override, File editorConfig) throws Exception {
        Provisioner provisioner = provisioner("spotless.ktlint.classpath");
        FileSignature signature = editorConfig == null ? null : FileSignature.signAsList(editorConfig);
        KtlintOptions options = KtlintOptions.defaults().withEditorConfigOverride(override).withEditorConfigPath(editorConfig);
        Map<Path, String> inputs = KtlintSamples.write(dir);
        List<String> differences = new ArrayList<>();
        try (FormatterStep spotless = KtLintStep.create("1.8.0", provisioner, signature, new TreeMap<>(override), List.of());
                FormatterStep ktrs = KtrsKtlintStep.create(options)) {
            for (Map.Entry<Path, String> input : inputs.entrySet()) {
                File file = input.getKey().toFile();
                String expected = outcome(spotless, input.getValue(), file);
                String actual = outcome(ktrs, input.getValue(), file);
                if (!expected.equals(actual)) {
                    differences.add(dir.relativize(input.getKey()) + "\n--- spotless\n" + expected + "\n--- ktrs\n" + actual);
                }
            }
        }
        assertEquals(List.of(), differences, differences.size() + " of " + inputs.size() + " files differ");
    }

    /** The Gradle test task's resolved class path {@code property}, whatever coordinates Spotless asks for. */
    private static Provisioner provisioner(String property) {
        String classpath = System.getProperty(property);
        assumeTrue(classpath != null && !classpath.isEmpty(), "needs the Gradle test task's ktlint classpath");
        return (withTransitives, coordinates) -> {
            Set<File> files = new LinkedHashSet<>();
            Arrays.stream(classpath.split(File.pathSeparator)).map(File::new).forEach(files::add);
            return files;
        };
    }

    private static String outcome(FormatterStep step, String code, File file) {
        try {
            return "formatted:\n" + step.format(code, file);
        } catch (Exception e) {
            return e instanceof Lint.Has ? "lints: " + ((Lint.Has) e).getLints() : "error: " + e.getMessage();
        }
    }
}

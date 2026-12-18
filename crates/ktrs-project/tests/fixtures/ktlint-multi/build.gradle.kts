import org.jlleitschuh.gradle.ktlint.KtlintExtension

plugins {
    alias(libs.plugins.ktlint) apply false
}

subprojects {
    apply(plugin = "org.jlleitschuh.gradle.ktlint")
    configure<KtlintExtension> {
        version.set("2.0.0")
        android.set(true)
        additionalEditorconfig.set(mapOf("max_line_length" to "120"))
    }
}

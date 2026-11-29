// Root build for the JVM bindings (disarm-java + disarm-kotlin). Declares the shared
// Kotlin plugin version once (applied in the modules). Publishing uses Gradle's
// built-in `maven-publish` + `signing` (no external plugin — Gradle-9-native, and it
// resolves project() deps to POM coordinates correctly); the release workflow uploads
// the signed staging bundle to the Central Portal via its REST API.
plugins {
    kotlin("jvm") version "2.4.21" apply false
}

// The JVM the test suites run on. Each module compiles for the floor its toolchain declares,
// and without this Gradle also runs its tests there, so "JDK 21 or newer" would only ever be
// checked on 21. CI's java matrix passes `-PtestJdk=<major>` for every LTS it lists.
val testJdk = providers.gradleProperty("testJdk")
subprojects {
    tasks.withType<Test>().configureEach {
        val requested = testJdk.orNull ?: return@configureEach
        val major = requested.toIntOrNull()
            ?: throw GradleException("-PtestJdk takes a Java major version such as 25, not '$requested'")
        val toolchains = project.extensions.getByType<JavaToolchainService>()
        javaLauncher.set(toolchains.launcherFor { languageVersion.set(JavaLanguageVersion.of(major)) })
    }
}

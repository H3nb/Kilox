// SPDX-License-Identifier: GPL-3.0-only
plugins {
    id("com.android.application") version "9.0.1"
}

android {
    namespace = "org.kilox.android"
    compileSdk = 36
    ndkVersion = "30.0.16248370"

    defaultConfig {
        applicationId = "org.kilox.android"
        minSdk = 24
        targetSdk = 36
        versionCode = 1
        versionName = "0.1"
    }
}

val fixtures = rootProject.layout.projectDirectory.dir("../tests/fixtures")
abstract class BundleFixture : DefaultTask() {
    @get:InputFiles abstract val fixtureJars: ConfigurableFileCollection
    @get:OutputDirectory abstract val assets: DirectoryProperty

    @TaskAction
    fun bundle() {
        for (jar in fixtureJars) {
            jar.copyTo(assets.file(jar.name).get().asFile, overwrite = true)
        }
    }
}

androidComponents.onVariants { variant ->
    val bundleFixture = tasks.register<BundleFixture>("bundle${variant.name.replaceFirstChar { it.uppercase() }}Fixture") {
        fixtureJars.from(fixtures.file("android-embedding.jar"), fixtures.file("m3g-mixed-screen.jar"))
        assets.set(layout.buildDirectory.dir("generated/fixture-assets/${variant.name}"))
    }
    variant.sources.assets?.addGeneratedSourceDirectory(bundleFixture, BundleFixture::assets)
}

val nativeLibrary = layout.projectDirectory.file("src/main/jniLibs/arm64-v8a/libkilox_android.so")
tasks.register("checkNativeLibrary") {
    doLast {
        check(nativeLibrary.asFile.isFile) { "Build and stage libkilox_android.so as described in android/README.md." }
    }
}
tasks.named("preBuild") { dependsOn("checkNativeLibrary") }

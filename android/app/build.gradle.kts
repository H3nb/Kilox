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

val fixture = rootProject.layout.projectDirectory.file("../tests/fixtures/android-embedding.jar")
abstract class BundleFixture : DefaultTask() {
    @get:InputFile abstract val fixtureJar: RegularFileProperty
    @get:OutputDirectory abstract val assets: DirectoryProperty

    @TaskAction
    fun bundle() {
        fixtureJar.get().asFile.copyTo(assets.file("android-embedding.jar").get().asFile, overwrite = true)
    }
}

androidComponents.onVariants { variant ->
    val bundleFixture = tasks.register<BundleFixture>("bundle${variant.name.replaceFirstChar { it.uppercase() }}Fixture") {
        fixtureJar.set(fixture)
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

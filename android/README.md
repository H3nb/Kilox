# Android JNI binding

[NativeEngine.kt](app/src/main/java/org/kilox/android/NativeEngine.kt) declares the Kotlin interface to [kilox-android](../crates/kilox-android/). Keep the package and class name aligned with the JNI exports.

This repository contains no Android Player application or APK build. A future Android Player will target the new `kilox-ffi` interface.

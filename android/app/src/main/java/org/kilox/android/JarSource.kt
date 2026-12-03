// SPDX-License-Identifier: GPL-3.0-only
package org.kilox.android

import android.content.Context
import android.net.Uri
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.security.MessageDigest

internal sealed interface JarSource {
    data class Fixture(val mixed: Boolean) : JarSource
    data class Document(val uri: Uri) : JarSource
    data class PrivateFile(val name: String) : JarSource

    fun load(context: Context, badJar: Boolean): LoadedJar {
        val limit = NativeEngine.archiveLimit()
        val bytes = when (this) {
            is Fixture -> if (badJar) byteArrayOf(1, 2, 3) else {
                val name = if (mixed) "m3g-mixed-screen.jar" else "android-embedding.jar"
                context.assets.open(name).use { it.readJar(limit) }
            }
            is Document -> {
                val stream = context.contentResolver.openInputStream(uri)
                    ?: throw IOException("The selected document could not be opened")
                stream.use { it.readJar(limit) }
            }
            is PrivateFile -> {
                val directory = File(context.filesDir, "dev-jars").canonicalFile
                val file = File(directory, name).canonicalFile
                require(file.parentFile == directory && file.name.endsWith(".jar", ignoreCase = true)) {
                    "Use a JAR filename inside files/dev-jars"
                }
                file.inputStream().use { it.readJar(limit) }
            }
        }
        val records = if (this is Fixture) {
            if (mixed) "mixed-rms" else "embedding-rms"
        } else {
            val digest = MessageDigest.getInstance("SHA-256").digest(bytes)
                .joinToString("") { "%02x".format(it) }
            "games/$digest"
        }
        return LoadedJar(bytes, File(context.filesDir, records).absolutePath)
    }
}

internal data class LoadedJar(val bytes: ByteArray, val storagePath: String)

private fun InputStream.readJar(limit: Int): ByteArray {
    val output = ByteArrayOutputStream()
    val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
    var remaining = limit
    while (true) {
        val count = read(buffer, 0, minOf(buffer.size.toLong(), remaining.toLong() + 1).toInt())
        if (count == -1) return output.toByteArray()
        if (count > remaining) throw IOException("JAR exceeds the $limit-byte engine archive budget")
        output.write(buffer, 0, count)
        remaining -= count
    }
}

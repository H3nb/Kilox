// SPDX-License-Identifier: GPL-3.0-only
package org.kilox.android

import android.content.Context
import android.net.Uri
import java.io.File
import java.io.IOException

internal fun soundFontFile(context: Context) = File(context.filesDir, "soundfont.sf2")

internal fun updateSoundFont(context: Context, uri: Uri?) {
    val selected = soundFontFile(context)
    if (uri == null) {
        if (selected.exists() && !selected.delete()) throw IOException("Could not remove the SoundFont")
        return
    }
    val pending = File.createTempFile("soundfont-", ".pending", context.filesDir)
    try {
        val input = context.contentResolver.openInputStream(uri)
            ?: throw IOException("The SoundFont document could not be opened")
        val limit = NativeEngine.soundFontLimit()
        input.use { stream ->
            pending.outputStream().use { output ->
                val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
                var remaining = limit
                while (true) {
                    val count = stream.read(buffer)
                    if (count == -1) break
                    if (count > remaining) throw IOException("SoundFont exceeds the $limit-byte import budget")
                    output.write(buffer, 0, count)
                    remaining -= count
                }
            }
        }
        NativeEngine.validateSoundFont(pending.absolutePath)
        if (!pending.renameTo(selected)) throw IOException("Could not keep the SoundFont")
    } finally {
        pending.delete()
    }
}

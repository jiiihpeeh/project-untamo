package com.untamo.app

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.result.contract.ActivityResultContracts

/**
 * Owns the Storage Access Framework export flow (stopwatch CSV/XLSX). The
 * launcher is registered during MainActivity construction and results are
 * forwarded to the Rust bridge.
 */
internal class ExportSaver(
    private val activity: MainActivity,
    private val onResult: (result: String, location: String) -> Unit,
) {
    private var pendingBytes: ByteArray? = null
    private var pendingFilename: String? = null

    private val launcher = activity.registerForActivityResult(
        ActivityResultContracts.StartActivityForResult(),
    ) { result ->
        finishExportSave(result.resultCode, result.data)
    }

    fun save(filename: String, mimeType: String, bytes: ByteArray) {
        activity.runOnUiThread {
            if (pendingBytes != null) {
                report("error", "Another export is already in progress")
                return@runOnUiThread
            }
            pendingBytes = bytes
            pendingFilename = filename
            val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = mimeType
                putExtra(Intent.EXTRA_TITLE, filename)
            }
            try {
                launcher.launch(intent)
            } catch (err: Throwable) {
                pendingBytes = null
                pendingFilename = null
                report("error", err.message ?: "Could not open save dialog")
            }
        }
    }

    private fun finishExportSave(resultCode: Int, data: Intent?) {
        val bytes = pendingBytes
        val filename = pendingFilename ?: "untamo-export"
        pendingBytes = null
        pendingFilename = null
        if (resultCode != Activity.RESULT_OK) {
            report("cancelled", "")
            return
        }
        val uri = data?.data
        if (uri == null) {
            report("cancelled", "")
            return
        }
        if (bytes == null) {
            report("error", "Export data is no longer available")
            return
        }
        try {
            val stream = activity.contentResolver.openOutputStream(uri, "w")
                ?: throw IllegalStateException("Could not open the selected file")
            stream.use { output ->
                output.write(bytes)
                output.flush()
            }
            val name = exportDisplayName(uri) ?: filename
            report("saved", name)
        } catch (err: Throwable) {
            report("error", err.message ?: "Could not write export file")
        }
    }

    private fun exportDisplayName(uri: Uri): String? =
        try {
            activity.contentResolver
                .query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                ?.use { cursor ->
                    if (!cursor.moveToFirst()) {
                        null
                    } else {
                        val index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                        if (index >= 0) cursor.getString(index) else null
                    }
                }
        } catch (_: Throwable) {
            null
        }

    private fun report(result: String, location: String) {
        try {
            onResult(result, location)
        } catch (_: Throwable) {
        }
    }
}

package com.untamo.app

import android.util.Log
import androidx.camera.core.ImageProxy
import java.nio.ByteBuffer

private external fun nativeQrEngineStart(): Long
private external fun nativeQrEngineStop(session: Long)
private external fun nativeQrEngineDispose()
private external fun nativeQrEngineDecodeDirect(
    session: Long,
    buffer: ByteBuffer,
    width: Int,
    height: Int,
    rowStride: Int,
    pixelStride: Int,
    cropLeft: Int,
    cropTop: Int,
    cropRight: Int,
    cropBottom: Int,
    requestedZoom: Float,
): String?
private external fun nativeQrEngineDecodeArray(
    session: Long,
    data: ByteArray,
    width: Int,
    height: Int,
    rowStride: Int,
    pixelStride: Int,
    cropLeft: Int,
    cropTop: Int,
    cropRight: Int,
    cropBottom: Int,
    requestedZoom: Float,
): String?

/**
 * Pure-Rust QR decoding pipeline used by the Android scanner. The engine owns
 * session lifecycle/zoom/crop/decoding in Rust; Kotlin only forwards the
 * CameraX Y-plane buffer and returns the decoded payload (or null).
 */
internal object RustQrEngine {
    private const val TAG = "UntamoQrRust"

    fun start(): Long = nativeQrEngineStart()

    fun stop(session: Long) {
        if (session > 0) {
            nativeQrEngineStop(session)
        }
    }

    fun dispose() {
        nativeQrEngineDispose()
    }

    fun decode(image: ImageProxy, session: Long, zoom: Float): String? {
        if (session <= 0) return null
        val plane = image.planes.firstOrNull() ?: return null
        val width = image.width
        val height = image.height
        if (width <= 0 || height <= 0) return null
        val buffer = plane.buffer
        val rowStride = plane.rowStride
        val pixelStride = plane.pixelStride
        if (rowStride <= 0 || pixelStride <= 0) return null
        val crop = try {
            image.cropRect
        } catch (_: Exception) {
            null
        }
        val left = crop?.left ?: 0
        val top = crop?.top ?: 0
        val right = crop?.right ?: width
        val bottom = crop?.bottom ?: height
        return try {
            if (buffer.isDirect) {
                nativeQrEngineDecodeDirect(
                    session,
                    buffer,
                    width,
                    height,
                    rowStride,
                    pixelStride,
                    left,
                    top,
                    right,
                    bottom,
                    zoom,
                )
            } else {
                val duplicate = buffer.duplicate()
                val bytes = ByteArray(duplicate.remaining())
                duplicate.get(bytes)
                nativeQrEngineDecodeArray(
                    session,
                    bytes,
                    width,
                    height,
                    rowStride,
                    pixelStride,
                    left,
                    top,
                    right,
                    bottom,
                    zoom,
                )
            }
        } catch (err: Exception) {
            Log.w(TAG, "Rust QR decode failed", err)
            null
        }
    }
}

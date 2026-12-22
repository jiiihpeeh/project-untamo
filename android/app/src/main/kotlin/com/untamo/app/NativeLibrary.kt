package com.untamo.app

/**
 * Loads the shared native library once for every Kotlin bridge (MainActivity,
 * alarm receivers, push workers and audio callbacks).
 */
internal object NativeLibrary {
    init {
        System.loadLibrary("untamo_egui")
    }

    fun ensureLoaded() {
        // Touching the object triggers its initializer.
    }
}

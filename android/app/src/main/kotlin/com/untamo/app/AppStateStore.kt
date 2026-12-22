package com.untamo.app

import android.content.Context
import java.io.File

/**
 * Central location for the shared egui/core persistence paths on Android.
 * The Rust `untamo-core` code writes `state.json` and cached audio into this
 * directory, so every Kotlin component must resolve the same paths.
 */
internal object AppStateStore {
    private const val APP_DIR = "untamo-egui"
    private const val STATE_FILE = "state.json"
    private const val AUDIO_DIR = "audio"

    fun stateFile(context: Context): File =
        File(File(context.applicationContext.filesDir, APP_DIR), STATE_FILE)

    fun statePath(context: Context): String = stateFile(context).absolutePath

    fun audioDir(context: Context): File =
        File(File(context.applicationContext.filesDir, APP_DIR), AUDIO_DIR)
}

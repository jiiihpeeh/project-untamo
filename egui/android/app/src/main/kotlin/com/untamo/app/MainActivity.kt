package com.untamo.app

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.text.InputType
import android.view.inputmethod.EditorInfo
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.google.androidgamesdk.GameActivity
import com.google.androidgamesdk.gametextinput.State

class MainActivity : GameActivity() {
    companion object {
        init {
            System.loadLibrary("untamo_egui")
        }
    }

    private var lastImePassword: Boolean? = null

    private val cameraPermissionLauncher =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            nativeOnCameraPermission(granted)
        }

    private val notificationPermissionLauncher =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { _ -> }

    private external fun nativeSetInsets(
        top: Float,
        bottom: Float,
        left: Float,
        right: Float,
        ime: Float,
    )

    private external fun nativeOnImeState(
        text: String,
        selectionStart: Int,
        selectionEnd: Int,
        composingStart: Int,
        composingEnd: Int,
        dismiss: Boolean,
    )

    private external fun nativeRequestBack()

    private external fun nativeOnCameraPermission(granted: Boolean)

    private external fun nativeOnAlarmLaunch(alarmId: String)

    override fun onCreate(savedInstanceState: Bundle?) {
        WindowCompat.setDecorFitsSystemWindows(window, false)
        super.onCreate(savedInstanceState)

        val controller = WindowInsetsControllerCompat(window, window.decorView)
        controller.isAppearanceLightStatusBars = true
        controller.isAppearanceLightNavigationBars = true

        val decorView = window.decorView
        ViewCompat.setOnApplyWindowInsetsListener(decorView) { _, insets ->
            val density = resources.displayMetrics.density.takeIf { it > 0f } ?: 1f
            val bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or
                    WindowInsetsCompat.Type.displayCutout(),
            )
            val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
            nativeSetInsets(
                bars.top / density,
                bars.bottom / density,
                bars.left / density,
                bars.right / density,
                ime.bottom / density,
            )
            insets
        }
        ViewCompat.requestApplyInsets(decorView)

        onBackPressedDispatcher.addCallback(
            this,
            object : OnBackPressedCallback(true) {
                override fun handleOnBackPressed() {
                    nativeRequestBack()
                }
            },
        )

        handleAlarmLaunch(intent)
        AlarmScheduler.sync(this)
        PushManager.start(applicationContext)
        requestNotificationPermissionIfNeeded()
    }

    override fun onResume() {
        super.onResume()
        PushManager.emitStatus(applicationContext)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleAlarmLaunch(intent)
    }

    private fun handleAlarmLaunch(intent: Intent?) {
        val alarmId = intent?.getStringExtra(AlarmScheduler.EXTRA_ALARM_ID) ?: return
        if (alarmId.isNotEmpty()) {
            nativeOnAlarmLaunch(alarmId)
            intent.removeExtra(AlarmScheduler.EXTRA_ALARM_ID)
        }
    }

    private fun notificationPermissionGranted(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    private fun requestNotificationPermissionIfNeeded() {
        if (!notificationPermissionGranted()) {
            notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    /** Called when the user opts into system notifications in Settings. */
    fun requestNotificationPermission() {
        if (notificationPermissionGranted()) return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            shouldShowRequestPermissionRationale(Manifest.permission.POST_NOTIFICATIONS)
        ) {
            notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            openNotificationSettings()
        }
    }

    fun openNotificationSettings() {
        val intent = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).apply {
                putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
            }
        } else {
            Intent(
                Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.parse("package:$packageName"),
            )
        }
        try {
            startActivity(intent)
        } catch (_: Throwable) {
        }
    }

    fun showAppNotification(title: String, body: String): Boolean =
        AppNotifications.show(this, title, body)

    fun requestCameraPermission() {
        cameraPermissionLauncher.launch(Manifest.permission.CAMERA)
    }

    fun playAudio(track: String, bytes: ByteArray, volume: Float, repeat: Boolean) {
        AudioPlaybackService.start(this, track, bytes, volume, repeat)
    }

    fun stopAudio() {
        AudioPlaybackService.stop(this)
    }

    fun setAudioVolume(volume: Float) {
        AudioPlaybackService.setVolume(volume)
    }

    fun rescheduleAlarm() {
        AlarmScheduler.sync(this)
    }

    fun clearAlarmNotification() {
        AlarmScheduler.clearFiringNotification(this)
    }

    fun requestPushEnable() {
        PushManager.enable(applicationContext)
    }

    fun requestPushDisable() {
        PushManager.disable(applicationContext)
    }

    fun requestPushStatus() {
        PushManager.emitStatus(applicationContext)
    }

    override fun stateChanged(state: State, dismiss: Boolean) {
        super.stateChanged(state, dismiss)
        nativeOnImeState(
            state.text ?: "",
            state.selectionStart,
            state.selectionEnd,
            state.composingRegionStart,
            state.composingRegionEnd,
            dismiss,
        )
    }

    /**
     * Called from Rust via JNI when the focused egui text field changes so
     * GameActivity's InputConnection operates on the current field text and
     * cursor/selection.
     */
    fun getClipboardText(): String {
        val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        val clip = clipboard.primaryClip ?: return ""
        if (clip.itemCount == 0) return ""
        return clip.getItemAt(0).coerceToText(this)?.toString() ?: ""
    }

    fun setClipboardText(text: String) {
        val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        clipboard.setPrimaryClip(ClipData.newPlainText("Untamo", text))
    }

    fun setImeState(text: String, selectionStart: Int, selectionEnd: Int, password: Boolean) {
        if (lastImePassword != password) {
            lastImePassword = password
            val inputType = if (password) {
                InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            } else {
                InputType.TYPE_CLASS_TEXT
            }
            setImeEditorInfoFields(inputType, EditorInfo.IME_ACTION_DONE, 0)
        }
        setTextInputState(State(text, selectionStart, selectionEnd, -1, -1))
    }
}

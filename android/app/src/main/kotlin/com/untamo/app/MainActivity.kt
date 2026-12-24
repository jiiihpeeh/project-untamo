package com.untamo.app

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.text.InputType
import android.view.HapticFeedbackConstants
import android.view.ViewGroup
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.widget.Toast
import androidx.core.content.FileProvider
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.google.androidgamesdk.GameActivity
import com.google.androidgamesdk.gametextinput.State
import java.io.File

class MainActivity : GameActivity() {
    companion object {
        init {
            NativeLibrary.ensureLoaded()
        }

        @Volatile
        private var instance: MainActivity? = null

        @Volatile
        private var foreground = false

        fun isInForeground(): Boolean = foreground

        fun clearAlarmLockScreenIfAny() {
            instance?.clearAlarmOverLockScreen()
        }
    }

    private var lastImePassword: Boolean? = null

    private val exportSaver = ExportSaver(this) { result, location ->
        nativeOnExportSaveResult(result, location)
    }

    private val qrScanner = QrScannerController(
        this,
        { qrPreviewParent() },
        object : QrScannerCallbacks {
            override fun onScanned(code: String) {
                nativeOnQrScanned(code)
            }

            override fun onScanStarted(maxZoom: Float) {
                nativeOnQrScanStarted(maxZoom)
            }

            override fun onZoomChanged(zoom: Float, maxZoom: Float) {
                nativeOnQrZoomChanged(zoom, maxZoom)
            }

            override fun onScanFailed(message: String) {
                nativeOnQrScanFailed(message)
            }
        },
    )

    private val cameraPermissionLauncher =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            nativeOnCameraPermission(granted)
        }

    private val notificationPermissionLauncher =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { _ ->
            emitPermissionStatus()
        }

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

    private external fun nativeOnNotificationRoute(route: String, reminderId: String)

    private external fun nativeOnPermissionStatus(statusJson: String)

    private external fun nativeOnExportSaveResult(result: String, location: String)

    private external fun nativeOnQrScanned(code: String)

    private external fun nativeOnQrScanStarted(maxZoom: Float)

    private external fun nativeOnQrZoomChanged(zoom: Float, maxZoom: Float)

    private external fun nativeOnQrScanFailed(message: String)

    override fun onCreate(savedInstanceState: Bundle?) {
        WindowCompat.setDecorFitsSystemWindows(window, false)
        super.onCreate(savedInstanceState)
        instance = this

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
        handleNotificationRoute(intent)
        AlarmScheduler.ensureAlarmChannel(this)
        AlarmScheduler.sync(this)
        ReminderScheduler.sync(this)
        BaselineSync.ensureScheduled(this)
        PushManager.start(applicationContext)
        requestNotificationPermissionIfNeeded()
        emitPermissionStatus()
    }

    override fun onResume() {
        super.onResume()
        foreground = true
        // Permissions (such as exact alarms) may have changed while in system
        // settings; recompute the native schedules on every resume.
        AlarmScheduler.sync(this)
        ReminderScheduler.sync(this)
        PushManager.emitStatus(applicationContext)
        emitPermissionStatus()
    }

    override fun onPause() {
        super.onPause()
        foreground = false
        // Persisted Rust state is saved on every mutation; re-sync the native
        // alarm/reminder plans and periodic baseline job when the UI backgrounds.
        AlarmScheduler.sync(this)
        ReminderScheduler.sync(this)
        BaselineSync.ensureScheduled(this)
    }

    fun hapticFeedback() {
        window.decorView.performHapticFeedback(HapticFeedbackConstants.CONTEXT_CLICK)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleAlarmLaunch(intent)
        handleNotificationRoute(intent)
    }

    override fun onDestroy() {
        qrScanner.dispose()
        if (instance === this) {
            instance = null
        }
        super.onDestroy()
    }

    private fun handleAlarmLaunch(intent: Intent?) {
        val alarmId = intent?.getStringExtra(AlarmScheduler.EXTRA_ALARM_ID) ?: return
        if (alarmId.isNotEmpty()) {
            val dueAt = intent.getLongExtra(AlarmScheduler.EXTRA_DUE_AT, 0L)
            intent.removeExtra(AlarmScheduler.EXTRA_ALARM_ID)
            intent.removeExtra(AlarmScheduler.EXTRA_DUE_AT)
            if (AlarmScheduler.isRecentlyDismissed(this, alarmId)
                || !AlarmScheduler.isAlarmOccurrenceCurrent(this, alarmId, dueAt)
            ) {
                clearAlarmOverLockScreen()
                return
            }
            showAlarmOverLockScreen()
            nativeOnAlarmLaunch(alarmId)
        }
    }

    private fun handleNotificationRoute(intent: Intent?) {
        val route = intent?.getStringExtra(AppNotifications.EXTRA_ROUTE) ?: return
        if (route.isBlank()) return
        val reminderId = intent.getStringExtra(AppNotifications.EXTRA_REMINDER_ID).orEmpty()
        intent.removeExtra(AppNotifications.EXTRA_ROUTE)
        intent.removeExtra(AppNotifications.EXTRA_REMINDER_ID)
        nativeOnNotificationRoute(route, reminderId)
    }

    private fun qrPreviewParent(): ViewGroup? =
        (mSurfaceView?.parent as? ViewGroup)
            ?: findViewById<ViewGroup>(android.R.id.content)

    fun showAlarmOverLockScreen() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
            setShowWhenLocked(true)
            setTurnScreenOn(true)
        } else {
            @Suppress("DEPRECATION")
            window.addFlags(
                WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or
                    WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON,
            )
        }
    }

    private fun clearAlarmOverLockScreen() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
            setShowWhenLocked(false)
            setTurnScreenOn(false)
        } else {
            @Suppress("DEPRECATION")
            window.clearFlags(
                WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or
                    WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON,
            )
        }
    }

    fun emitPermissionStatus() {
        val json = PermissionStatus.buildJson(applicationContext)
        try {
            nativeOnPermissionStatus(json)
        } catch (_: Throwable) {
        }
    }

    fun requestPermissionStatus() {
        emitPermissionStatus()
    }

    fun openFullScreenIntentSettings() {
        SystemSettingsNavigator.openFullScreenIntentSettings(this)
    }

    fun openExactAlarmSettings() {
        SystemSettingsNavigator.openExactAlarmSettings(this)
    }

    fun openAlarmChannelSettings() {
        SystemSettingsNavigator.openAlarmChannelSettings(this)
    }

    fun openBatteryOptimizationSettings() {
        if (SystemSettingsNavigator.openBatteryOptimizationSettings(this)) {
            emitPermissionStatus()
        }
    }

    private fun requestNotificationPermissionIfNeeded() {
        if (!PermissionStatus.notificationPermissionGranted(this)) {
            notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    /** Called when the user opts into system notifications in Settings. */
    fun requestNotificationPermission() {
        if (PermissionStatus.notificationPermissionGranted(this)) return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            shouldShowRequestPermissionRationale(Manifest.permission.POST_NOTIFICATIONS)
        ) {
            notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            openNotificationSettings()
        }
    }

    fun openNotificationSettings() {
        SystemSettingsNavigator.openNotificationSettings(this)
    }

    fun showAppNotification(title: String, body: String): Boolean =
        AppNotifications.show(this, title, body)

    fun requestCameraPermission() {
        cameraPermissionLauncher.launch(Manifest.permission.CAMERA)
    }

    fun startQrScan() {
        qrScanner.start()
    }

    fun stopQrScan() {
        qrScanner.stop()
    }

    fun setQrZoom(zoom: Float) {
        qrScanner.setZoom(zoom)
    }

    fun setQrPreviewRect(left: Float, top: Float, width: Float, height: Float) {
        qrScanner.setPreviewRect(left, top, width, height)
    }

    fun saveExportFile(filename: String, mimeType: String, bytes: ByteArray) {
        exportSaver.save(filename, mimeType, bytes)
    }

    fun shareExportFile(filename: String, mimeType: String, bytes: ByteArray) {
        runOnUiThread {
            try {
                val dir = File(cacheDir, "exports").apply { mkdirs() }
                val safeName = filename.replace('/', '_').replace('\\', '_')
                val file = File(dir, safeName)
                file.writeBytes(bytes)
                val uri = FileProvider.getUriForFile(
                    this,
                    "${packageName}.fileprovider",
                    file,
                )
                val send = Intent(Intent.ACTION_SEND).apply {
                    type = mimeType
                    putExtra(Intent.EXTRA_STREAM, uri)
                    putExtra(Intent.EXTRA_SUBJECT, "Untamo stopwatch export")
                    putExtra(Intent.EXTRA_TITLE, safeName)
                    clipData = ClipData.newUri(contentResolver, safeName, uri)
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }
                startActivity(Intent.createChooser(send, "Share stopwatch export"))
            } catch (err: Throwable) {
                Toast.makeText(
                    this,
                    err.message ?: "Could not share export",
                    Toast.LENGTH_SHORT,
                ).show()
            }
        }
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
        ReminderScheduler.sync(this)
    }

    fun clearAlarmNotification() {
        AlarmScheduler.clearFiringNotification(this)
        clearAlarmOverLockScreen()
    }

    fun ensureBaselineSync() {
        BaselineSync.ensureScheduled(this)
    }

    fun cancelBaselineSync() {
        BaselineSync.cancel(this)
    }

    fun scheduleBaselineSyncNow() {
        BaselineSync.scheduleNow(this)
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
            val imeAction = if (password) EditorInfo.IME_ACTION_DONE else EditorInfo.IME_ACTION_NEXT
            setImeEditorInfoFields(inputType, imeAction, 0)
        }
        setTextInputState(State(text, selectionStart, selectionEnd, -1, -1))
    }
}

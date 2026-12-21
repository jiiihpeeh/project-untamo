package com.untamo.app

import android.Manifest
import android.app.Activity
import android.app.AlarmManager
import android.app.NotificationManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.OpenableColumns
import android.provider.Settings
import android.text.InputType
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.google.androidgamesdk.GameActivity
import com.google.androidgamesdk.gametextinput.State
import org.json.JSONObject

class MainActivity : GameActivity() {
    companion object {
        init {
            System.loadLibrary("untamo_egui")
        }

        @Volatile
        private var instance: MainActivity? = null

        fun clearAlarmLockScreenIfAny() {
            instance?.clearAlarmOverLockScreen()
        }
    }

    private var lastImePassword: Boolean? = null
    private var pendingExportBytes: ByteArray? = null
    private var pendingExportFilename: String? = null

    private val exportSaveLauncher =
        registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
            finishExportSave(result.resultCode, result.data)
        }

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

    private external fun nativeOnPermissionStatus(statusJson: String)

    private external fun nativeOnExportSaveResult(result: String, location: String)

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
        AlarmScheduler.ensureAlarmChannel(this)
        AlarmScheduler.sync(this)
        BaselineSync.ensureScheduled(this)
        PushManager.start(applicationContext)
        requestNotificationPermissionIfNeeded()
        emitPermissionStatus()
    }

    override fun onResume() {
        super.onResume()
        PushManager.emitStatus(applicationContext)
        emitPermissionStatus()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleAlarmLaunch(intent)
    }

    override fun onDestroy() {
        if (instance === this) {
            instance = null
        }
        super.onDestroy()
    }

    private fun handleAlarmLaunch(intent: Intent?) {
        val alarmId = intent?.getStringExtra(AlarmScheduler.EXTRA_ALARM_ID) ?: return
        if (alarmId.isNotEmpty()) {
            intent.removeExtra(AlarmScheduler.EXTRA_ALARM_ID)
            if (AlarmScheduler.isRecentlyDismissed(this, alarmId)) {
                clearAlarmOverLockScreen()
                return
            }
            showAlarmOverLockScreen()
            nativeOnAlarmLaunch(alarmId)
        }
    }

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

    private fun notificationPermissionGranted(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    private fun notificationsAllowed(): Boolean {
        val manager = getSystemService(NotificationManager::class.java)
        return manager?.areNotificationsEnabled() ?: notificationPermissionGranted()
    }

    private fun fullScreenAllowed(): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            getSystemService(NotificationManager::class.java)?.canUseFullScreenIntent() ?: false
        } else {
            true
        }

    private fun exactAlarmAllowed(): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            getSystemService(AlarmManager::class.java)?.canScheduleExactAlarms() ?: false
        } else {
            true
        }

    private fun batteryOptimizationIgnored(): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            getSystemService(PowerManager::class.java)
                ?.isIgnoringBatteryOptimizations(packageName) == true
        } else {
            true
        }

    fun emitPermissionStatus() {
        val json = JSONObject().apply {
            put("notificationsAllowed", notificationsAllowed())
            put("fullScreenAllowed", fullScreenAllowed())
            put("exactAlarmAllowed", exactAlarmAllowed())
            put("alarmChannelAllowed", AlarmScheduler.alarmChannelAllowed(applicationContext))
            put("batteryUnrestricted", batteryOptimizationIgnored())
        }.toString()
        try {
            nativeOnPermissionStatus(json)
        } catch (_: Throwable) {
        }
    }

    fun requestPermissionStatus() {
        emitPermissionStatus()
    }

    fun openFullScreenIntentSettings() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            try {
                startActivity(
                    Intent(
                        Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT,
                        Uri.parse("package:$packageName"),
                    ),
                )
            } catch (_: Throwable) {
                openNotificationSettings()
            }
        } else {
            openNotificationSettings()
        }
    }

    fun openExactAlarmSettings() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            try {
                startActivity(
                    Intent(
                        Settings.ACTION_REQUEST_SCHEDULE_EXACT_ALARM,
                        Uri.parse("package:$packageName"),
                    ),
                )
            } catch (_: Throwable) {
            }
        }
    }

    fun openAlarmChannelSettings() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            try {
                startActivity(
                    Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS).apply {
                        putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
                        putExtra(Settings.EXTRA_CHANNEL_ID, AlarmScheduler.ALARM_CHANNEL_ID)
                    },
                )
            } catch (_: Throwable) {
                openNotificationSettings()
            }
        } else {
            openNotificationSettings()
        }
    }

    fun openBatteryOptimizationSettings() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) return
        val power = getSystemService(PowerManager::class.java)
        if (power?.isIgnoringBatteryOptimizations(packageName) == true) {
            emitPermissionStatus()
            return
        }
        try {
            startActivity(
                Intent(
                    Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                    Uri.parse("package:$packageName"),
                ),
            )
        } catch (_: Throwable) {
            try {
                startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
            } catch (_: Throwable) {
            }
        }
    }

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

    fun saveExportFile(filename: String, mimeType: String, bytes: ByteArray) {
        runOnUiThread {
            if (pendingExportBytes != null) {
                nativeOnExportSaveResult("error", "Another export is already in progress")
                return@runOnUiThread
            }
            pendingExportBytes = bytes
            pendingExportFilename = filename
            val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = mimeType
                putExtra(Intent.EXTRA_TITLE, filename)
            }
            try {
                exportSaveLauncher.launch(intent)
            } catch (err: Throwable) {
                pendingExportBytes = null
                pendingExportFilename = null
                nativeOnExportSaveResult("error", err.message ?: "Could not open save dialog")
            }
        }
    }

    private fun finishExportSave(resultCode: Int, data: Intent?) {
        val bytes = pendingExportBytes
        val filename = pendingExportFilename ?: "untamo-export"
        pendingExportBytes = null
        pendingExportFilename = null
        if (resultCode != Activity.RESULT_OK) {
            nativeOnExportSaveResult("cancelled", "")
            return
        }
        val uri = data?.data
        if (uri == null) {
            nativeOnExportSaveResult("cancelled", "")
            return
        }
        if (bytes == null) {
            nativeOnExportSaveResult("error", "Export data is no longer available")
            return
        }
        try {
            val stream = contentResolver.openOutputStream(uri, "w")
                ?: throw IllegalStateException("Could not open the selected file")
            stream.use { output ->
                output.write(bytes)
                output.flush()
            }
            val name = exportDisplayName(uri) ?: filename
            nativeOnExportSaveResult("saved", name)
        } catch (err: Throwable) {
            nativeOnExportSaveResult("error", err.message ?: "Could not write export file")
        }
    }

    private fun exportDisplayName(uri: Uri): String? =
        try {
            contentResolver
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
            setImeEditorInfoFields(inputType, EditorInfo.IME_ACTION_DONE, 0)
        }
        setTextInputState(State(text, selectionStart, selectionEnd, -1, -1))
    }
}

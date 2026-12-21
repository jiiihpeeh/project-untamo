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
import android.graphics.Outline
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.OpenableColumns
import android.provider.Settings
import android.util.Log
import android.util.Size
import android.text.InputType
import android.view.ScaleGestureDetector
import android.view.View
import android.view.ViewGroup
import android.view.ViewOutlineProvider
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.widget.FrameLayout
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.Camera
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.ZoomState
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Observer
import com.google.androidgamesdk.GameActivity
import com.google.androidgamesdk.gametextinput.State
import com.google.common.util.concurrent.ListenableFuture
import com.google.mlkit.vision.barcode.BarcodeScanner
import com.google.mlkit.vision.barcode.BarcodeScannerOptions
import com.google.mlkit.vision.barcode.BarcodeScanning
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.common.InputImage
import org.json.JSONObject
import java.util.concurrent.Executors
import kotlin.math.roundToInt

private const val MAX_QR_ZOOM = 4f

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
    private var qrScanner: BarcodeScanner? = null
    private val qrScanExecutor = Executors.newSingleThreadExecutor()
    @Volatile
    private var qrScanSession = 0
    @Volatile
    private var qrScanActive = false
    private var qrCameraProviderFuture: ListenableFuture<ProcessCameraProvider>? = null
    private var qrCameraProvider: ProcessCameraProvider? = null
    private var qrCamera: Camera? = null
    private var qrZoomObserver: Observer<ZoomState>? = null
    private var qrScaleDetector: ScaleGestureDetector? = null
    private var qrPreviewContainer: FrameLayout? = null
    private var qrPreviewView: PreviewView? = null
    private var qrPreviewRectPx: android.graphics.Rect? = null
    private var qrRequestedZoom = 1f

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
        stopQrScan()
        qrScanner?.close()
        qrScanner = null
        qrScanExecutor.shutdownNow()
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

    fun startQrScan() {
        runOnUiThread {
            if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
                try {
                    nativeOnQrScanFailed(
                        "Camera permission was denied. Allow camera access in system settings and try again.",
                    )
                } catch (_: Throwable) {
                }
                return@runOnUiThread
            }
            qrScanSession += 1
            val session = qrScanSession
            qrScanActive = true
            qrRequestedZoom = 1f
            cleanupQrCamera()
            if (!ensureQrPreviewView()) {
                failQrScan("Camera preview is unavailable.", session)
                return@runOnUiThread
            }
            applyQrPreviewLayout()
            bindQrCamera(session)
        }
    }

    fun stopQrScan() {
        runOnUiThread {
            qrScanSession += 1
            qrScanActive = false
            cleanupQrCamera()
        }
    }

    fun setQrZoom(zoom: Float) {
        runOnUiThread {
            val camera = qrCamera ?: return@runOnUiThread
            val range = camera.cameraInfo.zoomState.value?.let { hardwareZoomRange(it) }
            if (range != null) {
                val (minZoom, maxZoom) = range
                val next = zoom.coerceIn(minZoom, maxZoom)
                qrRequestedZoom = next
                camera.cameraControl.setZoomRatio(next)
            } else {
                val next = zoom.coerceIn(1f, MAX_QR_ZOOM)
                qrRequestedZoom = next
                applyQrPreviewZoom(next)
                try {
                    nativeOnQrZoomChanged(next, MAX_QR_ZOOM)
                } catch (_: Throwable) {
                }
            }
        }
    }

    fun setQrPreviewRect(left: Float, top: Float, width: Float, height: Float) {
        runOnUiThread {
            val x = left.roundToInt().coerceAtLeast(0)
            val y = top.roundToInt().coerceAtLeast(0)
            val w = width.roundToInt().coerceAtLeast(0)
            val h = height.roundToInt().coerceAtLeast(0)
            val next = android.graphics.Rect(x, y, x + w, y + h)
            if (qrPreviewRectPx != next) {
                qrPreviewRectPx = next
                applyQrPreviewLayout()
            }
        }
    }

    private fun ensureQrPreviewView(): Boolean {
        if (qrPreviewContainer != null) {
            return true
        }
        val parent = (mSurfaceView?.parent as? ViewGroup)
            ?: findViewById<ViewGroup>(android.R.id.content)
            ?: return false
        val density = resources.displayMetrics.density
        val radius = 8f * density
        val container = FrameLayout(this).apply {
            setBackgroundColor(android.graphics.Color.BLACK)
            clipToOutline = true
            outlineProvider = object : ViewOutlineProvider() {
                override fun getOutline(view: View, outline: Outline) {
                    outline.setRoundRect(0, 0, view.width, view.height, radius)
                }
            }
            visibility = View.INVISIBLE
        }
        val previewView = PreviewView(this).apply {
            implementationMode = PreviewView.ImplementationMode.COMPATIBLE
            scaleType = PreviewView.ScaleType.FILL_CENTER
            layoutParams = FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            )
        }
        container.addView(previewView)
        val detector = ScaleGestureDetector(
            this,
            object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
                override fun onScaleBegin(detector: ScaleGestureDetector): Boolean = true

                override fun onScale(detector: ScaleGestureDetector): Boolean {
                    val camera = qrCamera ?: return false
                    val range = camera.cameraInfo.zoomState.value?.let { hardwareZoomRange(it) }
                    if (range != null) {
                        val (minZoom, maxZoom) = range
                        val next = (qrRequestedZoom * detector.scaleFactor).coerceIn(minZoom, maxZoom)
                        if (next != qrRequestedZoom) {
                            qrRequestedZoom = next
                            camera.cameraControl.setZoomRatio(next)
                            try {
                                nativeOnQrZoomChanged(next, maxZoom)
                            } catch (_: Throwable) {
                            }
                        }
                    } else {
                        val next = (qrRequestedZoom * detector.scaleFactor).coerceIn(1f, MAX_QR_ZOOM)
                        if (next != qrRequestedZoom) {
                            qrRequestedZoom = next
                            applyQrPreviewZoom(next)
                            try {
                                nativeOnQrZoomChanged(next, MAX_QR_ZOOM)
                            } catch (_: Throwable) {
                            }
                        }
                    }
                    return true
                }
            },
        )
        val touchListener = View.OnTouchListener { _, event ->
            detector.onTouchEvent(event)
            true
        }
        container.setOnTouchListener(touchListener)
        previewView.setOnTouchListener(touchListener)
        parent.addView(container, FrameLayout.LayoutParams(1, 1))
        qrPreviewContainer = container
        qrPreviewView = previewView
        qrScaleDetector = detector
        return true
    }

    private fun applyQrPreviewLayout() {
        val container = qrPreviewContainer ?: return
        val rect = qrPreviewRectPx
        if (rect == null || rect.width() <= 0 || rect.height() <= 0) {
            container.visibility = View.INVISIBLE
            return
        }
        val lp = container.layoutParams as? FrameLayout.LayoutParams
            ?: FrameLayout.LayoutParams(rect.width(), rect.height())
        lp.width = rect.width()
        lp.height = rect.height()
        lp.leftMargin = rect.left
        lp.topMargin = rect.top
        container.layoutParams = lp
        qrPreviewView?.let { view ->
            view.pivotX = rect.width() / 2f
            view.pivotY = rect.height() / 2f
        }
        container.visibility = View.VISIBLE
    }

    private fun hardwareZoomRange(state: ZoomState): Pair<Float, Float>? {
        val minZoom = maxOf(state.minZoomRatio, 1f)
        val maxZoom = state.maxZoomRatio.coerceAtMost(MAX_QR_ZOOM)
        return if (maxZoom > minZoom + 0.001f) minZoom to maxZoom else null
    }

    // Cameras without a hardware zoom range (e.g. emulator virtual scene) still
    // zoom the preview view; hardware zoom is preferred when CameraX reports it.
    private fun applyQrPreviewZoom(zoom: Float) {
        qrPreviewView?.let { view ->
            view.scaleX = zoom
            view.scaleY = zoom
        }
    }

    private fun bindQrCamera(session: Int) {
        val previewView = qrPreviewView
        if (previewView == null) {
            failQrScan("Camera preview is unavailable.", session)
            return
        }
        val providerFuture = ProcessCameraProvider.getInstance(this)
        qrCameraProviderFuture = providerFuture
        providerFuture.addListener(
            {
                if (!qrScanActive || session != qrScanSession) {
                    return@addListener
                }
                try {
                    val provider = providerFuture.get()
                    qrCameraProvider = provider
                    provider.unbindAll()
                    val preview = Preview.Builder().build().also {
                        it.setSurfaceProvider(previewView.surfaceProvider)
                    }
                    val analysis = ImageAnalysis.Builder()
                        .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                        .setTargetResolution(Size(1280, 720))
                        .build()
                    val scanner = try {
                        getQrScanner()
                    } catch (err: Throwable) {
                        failQrScan(err.message ?: "Barcode scanner is unavailable.", session)
                        return@addListener
                    }
                    analysis.setAnalyzer(qrScanExecutor) { image ->
                        analyzeQrFrame(image, scanner, session)
                    }
                    val selector = CameraSelector.Builder()
                        .requireLensFacing(CameraSelector.LENS_FACING_BACK)
                        .build()
                    val camera = provider.bindToLifecycle(this, selector, preview, analysis)
                    if (!qrScanActive || session != qrScanSession) {
                        provider.unbindAll()
                        return@addListener
                    }
                    qrCamera = camera
                    observeQrZoom(camera, session)
                } catch (err: Throwable) {
                    Log.w("UntamoQr", "Could not start CameraX QR scanner", err)
                    failQrScan(err.message ?: "Could not start the camera.", session)
                }
            },
            ContextCompat.getMainExecutor(this),
        )
    }

    private fun observeQrZoom(camera: Camera, session: Int) {
        val observer = Observer<ZoomState> { state ->
            if (!qrScanActive || session != qrScanSession) return@Observer
            val range = hardwareZoomRange(state)
            if (range != null) {
                val (minZoom, maxZoom) = range
                applyQrPreviewZoom(1f)
                if (qrScaleDetector?.isInProgress != true) {
                    qrRequestedZoom = state.zoomRatio.coerceIn(minZoom, maxZoom)
                }
                try {
                    nativeOnQrZoomChanged(state.zoomRatio.coerceIn(minZoom, maxZoom), maxZoom)
                } catch (_: Throwable) {
                }
            } else {
                try {
                    nativeOnQrZoomChanged(qrRequestedZoom, MAX_QR_ZOOM)
                } catch (_: Throwable) {
                }
            }
        }
        qrZoomObserver = observer
        camera.cameraInfo.zoomState.observe(this, observer)
        val state = camera.cameraInfo.zoomState.value
        val maxZoom = state?.let { hardwareZoomRange(it)?.second } ?: MAX_QR_ZOOM
        try {
            nativeOnQrScanStarted(maxZoom)
        } catch (_: Throwable) {
        }
    }

    private fun analyzeQrFrame(image: ImageProxy, scanner: BarcodeScanner, session: Int) {
        if (!qrScanActive || session != qrScanSession) {
            image.close()
            return
        }
        val mediaImage = image.image
        if (mediaImage == null) {
            image.close()
            return
        }
        try {
            val inputImage =
                InputImage.fromMediaImage(mediaImage, image.imageInfo.rotationDegrees)
            scanner.process(inputImage)
                .addOnSuccessListener { barcodes ->
                    val raw = barcodes.asSequence()
                        .mapNotNull { it.rawValue }
                        .firstOrNull { it.isNotEmpty() }
                    if (!raw.isNullOrEmpty() && qrScanActive && session == qrScanSession) {
                        qrScanActive = false
                        try {
                            nativeOnQrScanned(raw)
                        } catch (_: Throwable) {
                        }
                    }
                }
                .addOnFailureListener { err ->
                    Log.w("UntamoQr", "ML Kit barcode scan failed", err)
                }
                .addOnCompleteListener {
                    try {
                        image.close()
                    } catch (_: Throwable) {
                    }
                }
        } catch (err: Throwable) {
            Log.w("UntamoQr", "ML Kit barcode scan dispatch failed", err)
            try {
                image.close()
            } catch (_: Throwable) {
            }
        }
    }

    private fun getQrScanner(): BarcodeScanner {
        qrScanner?.let { return it }
        val options = BarcodeScannerOptions.Builder()
            .setBarcodeFormats(Barcode.FORMAT_QR_CODE)
            .build()
        return BarcodeScanning.getClient(options).also { qrScanner = it }
    }

    private fun cleanupQrCamera() {
        val camera = qrCamera
        val observer = qrZoomObserver
        if (camera != null && observer != null) {
            try {
                camera.cameraInfo.zoomState.removeObserver(observer)
            } catch (_: Throwable) {
            }
        }
        qrZoomObserver = null
        qrCamera = null
        qrCameraProvider?.unbindAll()
        qrCameraProvider = null
        qrCameraProviderFuture = null
        qrScaleDetector = null
        qrPreviewContainer?.let { container ->
            (container.parent as? ViewGroup)?.removeView(container)
        }
        qrPreviewContainer = null
        qrPreviewView = null
    }

    private fun failQrScan(message: String, session: Int? = null) {
        if (session != null && (session != qrScanSession || !qrScanActive)) {
            return
        }
        if (!qrScanActive) {
            return
        }
        qrScanActive = false
        qrScanSession += 1
        cleanupQrCamera()
        try {
            nativeOnQrScanFailed(message)
        } catch (_: Throwable) {
        }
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

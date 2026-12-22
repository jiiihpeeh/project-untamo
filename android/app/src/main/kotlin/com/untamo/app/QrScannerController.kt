package com.untamo.app

import android.Manifest
import android.content.pm.PackageManager
import android.graphics.Outline
import android.graphics.Rect
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.util.Size
import android.view.ScaleGestureDetector
import android.view.View
import android.view.ViewGroup
import android.view.ViewOutlineProvider
import android.widget.FrameLayout
import androidx.camera.core.Camera
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.UseCaseGroup
import androidx.camera.core.ZoomState
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.core.content.ContextCompat
import androidx.lifecycle.Observer
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.roundToInt

/**
 * Callbacks from [QrScannerController] are delivered on the main thread while
 * the controller's callback lock is held. Implementations must stay
 * lightweight and non-blocking, and must not wait on another thread that could
 * concurrently call [QrScannerController.dispose] (which also acquires that
 * lock), to avoid lock inversion/deadlock.
 */
internal interface QrScannerCallbacks {
    fun onScanned(code: String)
    fun onScanStarted(maxZoom: Float)
    fun onZoomChanged(zoom: Float, maxZoom: Float)
    fun onScanFailed(message: String)
}

/**
 * CameraX PreviewView + pure-Rust QR scanner hosted inside the GameActivity.
 * Camera and preview-view lifecycle state is owned by the main thread;
 * [stop] may be called repeatedly and [dispose] is idempotent and only releases
 * the Rust engine/executor after in-flight frame processing completes.
 */
internal class QrScannerController(
    private val activity: MainActivity,
    private val previewParent: () -> ViewGroup?,
    private val callbacks: QrScannerCallbacks,
    private val cameraProviderTimeoutMs: Long = 10_000L,
) {
    companion object {
        private const val MAX_QR_ZOOM = 4f
        private const val TAG = "UntamoQr"
    }

    private val scanExecutor = Executors.newSingleThreadExecutor()
    private val mainHandler = Handler(Looper.getMainLooper())
    private val scanActive = AtomicBoolean(false)
    private val disposed = AtomicBoolean(false)
    @Volatile
    private var scanSession = 0
    private var rustSessionId = 0L

    // Main-thread owned view/camera state.
    private var cameraProvider: ProcessCameraProvider? = null
    private var boundPreview: Preview? = null
    private var boundAnalysis: ImageAnalysis? = null
    private var camera: Camera? = null
    private var zoomObserver: Observer<ZoomState>? = null
    private var scaleDetector: ScaleGestureDetector? = null
    private var previewContainer: FrameLayout? = null
    private var previewView: PreviewView? = null
    private var previewRectPx: Rect? = null
    private var requestedZoom = 1f
    @Volatile
    private var digitalZoom = 1f
    private var hardwareZoomEnabled: Boolean? = null
    private var previewReady = false
    private var providerTimeout: Runnable? = null

    // Analysis/executor ownership. In-flight work is counted so dispose() can
    // safely shut the executor down after the analyzer finishes its frame.
    private val pipelineLock = Any()
    private var inFlightAnalyses = 0
    private var releaseRequested = false
    private var analyzerReleased = false

    // Serializes callback delivery with disposal so a new callback cannot
    // begin after dispose() has taken effect.
    private val callbackLock = Any()

    fun start() {
        activity.runOnUiThread { beginSessionOnUiThread() }
    }

    private fun beginSessionOnUiThread() {
        if (disposed.get()) return
        // Always invalidate and tear down an existing session before checking
        // permission again so a failed start cannot leave an older camera
        // session running.
        scanSession += 1
        scanActive.set(false)
        cleanupCamera()
        if (ContextCompat.checkSelfPermission(activity, Manifest.permission.CAMERA) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            deliverCallback {
                callbacks.onScanFailed(
                    "Camera permission was denied. Allow camera access in system settings and try again.",
                )
            }
            return
        }
        val session = scanSession
        scanActive.set(true)
        requestedZoom = 1f
        digitalZoom = 1f
        hardwareZoomEnabled = null
        previewReady = false
        rustSessionId = RustQrEngine.start()
        if (!ensurePreviewView()) {
            failScan("Camera preview is unavailable.", session)
            return
        }
        applyPreviewLayout()
        bindCamera(session)
    }

    private fun restartSessionForPreviewParentChange() {
        if (disposed.get()) return
        val wasActive = scanActive.get()
        scanSession += 1
        scanActive.set(false)
        cleanupCamera()
        if (wasActive) {
            beginSessionOnUiThread()
        }
    }

    fun stop() {
        activity.runOnUiThread {
            if (disposed.get()) return@runOnUiThread
            stopOnUiThread()
        }
    }

    fun dispose() {
        synchronized(callbackLock) {
            if (!disposed.compareAndSet(false, true)) return
            // Immediately stop accepting scan callbacks, even before the
            // queued main-thread camera teardown runs.
            scanActive.set(false)
        }
        activity.runOnUiThread {
            stopOnUiThread()
            RustQrEngine.dispose()
            synchronized(pipelineLock) {
                releaseRequested = true
            }
            releaseAnalyzerIfIdle()
        }
    }

    private fun stopOnUiThread() {
        scanSession += 1
        scanActive.set(false)
        cleanupCamera()
    }

    private fun stopRustSession() {
        val session = rustSessionId
        rustSessionId = 0L
        if (session > 0L) {
            RustQrEngine.stop(session)
        }
    }

    fun setZoom(zoom: Float) {
        if (!zoom.isFinite()) return
        activity.runOnUiThread {
            if (disposed.get()) return@runOnUiThread
            val camera = camera ?: return@runOnUiThread
            val state = camera.cameraInfo.zoomState.value
            val range = if (hardwareZoomEnabled != false && state != null) {
                hardwareZoomRange(state)
            } else {
                null
            }
            if (range != null) {
                hardwareZoomEnabled = true
                val (minZoom, maxZoom) = range
                val next = zoom.coerceIn(minZoom, maxZoom)
                requestedZoom = next
                digitalZoom = 1f
                camera.cameraControl.setZoomRatio(next)
            } else if (hardwareZoomEnabled != true) {
                // Keep the mode unset while ZoomState is not available yet; the
                // first available ZoomState decides hardware vs. digital for
                // the rest of this session.
                if (state != null && hardwareZoomEnabled == null) {
                    hardwareZoomEnabled = false
                }
                val next = zoom.coerceIn(1f, MAX_QR_ZOOM)
                requestedZoom = next
                digitalZoom = next
                applyPreviewZoom(next)
                deliverCallback { callbacks.onZoomChanged(next, MAX_QR_ZOOM) }
            }
        }
    }

    fun setPreviewRect(left: Float, top: Float, width: Float, height: Float) {
        if (!left.isFinite() || !top.isFinite() || !width.isFinite() || !height.isFinite()) {
            return
        }
        activity.runOnUiThread {
            if (disposed.get()) return@runOnUiThread
            val x = left.roundToInt().coerceAtLeast(0)
            val y = top.roundToInt().coerceAtLeast(0)
            val w = width.roundToInt().coerceAtLeast(0)
            val h = height.roundToInt().coerceAtLeast(0)
            val existing = previewContainer
            if (existing != null && scanActive.get()) {
                val currentParent = previewParent()
                if (currentParent != null && existing.parent !== currentParent) {
                    restartSessionForPreviewParentChange()
                }
            }
            val next = Rect(x, y, x + w, y + h)
            if (previewRectPx != next) {
                previewRectPx = next
                applyPreviewLayout()
            }
        }
    }

    private inline fun safeCallback(block: () -> Unit) {
        try {
            block()
        } catch (err: Exception) {
            Log.w(TAG, "QR scanner callback failed", err)
        }
    }

    /**
     * Delivers a callback under [callbackLock] so disposal cannot race with
     * callback entry. The lock is held during invocation; see
     * [QrScannerCallbacks] for the lightweight/non-blocking contract.
     */
    private fun deliverCallback(block: () -> Unit) {
        synchronized(callbackLock) {
            if (disposed.get()) return
            safeCallback(block)
        }
    }

    private fun ensurePreviewView(): Boolean {
        val parent = previewParent() ?: return false
        val existing = previewContainer
        if (existing != null) {
            val existingParent = existing.parent as? ViewGroup
            if (existingParent === parent) {
                return true
            }
            // The host recreated/reparented its content view; detach the old
            // overlay before attaching a fresh PreviewView below.
            existingParent?.removeView(existing)
            previewContainer = null
            previewView = null
            scaleDetector = null
        }
        val density = activity.resources.displayMetrics.density
        val radius = 8f * density
        val container = FrameLayout(activity).apply {
            setBackgroundColor(android.graphics.Color.BLACK)
            clipToOutline = true
            outlineProvider = object : ViewOutlineProvider() {
                override fun getOutline(view: View, outline: Outline) {
                    outline.setRoundRect(0, 0, view.width, view.height, radius)
                }
            }
            visibility = View.INVISIBLE
        }
        val preview = PreviewView(activity).apply {
            implementationMode = PreviewView.ImplementationMode.COMPATIBLE
            scaleType = PreviewView.ScaleType.FILL_CENTER
            layoutParams = FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            )
        }
        container.addView(preview)
        val detector = ScaleGestureDetector(
            activity,
            object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
                override fun onScaleBegin(detector: ScaleGestureDetector): Boolean = true

                override fun onScale(detector: ScaleGestureDetector): Boolean {
                    val camera = camera ?: return false
                    val state = camera.cameraInfo.zoomState.value
                    val range = if (hardwareZoomEnabled != false && state != null) {
                        hardwareZoomRange(state)
                    } else {
                        null
                    }
                    if (range != null) {
                        hardwareZoomEnabled = true
                        val (minZoom, maxZoom) = range
                        val next = (requestedZoom * detector.scaleFactor).coerceIn(minZoom, maxZoom)
                        if (next != requestedZoom) {
                            requestedZoom = next
                            digitalZoom = 1f
                            camera.cameraControl.setZoomRatio(next)
                            deliverCallback { callbacks.onZoomChanged(next, maxZoom) }
                        }
                    } else if (hardwareZoomEnabled != true) {
                        if (state != null && hardwareZoomEnabled == null) {
                            hardwareZoomEnabled = false
                        }
                        val next = (requestedZoom * detector.scaleFactor).coerceIn(1f, MAX_QR_ZOOM)
                        if (next != requestedZoom) {
                            requestedZoom = next
                            digitalZoom = next
                            applyPreviewZoom(next)
                            deliverCallback { callbacks.onZoomChanged(next, MAX_QR_ZOOM) }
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
        container.addOnAttachStateChangeListener(object : View.OnAttachStateChangeListener {
            override fun onViewAttachedToWindow(view: View) {
            }

            override fun onViewDetachedFromWindow(view: View) {
                if (disposed.get() || !scanActive.get() || previewContainer !== view) {
                    return
                }
                mainHandler.post {
                    if (!disposed.get() &&
                        scanActive.get() &&
                        previewContainer === view &&
                        view.parent == null
                    ) {
                        restartSessionForPreviewParentChange()
                    }
                }
            }
        })
        container.setOnTouchListener(touchListener)
        preview.setOnTouchListener(touchListener)
        // Passing base LayoutParams lets the actual parent convert them to its
        // own layout-parameter type when the child is attached.
        parent.addView(container, ViewGroup.LayoutParams(1, 1))
        previewContainer = container
        previewView = preview
        scaleDetector = detector
        return true
    }

    private fun applyPreviewLayout() {
        val container = previewContainer ?: return
        val rect = previewRectPx
        if (rect == null || rect.width() <= 0 || rect.height() <= 0) {
            container.visibility = View.INVISIBLE
            return
        }
        val lp = container.layoutParams
            ?: ViewGroup.LayoutParams(rect.width(), rect.height())
        lp.width = rect.width()
        lp.height = rect.height()
        if (lp is ViewGroup.MarginLayoutParams) {
            lp.leftMargin = rect.left
            lp.topMargin = rect.top
        } else {
            container.x = rect.left.toFloat()
            container.y = rect.top.toFloat()
        }
        container.layoutParams = lp
        previewView?.let { view ->
            view.pivotX = rect.width() / 2f
            view.pivotY = rect.height() / 2f
        }
        container.visibility = if (previewReady) View.VISIBLE else View.INVISIBLE
    }

    private fun hardwareZoomRange(state: ZoomState): Pair<Float, Float>? {
        val minZoom = maxOf(state.minZoomRatio, 1f)
        val maxZoom = state.maxZoomRatio.coerceAtMost(MAX_QR_ZOOM)
        return if (maxZoom > minZoom + 0.001f) minZoom to maxZoom else null
    }

    // Cameras without a hardware zoom range (e.g. emulator virtual scene) still
    // zoom the preview view; hardware zoom is preferred when CameraX reports it.
    private fun applyPreviewZoom(zoom: Float) {
        previewView?.let { view ->
            view.scaleX = zoom
            view.scaleY = zoom
        }
    }

    private fun bindCamera(session: Int) {
        val preview = previewView
        if (preview == null) {
            failScan("Camera preview is unavailable.", session)
            return
        }
        val timeout = Runnable {
            if (!disposed.get() &&
                scanActive.get() &&
                session == scanSession &&
                camera == null
            ) {
                failScan("Camera initialization timed out.", session)
            }
        }
        providerTimeout = timeout
        mainHandler.postDelayed(timeout, cameraProviderTimeoutMs)
        if (!preview.isLaidOut) {
            preview.post {
                mainHandler.removeCallbacks(timeout)
                if (providerTimeout === timeout) {
                    providerTimeout = null
                }
                if (!disposed.get() &&
                    scanActive.get() &&
                    session == scanSession &&
                    previewView === preview
                ) {
                    bindCamera(session)
                }
            }
            return
        }
        val providerFuture = ProcessCameraProvider.getInstance(activity)
        providerFuture.addListener(
            {
                if (disposed.get() || !scanActive.get() || session != scanSession) {
                    return@addListener
                }
                mainHandler.removeCallbacks(timeout)
                if (providerTimeout === timeout) {
                    providerTimeout = null
                }
                val provider = try {
                    providerFuture.get()
                } catch (err: Exception) {
                    Log.w(TAG, "CameraX provider initialization failed", err)
                    failScan(err.message ?: "Could not initialize the camera.", session)
                    return@addListener
                }
                if (disposed.get() || !scanActive.get() || session != scanSession) {
                    return@addListener
                }
                try {
                    cameraProvider = provider
                    val cameraPreview = Preview.Builder().build().also {
                        it.setSurfaceProvider(preview.surfaceProvider)
                    }
                    val analysis = ImageAnalysis.Builder()
                        .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                        .setResolutionSelector(
                            ResolutionSelector.Builder()
                                .setResolutionStrategy(
                                    ResolutionStrategy(
                                        Size(1280, 720),
                                        ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER,
                                    ),
                                )
                                .build(),
                        )
                        .build()
                    val rustSession = rustSessionId
                    analysis.setAnalyzer(scanExecutor) { image ->
                        analyzeFrame(image, session, rustSession)
                    }
                    val selector = CameraSelector.Builder()
                        .requireLensFacing(CameraSelector.LENS_FACING_BACK)
                        .build()
                    val viewPort = try {
                        preview.viewPort
                    } catch (_: Exception) {
                        null
                    }
                    val boundCamera = if (viewPort != null) {
                        val group = UseCaseGroup.Builder()
                            .addUseCase(cameraPreview)
                            .addUseCase(analysis)
                            .setViewPort(viewPort)
                            .build()
                        provider.bindToLifecycle(activity, selector, group)
                    } else {
                        provider.bindToLifecycle(activity, selector, cameraPreview, analysis)
                    }
                    if (disposed.get() || !scanActive.get() || session != scanSession) {
                        try {
                            provider.unbind(cameraPreview, analysis)
                        } catch (err: Exception) {
                            Log.w(TAG, "Could not unbind stale camera use cases", err)
                        }
                        return@addListener
                    }
                    boundPreview = cameraPreview
                    boundAnalysis = analysis
                    camera = boundCamera
                    observeZoom(boundCamera, session)
                    if (disposed.get() || !scanActive.get() || session != scanSession) {
                        stopOnUiThread()
                        return@addListener
                    }
                    previewReady = true
                    applyPreviewLayout()
                } catch (err: Exception) {
                    Log.w(TAG, "Could not start CameraX QR scanner", err)
                    failScan(err.message ?: "Could not start the camera.", session)
                }
            },
            ContextCompat.getMainExecutor(activity),
        )
    }

    private fun observeZoom(camera: Camera, session: Int) {
        val observer = Observer<ZoomState> { state ->
            if (disposed.get() || !scanActive.get() || session != scanSession) return@Observer
            val range = hardwareZoomRange(state)
            var appliedInitialZoom = false
            if (hardwareZoomEnabled == null) {
                hardwareZoomEnabled = range != null
                if (hardwareZoomEnabled == true && range != null && requestedZoom > 1f) {
                    val (minZoom, maxZoom) = range
                    val next = requestedZoom.coerceIn(minZoom, maxZoom)
                    requestedZoom = next
                    digitalZoom = 1f
                    camera.cameraControl.setZoomRatio(next)
                    applyPreviewZoom(1f)
                    deliverCallback { callbacks.onZoomChanged(next, maxZoom) }
                    appliedInitialZoom = true
                }
            }
            if (hardwareZoomEnabled == true) {
                if (range != null && !appliedInitialZoom) {
                    val (minZoom, maxZoom) = range
                    digitalZoom = 1f
                    applyPreviewZoom(1f)
                    if (scaleDetector?.isInProgress != true) {
                        requestedZoom = state.zoomRatio.coerceIn(minZoom, maxZoom)
                    }
                    deliverCallback {
                        callbacks.onZoomChanged(state.zoomRatio.coerceIn(minZoom, maxZoom), maxZoom)
                    }
                }
            } else {
                digitalZoom = requestedZoom
                deliverCallback { callbacks.onZoomChanged(requestedZoom, MAX_QR_ZOOM) }
            }
        }
        zoomObserver = observer
        camera.cameraInfo.zoomState.observe(activity, observer)
        val state = camera.cameraInfo.zoomState.value
        val maxZoom = state?.let { hardwareZoomRange(it)?.second } ?: MAX_QR_ZOOM
        deliverCallback { callbacks.onScanStarted(maxZoom) }
    }

    private fun closeImage(image: ImageProxy) {
        try {
            image.close()
        } catch (err: Exception) {
            Log.w(TAG, "Could not close ImageProxy", err)
        }
    }

    private fun analyzeFrame(image: ImageProxy, session: Int, rustSession: Long) {
        if (disposed.get() || !scanActive.get() || session != scanSession) {
            closeImage(image)
            return
        }
        val accepted = synchronized(pipelineLock) {
            if (releaseRequested || !scanActive.get() || session != scanSession) {
                false
            } else {
                inFlightAnalyses += 1
                true
            }
        }
        if (!accepted) {
            closeImage(image)
            return
        }
        try {
            val payload = RustQrEngine.decode(image, rustSession, digitalZoom)
            if (!payload.isNullOrEmpty()) {
                mainHandler.post { deliverScanResult(payload, session) }
            }
        } catch (err: Exception) {
            Log.w(TAG, "QR frame analysis failed", err)
        } finally {
            closeImage(image)
            finishAnalysis()
        }
    }

    private fun deliverScanResult(payload: String, session: Int) {
        synchronized(callbackLock) {
            if (disposed.get() || session != scanSession || !scanActive.compareAndSet(true, false)) {
                return
            }
            safeCallback { callbacks.onScanned(payload) }
        }
    }

    private fun finishAnalysis() {
        val shouldRelease = synchronized(pipelineLock) {
            if (inFlightAnalyses > 0) {
                inFlightAnalyses -= 1
            }
            releaseRequested && inFlightAnalyses == 0 && !analyzerReleased
        }
        if (shouldRelease) {
            mainHandler.post { releaseAnalyzerIfIdle() }
        }
    }

    private fun releaseAnalyzerIfIdle() {
        val shouldShutdown = synchronized(pipelineLock) {
            if (!releaseRequested || inFlightAnalyses > 0 || analyzerReleased) {
                return
            }
            analyzerReleased = true
            true
        }
        if (shouldShutdown) {
            // Allow already-queued analyzer callbacks to run and close their
            // ImageProxy; they observe releaseRequested and do not process.
            scanExecutor.shutdown()
        }
    }

    private fun cleanupCamera() {
        previewReady = false
        stopRustSession()
        providerTimeout?.let { mainHandler.removeCallbacks(it) }
        providerTimeout = null
        val currentCamera = camera
        val observer = zoomObserver
        if (currentCamera != null && observer != null) {
            try {
                currentCamera.cameraInfo.zoomState.removeObserver(observer)
            } catch (_: Exception) {
            }
        }
        zoomObserver = null
        camera = null
        val provider = cameraProvider
        val preview = boundPreview
        val analysis = boundAnalysis
        analysis?.clearAnalyzer()
        if (provider != null && (preview != null || analysis != null)) {
            val useCases = listOfNotNull(preview, analysis).toTypedArray()
            try {
                provider.unbind(*useCases)
            } catch (err: Exception) {
                Log.w(TAG, "Could not unbind camera use cases", err)
            }
        }
        boundPreview = null
        boundAnalysis = null
        cameraProvider = null
        scaleDetector = null
        previewView?.apply {
            scaleX = 1f
            scaleY = 1f
        }
        previewContainer?.let { container ->
            (container.parent as? ViewGroup)?.removeView(container)
        }
        previewContainer = null
        previewView = null
        requestedZoom = 1f
        digitalZoom = 1f
        hardwareZoomEnabled = null
    }

    private fun failScan(message: String, session: Int? = null) {
        if (disposed.get()) return
        if (session != null && (session != scanSession || !scanActive.get())) {
            return
        }
        if (!scanActive.compareAndSet(true, false)) {
            return
        }
        scanSession += 1
        cleanupCamera()
        deliverCallback { callbacks.onScanFailed(message) }
    }
}

package com.untamo.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.AudioAttributes as PlatformAudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.datasource.ByteArrayDataSource
import androidx.media3.datasource.DataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.ProgressiveMediaSource

/**
 * Foreground Media3/ExoPlayer playback service for alarm tunes and previews.
 * Uses USAGE_ALARM, holds a wake lock while playing, supports looping and
 * exposes a Stop action through the ongoing notification.
 */
class AudioPlaybackService : Service() {
    data class Payload(
        val track: String,
        val bytes: ByteArray,
        val volume: Float,
        val repeat: Boolean,
    )

    companion object {
        private const val CHANNEL_ID = "untamo_playback"
        private const val CHANNEL_NAME = "Alarm playback"
        private const val NOTIFICATION_ID = 4201
        const val ACTION_PLAY = "com.untamo.app.action.PLAY_AUDIO"
        const val ACTION_STOP = "com.untamo.app.action.STOP_AUDIO"

        @Volatile
        private var instance: AudioPlaybackService? = null

        @Volatile
        private var pending: Payload? = null

        fun start(context: Context, track: String, bytes: ByteArray, volume: Float, repeat: Boolean) {
            pending = Payload(track, bytes, volume.coerceIn(0f, 1f), repeat)
            val intent = Intent(context, AudioPlaybackService::class.java).setAction(ACTION_PLAY)
            ContextCompat.startForegroundService(context, intent)
        }

        fun stop(context: Context) {
            pending = null
            val service = instance
            if (service != null) {
                service.stopPlayback()
            } else {
                context.stopService(Intent(context, AudioPlaybackService::class.java))
            }
        }

        fun setVolume(volume: Float) {
            instance?.setPlayerVolume(volume)
        }
    }

    private external fun nativeOnAudioPlaying(playing: Boolean)

    private var player: ExoPlayer? = null
    private var reportedPlaying = false

    override fun onCreate() {
        super.onCreate()
        instance = this
        createNotificationChannel()
        val attributes = AudioAttributes.Builder()
            .setUsage(C.USAGE_ALARM)
            .setContentType(C.AUDIO_CONTENT_TYPE_SONIFICATION)
            .build()
        val exo = ExoPlayer.Builder(this)
            .setAudioAttributes(attributes, false)
            .setHandleAudioBecomingNoisy(true)
            .build()
        exo.setWakeMode(C.WAKE_MODE_LOCAL)
        exo.addListener(object : Player.Listener {
            override fun onIsPlayingChanged(isPlaying: Boolean) {
                if (isPlaying) {
                    reportPlaying(true)
                } else if (exo.playbackState == Player.STATE_ENDED || exo.playbackState == Player.STATE_IDLE) {
                    reportPlaying(false)
                    if (exo.playbackState == Player.STATE_ENDED && !currentRepeat) {
                        stopPlayback()
                    }
                }
            }

            override fun onPlaybackStateChanged(playbackState: Int) {
                if (playbackState == Player.STATE_ENDED && !currentRepeat) {
                    reportPlaying(false)
                    stopPlayback()
                }
            }

            override fun onPlayerError(error: PlaybackException) {
                reportPlaying(false)
                stopPlayback()
            }
        })
        player = exo
    }

    private var currentRepeat = false
    private var currentTrack = ""
    private var currentVolume = 1f
    private var audioManager: AudioManager? = null
    private var focusRequest: AudioFocusRequest? = null
    private var resumeOnFocusGain = false
    private var ducked = false

    private fun requestAlarmAudioFocus() {
        val manager = getSystemService(AudioManager::class.java)
        audioManager = manager
        val platformAttributes = PlatformAudioAttributes.Builder()
            .setUsage(PlatformAudioAttributes.USAGE_ALARM)
            .setContentType(PlatformAudioAttributes.CONTENT_TYPE_SONIFICATION)
            .build()
        val request = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
            .setAudioAttributes(platformAttributes)
            .setAcceptsDelayedFocusGain(false)
            .setOnAudioFocusChangeListener { change ->
                val exo = player ?: return@setOnAudioFocusChangeListener
                when (change) {
                    AudioManager.AUDIOFOCUS_LOSS -> stopPlayback()
                    AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
                        if (exo.isPlaying) {
                            resumeOnFocusGain = true
                            exo.pause()
                        }
                    }
                    AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> {
                        if (!ducked) {
                            ducked = true
                            exo.volume = currentVolume * 0.2f
                        }
                    }
                    AudioManager.AUDIOFOCUS_GAIN -> {
                        if (ducked) {
                            ducked = false
                            exo.volume = currentVolume
                        }
                        if (resumeOnFocusGain) {
                            resumeOnFocusGain = false
                            exo.play()
                        }
                    }
                }
            }
            .build()
        focusRequest = request
        // Focus can be denied when an exact-alarm broadcast starts this
        // foreground service from the background (e.g. Android 15 hardening).
        // Keep playing the alarm on the alarm stream regardless; the
        // foreground PlayAlarm UI will request focus again when attached.
        manager.requestAudioFocus(request)
    }

    private fun abandonAlarmAudioFocus() {
        val manager = audioManager
        val request = focusRequest
        if (manager != null && request != null) {
            manager.abandonAudioFocusRequest(request)
        }
        focusRequest = null
        resumeOnFocusGain = false
        ducked = false
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_PLAY -> {
                val payload = pending
                pending = null
                if (payload != null) {
                    playPayload(payload)
                } else {
                    startForegroundCompat(buildNotification(currentTrack.ifEmpty { "Alarm" }))
                    player?.let { if (it.isPlaying) return START_NOT_STICKY }
                    stopPlayback()
                }
            }
            ACTION_STOP -> stopPlayback()
        }
        return START_NOT_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun playPayload(payload: Payload) {
        val exo = player ?: return
        currentTrack = payload.track
        currentRepeat = payload.repeat
        currentVolume = payload.volume
        startForegroundCompat(buildNotification(payload.track))
        abandonAlarmAudioFocus()
        requestAlarmAudioFocus()
        exo.stop()
        exo.clearMediaItems()
        exo.repeatMode = if (payload.repeat) Player.REPEAT_MODE_ONE else Player.REPEAT_MODE_OFF
        exo.volume = payload.volume
        val dataSourceFactory = DataSource.Factory { ByteArrayDataSource(payload.bytes) }
        val itemBuilder = MediaItem.Builder().setUri("untamo://audio/${payload.track}")
        detectMimeType(payload.bytes)?.let { itemBuilder.setMimeType(it) }
        val mediaSource = ProgressiveMediaSource.Factory(dataSourceFactory)
            .createMediaSource(itemBuilder.build())
        exo.setMediaSource(mediaSource)
        exo.prepare()
        exo.play()
    }

    private fun detectMimeType(bytes: ByteArray): String? {
        if (bytes.size >= 4 &&
            bytes[0] == 'O'.code.toByte() &&
            bytes[1] == 'g'.code.toByte() &&
            bytes[2] == 'g'.code.toByte() &&
            bytes[3] == 'S'.code.toByte()
        ) {
            return "audio/ogg"
        }
        if (bytes.size >= 12 &&
            bytes[0] == 'R'.code.toByte() &&
            bytes[1] == 'I'.code.toByte() &&
            bytes[2] == 'F'.code.toByte() &&
            bytes[3] == 'F'.code.toByte() &&
            bytes[8] == 'W'.code.toByte() &&
            bytes[9] == 'A'.code.toByte() &&
            bytes[10] == 'V'.code.toByte() &&
            bytes[11] == 'E'.code.toByte()
        ) {
            return "audio/wav"
        }
        if (bytes.size >= 4 &&
            bytes[0] == 'f'.code.toByte() &&
            bytes[1] == 'L'.code.toByte() &&
            bytes[2] == 'a'.code.toByte() &&
            bytes[3] == 'C'.code.toByte()
        ) {
            return "audio/flac"
        }
        return null
    }

    private fun setPlayerVolume(volume: Float) {
        currentVolume = volume.coerceIn(0f, 1f)
        if (!ducked) {
            player?.volume = currentVolume
        }
    }

    private fun stopPlayback() {
        reportPlaying(false)
        abandonAlarmAudioFocus()
        player?.let {
            it.stop()
            it.clearMediaItems()
        }
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun reportPlaying(playing: Boolean) {
        if (reportedPlaying != playing) {
            reportedPlaying = playing
            try {
                nativeOnAudioPlaying(playing)
            } catch (_: Throwable) {
            }
        }
    }

    private fun startForegroundCompat(notification: Notification) {
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
        } else {
            0
        }
        ServiceCompat.startForeground(this, NOTIFICATION_ID, notification, type)
    }

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val manager = getSystemService(NotificationManager::class.java)
            val channel = NotificationChannel(
                CHANNEL_ID,
                CHANNEL_NAME,
                NotificationManager.IMPORTANCE_LOW,
            )
            channel.description = "Alarm and preview audio playback"
            channel.setSound(null, null)
            channel.enableVibration(false)
            channel.setShowBadge(false)
            channel.lockscreenVisibility = Notification.VISIBILITY_PUBLIC
            manager.createNotificationChannel(channel)
        }
    }

    private fun buildNotification(track: String): Notification {
        val alarmId = if (currentRepeat) AlarmScheduler.firingAlarmId(this) else null
        val launchIntent = Intent(this, MainActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
            if (alarmId != null) {
                putExtra(AlarmScheduler.EXTRA_ALARM_ID, alarmId)
            }
        }
        val contentIntent = PendingIntent.getActivity(
            this,
            1,
            launchIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val builder = NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification_alarm)
            .setContentTitle("Untamo alarm")
            .setContentText(track)
            .setCategory(NotificationCompat.CATEGORY_ALARM)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setContentIntent(contentIntent)
        if (alarmId != null) {
            val snoozeIntent = Intent(this, AlarmReceiver::class.java)
                .setAction(AlarmScheduler.ACTION_ALARM_ACTION)
                .putExtra(AlarmScheduler.EXTRA_ACTION, AlarmScheduler.ACTION_SNOOZE)
                .putExtra(AlarmScheduler.EXTRA_ALARM_ID, alarmId)
            val snoozePendingIntent = PendingIntent.getBroadcast(
                this,
                NOTIFICATION_ID + 1,
                snoozeIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            val stopAlarmIntent = Intent(this, AlarmReceiver::class.java)
                .setAction(AlarmScheduler.ACTION_ALARM_ACTION)
                .putExtra(AlarmScheduler.EXTRA_ACTION, AlarmScheduler.ACTION_STOP)
                .putExtra(AlarmScheduler.EXTRA_ALARM_ID, alarmId)
            val stopAlarmPendingIntent = PendingIntent.getBroadcast(
                this,
                NOTIFICATION_ID + 2,
                stopAlarmIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            builder
                .addAction(0, "Snooze", snoozePendingIntent)
                .addAction(0, "Stop", stopAlarmPendingIntent)
        } else {
            val stopIntent = Intent(this, AudioPlaybackService::class.java).setAction(ACTION_STOP)
            val stopPendingIntent = PendingIntent.getService(
                this,
                2,
                stopIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            builder.addAction(0, "Stop", stopPendingIntent)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            builder.setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
        }
        return builder.build()
    }

    override fun onDestroy() {
        reportPlaying(false)
        abandonAlarmAudioFocus()
        pending = null
        player?.release()
        player = null
        if (instance === this) {
            instance = null
        }
        super.onDestroy()
    }
}

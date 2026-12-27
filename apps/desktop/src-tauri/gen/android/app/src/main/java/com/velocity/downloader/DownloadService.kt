package com.velocity.downloader

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.MediaScannerConnection
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import org.json.JSONObject
import java.io.File

/** Makes a finished file appear in the gallery and music apps. */
fun addToLibrary(context: Context, path: String) =
  MediaScannerConnection.scanFile(context.applicationContext, arrayOf(File(path).canonicalPath), null, null)

/**
 * Keeps the app running, with a notification, while something downloads. It asks
 * the Rust side for the state every second and ends itself when there is no work,
 * so it does not depend on the app having a window.
 */
class DownloadService : Service() {
  private val handler = Handler(Looper.getMainLooper())
  private var wakeLock: PowerManager.WakeLock? = null
  private var lastStart = 0
  private var shown = ""
  private var nextNotice = NOTICES

  /** JSON: { text, notices: [{ title, body }], files: [path] }, see src/android.rs. */
  private external fun poll(): String

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onCreate() {
    super.onCreate()
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      manager.createNotificationChannel(
        NotificationChannel(PROGRESS, getString(R.string.progress_channel), NotificationManager.IMPORTANCE_LOW)
      )
      manager.createNotificationChannel(
        NotificationChannel(FINISHED, getString(R.string.finished_channel), NotificationManager.IMPORTANCE_DEFAULT)
      )
    }
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    lastStart = startId
    val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0
    ServiceCompat.startForeground(this, ID, progress(shown), type)
    if (wakeLock == null) {
      wakeLock = (getSystemService(Context.POWER_SERVICE) as PowerManager)
        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "velocity:download")
        .apply { setReferenceCounted(false) }
    }
    wakeLock?.acquire(6 * 60 * 60 * 1000L)
    handler.removeCallbacks(tick)
    handler.post(tick)
    // The queue lives in the app's process: after a kill there is nothing to restart.
    return START_NOT_STICKY
  }

  private val tick = object : Runnable {
    override fun run() {
      val state = JSONObject(poll())
      val notices = state.getJSONArray("notices")
      for (i in 0 until notices.length()) {
        val n = notices.getJSONObject(i)
        if (!MainActivity.visible) finished(n.getString("title"), n.getString("body"))
      }
      val files = state.getJSONArray("files")
      for (i in 0 until files.length()) addToLibrary(this@DownloadService, files.getString(i))
      val text = state.getString("text")
      if (text.isEmpty()) {
        // not if a new download has started the service again in the meantime
        if (stopSelfResult(lastStart)) return
      } else if (text != shown) {
        shown = text
        manager.notify(ID, progress(text))
      }
      handler.postDelayed(this, 1000)
    }
  }

  /** Android 15 and later stop this kind of service after six hours a day. */
  override fun onTimeout(startId: Int, fgsType: Int) {
    stopSelf()
  }

  override fun onDestroy() {
    handler.removeCallbacks(tick)
    wakeLock?.let { if (it.isHeld) it.release() }
    super.onDestroy()
  }

  private val manager get() = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

  private fun base(channel: String, title: String, text: String) =
    NotificationCompat.Builder(this, channel)
      .setSmallIcon(R.drawable.ic_notification)
      .setContentTitle(title)
      .setContentText(text)
      .setContentIntent(
        PendingIntent.getActivity(
          this, 0,
          Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
          PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
      )

  private fun progress(text: String) =
    base(PROGRESS, getString(R.string.app_name), text)
      .setOngoing(true)
      .setOnlyAlertOnce(true)
      // otherwise Android 12+ waits ten seconds before showing it
      .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
      .build()

  private fun finished(title: String, text: String) =
    manager.notify(nextNotice++, base(FINISHED, title, text).setAutoCancel(true).build())

  private companion object {
    const val ID = 7001
    const val NOTICES = 8000
    const val PROGRESS = "progress"
    const val FINISHED = "finished"
  }
}

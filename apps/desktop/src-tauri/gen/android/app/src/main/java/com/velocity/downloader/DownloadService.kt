package com.velocity.downloader

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat

/** Keeps the app running, with a notification, while something downloads. */
class DownloadService : Service() {
  private var wakeLock: PowerManager.WakeLock? = null

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0
    ServiceCompat.startForeground(this, ID, notification(this, intent?.getStringExtra("text") ?: ""), type)
    if (wakeLock == null) {
      wakeLock = (getSystemService(Context.POWER_SERVICE) as PowerManager)
        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "velocity:download")
        // a limit in case the app never says it is done; renewed on each start
        .apply { setReferenceCounted(false) }
    }
    wakeLock?.acquire(6 * 60 * 60 * 1000L)
    // The queue lives in the app's process: after a kill there is nothing to restart.
    return START_NOT_STICKY
  }

  /** Android 15 and later stop this kind of service after six hours a day. */
  override fun onTimeout(startId: Int, fgsType: Int) {
    stopSelf()
  }

  override fun onDestroy() {
    wakeLock?.let { if (it.isHeld) it.release() }
    super.onDestroy()
  }

  companion object {
    private const val ID = 7001
    private const val CHANNEL = "progress"
    private var running = false

    fun update(context: Context, active: Boolean, text: String) {
      val intent = Intent(context, DownloadService::class.java).putExtra("text", text)
      if (!active) {
        running = false
        context.stopService(intent)
      } else if (!running) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) context.startForegroundService(intent) else context.startService(intent)
        running = true
      } else {
        manager(context).notify(ID, notification(context, text))
      }
    }

    private fun manager(context: Context) = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

    private fun notification(context: Context, text: String): Notification {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
        manager(context).createNotificationChannel(
          NotificationChannel(CHANNEL, context.getString(R.string.downloads_channel), NotificationManager.IMPORTANCE_LOW)
        )
      }
      val open = PendingIntent.getActivity(
        context, 0,
        Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
      )
      return NotificationCompat.Builder(context, CHANNEL)
        .setSmallIcon(R.drawable.ic_download)
        .setContentTitle("VELOCITY")
        .setContentText(text)
        .setContentIntent(open)
        .setOngoing(true)
        .setOnlyAlertOnce(true)
        .build()
    }
  }
}

package com.velocity.downloader

import android.Manifest
import android.app.Activity
import android.app.DownloadManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.MediaScannerConnection
import android.os.Build
import android.webkit.MimeTypeMap
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import kotlin.concurrent.thread

@InvokeArg
class PrepareArgs { lateinit var dir: String }

@InvokeArg
class OpenArgs { lateinit var path: String; var folder: Boolean = false }

@InvokeArg
class ScanArgs { lateinit var path: String }

@InvokeArg
class SharedDoneArgs { var id: Int = 0 }

@InvokeArg
class ThemeArgs { var light: Boolean = false }

/** What the Rust side asks of Android. The web page cannot call it. */
@TauriPlugin
class VelocityPlugin(private var activity: Activity) : Plugin(activity) {
  private val context = activity.applicationContext
  private var askedToNotify = false

  @Command
  fun prepare(invoke: Invoke) {
    val dir = File(invoke.parseArgs(PrepareArgs::class.java).dir)
    thread(name = "unpack-tools") {
      try {
        val env = JSObject()
        Tools.prepare(context, dir).forEach { (k, v) -> env.put(k, v) }
        invoke.resolve(JSObject().apply { put("env", env) })
      } catch (e: Exception) {
        invoke.reject(e.toString())
      }
    }
  }

  @Command
  fun startService(invoke: Invoke) {
    askToNotify()
    try {
      ContextCompat.startForegroundService(context, Intent(context, DownloadService::class.java))
      invoke.resolve()
    } catch (e: Exception) {
      // Android 12+ refuses a start from the background; the download still runs
      invoke.reject(e.toString())
    }
  }

  /** The progress notification needs permission since Android 13. Ask once, at the first download. */
  private fun askToNotify() {
    val p = Manifest.permission.POST_NOTIFICATIONS
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU || askedToNotify) return
    askedToNotify = true
    if (ContextCompat.checkSelfPermission(context, p) != PackageManager.PERMISSION_GRANTED) {
      ActivityCompat.requestPermissions(activity, arrayOf(p), 2)
    }
  }

  @Command
  fun open(invoke: Invoke) {
    val a = invoke.parseArgs(OpenArgs::class.java)
    try {
      val intent = if (a.folder) {
        Intent(DownloadManager.ACTION_VIEW_DOWNLOADS)
      } else {
        val file = File(a.path)
        val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase()) ?: "*/*"
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file)
        Intent(Intent.ACTION_VIEW).setDataAndType(uri, type).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      }
      activity.startActivity(intent)
      invoke.resolve()
    } catch (e: ActivityNotFoundException) {
      invoke.reject("no app on this device can open it")
    } catch (e: Exception) {
      invoke.reject(e.message ?: e.toString())
    }
  }

  @Command
  fun scan(invoke: Invoke) {
    val path = File(invoke.parseArgs(ScanArgs::class.java).path).canonicalPath
    MediaScannerConnection.scanFile(context, arrayOf(path), null, null)
    invoke.resolve()
  }

  /** The system bars follow the theme of the page, also at the next start. */
  @Command
  fun setTheme(invoke: Invoke) {
    val light = invoke.parseArgs(ThemeArgs::class.java).light
    context.getSharedPreferences("ui", Context.MODE_PRIVATE).edit().putBoolean("light", light).apply()
    activity.runOnUiThread { showTheme(activity) }
    invoke.resolve()
  }

  /** The link another app shared, until [sharedDone]. */
  @Command
  fun getShared(invoke: Invoke) {
    val r = JSObject()
    Shared.current()?.let { (id, url) -> r.put("id", id).put("url", url) }
    invoke.resolve(r)
  }

  @Command
  fun sharedDone(invoke: Invoke) {
    Shared.done(invoke.parseArgs(SharedDoneArgs::class.java).id)
    invoke.resolve()
  }

  /** Android may have closed the first activity while a download kept the app alive. */
  override fun onResume(activity: AppCompatActivity) {
    this.activity = activity
  }
}

package com.velocity.downloader

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat

/** Window background and system bar icons for the theme that [VelocityPlugin.setTheme] stored. */
fun showTheme(activity: Activity) {
  val light = activity.getSharedPreferences("ui", Context.MODE_PRIVATE).getBoolean("light", false)
  val window = activity.window
  window.setBackgroundDrawableResource(if (light) R.color.background_light else R.color.background)
  WindowCompat.getInsetsController(window, window.decorView).apply {
    isAppearanceLightStatusBars = light
    isAppearanceLightNavigationBars = light
  }
}

class MainActivity : TauriActivity() {
  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    if (Shared.offer(intent)) sharedArrived()
  }

  /** Tells the page to ask for the link, see src/android.rs. */
  private external fun sharedArrived()

  override fun onStart() {
    super.onStart()
    visible = true
  }

  override fun onStop() {
    super.onStop()
    visible = false
  }

  private var page: WebView? = null

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    page = webView
  }

  /**
   * Android makes a new activity after some changes of settings, and Tauri then
   * loads the page again. It does not close the old page, which would go on in the
   * background and wait for replies that go to the new one.
   */
  override fun onDestroy() {
    super.onDestroy()
    page?.let {
      (it.parent as? ViewGroup)?.removeView(it)
      it.destroy()
    }
    page = null
  }

  companion object {
    /** While true, the page itself says when a download is complete. */
    @Volatile var visible = false
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    // Lowest priority: runs when the page has nothing to go back to. The app
    // goes to the background instead of closing, so downloads are not affected.
    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        moveTaskToBack(true)
      }
    })
    // An activity that Android restores still has its old intent: not a new share.
    if (savedInstanceState == null) Shared.offer(intent)
    enableEdgeToEdge(SystemBarStyle.dark(Color.TRANSPARENT), SystemBarStyle.dark(Color.TRANSPARENT))
    super.onCreate(savedInstanceState)
    showTheme(this)

    // Keep the page clear of the status bar, the camera cutout and the keyboard.
    ViewCompat.setOnApplyWindowInsetsListener(findViewById<View>(android.R.id.content)) { v, insets ->
      val i = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime()
      )
      v.setPadding(i.left, i.top, i.right, i.bottom)
      WindowInsetsCompat.CONSUMED
    }

    if (Build.VERSION.SDK_INT <= Build.VERSION_CODES.Q &&
      ContextCompat.checkSelfPermission(this, Manifest.permission.WRITE_EXTERNAL_STORAGE) != PackageManager.PERMISSION_GRANTED
    ) {
      ActivityCompat.requestPermissions(this, arrayOf(Manifest.permission.WRITE_EXTERNAL_STORAGE), 1)
    }
  }
}

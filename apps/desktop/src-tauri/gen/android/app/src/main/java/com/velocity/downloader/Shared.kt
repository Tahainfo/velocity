package com.velocity.downloader

import android.content.Intent

/**
 * The link another app shared last. It stays here until the page reports that it
 * has dealt with it, so nothing is lost when the link arrives before the page is
 * ready, or when the page is loaded again while the app starts.
 */
object Shared {
  private var id = 0
  private var url: String? = null

  /** Take the link out of [intent]; false if it carries none. */
  @Synchronized
  fun offer(intent: Intent?): Boolean {
    if (intent?.action != Intent.ACTION_SEND) return false
    // opened from the list of recent apps: the same share as before, not a new one
    if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return false
    val text = intent.getStringExtra(Intent.EXTRA_TEXT) ?: return false
    url = Regex("https?://\\S+").find(text)?.value ?: return false
    id++
    return true
  }

  @Synchronized
  fun current(): Pair<Int, String>? = url?.let { id to it }

  @Synchronized
  fun done(id: Int) {
    if (id == this.id) url = null
  }
}

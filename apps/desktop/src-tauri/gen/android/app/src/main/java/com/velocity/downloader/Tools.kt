package com.velocity.downloader

import android.content.Context
import android.system.Os
import java.io.File
import java.util.zip.ZipInputStream

/**
 * Unpacks the programs that come with the app: Python with yt-dlp, FFmpeg and
 * QuickJS. The archives are made by tools/android/fetch-runtime.py.
 */
object Tools {
  private const val LINKS = "SYMLINKS"

  /** Prepare [dir] and return the environment the programs need. */
  @Synchronized
  fun prepare(context: Context, dir: File): Map<String, String> {
    val native = File(context.applicationInfo.nativeLibraryDir)
    val info = context.packageManager.getPackageInfo(context.packageName, 0)
    val stamp = info.lastUpdateTime.toString()
    val marker = File(dir, ".unpacked")
    if (!marker.exists() || marker.readText() != stamp) {
      dir.deleteRecursively()
      dir.mkdirs()
      File(native, "libvpython.zip.so").inputStream().use { unzip(it, File(dir, "python-files")) }
      File(native, "libvffmpeg.zip.so").inputStream().use { unzip(it, File(dir, "ffmpeg-files")) }
      context.assets.open("ytdlp.zip").use { unzip(it, File(dir, "ytdlp")) }
      File(dir, "yt-dlp").writeText(
        "import os, sys\n" +
          "sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'ytdlp'))\n" +
          "import yt_dlp\n" +
          "yt_dlp.main()\n"
      )
      // last, so that an interrupted unpacking starts again
      marker.writeText(stamp)
    }
    // Android moves the native folder with every update, so link again each time.
    for ((name, lib) in listOf(
      "velocity-python" to "libvpython.so",
      "velocity-qjs" to "libvqjs.so",
      "ffmpeg" to "libvffmpeg.so",
      "ffprobe" to "libvffprobe.so",
    )) {
      val link = File(dir, name)
      link.delete()
      Os.symlink(File(native, lib).path, link.path)
    }
    val python = File(dir, "python-files/usr")
    return mapOf(
      "LD_LIBRARY_PATH" to "$python/lib:$dir/ffmpeg-files/usr/lib",
      "PYTHONHOME" to python.path,
      "SSL_CERT_FILE" to "$python/etc/tls/cert.pem",
      "HOME" to dir.path,
      "TMPDIR" to context.cacheDir.path,
    )
  }

  private fun unzip(input: java.io.InputStream, into: File) {
    into.mkdirs()
    val root = into.canonicalPath + File.separator
    ZipInputStream(input.buffered(1 shl 16)).use { zip ->
      while (true) {
        val entry = zip.nextEntry ?: break
        val out = File(into, entry.name)
        require(out.canonicalPath.startsWith(root)) { "unsafe path in archive: ${entry.name}" }
        if (entry.isDirectory) {
          out.mkdirs()
        } else {
          out.parentFile!!.mkdirs()
          out.outputStream().use { zip.copyTo(it, 1 shl 16) }
        }
      }
    }
    // java.util.zip cannot store links; the archives list them in a file
    val links = File(into, LINKS)
    if (links.exists()) {
      links.forEachLine { line ->
        val (path, target) = line.split('\t')
        Os.symlink(target, File(into, path).path)
      }
      links.delete()
    }
  }
}

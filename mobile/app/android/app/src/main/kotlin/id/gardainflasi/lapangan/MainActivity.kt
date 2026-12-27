package id.gardainflasi.lapangan

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
import android.view.WindowManager
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        val channel = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "garda/device_privacy")
        channel.setMethodCallHandler { call, result ->
            when (call.method) {
                "setScreenPrivate" -> {
                    setScreenPrivate(call.arguments == true)
                    result.success(null)
                }
                "copySensitive" -> {
                    copySensitive(call.arguments as String)
                    result.success(null)
                }
                else -> result.notImplemented()
            }
        }
    }

    /** No screenshots, screen recordings or preview in the app switcher. */
    private fun setScreenPrivate(isPrivate: Boolean) {
        if (isPrivate) {
            window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        } else {
            window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
    }

    /** Hidden from the clipboard preview, and removed after a minute unless something else was copied. */
    private fun copySensitive(text: String) {
        val clipboard = getSystemService(CLIPBOARD_SERVICE) as ClipboardManager
        val clip = ClipData.newPlainText(CLIP_LABEL, text)
        clip.description.extras = PersistableBundle().apply { putBoolean(EXTRA_IS_SENSITIVE, true) }
        clipboard.setPrimaryClip(clip)
        Handler(Looper.getMainLooper()).postDelayed({
            val description: ClipDescription? = clipboard.primaryClipDescription
            // Null also means that the app is in the background and may not look; clearing is the safe choice.
            if (description == null || description.label == CLIP_LABEL) {
                clipboard.setPrimaryClip(ClipData.newPlainText("", ""))
            }
        }, CLEAR_AFTER_MS)
    }

    private companion object {
        const val CLIP_LABEL = "Garda Lapangan"
        /** `ClipDescription.EXTRA_IS_SENSITIVE`, which older Android versions do not define. */
        const val EXTRA_IS_SENSITIVE = "android.content.extra.IS_SENSITIVE"
        const val CLEAR_AFTER_MS = 60_000L
    }
}

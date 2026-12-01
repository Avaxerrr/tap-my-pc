package dev.tapmypc.tapmypc_mobile

import android.app.Activity
import android.content.Intent
import io.flutter.plugin.common.MethodChannel
import java.util.concurrent.Executors

/** System picker grants access to one selected document; no storage permission. */
class RelayEnrollmentFiles(private val activity: Activity, channel: MethodChannel) {
    private var pending: MethodChannel.Result? = null
    private val reader = Executors.newSingleThreadExecutor()
    private var closed = false

    init {
        channel.setMethodCallHandler { call, result ->
            if (call.method != "pickEnrollment") result.notImplemented()
            else if (pending != null) result.error("busy", "A file selection is already open.", null)
            else {
                pending = result
                try {
                    val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                        addCategory(Intent.CATEGORY_OPENABLE)
                        type = "*/*"
                        putExtra(Intent.EXTRA_MIME_TYPES, arrayOf("application/json", "text/plain", "application/octet-stream"))
                    }
                    @Suppress("DEPRECATION")
                    activity.startActivityForResult(intent, REQUEST)
                } catch (_: RuntimeException) {
                    pending = null
                    result.error("picker", "Could not open the enrollment file picker.", null)
                }
            }
        }
    }

    fun activityResult(request: Int, result: Int, data: Intent?): Boolean {
        if (request != REQUEST) return false
        val callback = pending ?: return true
        val uri = data?.data
        if (result != Activity.RESULT_OK || uri == null) { pending = null; callback.success(null); return true }
        reader.execute {
            // Bound untrusted content before decoding; never log paths or contents.
            val text = try {
                activity.contentResolver.openInputStream(uri)?.use { stream ->
                    val output = java.io.ByteArrayOutputStream()
                    val buffer = ByteArray(1024)
                    while (output.size() <= 8192) {
                        val count = stream.read(buffer)
                        if (count < 0) break
                        output.write(buffer, 0, count)
                    }
                    val bytes = output.toByteArray()
                    require(bytes.size <= 8192)
                    val decoder = Charsets.UTF_8.newDecoder()
                    decoder.decode(java.nio.ByteBuffer.wrap(bytes)).toString()
                }
            } catch (_: Exception) { null }
            activity.runOnUiThread {
                if (!closed && pending === callback) {
                    pending = null
                    if (text == null) callback.error("read", "Use a UTF-8 enrollment JSON file of at most 8 KB.", null)
                    else callback.success(text)
                }
            }
        }
        return true
    }

    fun close() {
        closed = true
        pending?.error("closed", "Enrollment import was closed.", null)
        pending = null
        reader.shutdownNow()
    }

    companion object { private const val REQUEST = 4726 }
}

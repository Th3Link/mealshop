package org.mealshop.pocket.dev

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.Handler
import android.os.Looper
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.RandomAccessFile
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Dictation on the device (F42, ADR 0046). Audio stays in memory, is never written or logged and
 * is cleared after recognition. The only network use is the consented, checksummed model download.
 */
class DeviceDictation(private val context: Context) {
    companion object {
        const val PERMISSION_REQUEST = 612
        private const val RATE = 16000
        private const val MAX_SECONDS = 120
        private const val MAX_MODEL = 268435456L // No pinned model may exceed 256 MiB.
        private val worker = Executors.newSingleThreadExecutor()
        private val transfers = Executors.newSingleThreadExecutor()
        private val main = Handler(Looper.getMainLooper())
        private val loaded: Boolean = try {
            System.loadLibrary("mealshop_speech"); true
        } catch (_: UnsatisfiedLinkError) { false }

        @JvmStatic private external fun transcribe(model: String, audio: FloatArray, language: String, threads: Int): String?
    }

    private val folder get() = File(context.noBackupFilesDir, "speech")
    private val downloading = AtomicBoolean(false)
    private val stopDownload = AtomicBoolean(false)
    @Volatile private var downloadError: String? = null
    @Volatile private var downloadName: String? = null
    private val recording = AtomicBoolean(false)
    @Volatile private var recorder: Thread? = null
    @Volatile private var samples = ShortArray(0)
    @Volatile private var recorded = 0
    private var permissionResult: MethodChannel.Result? = null

    private fun model(name: String) = File(folder, name)
    private fun part(name: String) = File(folder, "$name.part")
    private fun name(call: MethodCall): String {
        val value = requireNotNull(call.argument<String>("name"))
        require(Regex("^[a-z0-9][a-z0-9._-]{0,63}$").matches(value))
        return value
    }

    fun permissionResult(code: Int, grants: IntArray) {
        if (code != PERMISSION_REQUEST) return
        val result = permissionResult ?: return
        permissionResult = null
        result.success(grants.isNotEmpty() && grants[0] == PackageManager.PERMISSION_GRANTED)
    }

    fun handle(activity: MainActivity, call: MethodCall, result: MethodChannel.Result) {
        try {
            when (call.method) {
                "status" -> {
                    val name = name(call)
                    result.success(mapOf(
                        "available" to loaded,
                        "ready" to model(name).isFile,
                        "downloaded" to (if (model(name).isFile) model(name).length() else part(name).length()),
                        "downloading" to (downloading.get() && downloadName == name),
                        "error" to (if (downloadName == name) downloadError else null),
                        "recording" to recording.get(),
                        "seconds" to recorded / RATE,
                    ))
                }
                "download" -> {
                    val name = name(call)
                    val url = requireNotNull(call.argument<String>("url"))
                    val sha256 = requireNotNull(call.argument<String>("sha256"))
                    val bytes = requireNotNull(call.argument<Number>("bytes")).toLong()
                    require(url.startsWith("https://") && bytes in 1..MAX_MODEL)
                    if (!model(name).isFile && downloading.compareAndSet(false, true)) {
                        stopDownload.set(false)
                        downloadError = null
                        downloadName = name
                        transfers.execute { download(name, url, sha256, bytes) }
                    }
                    result.success(null)
                }
                "cancelDownload" -> { stopDownload.set(true); result.success(null) }
                "remove" -> {
                    val name = name(call)
                    stopDownload.set(true)
                    transfers.execute {
                        model(name).delete(); part(name).delete()
                        main.post { result.success(null) }
                    }
                }
                "permission" -> {
                    if (context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
                        result.success(true)
                    } else if (permissionResult != null) {
                        result.error("dictation_failed", "Permission request already open", null)
                    } else {
                        permissionResult = result
                        activity.requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), PERMISSION_REQUEST)
                    }
                }
                "start" -> { start(); result.success(null) }
                "cancel" -> { stop(); clear(); result.success(null) }
                "finish" -> {
                    val name = name(call)
                    val language = language(call)
                    stop()
                    val audio = FloatArray(recorded) { samples[it] / 32768f }
                    clear()
                    recognize(name, audio, language, result)
                }
                "recognize" -> {
                    // Verification entry: 16 kHz mono 16-bit little-endian samples supplied by a test.
                    val name = name(call)
                    val raw = requireNotNull(call.argument<ByteArray>("samples"))
                    require(raw.size <= RATE * MAX_SECONDS * 2)
                    val audio = FloatArray(raw.size / 2) {
                        ((raw[2 * it + 1].toInt() shl 8) or (raw[2 * it].toInt() and 0xff)) / 32768f
                    }
                    recognize(name, audio, language(call), result)
                }
                else -> result.notImplemented()
            }
        } catch (_: SecurityException) {
            result.error("dictation_permission", "Microphone not allowed", null)
        } catch (_: Exception) {
            result.error("dictation_failed", "Dictation request failed", null)
        }
    }

    private fun language(call: MethodCall): String {
        val value = call.argument<String>("language")
        require(value == "de" || value == "en")
        return value!!
    }

    private fun start() {
        if (context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            throw SecurityException()
        }
        if (!recording.compareAndSet(false, true)) return
        val minimum = AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
        val source = try {
            AudioRecord(MediaRecorder.AudioSource.VOICE_RECOGNITION, RATE, AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT, maxOf(minimum, RATE))
        } catch (error: Exception) { recording.set(false); throw error }
        if (source.state != AudioRecord.STATE_INITIALIZED) {
            source.release(); recording.set(false); throw IllegalStateException()
        }
        val buffer = ShortArray(RATE * MAX_SECONDS)
        samples = buffer
        recorded = 0
        recorder = Thread {
            try {
                source.startRecording()
                while (recording.get() && recorded < buffer.size) {
                    val read = source.read(buffer, recorded, minOf(RATE / 10, buffer.size - recorded))
                    if (read < 0) break
                    recorded += read
                }
            } catch (_: Exception) { /* The transcript of what was captured is still offered. */ }
            finally {
                try { source.stop() } catch (_: Exception) {}
                source.release()
                recording.set(false)
            }
        }.also { it.start() }
    }

    private fun stop() {
        recording.set(false)
        recorder?.join(2000)
        recorder = null
    }

    private fun clear() {
        samples.fill(0)
        samples = ShortArray(0)
        recorded = 0
    }

    private fun recognize(name: String, audio: FloatArray, language: String, result: MethodChannel.Result) {
        if (!loaded || !model(name).isFile) {
            audio.fill(0f)
            result.error("dictation_model", "Speech model missing", null)
            return
        }
        if (audio.size < RATE / 2) {
            audio.fill(0f)
            result.success("")
            return
        }
        worker.execute {
            val threads = Runtime.getRuntime().availableProcessors().coerceIn(1, 4)
            val text = try { transcribe(model(name).path, audio, language, threads) } catch (_: Throwable) { null }
            audio.fill(0f)
            main.post {
                if (text == null) result.error("dictation_failed", "Recognition failed", null)
                else result.success(text.trim())
            }
        }
    }

    private fun download(name: String, url: String, sha256: String, bytes: Long) {
        val target = part(name)
        try {
            folder.mkdirs()
            if (target.length() > bytes) target.delete()
            var offset = target.length()
            if (offset < bytes) {
                val connection = URL(url).openConnection() as HttpURLConnection
                connection.connectTimeout = 20000
                connection.readTimeout = 30000
                if (offset > 0) connection.setRequestProperty("Range", "bytes=$offset-")
                try {
                    val status = connection.responseCode
                    if (connection.url.protocol != "https") throw IllegalStateException()
                    if (status == 200) offset = 0 else if (status != 206) throw IllegalStateException()
                    RandomAccessFile(target, "rw").use { file ->
                        file.setLength(offset)
                        file.seek(offset)
                        connection.inputStream.use { input ->
                            val buffer = ByteArray(65536)
                            while (true) {
                                if (stopDownload.get()) return
                                val read = input.read(buffer)
                                if (read < 0) break
                                if (file.filePointer + read > bytes) throw IllegalStateException()
                                file.write(buffer, 0, read)
                            }
                        }
                    }
                } finally { connection.disconnect() }
            }
            val digest = MessageDigest.getInstance("SHA-256")
            target.inputStream().use { input ->
                val buffer = ByteArray(65536)
                while (true) { val read = input.read(buffer); if (read < 0) break; digest.update(buffer, 0, read) }
            }
            val actual = digest.digest().joinToString("") { "%02x".format(it) }
            if (target.length() != bytes || actual != sha256) {
                target.delete()
                downloadError = "dictation_model_invalid"
                return
            }
            if (!target.renameTo(model(name))) downloadError = "dictation_download"
        } catch (_: Exception) {
            // A partial file stays for the next attempt to resume.
            downloadError = "dictation_download"
        } finally {
            downloading.set(false)
        }
    }
}

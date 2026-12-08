package social.hop.call

import android.annotation.SuppressLint
import android.content.Context
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioFocusRequest
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioRecord
import android.media.AudioTrack
import android.media.MediaRecorder
import android.media.audiofx.AcousticEchoCanceler
import android.media.audiofx.AutomaticGainControl
import android.media.audiofx.NoiseSuppressor
import android.os.Build
import android.os.Process
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.TimeUnit
import social.hop.data.model.Limits

/** Where call audio plays. */
enum class AudioRoute(val label: String) { Earpiece("Phone"), Speaker("Speaker"), Wired("Headphones"), Bluetooth("Bluetooth") }

/**
 * Two-way call audio: 48 kHz mono, 20 ms frames. The microphone runs with the
 * platform's echo cancellation, noise suppression and gain control; incoming
 * frames go through a small jitter queue to a voice-communication AudioTrack.
 */
class AudioEngine(private val context: Context, private val send: (ShortArray) -> Unit) {
    private val am = context.getSystemService(AudioManager::class.java)
    private val rate = Limits.CALL_SAMPLE_RATE
    private val frame = Limits.CALL_FRAME_SAMPLES

    private var record: AudioRecord? = null
    private var track: AudioTrack? = null
    private var effects: List<android.media.audiofx.AudioEffect> = emptyList()
    private var recordThread: Thread? = null
    private var playThread: Thread? = null
    private var focus: AudioFocusRequest? = null
    private var previousMode = AudioManager.MODE_NORMAL
    private val incoming = ArrayBlockingQueue<ShortArray>(JITTER_FRAMES)

    // Field diagnostics, logged every 5 s under the tag HopCall.
    private val micFrames = java.util.concurrent.atomic.AtomicLong()
    private val rxFrames = java.util.concurrent.atomic.AtomicLong()
    private val underruns = java.util.concurrent.atomic.AtomicLong()
    private val dropped = java.util.concurrent.atomic.AtomicLong()
    @Volatile private var trackUnderruns = 0
    @Volatile private var cushionFrames = START_CUSHION_FRAMES

    @Volatile private var running = false
    @Volatile var muted = false

    var route: AudioRoute = AudioRoute.Earpiece
        private set

    @SuppressLint("MissingPermission")
    fun start(video: Boolean) {
        if (running) return
        running = true
        previousMode = am.mode
        am.mode = AudioManager.MODE_IN_COMMUNICATION
        val attrs = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_VOICE_COMMUNICATION)
            .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
            .build()
        focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT).setAudioAttributes(attrs).build().also { am.requestAudioFocus(it) }
        setRoute(defaultRoute(video))

        val minRec = AudioRecord.getMinBufferSize(rate, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
        val rec = runCatching {
            AudioRecord(MediaRecorder.AudioSource.VOICE_COMMUNICATION, rate, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, maxOf(minRec, frame * 2 * 4))
        }.getOrNull()?.takeIf { it.state == AudioRecord.STATE_INITIALIZED }
        record = rec
        if (rec != null) {
            val session = rec.audioSessionId
            effects = listOfNotNull(
                if (AcousticEchoCanceler.isAvailable()) AcousticEchoCanceler.create(session) else null,
                if (NoiseSuppressor.isAvailable()) NoiseSuppressor.create(session) else null,
                if (AutomaticGainControl.isAvailable()) AutomaticGainControl.create(session) else null,
            ).onEach { runCatching { it.enabled = true } }
        }

        val minPlay = AudioTrack.getMinBufferSize(rate, AudioFormat.CHANNEL_OUT_MONO, AudioFormat.ENCODING_PCM_16BIT)
        track = runCatching {
            AudioTrack.Builder()
                .setAudioAttributes(attrs)
                .setAudioFormat(AudioFormat.Builder().setSampleRate(rate).setChannelMask(AudioFormat.CHANNEL_OUT_MONO).setEncoding(AudioFormat.ENCODING_PCM_16BIT).build())
                .setBufferSizeInBytes(maxOf(minPlay, frame * 2 * (MAX_CUSHION_FRAMES + 3)))
                .setTransferMode(AudioTrack.MODE_STREAM)
                .build()
        }.getOrNull()

        recordThread = Thread({
            Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
            val r = record ?: return@Thread
            runCatching { r.startRecording() }
            val buf = ShortArray(frame)
            val silence = ShortArray(frame)
            while (running) {
                var read = 0
                while (read < frame && running) {
                    val n = r.read(buf, read, frame - read)
                    if (n <= 0) break
                    read += n
                }
                if (read < frame) continue
                micFrames.incrementAndGet()
                runCatching { send(if (muted) silence.copyOf() else buf.copyOf()) }
            }
        }, "hop-call-mic").apply { start() }

        playThread = Thread({
            Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
            val t = track ?: return@Thread
            // Keep a cushion of audio queued inside the track. We only write when a frame
            // arrives, so without this the hardware buffer holds ~one frame and any
            // scheduling hiccup or GC pause underruns it, which is heard as a tick.
            val silence = ShortArray(frame)
            var written = 0 // samples handed to the track; wraps like playbackHeadPosition
            repeat(cushionFrames) { t.write(silence, 0, frame); written += frame }
            t.play()
            var lastLog = System.nanoTime()
            var gc0 = gcStats()
            var lastTail = 0
            var filling = false
            while (running) {
                val got = incoming.poll(FRAME_WAIT_MS, TimeUnit.MILLISECONDS)
                val pcm = if (got != null) {
                    if (filling) fadeIn(got)
                    filling = false
                    got
                } else {
                    // Late, but the track still holds a frame or more: keep waiting. Padding now would
                    // only add latency for good.
                    if (written - t.playbackHeadPosition >= frame) continue
                    // Nearly dry: ramp the last sample to zero instead of cutting to it.
                    underruns.incrementAndGet()
                    filling = true
                    fadeOutFrom(lastTail, frame)
                }
                lastTail = if (pcm.isNotEmpty()) pcm[pcm.size - 1].toInt() else 0
                t.write(pcm, 0, pcm.size)
                written += pcm.size
                // The hardware buffer ran dry despite the cushion: widen it by one frame.
                val hw = t.underrunCount
                if (hw > trackUnderruns) {
                    trackUnderruns = hw
                    if (cushionFrames < MAX_CUSHION_FRAMES) {
                        cushionFrames++
                        t.write(silence, 0, frame)
                        written += frame
                    }
                }
                val now = System.nanoTime()
                if (now - lastLog >= 5_000_000_000L) {
                    lastLog = now
                    val gc = gcStats()
                    android.util.Log.i(
                        "HopCall",
                        "audio mic=${micFrames.get()} rx=${rxFrames.get()} underruns=${underruns.get()} dropped=${dropped.get()} " +
                            "trackUnderruns=$trackUnderruns cushion=${cushionFrames * FRAME_MS}ms " +
                            "recorder=${record != null} gc5s=${gc.first - gc0.first} gcMs5s=${gc.second - gc0.second}",
                    )
                    gc0 = gc
                }
            }
        }, "hop-call-speaker").apply { start() }
    }

    /** From the core thread: never blocks. Drops the oldest frame when the queue is full. */
    fun play(pcm: ShortArray) {
        if (!running) return
        rxFrames.incrementAndGet()
        if (!incoming.offer(pcm)) {
            dropped.incrementAndGet()
            incoming.poll()
            incoming.offer(pcm)
        }
    }

    fun availableRoutes(): List<AudioRoute> {
        val devices = am.getDevices(AudioManager.GET_DEVICES_OUTPUTS).map { it.type }
        return buildList {
            if (devices.any { it == AudioDeviceInfo.TYPE_WIRED_HEADSET || it == AudioDeviceInfo.TYPE_WIRED_HEADPHONES || it == AudioDeviceInfo.TYPE_USB_HEADSET }) add(AudioRoute.Wired) else add(AudioRoute.Earpiece)
            add(AudioRoute.Speaker)
            if (devices.any { it == AudioDeviceInfo.TYPE_BLUETOOTH_SCO || (Build.VERSION.SDK_INT >= 31 && it == AudioDeviceInfo.TYPE_BLE_HEADSET) }) add(AudioRoute.Bluetooth)
        }
    }

    private fun defaultRoute(video: Boolean): AudioRoute {
        val routes = availableRoutes()
        return when {
            AudioRoute.Bluetooth in routes -> AudioRoute.Bluetooth
            AudioRoute.Wired in routes -> AudioRoute.Wired
            video -> AudioRoute.Speaker
            else -> AudioRoute.Earpiece
        }
    }

    @Suppress("DEPRECATION")
    fun setRoute(r: AudioRoute) {
        route = r
        if (Build.VERSION.SDK_INT >= 31) {
            val wanted = when (r) {
                AudioRoute.Earpiece -> listOf(AudioDeviceInfo.TYPE_BUILTIN_EARPIECE)
                AudioRoute.Speaker -> listOf(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER)
                AudioRoute.Wired -> listOf(AudioDeviceInfo.TYPE_WIRED_HEADSET, AudioDeviceInfo.TYPE_WIRED_HEADPHONES, AudioDeviceInfo.TYPE_USB_HEADSET)
                AudioRoute.Bluetooth -> listOf(AudioDeviceInfo.TYPE_BLUETOOTH_SCO, AudioDeviceInfo.TYPE_BLE_HEADSET)
            }
            val device = am.availableCommunicationDevices.firstOrNull { it.type in wanted }
            if (device != null) am.setCommunicationDevice(device) else am.clearCommunicationDevice()
        } else {
            am.isSpeakerphoneOn = r == AudioRoute.Speaker
            if (r == AudioRoute.Bluetooth) {
                am.startBluetoothSco(); am.isBluetoothScoOn = true
            } else if (am.isBluetoothScoOn) {
                am.isBluetoothScoOn = false; am.stopBluetoothSco()
            }
        }
    }

    @Suppress("DEPRECATION")
    fun stop() {
        if (!running) return
        running = false
        recordThread?.join(300)
        playThread?.join(300)
        recordThread = null
        playThread = null
        runCatching { record?.stop() }
        record?.release()
        record = null
        effects.forEach { runCatching { it.release() } }
        effects = emptyList()
        runCatching { track?.stop() }
        track?.release()
        track = null
        incoming.clear()
        if (Build.VERSION.SDK_INT >= 31) am.clearCommunicationDevice() else {
            am.isSpeakerphoneOn = false
            if (am.isBluetoothScoOn) { am.isBluetoothScoOn = false; am.stopBluetoothSco() }
        }
        focus?.let { am.abandonAudioFocusRequest(it) }
        focus = null
        am.mode = previousMode
    }

    /** ART's (gc count, gc time ms) so far. */
    private fun gcStats(): Pair<Long, Long> = Pair(
        android.os.Debug.getRuntimeStat("art.gc.gc-count")?.toLongOrNull() ?: 0,
        android.os.Debug.getRuntimeStat("art.gc.gc-time")?.toLongOrNull() ?: 0,
    )

    private companion object {
        /** About 160 ms of audio. */
        const val JITTER_FRAMES = 8

        const val FRAME_MS = 20
        /** Audio held inside the AudioTrack at the start (40 ms), grown on real underruns. */
        const val START_CUSHION_FRAMES = 2
        const val MAX_CUSHION_FRAMES = 6
        /** How long to wait for the next frame: one frame period plus a little slack. */
        const val FRAME_WAIT_MS = 25L
    }
}

/** Samples (1 ms at 48 kHz) over which a frame is faded in after a gap. */
internal const val FADE_SAMPLES = 48

/** A frame that starts at [from] and ramps linearly to zero. */
internal fun fadeOutFrom(from: Int, size: Int): ShortArray {
    val out = ShortArray(size)
    if (from == 0) return out
    val n = minOf(size, 4 * FADE_SAMPLES)
    for (i in 0 until n) out[i] = (from * (n - i) / n).toShort()
    return out
}

/** Ramps the start of [pcm] up from zero so audio resuming after a gap doesn't click. */
internal fun fadeIn(pcm: ShortArray) {
    val n = minOf(pcm.size, FADE_SAMPLES)
    for (i in 0 until n) pcm[i] = (pcm[i] * i / n).toShort()
}

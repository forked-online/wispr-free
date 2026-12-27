package online.forked.wisprfree.dictation.compare

import android.app.Service
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import android.os.Process
import android.os.RemoteException
import android.os.SharedMemory
import android.system.ErrnoException
import android.system.OsConstants
import android.util.Log
import java.io.File
import java.nio.ByteBuffer
import java.util.concurrent.CompletableFuture
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import online.forked.wisprfree.core.BindException
import online.forked.wisprfree.core.Engine
import online.forked.wisprfree.core.TtsEngine
import online.forked.wisprfree.core.prepareTtsSentences
import online.forked.wisprfree.core.ttsSettings
import online.forked.wisprfree.dictation.engine.modelsRoot
import online.forked.wisprfree.dictation.tts.RustSpeechSynthesizer

private const val TAG = "WisprCompare"
private const val MSG_RUN = 1
private const val MSG_MEASURED = 2
private const val MSG_FAILED = 3
/** First reply, before loading: arg1 is the helper's pid, so the app can end a stuck helper. */
private const val MSG_STARTED = 4
/** Speaks the fixed sample with one voice (#138). Also answers with MSG_STARTED first. */
private const val MSG_RUN_TTS = 5
private const val MSG_SPOKEN = 6
/** From the app: it has read the answer, so the helper can end. */
private const val MSG_ACK = 7
private const val KEY_PCM = "pcm"
private const val KEY_LENGTH = "length"
private const val KEY_MODEL = "model"
private const val KEY_TEXT = "text"
private const val KEY_LOAD_MS = "loadMs"
private const val KEY_TRANSCRIBE_MS = "transcribeMs"
private const val KEY_PEAK_BYTES = "peakBytes"
private const val KEY_TTFA_MS = "ttfaMs"
private const val KEY_SYNTH_MS = "synthMs"
private const val KEY_AUDIO_MS = "audioMs"
private const val KEY_SAMPLE_RATE = "sampleRate"

/** Load and transcribe; a model that takes longer counts as failed. */
private const val MODEL_TIMEOUT_SECONDS = 180L

/** What `AudioTrack` can play. */
private val SAMPLE_RATES = 4_000..192_000

/** How long to wait for the old helper process to be gone before the next model starts. */
private const val EXIT_TIMEOUT_SECONDS = 5L

/**
 * Runs in its own process (`:compare`), one model per process: it loads the model, transcribes
 * the audio, reads its own peak memory, answers and ends the process. A crash fails only that model.
 * A voice speaks a fixed text instead, and its audio goes back in shared memory.
 */
class CompareService : Service() {
    private val worker = HandlerThread("wispr-compare")
    private lateinit var messenger: Messenger
    private lateinit var exit: HelperExit

    override fun onCreate() {
        super.onCreate()
        worker.start()
        val handler = Handler(worker.looper) { message -> handle(message); true }
        messenger = Messenger(handler)
        exit = HelperExit({ delay, task -> handler.postDelayed(task, delay) }) {
            // The next model gets a fresh process, so its peak memory is its own.
            stopSelf()
            Process.killProcess(Process.myPid())
        }
    }

    override fun onBind(intent: Intent): IBinder = messenger.binder

    private fun handle(message: Message) {
        when (message.what) {
            MSG_RUN -> transcribe(message)
            MSG_RUN_TTS -> speak(message)
            MSG_ACK -> exit.acknowledged()
        }
    }

    private fun transcribe(message: Message) {
        val replyTo = message.replyTo
        val shared = message.data.getParcelable(KEY_PCM, SharedMemory::class.java)
        val length = message.data.getInt(KEY_LENGTH, -1)
        val model = message.data.getString(KEY_MODEL)
        reply(replyTo, Message.obtain(null, MSG_STARTED, Process.myPid(), 0))
        var pcm: ByteArray? = null
        val answer = try {
            if (shared == null || model == null || length !in 0..shared.size) error("missing audio or model")
            pcm = readOnlyCopy(shared, length)
            measure(pcm, model)
        } catch (error: Exception) {
            Log.w(TAG, "compare model=$model error=${error.javaClass.simpleName}")
            Message.obtain(null, MSG_FAILED)
        } finally {
            pcm?.fill(0)
            shared?.close()
        }
        reply(replyTo, answer)
        exit.answered()
    }

    /** Like [transcribe] for one voice, but the audio goes the other way. */
    private fun speak(message: Message) {
        val replyTo = message.replyTo
        val model = message.data.getString(KEY_MODEL)
        reply(replyTo, Message.obtain(null, MSG_STARTED, Process.myPid(), 0))
        var sample: SharedMemory? = null
        val answer = try {
            if (model == null) error("missing model")
            val root = modelsRoot(this).path
            val speech = measureVoice(
                load = { RustSpeechSynthesizer(TtsEngine.loadModel(root, model)) },
                sentences = prepareTtsSentences(TTS_SAMPLE_TEXT, true),
                speaker = ttsSettings(root).speakers[model] ?: 0,
            )
            val peak = peakBytes(File("/proc/self/status").readText())
            sample = try {
                sealed(speech.pcm16)
            } finally {
                speech.pcm16.fill(0)
            }
            Message.obtain(null, MSG_SPOKEN).apply {
                data = Bundle().apply {
                    putParcelable(KEY_PCM, sample)
                    putInt(KEY_LENGTH, speech.pcm16.size)
                    putInt(KEY_SAMPLE_RATE, speech.sampleRate)
                    putLong(KEY_LOAD_MS, speech.loadMs)
                    putLong(KEY_TTFA_MS, speech.ttfaMs)
                    putLong(KEY_SYNTH_MS, speech.synthMs)
                    putLong(KEY_AUDIO_MS, speech.audioMs)
                    peak?.let { putLong(KEY_PEAK_BYTES, it) }
                }
            }
        } catch (error: Exception) {
            Log.w(TAG, "compare voice=$model error=${error.javaClass.simpleName}")
            Message.obtain(null, MSG_FAILED)
        }
        sample.use { reply(replyTo, answer) } // the reply carries its own handle
        exit.answered()
    }

    /** A copy of [pcm] in shared memory that nobody can write to any more. */
    private fun sealed(pcm: ByteArray): SharedMemory {
        val memory = SharedMemory.create("wispr-tts-sample", pcm.size)
        return memory.sealedAfter(
            write = {
                val mapping = memory.mapReadWrite()
                try {
                    mapping.put(pcm)
                } finally {
                    SharedMemory.unmap(mapping)
                }
            },
            protect = { memory.setProtect(OsConstants.PROT_READ) },
        )
    }

    private fun reply(replyTo: Messenger?, message: Message) {
        try {
            replyTo?.send(message)
        } catch (error: RemoteException) {
            Log.w(TAG, "compare reply error=${error.javaClass.simpleName}")
        }
    }

    private fun measure(pcm: ByteArray, model: String): Message {
        val start = System.nanoTime()
        val engine = Engine.loadModel(modelsRoot(this).path, model)
        val loaded = System.nanoTime()
        val text = try {
            engine.transcribePcm16(pcm)
        } catch (_: BindException.NoSpeech) {
            "" // timed all the same; the row says nothing was heard
        } finally {
            engine.close()
        }
        val done = System.nanoTime()
        return Message.obtain(null, MSG_MEASURED).apply {
            data = Bundle().apply {
                putString(KEY_TEXT, text)
                putLong(KEY_LOAD_MS, (loaded - start) / 1_000_000)
                putLong(KEY_TRANSCRIBE_MS, (done - loaded) / 1_000_000)
                peakBytes(File("/proc/self/status").readText())?.let { putLong(KEY_PEAK_BYTES, it) }
            }
        }
    }
}

/** Tells the helper that its answer was read. */
private fun acknowledge(service: IBinder?) {
    try {
        service?.let { Messenger(it).send(Message.obtain(null, MSG_ACK)) }
    } catch (error: RemoteException) {
        Log.w(TAG, "compare helper is already gone")
    }
}

/** The mapping is read-only and gone when this returns. */
private fun readOnlyCopy(shared: SharedMemory, length: Int): ByteArray {
    val mapping = shared.mapReadOnly()
    try {
        return ByteArray(length).also { mapping.get(it) }
    } finally {
        SharedMemory.unmap(mapping)
    }
}

/**
 * The recording in shared memory: written once by the app, mapped read-only by each helper.
 * [close] zeroes the app's own mapping, unmaps it and releases the memory.
 */
class AndroidSharedPcm(pcm: ByteArray) : SharedPcm {
    val memory: SharedMemory = SharedMemory.create("wispr-compare", pcm.size)
    val length = pcm.size
    private val mapping: ByteBuffer

    init {
        try {
            mapping = memory.mapReadWrite()
        } catch (error: Exception) {
            memory.close()
            throw error
        }
        // Helpers can only map it read-only; this mapping stays writable for the wipe in close(),
        // which also runs when the memory can't be protected.
        sealedAfter(write = { mapping.put(pcm) }, protect = { memory.setProtect(OsConstants.PROT_READ) })
    }

    override fun close() {
        for (i in 0 until length) mapping.put(i, 0)
        SharedMemory.unmap(mapping)
        memory.close()
    }
}

/**
 * The app's side: binds a fresh [CompareService] for each model and blocks until it answers, dies,
 * times out or is cancelled. A helper that hasn't answered is killed by its pid, and the next model
 * starts only after the old process is gone. Call it from a worker thread; replies arrive on the
 * main looper.
 */
class ServiceModelRunner(private val context: Context) : (SharedPcm, String) -> CompareOutcome {
    private val current = AtomicReference<CompletableFuture<CompareOutcome>?>(null)

    /** Stops the model in progress; its row reads as skipped. */
    fun cancel() {
        current.get()?.complete(CompareOutcome.Skipped)
    }

    override fun invoke(audio: SharedPcm, modelId: String): CompareOutcome {
        val shared = audio as AndroidSharedPcm
        val result = CompletableFuture<CompareOutcome>()
        val answered = AtomicBoolean(false)
        val pid = AtomicInteger(0)
        val gone = CountDownLatch(1)
        val service = AtomicReference<IBinder?>(null) // held so the death link below stays alive
        val main = Handler(Looper.getMainLooper())
        val answer = HelperAnswer<CompareOutcome>({ main.post(it) }, CompareOutcome.Failed) { result.complete(it) }
        val replies = Messenger(Handler(Looper.getMainLooper()) { message ->
            if (message.what == MSG_STARTED) {
                pid.set(message.arg1)
            } else {
                answered.set(true)
                answer.replied({ outcome(message) }) { acknowledge(service.get()) }
            }
            true
        })
        val connection = object : ServiceConnection {
            override fun onServiceConnected(name: ComponentName, binder: IBinder) {
                service.set(binder)
                try {
                    binder.linkToDeath({
                        gone.countDown()
                        answer.died()
                    }, 0)
                    Messenger(binder).send(Message.obtain(null, MSG_RUN).apply {
                        replyTo = replies
                        data = Bundle().apply {
                            putParcelable(KEY_PCM, shared.memory)
                            putInt(KEY_LENGTH, shared.length)
                            putString(KEY_MODEL, modelId)
                        }
                    })
                } catch (error: RemoteException) {
                    Log.w(TAG, "compare send error=${error.javaClass.simpleName}")
                    gone.countDown()
                    result.complete(CompareOutcome.Failed)
                }
            }

            override fun onServiceDisconnected(name: ComponentName) = answer.died()

            override fun onBindingDied(name: ComponentName) {
                gone.countDown()
                answer.died()
            }

            override fun onNullBinding(name: ComponentName) {
                gone.countDown()
                result.complete(CompareOutcome.Failed)
            }
        }
        current.set(result)
        if (!context.bindService(Intent(context, CompareService::class.java), connection, Context.BIND_AUTO_CREATE)) {
            current.set(null)
            context.unbindService(connection)
            return CompareOutcome.Failed
        }
        return try {
            result.get(MODEL_TIMEOUT_SECONDS, TimeUnit.SECONDS)
        } catch (_: TimeoutException) {
            Log.w(TAG, "compare model=$modelId timed out")
            CompareOutcome.Failed
        } finally {
            current.set(null)
            // Timed out or cancelled: end the helper now rather than when it finishes.
            val helper = pid.get()
            if (!answered.get() && helper > 0) Process.killProcess(helper)
            context.unbindService(connection)
            // Binding again before the old process is gone could reach the dying process.
            if (service.get() != null && !gone.await(EXIT_TIMEOUT_SECONDS, TimeUnit.SECONDS)) {
                Log.w(TAG, "compare helper still running")
            }
            service.set(null)
        }
    }

    private fun outcome(message: Message): CompareOutcome {
        if (message.what != MSG_MEASURED) return CompareOutcome.Failed
        val data = message.data
        return CompareOutcome.Measured(
            text = data.getString(KEY_TEXT) ?: "",
            loadMs = data.getLong(KEY_LOAD_MS),
            transcribeMs = data.getLong(KEY_TRANSCRIBE_MS),
            peakBytes = if (data.containsKey(KEY_PEAK_BYTES)) data.getLong(KEY_PEAK_BYTES) else null,
        )
    }
}

/**
 * The app's side for voices: like [ServiceModelRunner], a fresh [CompareService] process for each.
 * Replies arrive on the main looper, so [start] and closing its result belong on a worker thread.
 */
class ServiceTtsModelRunner(private val context: Context) : TtsHelper {
    override fun start(modelId: String, room: () -> Int, answer: (TtsCompareOutcome) -> Unit): AutoCloseable {
        val process = VoiceProcess(modelId, room, answer)
        if (!context.bindService(Intent(context, CompareService::class.java), process, Context.BIND_AUTO_CREATE)) {
            answer(TtsCompareOutcome.Failed)
        }
        return process
    }

    private inner class VoiceProcess(
        private val modelId: String,
        private val room: () -> Int,
        answer: (TtsCompareOutcome) -> Unit,
    ) : ServiceConnection, AutoCloseable {
        private val main = Handler(Looper.getMainLooper())
        private val answer = HelperAnswer<TtsCompareOutcome>({ main.post(it) }, TtsCompareOutcome.Failed, answer)
        private val gone = CountDownLatch(1)
        private val replies = Messenger(Handler(Looper.getMainLooper()) { message -> onReply(message); true })
        // Guarded by this object: the helper may say its pid while [close] gives up on it. 0 once it answered.
        private var pid = 0
        private var ended = false
        @Volatile private var service: IBinder? = null // held so the death link below stays alive

        override fun onServiceConnected(name: ComponentName, binder: IBinder) {
            service = binder
            try {
                binder.linkToDeath({ onGone() }, 0)
                Messenger(binder).send(Message.obtain(null, MSG_RUN_TTS).apply {
                    replyTo = replies
                    data = Bundle().apply { putString(KEY_MODEL, modelId) }
                })
            } catch (error: RemoteException) {
                Log.w(TAG, "compare send error=${error.javaClass.simpleName}")
                onGone()
            }
        }

        override fun onServiceDisconnected(name: ComponentName) = answer.died()
        override fun onBindingDied(name: ComponentName) = onGone()
        override fun onNullBinding(name: ComponentName) = onGone()

        private fun onGone() {
            gone.countDown()
            answer.died()
        }

        private fun onReply(message: Message) {
            if (message.what == MSG_STARTED) {
                synchronized(this) {
                    pid = message.arg1
                    if (ended) kill()
                }
            } else {
                synchronized(this) { pid = 0 }
                answer.replied({ spoken(message, room) }) { acknowledge(service) }
            }
        }

        /** A helper that has answered ends by itself; one that hasn't is killed. */
        override fun close() {
            synchronized(this) {
                ended = true
                kill()
            }
            context.unbindService(this)
            // Binding again before the old process is gone could reach the dying process.
            if (service != null && !gone.await(EXIT_TIMEOUT_SECONDS, TimeUnit.SECONDS)) {
                Log.w(TAG, "compare helper still running")
            }
        }

        private fun kill() {
            if (pid > 0) Process.killProcess(pid)
        }
    }

    /**
     * Copies the sample out of the shared memory, which the app could not wipe: it is read-only.
     * One larger than [room] stays there, and only its numbers count.
     */
    private fun spoken(message: Message, room: () -> Int): TtsCompareOutcome {
        if (message.what != MSG_SPOKEN) return TtsCompareOutcome.Failed
        val data = message.data
        val shared = data.getParcelable(KEY_PCM, SharedMemory::class.java) ?: return TtsCompareOutcome.Failed
        return shared.use {
            val length = data.getInt(KEY_LENGTH)
            val rate = data.getInt(KEY_SAMPLE_RATE)
            if (length !in 2..minOf(shared.size, MAX_SAMPLE_BYTES) || length % 2 != 0 || rate !in SAMPLE_RATES) {
                return TtsCompareOutcome.Failed
            }
            try {
                TtsCompareOutcome.Measured(
                    loadMs = data.getLong(KEY_LOAD_MS),
                    ttfaMs = data.getLong(KEY_TTFA_MS),
                    synthMs = data.getLong(KEY_SYNTH_MS),
                    audioMs = data.getLong(KEY_AUDIO_MS),
                    peakBytes = if (data.containsKey(KEY_PEAK_BYTES)) data.getLong(KEY_PEAK_BYTES) else null,
                    sampleRate = rate,
                    pcm16 = if (length <= room()) readOnlyCopy(shared, length) else ByteArray(0),
                )
            } catch (error: ErrnoException) {
                Log.w(TAG, "compare sample error=${error.javaClass.simpleName}")
                TtsCompareOutcome.Failed
            }
        }
    }
}

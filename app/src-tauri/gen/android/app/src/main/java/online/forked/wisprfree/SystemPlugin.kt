package online.forked.wisprfree

import android.Manifest
import android.app.Activity
import android.app.ActivityManager
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.provider.Settings
import android.util.Log
import android.view.WindowManager
import androidx.appcompat.app.AppCompatActivity
import app.tauri.PermissionState
import app.tauri.annotation.Command
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import app.tauri.plugin.PluginManager
import java.io.File
import java.io.IOException
import java.util.concurrent.Executors
import org.json.JSONObject
import online.forked.wisprfree.core.listModels
import online.forked.wisprfree.dictation.capture.AndroidPcmSource
import online.forked.wisprfree.dictation.capture.Recording
import online.forked.wisprfree.dictation.compare.AndroidSharedPcm
import online.forked.wisprfree.dictation.compare.CompareOutcome
import online.forked.wisprfree.dictation.compare.CompareRun
import online.forked.wisprfree.dictation.compare.ServiceModelRunner
import online.forked.wisprfree.dictation.compare.ServiceTtsModelRunner
import online.forked.wisprfree.dictation.compare.TtsCompareOutcome
import online.forked.wisprfree.dictation.compare.TtsCompareRun
import online.forked.wisprfree.dictation.compare.TtsCompareSlot
import online.forked.wisprfree.dictation.compare.TtsPlayback
import online.forked.wisprfree.dictation.compare.TtsSampleStore
import online.forked.wisprfree.dictation.compare.residentBytes
import online.forked.wisprfree.dictation.secrets.KeyVault
import online.forked.wisprfree.dictation.service.DictationAccessibilityService
import online.forked.wisprfree.dictation.tts.AndroidAudioFocus
import online.forked.wisprfree.dictation.tts.AndroidPcmTrack
import online.forked.wisprfree.dictation.tts.EXTRA_OPEN_TAB
import online.forked.wisprfree.dictation.tts.ServiceTtsPreviewLink
import online.forked.wisprfree.dictation.tts.TtsAudioPlayer
import online.forked.wisprfree.dictation.tts.TtsPreviewSlot
import online.forked.wisprfree.dictation.tts.TtsPreviewStart

private const val MICROPHONE = "microphone"
private const val COMPARE_TAG = "WisprCompare"
private const val STATUS_TAG = "WisprStatus"
private const val COMPARE_MAX_SECONDS = 15
private const val COMPARE_BYTES_PER_MS = 32 // 16 kHz mono PCM16

/**
 * The Android side of app/src-tauri/src/system.rs. Tauri finds the commands by method name, calls
 * them on the main thread and turns an exception into a rejected call.
 */
@TauriPlugin(permissions = [Permission(strings = [Manifest.permission.RECORD_AUDIO], alias = MICROPHONE)])
class SystemPlugin(private val firstActivity: Activity) : Plugin(firstActivity) {
  private var microphoneRequest: Invoke? = null
  private val keyVault by lazy { KeyVault(firstActivity.applicationContext) }
  // Keystore I/O and provider checks run off the main thread, serialized on one worker.
  private val keyWorker = Executors.newSingleThreadExecutor { runnable ->
    Thread(runnable, "wispr-ai-key").apply { isDaemon = true }
  }

  // Compare on your phone (#93). Touched on the main thread; the run itself on compareWorker.
  private var compareRecording: Recording? = null
  @Volatile private var compareRun: CompareRun? = null
  // The Models screen asks for the status every 3 s: warn about unreadable processes once.
  private var appRamWarned = false
  private val compareWorker = Executors.newSingleThreadExecutor { runnable ->
    Thread(runnable, "wispr-compare-run").apply { isDaemon = true }
  }

  // Comparing voices (#138): runs on compareWorker too, so the two comparisons never overlap.
  private val ttsCompare = TtsCompareSlot(isPaused = { isPaused }, wipe = ::dropSamples)
  // Kept here, because the app can be paused before the first run creates the store.
  @Volatile private var isPaused = false
  private val ttsSamplesOnUse: Lazy<TtsSampleStore> = lazy {
    val main = Handler(Looper.getMainLooper())
    TtsSampleStore(
      TtsAudioPlayer(::AndroidPcmTrack, { main.post(it) }, { Log.i(COMPARE_TAG, it) }),
      // Every loss of focus is a negative number; a short sample need not come back after it.
      AndroidAudioFocus(firstActivity.applicationContext, main) { if (it < 0) ttsSamples.silence() },
      isPaused = { isPaused },
    )
  }
  private val ttsSamples: TtsSampleStore by ttsSamplesOnUse

  // Hearing a speaker before choosing it (#144); the sound is made in the :tts process.
  private val ttsPreview = TtsPreviewSlot(ServiceTtsPreviewLink(firstActivity.applicationContext)) { isPaused }

  // Android may recreate the activity; the plugin lives as long as the process.
  private val activity: Activity get() = PluginManager.activity ?: firstActivity

  @Command
  fun systemStatus(invoke: Invoke) = resolveStatus(invoke)

  @Command
  fun requestMicrophone(invoke: Invoke) {
    // Tauri only answers the latest request, so an earlier one would wait forever.
    microphoneRequest?.reject("a newer microphone request replaced this one")
    microphoneRequest = invoke
    requestPermissionForAlias(MICROPHONE, invoke, "microphoneAnswered")
  }

  @PermissionCallback
  fun microphoneAnswered(invoke: Invoke) {
    microphoneRequest = null
    resolveStatus(invoke)
  }

  @Command
  fun openSettings(invoke: Invoke) {
    val intent = when (val target = invoke.getArgs().getString("target")) {
      "accessibility" -> Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)
      "appInfo" -> Intent(
        Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
        Uri.fromParts("package", activity.packageName, null)
      )
      "battery" -> Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)
      "modelSearch" -> Intent(
        Intent.ACTION_VIEW,
        Uri.parse("https://huggingface.co/models?other=sherpa-onnx&pipeline_tag=automatic-speech-recognition")
      )
      // Most text-to-speech repos tagged sherpa-onnx hold engines we don't run; these hold one we do.
      "voiceSearch" -> Intent(
        Intent.ACTION_VIEW,
        Uri.parse("https://huggingface.co/models?search=sherpa-onnx-supertonic")
      )
      else -> return invoke.reject("unknown settings target: $target")
    }
    // Throws when the phone has no such screen.
    activity.startActivity(intent)
    invoke.resolve()
  }

  /** The app was open already; [takeOpenTab] reads the intent. */
  override fun onNewIntent(intent: Intent) {
    activity.intent = intent
  }

  /** Answers once per launch, so that a later check doesn't open the tab again. */
  @Command
  fun takeOpenTab(invoke: Invoke) {
    val intent = activity.intent
    val fromHistory = intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
    val tab = openTab(intent.getStringExtra(EXTRA_OPEN_TAB), fromHistory)
    intent.removeExtra(EXTRA_OPEN_TAB)
    invoke.resolve(JSObject().put("tab", tab ?: JSONObject.NULL))
  }

  @Command
  fun keepScreenOn(invoke: Invoke) {
    val on = invoke.getArgs().getBoolean("on")
    val target = activity
    target.runOnUiThread {
      if (on) target.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
      else target.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
      invoke.resolve()
    }
  }

  @Command
  fun saveKey(invoke: Invoke) {
    val key = invoke.getArgs().getString("key").trim()
    if (key.isEmpty()) {
      invoke.reject("API key is empty")
      return
    }
    keyWorker.execute {
      try {
        keyVault.save(key)
        invoke.resolve()
      } catch (_: IllegalArgumentException) {
        invoke.reject("API key is invalid or too long")
      } catch (_: Exception) {
        invoke.reject("could not save the API key")
      }
    }
  }

  @Command
  fun hasKey(invoke: Invoke) {
    keyWorker.execute {
      try {
        invoke.resolve(JSObject().put("hasKey", keyVault.has()))
      } catch (_: Exception) {
        invoke.reject("could not check the saved API key")
      }
    }
  }

  @Command
  fun clearKey(invoke: Invoke) {
    keyWorker.execute {
      try {
        keyVault.clear()
        invoke.resolve()
      } catch (_: Exception) {
        invoke.reject("could not remove the saved API key")
      }
    }
  }

  @Command
  fun testKey(invoke: Invoke) {
    val provider = parseAiProvider(invoke.getArgs().getString("provider"))
    if (provider == null) {
      invoke.reject("unknown AI provider")
      return
    }
    keyWorker.execute {
      val outcome = runKeyTest(provider, keyVault::load, ::listModels)
      val response = JSObject()
      when (outcome) {
        is KeyTestOutcome.Ok -> {
          response.put("ok", true)
          response.put("models", JSArray(outcome.models))
        }
        is KeyTestOutcome.Error -> {
          response.put("ok", false)
          response.put("error", outcome.error)
          outcome.status?.let { response.put("status", it) }
        }
      }
      invoke.resolve(response)
    }
  }

  /** Starts recording one sentence, at most 15 s, kept in memory. */
  @Command
  fun compareRecord(invoke: Invoke) {
    if (getPermissionState(MICROPHONE) != PermissionState.GRANTED) {
      invoke.reject("the microphone is not allowed")
      return
    }
    if (compareRun != null) {
      invoke.reject("a comparison is running")
      return
    }
    compareRecording?.stop(keepAudio = false)
    compareRecording = Recording(
      sessionId = 0,
      sourceFactory = ::AndroidPcmSource,
      listener = object : Recording.Listener {
        override fun onLevel(sessionId: Long, level: Float) = Unit
        override fun onCapReached(sessionId: Long) = Unit // the audio stays until compareRun
        override fun onFailed(sessionId: Long) = Unit // compareRun then finds no audio
      },
      log = { Log.i(COMPARE_TAG, it) },
      maxSeconds = COMPARE_MAX_SECONDS,
    ).also { it.start() }
    invoke.resolve()
  }

  /** Stops the recording and runs it through each model in [ids], one helper process each. */
  @Command
  fun compareRun(invoke: Invoke) {
    val recording = compareRecording
    if (recording == null) {
      invoke.reject("nothing was recorded")
      return
    }
    compareRecording = null
    recording.stop(keepAudio = true)
    val ids = invoke.getArgs().getJSONArray("ids")
    val models = (0 until ids.length()).map { ids.getString(it) }
    val runner = ServiceModelRunner(activity.applicationContext)
    val run = CompareRun(
      runModel = runner,
      share = ::AndroidSharedPcm,
      log = { Log.i(COMPARE_TAG, it) },
      onCancel = runner::cancel,
    )
    compareRun = run
    compareWorker.execute {
      try {
        val audio = recording.awaitAudio(2_000)
        if (audio == null || audio.isEmpty()) {
          invoke.reject("nothing was recorded")
          return@execute
        }
        val audioMs = audio.size / COMPARE_BYTES_PER_MS
        val rows = JSArray()
        for (row in run.run(audio, models)) rows.put(compareRow(row.modelId, row.outcome))
        invoke.resolve(JSObject().put("audioMs", audioMs).put("rows", rows))
      } catch (error: Exception) {
        Log.w(COMPARE_TAG, "compare error=${error.javaClass.simpleName}")
        invoke.reject("the comparison failed")
      } finally {
        compareRun = null
      }
    }
  }

  /** Drops an unfinished recording, or stops a running comparison before its next model. */
  @Command
  fun compareCancel(invoke: Invoke) {
    compareRecording?.stop(keepAudio = false)
    compareRecording = null
    compareRun?.cancel()
    invoke.resolve()
  }

  /**
   * Speaks the fixed sample with each voice in [ids]; the samples stay here, in memory. Skips them
   * all when a cancel, a wipe or a newer run got here first, or the app is paused.
   */
  @Command
  fun ttsCompareRun(invoke: Invoke) {
    val ids = invoke.getArgs().getJSONArray("ids")
    val models = (0 until ids.length()).map { ids.getString(it) }
    var samples = 0L // the store's number for this run
    // Ends one left behind by a closed screen; this one then waits for it on the worker.
    val run = ttsCompare.start(invoke.getArgs().getLong("seq")) {
      samples = ttsSamples.begin()
      val mine = samples
      TtsCompareRun(
        helper = ServiceTtsModelRunner(activity.applicationContext),
        canRetainSample = { ttsSamples.wants(mine) },
        retainSample = { id, sample -> ttsSamples.keep(mine, id, sample) },
        log = { Log.i(COMPARE_TAG, it) },
      )
    }
    if (run == null) {
      val rows = JSArray()
      for (id in models) rows.put(ttsCompareRow(id, TtsCompareOutcome.Skipped, hasSample = false))
      invoke.resolve(JSObject().put("rows", rows))
      return
    }
    compareWorker.execute {
      try {
        val results = run.run(models)
        val playable = ttsSamples.playable(samples)
        val rows = JSArray()
        for (row in results) rows.put(ttsCompareRow(row.modelId, row.outcome, hasSample = row.modelId in playable))
        invoke.resolve(JSObject().put("rows", rows))
      } catch (error: Exception) {
        Log.w(COMPARE_TAG, "compare voices error=${error.javaClass.simpleName}")
        invoke.reject("the comparison failed")
      } finally {
        ttsCompare.finish(run)
      }
    }
  }

  /** Answers when the sample was heard or stopped, or that it is gone or a later command got here first. */
  @Command
  fun ttsComparePlay(invoke: Invoke) {
    val args = invoke.getArgs()
    val id = args.getString("id")
    val inTime = ttsCompare.play(args.getLong("seq")) {
      ttsSamples.play(id) { result ->
        if (result == TtsPlayback.FAILED) invoke.reject("the sample can't be played")
        else invoke.resolve(JSObject().put("played", result == TtsPlayback.HEARD))
      }
    }
    if (!inTime) invoke.resolve(JSObject().put("played", false))
  }

  @Command
  fun ttsCompareStop(invoke: Invoke) {
    val args = invoke.getArgs()
    val seq = args.getLong("seq")
    if (args.getBoolean("keep")) ttsCompare.silence(seq, ttsSamples::silence) else ttsCompare.wipeBefore(seq)
    invoke.resolve()
  }

  @Command
  fun ttsCompareCancel(invoke: Invoke) {
    ttsCompare.cancelBefore(invoke.getArgs().getLong("seq"))
    invoke.resolve()
  }

  /** Answers when the sound begins, or that a later command got here first. */
  @Command
  fun ttsPreviewPlay(invoke: Invoke) {
    val args = invoke.getArgs()
    val speed = args.getDouble("speed").toFloat()
    ttsPreview.play(args.getLong("seq"), args.getString("model"), args.getInt("speaker"), speed) { start ->
      if (start == TtsPreviewStart.FAILED) invoke.reject("the voice can't be played")
      else invoke.resolve(JSObject().put("started", start == TtsPreviewStart.STARTED))
    }
  }

  /** Answers when the preview was heard or stopped. */
  @Command
  fun ttsPreviewWait(invoke: Invoke) {
    ttsPreview.awaitEnd(invoke.getArgs().getLong("seq")) { ok ->
      if (ok) invoke.resolve() else invoke.reject("the voice can't be played")
    }
  }

  @Command
  fun ttsPreviewStop(invoke: Invoke) {
    ttsPreview.stop(invoke.getArgs().getLong("seq"))
    invoke.resolve()
  }

  /** The samples go when the app does. A comparison in progress goes on, but brings only numbers. */
  override fun onPause(activity: AppCompatActivity) {
    isPaused = true // first, so that a run beginning right now is either refused samples or wiped
    dropSamples()
    ttsPreview.leave()
  }

  override fun onResume(activity: AppCompatActivity) {
    isPaused = false
  }

  private fun dropSamples() {
    if (ttsSamplesOnUse.isInitialized()) ttsSamples.stop()
  }

  private fun ttsCompareRow(id: String, outcome: TtsCompareOutcome, hasSample: Boolean): JSObject {
    val row = JSObject().put("id", id)
    when (outcome) {
      is TtsCompareOutcome.Measured -> row.put("outcome", "measured")
        .put("loadMs", outcome.loadMs)
        .put("ttfaMs", outcome.ttfaMs)
        .put("synthMs", outcome.synthMs)
        .put("audioMs", outcome.audioMs)
        .put("peakBytes", outcome.peakBytes ?: JSONObject.NULL)
        .put("hasSample", hasSample)
      TtsCompareOutcome.Failed -> row.put("outcome", "failed")
      TtsCompareOutcome.Skipped -> row.put("outcome", "skipped")
    }
    return row
  }

  private fun compareRow(id: String, outcome: CompareOutcome): JSObject {
    val row = JSObject().put("id", id)
    when (outcome) {
      is CompareOutcome.Measured -> row.put("outcome", "measured")
        .put("text", outcome.text)
        .put("loadMs", outcome.loadMs)
        .put("transcribeMs", outcome.transcribeMs)
        .put("peakBytes", outcome.peakBytes ?: JSONObject.NULL)
      CompareOutcome.Failed -> row.put("outcome", "failed")
      CompareOutcome.Skipped -> row.put("outcome", "skipped")
    }
    return row
  }

  private fun resolveStatus(invoke: Invoke) {
    val status = JSObject()
    statusFields(
      accessibilityEnabled = isServiceEnabled(
        Settings.Secure.getString(activity.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES),
        activity.packageName,
        DictationAccessibilityService::class.java.name,
      ),
      microphone = microphone(),
      batteryUnrestricted = activity.getSystemService(PowerManager::class.java)
        .isIgnoringBatteryOptimizations(activity.packageName),
      manufacturer = Build.MANUFACTURER,
      androidVersion = Build.VERSION.SDK_INT,
      freeBytes = activity.dataDir.usableSpace,
      appRamBytes = appRamBytes(),
    ).forEach { (key, value) -> status.put(key, value ?: JSONObject.NULL) }
    invoke.resolve(status)
  }

  /**
   * VmRSS of the main, :dictation and (during Compare) :compare processes. Not
   * ActivityManager.getProcessMemoryInfo: since Android Q it repeats old data when called often.
   */
  private fun appRamBytes(): Long? {
    val processes = activity.getSystemService(ActivityManager::class.java).runningAppProcesses.orEmpty()
    val sizes = processes.mapNotNull { process ->
      val bytes = try {
        residentBytes(File("/proc/${process.pid}/status").readText())
      } catch (error: IOException) {
        null // gone mid-read, or hidden
      }
      if (bytes == null && !appRamWarned) {
        appRamWarned = true
        Log.w(STATUS_TAG, "could not read VmRSS of ${process.processName}")
      }
      bytes
    }
    return if (sizes.isEmpty()) null else sizes.sum()
  }

  // After each request Tauri saves in SharedPreferences whether Android would ask again, so a
  // permission we never asked for isn't mistaken for a permanently denied one.
  private fun microphone(): String = when (getPermissionState(MICROPHONE)) {
    PermissionState.GRANTED -> "granted"
    PermissionState.DENIED -> "denied"
    else -> "notAsked"
  }
}

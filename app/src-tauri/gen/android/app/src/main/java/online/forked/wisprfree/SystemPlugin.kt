package online.forked.wisprfree

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import android.view.WindowManager
import app.tauri.PermissionState
import app.tauri.annotation.Command
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import app.tauri.plugin.PluginManager
import online.forked.wisprfree.dictation.service.DictationAccessibilityService

private const val MICROPHONE = "microphone"

/**
 * The Android side of app/src-tauri/src/system.rs. Tauri finds the commands by method name, calls
 * them on the main thread and turns an exception into a rejected call.
 */
@TauriPlugin(permissions = [Permission(strings = [Manifest.permission.RECORD_AUDIO], alias = MICROPHONE)])
class SystemPlugin(private val firstActivity: Activity) : Plugin(firstActivity) {
  private var microphoneRequest: Invoke? = null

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
      else -> return invoke.reject("unknown settings target: $target")
    }
    // Throws when the phone has no such screen.
    activity.startActivity(intent)
    invoke.resolve()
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
    ).forEach { (key, value) -> status.put(key, value) }
    invoke.resolve(status)
  }

  // After each request Tauri saves in SharedPreferences whether Android would ask again, so a
  // permission we never asked for isn't mistaken for a permanently denied one.
  private fun microphone(): String = when (getPermissionState(MICROPHONE)) {
    PermissionState.GRANTED -> "granted"
    PermissionState.DENIED -> "denied"
    else -> "notAsked"
  }
}

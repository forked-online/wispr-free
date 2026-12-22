package online.forked.wisprfree

/**
 * Looks for one service in Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES: "package/class" entries
 * separated by colons, where a class inside its own package may be shortened to ".Class".
 * Plain strings instead of ComponentName, which doesn't run in JVM tests.
 */
internal fun isServiceEnabled(setting: String?, packageName: String, className: String): Boolean =
  setting.orEmpty().split(':').any { entry ->
    val entryPackage = entry.substringBefore('/')
    val entryClass = entry.substringAfter('/', "")
    val fullClass = if (entryClass.startsWith('.')) entryPackage + entryClass else entryClass
    entryPackage == packageName && fullClass == className
  }

/** The fields of SystemStatus in app/src-tauri/src/system.rs. */
internal fun statusFields(
  accessibilityEnabled: Boolean,
  microphone: String,
  batteryUnrestricted: Boolean,
  manufacturer: String,
  androidVersion: Int,
  freeBytes: Long,
  /** VmRSS summed over the app's processes; null when none could be read. */
  appRamBytes: Long?,
): Map<String, Any?> = mapOf(
  "platform" to "android",
  "accessibilityEnabled" to accessibilityEnabled,
  "microphone" to microphone,
  "batteryUnrestricted" to batteryUnrestricted,
  "vendor" to manufacturer.lowercase(),
  "androidVersion" to androidVersion,
  "freeBytes" to freeBytes,
  "appRamBytes" to appRamBytes,
)

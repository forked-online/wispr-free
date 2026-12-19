package online.forked.wisprfree.dictation.service

import android.os.Build
import android.view.accessibility.AccessibilityNodeInfo

data class FieldInfo(
    val editable: Boolean,
    val focused: Boolean,
    val password: Boolean,
    val dataSensitive: Boolean,
    val packageName: String?,
    val isOwnApp: Boolean,
)

fun isEligible(field: FieldInfo, deniedPackages: Set<String> = emptySet()): Boolean =
    field.editable && field.focused && !field.password && !field.dataSensitive &&
        !field.isOwnApp && field.packageName != null && field.packageName !in deniedPackages

fun mapField(node: AccessibilityNodeInfo, ownPackageName: String): FieldInfo {
    val sensitive = Build.VERSION.SDK_INT >= 34 && node.isAccessibilityDataSensitive
    val packageName = node.packageName?.toString()
    return FieldInfo(
        editable = node.isEditable,
        focused = node.isFocused,
        password = node.isPassword,
        dataSensitive = sensitive,
        packageName = packageName,
        isOwnApp = packageName == ownPackageName,
    )
}

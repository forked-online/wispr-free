package online.forked.wispr.testbed

import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.WindowManager
import android.view.accessibility.AccessibilityNodeInfo
import android.webkit.WebView
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.text.input.PasswordVisualTransformation as InputPasswordTransformation
import androidx.compose.ui.unit.dp

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN)
        // Android 15+ draws under the system bars, where a tap would miss the first field.
        findViewById<View>(android.R.id.content).fitsSystemWindows = true
        when (intent.getStringExtra("screen") ?: "native") {
            "compose" -> showCompose()
            "web" -> showWeb()
            else -> showNative()
        }
    }

    private fun showNative() {
        val column = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            isFocusableInTouchMode = true
            setPadding(24, 24, 24, 24)
        }
        column.addView(edit("Single line", "Single-line hint", R.id.native_single, 1))
        column.addView(edit("Multi line", null, R.id.native_multiline, 5).apply { setText("Hello world, see you soon") })
        column.addView(edit("Password", "Password", R.id.native_password, 1).apply { inputType = 0x81 })
        val sensitive = edit("Sensitive", "Sensitive", R.id.native_sensitive, 1)
        if (Build.VERSION.SDK_INT >= 34) sensitive.setAccessibilityDataSensitive(View.ACCESSIBILITY_DATA_SENSITIVE_YES)
        column.addView(sensitive)
        column.addView(edit("Emoji draft", null, R.id.native_emoji, 1).apply { setText("Party 🎉🎉 tonight") })
        column.addView(HintAsTextEdit().apply { setup("Hint as text", "Message", R.id.native_hint_as_text, 1) })
        val scroll = ScrollView(this).apply { addView(column) }
        setContentView(scroll)
        scroll.clearFocus()
        column.requestFocus()
    }

    private fun edit(label: String, hint: String?, id: Int, lines: Int): EditText =
        EditText(this).apply { setup(label, hint, id, lines) }

    private fun EditText.setup(label: String, hint: String?, id: Int, lines: Int) {
        contentDescription = label
        this.hint = hint
        this.id = id
        setSingleLine(lines == 1)
        minLines = lines
        maxLines = lines
        isFocusableInTouchMode = true
    }

    /** Like Telegram's `EditTextBoldCursor`: when empty, the hint is reported as text, without the hint flag or a cursor. */
    private inner class HintAsTextEdit : EditText(this) {
        override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(info)
            if (text.isNullOrEmpty()) {
                info.text = hint
                info.isShowingHintText = false
                info.setTextSelection(-1, -1)
            }
        }
    }

    private fun showWeb() {
        val web = WebView(this)
        val html = """<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><textarea id="web_textarea" placeholder="Textarea hint"></textarea><div id="web_contenteditable" contenteditable="true"><b>Bold text</b> editor</div><input id="web_password" type="password" placeholder="Password">"""
        web.loadDataWithBaseURL("https://wispr.test/", html, "text/html", "UTF-8", null)
        setContentView(web)
    }

    @OptIn(ExperimentalComposeUiApi::class)
    private fun showCompose() {
        setContent {
            MaterialTheme {
                Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(16.dp)
                    .semantics { testTagsAsResourceId = true }) {
                    var empty by remember { mutableStateOf("") }
                    var prefilled by remember { mutableStateOf("Hello world, see you soon") }
                    var password by remember { mutableStateOf("secret") }
                    TextField(value = empty, onValueChange = { empty = it }, placeholder = { Text("Empty hint") }, modifier = Modifier.testTag("compose_empty"), label = { Text("Empty") })
                    TextField(value = prefilled, onValueChange = { prefilled = it }, modifier = Modifier.testTag("compose_prefilled"), label = { Text("Prefilled") })
                    TextField(value = password, onValueChange = { password = it }, visualTransformation = InputPasswordTransformation(), modifier = Modifier.testTag("compose_password"), label = { Text("Password") })
                }
            }
        }
    }
}

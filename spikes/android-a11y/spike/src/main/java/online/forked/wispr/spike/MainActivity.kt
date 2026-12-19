package online.forked.wispr.spike

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.provider.Settings
import android.view.ViewGroup
import android.widget.Button
import android.widget.LinearLayout
import java.io.File

class MainActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val mode = intent.getStringExtra("mode")
        if (mode != null) {
            require(mode in setOf("toast", "mic", "micfgs", "commit", "settext")) { "unsupported_mode" }
            val target = File(filesDir, "mode")
            val temporary = File.createTempFile("mode-", ".tmp", filesDir)
            try {
                temporary.writeText(mode)
                check(temporary.renameTo(target)) { "mode_file_replace_failed" }
            } finally {
                check(!temporary.exists() || temporary.delete()) { "mode_temp_cleanup_failed" }
            }
            android.util.Log.i("WisprSpike", "mode=$mode")
            finish()
            return
        }
        val layout = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setPadding(32, 32, 32, 32) }
        layout.addView(Button(this).apply {
            text = "Grant mic"
            setOnClickListener { requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), 1) }
        }, ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        layout.addView(Button(this).apply {
            text = "Open accessibility settings"
            setOnClickListener { startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)) }
        }, ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        setContentView(layout)
    }
}

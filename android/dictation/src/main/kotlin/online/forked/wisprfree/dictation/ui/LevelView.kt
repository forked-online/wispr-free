package online.forked.wisprfree.dictation.ui

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.util.AttributeSet
import android.view.View
import online.forked.wisprfree.dictation.R

/** The last second of microphone loudness as bars, newest on the right. */
class LevelView(context: Context, attributes: AttributeSet) : View(context, attributes) {
    private val levels = FloatArray(20)
    private val barWidth = 3 * resources.displayMetrics.density
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = context.getColor(R.color.recording)
        strokeWidth = barWidth
        strokeCap = Paint.Cap.ROUND
    }

    fun add(level: Float) {
        levels.copyInto(levels, destinationOffset = 0, startIndex = 1)
        levels[levels.lastIndex] = level
        invalidate()
    }

    fun clear() {
        levels.fill(0f)
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        val step = (width - barWidth) / levels.lastIndex
        val middle = height / 2f
        levels.forEachIndexed { index, level ->
            val x = barWidth / 2 + index * step
            val half = level * (middle - barWidth / 2)
            canvas.drawLine(x, middle - half, x, middle + half + 0.1f, paint) // never empty: silence is a dot
        }
    }
}

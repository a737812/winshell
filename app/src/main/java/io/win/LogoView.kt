package io.win

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.view.View

/**
 * 引导页顶部 LOGO：四格窗口图标 + 渐变 WinShell 字标。
 * 纯 Canvas 绘制，零外部资源。
 */
class LogoView(context: Context) : View(context) {

    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
    }
    private val subPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#8FA9BC")
        textSize = 12f * resources.displayMetrics.scaledDensity
        letterSpacing = 0.18f
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val w = width.toFloat()
        val h = height.toFloat()
        val cx = w / 2f
        val density = resources.displayMetrics.density

        // 四格窗口图标
        val box = 40f * density
        val gap = 4f * density
        val left = cx - box
        val top = 6f * density
        val colors = intArrayOf(
            Color.parseColor("#40E0C8"), Color.parseColor("#3BA7F0"),
            Color.parseColor("#6C7CF5"), Color.parseColor("#9A8CBA")
        )
        val cell = (box - gap) / 2f
        var idx = 0
        for (r in 0..1) {
            for (c in 0..1) {
                paint.color = colors[idx++]
                val x0 = cx - box + c * (cell + gap)
                val y0 = top + r * (cell + gap)
                canvas.drawRoundRect(RectF(x0, y0, x0 + cell, y0 + cell), 5f * density, 5f * density, paint)
            }
        }

        // 字标 WinShell
        val ty = top + box + 34f * density
        textPaint.textSize = 34f * resources.displayMetrics.scaledDensity
        val tw = textPaint.measureText("WinShell")
        textPaint.shader = LinearGradient(
            cx - tw / 2f, 0f, cx + tw / 2f, 0f,
            intArrayOf(
                Color.parseColor("#40E0C8"),
                Color.parseColor("#5BC8F5"),
                Color.parseColor("#8F9BFF")
            ),
            null, Shader.TileMode.CLAMP
        )
        canvas.drawText("WinShell", cx - tw / 2f, ty, textPaint)

        val sub = "WINDOWS ON ANDROID · OFFLINE · BUILT-IN"
        val sw = subPaint.measureText(sub)
        canvas.drawText(sub, cx - sw / 2f, ty + 20f * density, subPaint)
        // h 参数仅用于布局高度占位
        if (h < 0f) paint.color = Color.TRANSPARENT
    }
}

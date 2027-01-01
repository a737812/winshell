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
        color = Color.parseColor("#E6F1F7")
    }
    private val subPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#8FA9BC")
        textSize = 12f * resources.displayMetrics.scaledDensity
        letterSpacing = 0.12f
    }
    private val teal = Color.parseColor("#40E0C8")

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val cx = width / 2f
        val density = resources.displayMetrics.density

        // 单色窗口图标（青色描边 + 两个实心窗格），克制干净
        val box = 34f * density
        val top = 10f * density
        val gap = 4f * density
        val cell = (box - gap) / 2f
        paint.style = Paint.Style.FILL
        // 左上、右下两格实心，右上、左下描边，形成经典窗口标识
        paint.color = teal
        canvas.drawRoundRect(RectF(cx - box, top, cx - box + cell, top + cell), 4f * density, 4f * density, paint)
        canvas.drawRoundRect(RectF(cx - box + cell + gap, top + cell + gap, cx + box, top + box * 2), 4f * density, 4f * density, paint)
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 2.2f * density
        paint.color = Color.parseColor("#3C6B7A")
        canvas.drawRoundRect(RectF(cx - box + cell + gap, top, cx + box, top + cell), 4f * density, 4f * density, paint)
        canvas.drawRoundRect(RectF(cx - box, top + cell + gap, cx - box + cell, top + box * 2), 4f * density, 4f * density, paint)

        // 字标 WinShell（纯白，无渐变）
        textPaint.textSize = 32f * resources.displayMetrics.scaledDensity
        val tw = textPaint.measureText("WinShell")
        val ty = top + box * 2 + 34f * density
        canvas.drawText("WinShell", cx - tw / 2f, ty, textPaint)

        val sub = "WINDOWS ON ANDROID"
        val sw = subPaint.measureText(sub)
        canvas.drawText(sub, cx - sw / 2f, ty + 18f * density, subPaint)
    }
}

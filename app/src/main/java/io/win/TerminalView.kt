package io.win

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import android.os.Bundle
import android.os.Handler
import android.text.InputType
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.View
import android.view.inputmethod.CompletionInfo
import android.view.inputmethod.CorrectionInfo
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.ExtractedText
import android.view.inputmethod.ExtractedTextRequest
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputContentInfo
import android.view.inputmethod.InputMethodManager
import kotlin.math.abs

/**
 * 终端视图 v2：
 *  - 行模型：每条 Line 由 Span 组成（带颜色），支持 \r 覆盖写、\b、\t、\n
 *  - ANSI：SGR 16 色、清屏 CSI 2J、清行 CSI K、OSC 标题忽略
 *  - 自动换行（按等宽字符数切块）
 *  - 触摸拖动滚动历史；点击弹键盘
 *  - 输入通过 InputSink 交给上层做行编辑
 */
class TerminalView(context: Context) : View(context) {

    interface InputSink {
        fun onText(s: String)
        fun onBackspace()
        fun onEnter()
        fun onTab()
        fun onEscape()
        fun onArrow(keyCode: Int)
        fun onCtrl(key: Char)
    }

    var sink: InputSink? = null

    /** OSC 0/2 设置窗口标题时回调 */
    var onTitle: ((String) -> Unit)? = null

    /** 长按终端时回调（用于弹出复制/粘贴/字号菜单） */
    var onLongPress: (() -> Unit)? = null

    /** 导出当前屏幕 + 回滚区的纯文本 */
    fun allText(): String {
        val sb = StringBuilder()
        for (l in completed) {
            for (sp in l.spans) sb.append(sp.sb)
            sb.append('\n')
        }
        for (sp in cur.spans) sb.append(sp.sb)
        return sb.toString()
    }

    /** 清屏（相当于 cls） */
    fun clearAll() {
        completed.clear()
        cur.clear()
        scrollOffset = 0
        invalidate()
    }

    private val longPressRunnable = Runnable {
        if (!dragging && !scaleDetector.isInProgress) {
            onLongPress?.invoke()
        }
    }

    /** 捏合缩放改变字号时回调（参数为 sp） */
    var onFontChanged: ((Float) -> Unit)? = null

    /** 当前终端字号（sp） */
    var fontSp: Float = 14f
        private set

    private var gestureBaseSp = 14f
    private var scaleAcc = 1f
    private val scaleDetector = ScaleGestureDetector(context,
        object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
            override fun onScaleBegin(detector: ScaleGestureDetector): Boolean {
                gestureBaseSp = fontSp
                scaleAcc = 1f
                return true
            }
            override fun onScale(detector: ScaleGestureDetector): Boolean {
                scaleAcc *= detector.scaleFactor
                // 连续缩放但限频：每次变化 ≥0.02 才刷新
                val want = (gestureBaseSp * scaleAcc)
                if (kotlin.math.abs(want - fontSp) >= 0.05f) setFontSp(want, true)
                return true
            }
        })

    /** 设置字号（sp），自动重算字符宽/行高/行列数并重绘 */
    fun setFontSp(sp: Float, fromUser: Boolean = false) {
        val clamped = maxOf(8f, minOf(32f, sp))
        if (clamped == fontSp && fromUser) return
        fontSp = clamped
        textPaint.textSize = clamped * resources.displayMetrics.scaledDensity
        var w = textPaint.measureText("M")
        if (w <= 0f) w = clamped * 0.6f
        charW = w
        val fm = textPaint.fontMetrics
        lineH = fm.descent - fm.ascent + fm.leading
        if (lineH <= 0f) lineH = textPaint.textSize
        if (width > 0 && height > 0) {
            cols = maxOf(1, (width / charW).toInt())
            rows = maxOf(1, (height / lineH).toInt())
        }
        if (fromUser) onFontChanged?.invoke(fontSp)
        invalidate()
    }

    private class Span(val sb: StringBuilder, var color: Int)

    private class Line {
        val spans = ArrayList<Span>()
        var len = 0
        var col = 0

        fun truncate(n: Int) {
            if (n >= len) return
            var acc = 0
            val it = spans.iterator()
            while (it.hasNext()) {
                val sp = it.next()
                val l = sp.sb.length
                if (acc + l <= n) {
                    acc += l
                    continue
                }
                if (acc < n) {
                    sp.sb.setLength(n - acc)
                    acc = n
                } else {
                    it.remove()
                }
            }
            len = n
            if (col > n) col = n
        }

        fun put(ch: Char, color: Int) {
            if (col < len) truncate(col)
            if (spans.isNotEmpty() && spans[spans.size - 1].color == color) {
                spans[spans.size - 1].sb.append(ch)
            } else {
                val sb = StringBuilder()
                sb.append(ch)
                spans.add(Span(sb, color))
            }
            len++
            col++
        }

        fun backspace() {
            // 仅移动光标（不截断），覆盖写由 put() 里的 truncate 负责
            if (col > 0) {
                col--
            }
        }

        fun clear() {
            spans.clear()
            len = 0
            col = 0
        }
    }

    private class Block(val line: Line, val from: Int, val to: Int)

    private val completed = ArrayList<Line>()
    private var cur = Line()

    private var inEsc = false
    private var escOsc = false
    private val esc = StringBuilder()
    private val oscBuf = StringBuilder()
    private var textCursorVisible = true
    private var curColor = DEFAULT_COLOR

    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = Typeface.MONOSPACE
        textSize = 14f * resources.displayMetrics.scaledDensity
        color = DEFAULT_COLOR
    }
    private val cursorPaint = Paint().apply { color = ACCENT }
    private val bgColor = Color.BLACK

    private var charW = 0f
    private var lineH = 0f
    private var cols = 0
    private var rows = 0
    private var cursorOn = true

    private var scrollOffset = 0
    private var downY = 0f
    private var lastY = 0f
    private var dragging = false

    private val blinker = object : Runnable {
        override fun run() {
            cursorOn = !cursorOn
            invalidate()
            postDelayed(this, 500)
        }
    }

    init {
        setBackgroundColor(bgColor)
        isFocusable = true
        isFocusableInTouchMode = true
        charW = textPaint.measureText("M")
        if (charW <= 0f) charW = 8f
        val fm = textPaint.fontMetrics
        lineH = fm.descent - fm.ascent + fm.leading
        if (lineH <= 0f) lineH = textPaint.textSize
        postDelayed(blinker, 500)
    }

    override fun onDetachedFromWindow() {
        removeCallbacks(blinker)
        super.onDetachedFromWindow()
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        cols = maxOf(1, (w / charW).toInt())
        rows = maxOf(1, (h / lineH).toInt())
        invalidate()
    }

    /** 喂入进程输出（任意分片） */
    fun feed(s: String) {
        for (ch in s) {
            if (inEsc) {
                if (escOsc) {
                    if (ch == '\u0007' || ch == '\u001b') {
                        handleOsc(oscBuf.toString())
                        oscBuf.setLength(0)
                        escOsc = false
                        inEsc = false
                    } else if (oscBuf.length < 512) {
                        oscBuf.append(ch)
                    }
                    continue
                }
                if (esc.isEmpty()) {
                    when (ch) {
                        ']' -> {
                            escOsc = true
                            oscBuf.setLength(0)
                            continue
                        }
                        '[' -> {
                            esc.append('[')
                            continue
                        }
                        else -> {
                            // ESC 后跟单字符（ESC 7 / ESC = / ESC c 等）：忽略该序列
                            inEsc = false
                            continue
                        }
                    }
                }
                esc.append(ch)
                if (ch in '@'..'~') {
                    handleEsc(esc.toString())
                    esc.setLength(0)
                    inEsc = false
                }
                continue
            }
            when (ch) {
                '\u001b' -> {
                    inEsc = true
                    esc.setLength(0)
                }
                '\r' -> cur.col = 0
                '\n' -> {
                    completed.add(cur)
                    cur = Line()
                    if (completed.size > 4000) completed.subList(0, 2000).clear()
                    scrollOffset = 0
                }
                '\b' -> cur.backspace()
                '\t' -> {
                    do {
                        cur.put(' ', curColor)
                    } while (cur.col % 8 != 0)
                }
                '\u0007' -> {
                }
                else -> if (ch >= ' ') cur.put(ch, curColor)
            }
        }
        invalidate()
    }

    private fun handleEsc(seq: String) {
        if (seq.length < 2 || !seq.startsWith("[")) return
        val final = seq.last()
        val params = seq.substring(1, seq.length - 1)
        when (final) {
            'm' -> applySgr(params)
            'J' -> if (params == "2" || params == "3") {
                completed.clear()
                cur = Line()
                scrollOffset = 0
            }
            'K' -> when (params) {
                "", "0" -> cur.truncate(cur.col)
                "1" -> {
                    val keep = cur.col
                    cur.clear()
                    for (i in 0 until keep) cur.put(' ', curColor)
                }
                "2" -> cur.clear()
                else -> {
                }
            }
            'D' -> {
                val n = (params.toIntOrNull() ?: 1).coerceIn(0, 500)
                repeat(n) { if (cur.col > 0) cur.col -= 1 }
            }
            'C' -> {
                val n = (params.toIntOrNull() ?: 1).coerceIn(0, 500)
                cur.col = minOf(cur.len, cur.col + n)
            }
            'G' -> {
                val c = ((params.toIntOrNull() ?: 1) - 1).coerceAtLeast(0)
                while (cur.col > c) cur.col -= 1
                while (cur.col < c) cur.put(' ', curColor)
            }
            'H', 'f' -> {
                // 光标置位：清空当前行从头开始（行模型下近似）
                cur.clear()
            }
            'h', 'l' -> {
                if (params.contains("25")) textCursorVisible = (final == 'h')
            }
            else -> {
            }
        }
    }

    private fun handleOsc(s: String) {
        val idx = s.indexOf(';')
        if (idx <= 0) return
        val code = s.substring(0, idx)
        val body = s.substring(idx + 1)
        if (code == "0" || code == "2") {
            onTitle?.invoke(body)
        }
    }

    private fun clamp255(v: Int): Int = if (v < 0) 0 else if (v > 255) 255 else v

    private fun xterm256(n: Int): Int {
        val v = clamp255(n)
        if (v < 16) return PALETTE[v]
        if (v >= 232) {
            val g = 8 + (v - 232) * 10
            return Color.rgb(g, g, g)
        }
        val idx = v - 16
        val r = idx / 36
        val g = (idx / 6) % 6
        val b = idx % 6
        val lv = intArrayOf(0, 95, 135, 175, 215, 255)
        return Color.rgb(lv[r], lv[g], lv[b])
    }

    private fun applySgr(params: String) {
        if (params.isEmpty()) {
            curColor = DEFAULT_COLOR
            return
        }
        val f = ArrayList<Int>()
        for (p in params.split(';')) f.add(p.toIntOrNull() ?: -1)
        var i = 0
        while (i < f.size) {
            val n = f[i]
            when {
                n == 0 || n == -1 -> curColor = DEFAULT_COLOR
                n in 30..37 -> curColor = PALETTE[n - 30]
                n in 90..97 -> curColor = PALETTE[n - 90 + 8]
                n == 39 -> curColor = DEFAULT_COLOR
                n == 38 && i + 1 < f.size && f[i + 1] == 5 && i + 2 < f.size -> {
                    curColor = xterm256(f[i + 2])
                    i += 2
                }
                n == 38 && i + 1 < f.size && f[i + 1] == 2 && i + 4 < f.size -> {
                    curColor = Color.rgb(clamp255(f[i + 2]), clamp255(f[i + 3]), clamp255(f[i + 4]))
                    i += 4
                }
                n == 48 && i + 1 < f.size && f[i + 1] == 5 && i + 2 < f.size -> {
                    i += 2
                }
                n == 48 && i + 1 < f.size && f[i + 1] == 2 && i + 4 < f.size -> {
                    i += 4
                }
                else -> {
                }
            }
            i++
        }
    }

    private fun blocksReversed(out: ArrayList<Block>, line: Line) {
        if (cols <= 0) return
        if (line.len == 0) {
            out.add(Block(line, 0, 0))
            return
        }
        var end = line.len
        if (end % cols == 0) out.add(Block(line, end, end))
        while (end > 0) {
            val from = if (end > cols) end - cols else 0
            out.add(Block(line, from, end))
            end = from
        }
    }

    private fun drawRange(canvas: Canvas, b: Block, y: Float) {
        var pos = 0
        for (sp in b.line.spans) {
            val l = sp.sb.length
            val sStart = pos
            val sEnd = pos + l
            pos = sEnd
            if (sEnd <= b.from || sStart >= b.to) continue
            val a = maxOf(sStart, b.from)
            val z = minOf(sEnd, b.to)
            textPaint.color = sp.color
            canvas.drawText(sp.sb, a - sStart, z - sStart, (a - b.from) * charW, y, textPaint)
        }
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        canvas.drawColor(bgColor)
        if (rows <= 0 || cols <= 0) return

        val blocks = ArrayList<Block>()
        blocksReversed(blocks, cur)
        var idx = completed.size - 1
        while (idx >= 0 && blocks.size < rows + scrollOffset) {
            blocksReversed(blocks, completed[idx])
            idx--
        }
        val maxOffset = maxOf(0, blocks.size - rows)
        if (scrollOffset > maxOffset) scrollOffset = maxOffset

        val n = minOf(rows, blocks.size - scrollOffset)
        val fm = textPaint.fontMetrics
        var y = -fm.ascent
        for (k in 0 until n) {
            drawRange(canvas, blocks[n - 1 - k + scrollOffset], y)
            y += lineH
        }

        if (textCursorVisible && cursorOn && scrollOffset == 0 && n > 0 && blocks[0].line === cur) {
            val b = blocks[0]
            val cx = (cur.col - b.from) * charW
            val cy = -fm.ascent + (n - 1) * lineH
            canvas.drawRect(cx, cy + fm.ascent, cx + charW, cy + fm.descent, cursorPaint)
        }
    }

    private fun showIme() {
        val imm = context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
        imm?.showSoftInput(this, InputMethodManager.SHOW_IMPLICIT)
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        scaleDetector.onTouchEvent(event)
        if (event.pointerCount > 1 || scaleDetector.isInProgress) {
            // 双指捏合缩放：不触发滚动/键盘/长按
            removeCallbacks(longPressRunnable)
            dragging = true
            downY = event.y
            lastY = event.y
            if (event.actionMasked == MotionEvent.ACTION_UP || event.actionMasked == MotionEvent.ACTION_POINTER_UP) {
                dragging = false
            }
            return true
        }
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downY = event.y
                lastY = event.y
                dragging = false
                removeCallbacks(longPressRunnable)
                postDelayed(longPressRunnable, 550)
            }
            MotionEvent.ACTION_MOVE -> {
                if (abs(event.y - downY) > 16f) { dragging = true; removeCallbacks(longPressRunnable) }
                if (dragging) {
                    val dy = event.y - lastY
                    val step = (dy / lineH).toInt()
                    if (step != 0) {
                        scrollOffset = maxOf(0, scrollOffset + step)
                        lastY += step * lineH
                        invalidate()
                    }
                }
            }
            MotionEvent.ACTION_UP -> {
                removeCallbacks(longPressRunnable)
                if (!dragging) {
                    requestFocus()
                    showIme()
                    val im = context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
                    im?.restartInput(this)
                }
            }
        }
        return true
    }

    override fun onCheckIsTextEditor(): Boolean = true

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection {
        outAttrs.inputType = InputType.TYPE_CLASS_TEXT or
            InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS or
            InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
        outAttrs.imeOptions = EditorInfo.IME_ACTION_NONE or EditorInfo.IME_FLAG_NO_ENTER_ACTION
        return TermInputConnection()
    }

    private inner class TermInputConnection : InputConnection {
        override fun getTextBeforeCursor(n: Int, flags: Int): CharSequence = ""
        override fun getTextAfterCursor(n: Int, flags: Int): CharSequence = ""
        override fun getSelectedText(flags: Int): CharSequence? = null
        override fun getCursorCapsMode(reqModes: Int): Int = 0
        override fun getExtractedText(request: ExtractedTextRequest?, flags: Int): ExtractedText? = null

        override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
            repeat(maxOf(0, beforeLength)) { sink?.onBackspace() }
            return true
        }

        override fun deleteSurroundingTextInCodePoints(beforeLength: Int, afterLength: Int): Boolean =
            deleteSurroundingText(beforeLength, afterLength)

        override fun setComposingText(text: CharSequence?, newCursorPosition: Int): Boolean = true
        override fun setComposingRegion(start: Int, end: Int): Boolean = true
        override fun finishComposingText(): Boolean = true

        override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
            if (text != null) sink?.onText(text.toString())
            return true
        }

        override fun commitCompletion(text: CompletionInfo?): Boolean = false
        override fun commitCorrection(correctionInfo: CorrectionInfo?): Boolean = false
        override fun setSelection(start: Int, end: Int): Boolean = true
        override fun performEditorAction(editorAction: Int): Boolean {
            sink?.onEnter()
            return true
        }
        override fun performContextMenuAction(id: Int): Boolean = true
        override fun beginBatchEdit(): Boolean = true
        override fun endBatchEdit(): Boolean = true

        override fun sendKeyEvent(event: KeyEvent?): Boolean {
            if (event == null) return true
            if (event.action != KeyEvent.ACTION_DOWN) return true
            when (event.keyCode) {
                KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> sink?.onEnter()
                KeyEvent.KEYCODE_DEL -> sink?.onBackspace()
                KeyEvent.KEYCODE_TAB -> sink?.onTab()
                KeyEvent.KEYCODE_DPAD_UP -> sink?.onArrow(KeyEvent.KEYCODE_DPAD_UP)
                KeyEvent.KEYCODE_DPAD_DOWN -> sink?.onArrow(KeyEvent.KEYCODE_DPAD_DOWN)
                KeyEvent.KEYCODE_DPAD_RIGHT -> sink?.onArrow(KeyEvent.KEYCODE_DPAD_RIGHT)
                KeyEvent.KEYCODE_DPAD_LEFT -> sink?.onArrow(KeyEvent.KEYCODE_DPAD_LEFT)
                KeyEvent.KEYCODE_ESCAPE -> sink?.onEscape()
                else -> {
                    val c = event.unicodeChar
                    if (c != 0) sink?.onText(String(Character.toChars(c)))
                }
            }
            return true
        }

        override fun clearMetaKeyStates(states: Int): Boolean = true
        override fun reportFullscreenMode(enabled: Boolean): Boolean = true
        override fun performPrivateCommand(action: String?, data: Bundle?): Boolean = false
        override fun requestCursorUpdates(cursorUpdateMode: Int): Boolean = false
        override fun getHandler(): Handler? = null
        override fun closeConnection() {
        }
        override fun commitContent(inputContentInfo: InputContentInfo, flags: Int, opts: Bundle?): Boolean = false
    }

    companion object {
        private val DEFAULT_COLOR = Color.parseColor("#DCE9FF")
        private val ACCENT = Color.parseColor("#4DD6FF")
        private val PALETTE = intArrayOf(
            0xFFCCCCCC.toInt(), 0xFFE74856.toInt(), 0xFF16C60C.toInt(), 0xFFF9F1A5.toInt(),
            0xFF3B78FF.toInt(), 0xFFB4009E.toInt(), 0xFF61D6D6.toInt(), 0xFFF2F2F2.toInt(),
            0xFF686868.toInt(), 0xFFFF6E6E.toInt(), 0xFF5CFF5C.toInt(), 0xFFFFFF6E.toInt(),
            0xFF6EA8FF.toInt(), 0xFFFF6EFF.toInt(), 0xFF8DFFFF.toInt(), 0xFFFFFFFF.toInt()
        )
    }
}

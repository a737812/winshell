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
import android.view.View
import android.view.inputmethod.CompletionInfo
import android.view.inputmethod.CorrectionInfo
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.ExtractedText
import android.view.inputmethod.ExtractedTextRequest
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputContentInfo
import android.view.inputmethod.InputMethodManager

/**
 * M0 终端视图：行缓冲 + 基础 ANSI 处理（清屏/清行/OSC 标题忽略），
 * 输入走 InputConnection（IME 文本直接送给进程）。
 * 颜色/滚动等 M5 之前逐步补齐。
 */
class TerminalView(context: Context) : View(context) {

    var onInput: ((String) -> Unit)? = null

    private val completed = ArrayList<String>()
    private val cur = StringBuilder()

    private var inEsc = false
    private var escOsc = false
    private val esc = StringBuilder()

    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = Typeface.MONOSPACE
        textSize = 14f * resources.displayMetrics.scaledDensity
        color = Color.parseColor("#DCE9FF")
    }
    private val cursorPaint = Paint().apply { color = Color.parseColor("#4DD6FF") }
    private val bgColor = Color.parseColor("#0B1424")

    private var charW = 0f
    private var lineH = 0f
    private var rows = 0
    private var cursorOn = true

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
        val fm = textPaint.fontMetrics
        lineH = fm.descent - fm.ascent + fm.leading
        postDelayed(blinker, 500)
    }

    override fun onDetachedFromWindow() {
        removeCallbacks(blinker)
        super.onDetachedFromWindow()
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        rows = maxOf(1, (h / lineH).toInt())
    }

    /** 喂入进程输出（可为任意分片） */
    fun feed(s: String) {
        for (ch in s) {
            if (inEsc) {
                if (escOsc) {
                    if (ch == '\u0007' || ch == '\u001b') {
                        escOsc = false
                        inEsc = false
                        esc.setLength(0)
                    }
                    continue
                }
                if (ch == ']') {
                    escOsc = true
                    continue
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
                '\r' -> cur.setLength(0)
                '\n' -> {
                    completed.add(cur.toString())
                    cur.setLength(0)
                    if (completed.size > 4000) {
                        completed.subList(0, 2000).clear()
                    }
                }
                '\b' -> if (cur.isNotEmpty()) cur.setLength(cur.length - 1)
                '\t' -> {
                    do {
                        cur.append(' ')
                    } while (cur.length % 8 != 0)
                }
                '\u0007' -> {
                }
                else -> if (ch >= ' ') cur.append(ch)
            }
        }
        invalidate()
    }

    private fun handleEsc(seq: String) {
        if (!seq.startsWith("[")) return
        val final = seq.last()
        val params = seq.substring(1, seq.length - 1)
        when (final) {
            'J' -> if (params == "2" || params == "3") {
                completed.clear()
                cur.setLength(0)
            }
            'K' -> {
            }
            else -> {
            }
        }
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        canvas.drawColor(bgColor)
        if (rows <= 0) return
        val fm = textPaint.fontMetrics
        val maxBody = rows - 1
        val start = maxOf(0, completed.size - maxBody)
        var y = -fm.ascent
        for (i in start until completed.size) {
            canvas.drawText(completed[i], 0f, y, textPaint)
            y += lineH
        }
        canvas.drawText(cur.toString(), 0f, y, textPaint)
        if (cursorOn) {
            val x = cur.length * charW
            canvas.drawRect(x, y + fm.ascent, x + charW, y + fm.descent, cursorPaint)
        }
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (event.action == MotionEvent.ACTION_UP) {
            requestFocus()
            val imm = context.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
            imm.showSoftInput(this, InputMethodManager.SHOW_IMPLICIT)
        }
        return true
    }

    override fun onCheckIsTextEditor(): Boolean = true

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection {
        outAttrs.inputType =
            InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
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
            if (beforeLength > 0) {
                val sb = StringBuilder()
                repeat(beforeLength) { sb.append('\u007f') }
                onInput?.invoke(sb.toString())
            }
            return true
        }
        override fun deleteSurroundingTextInCodePoints(beforeLength: Int, afterLength: Int): Boolean =
            deleteSurroundingText(beforeLength, afterLength)
        override fun setComposingText(text: CharSequence?, newCursorPosition: Int): Boolean {
            if (text != null && text.isNotEmpty()) onInput?.invoke(text.toString())
            return true
        }
        override fun setComposingRegion(start: Int, end: Int): Boolean = true
        override fun finishComposingText(): Boolean = true
        override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
            if (text != null) onInput?.invoke(text.toString())
            return true
        }
        override fun commitCompletion(text: CompletionInfo?): Boolean = false
        override fun commitCorrection(correctionInfo: CorrectionInfo?): Boolean = false
        override fun setSelection(start: Int, end: Int): Boolean = true
        override fun performEditorAction(editorAction: Int): Boolean = true
        override fun performContextMenuAction(id: Int): Boolean = true
        override fun beginBatchEdit(): Boolean = true
        override fun endBatchEdit(): Boolean = true
        override fun sendKeyEvent(event: KeyEvent?): Boolean {
            if (event == null || event.action != KeyEvent.ACTION_DOWN) return true
            when (event.keyCode) {
                KeyEvent.KEYCODE_ENTER -> onInput?.invoke("\r")
                KeyEvent.KEYCODE_DEL -> onInput?.invoke("\u007f")
                KeyEvent.KEYCODE_TAB -> onInput?.invoke("\t")
                KeyEvent.KEYCODE_DPAD_UP -> onInput?.invoke("\u001b[A")
                KeyEvent.KEYCODE_DPAD_DOWN -> onInput?.invoke("\u001b[B")
                KeyEvent.KEYCODE_DPAD_RIGHT -> onInput?.invoke("\u001b[C")
                KeyEvent.KEYCODE_DPAD_LEFT -> onInput?.invoke("\u001b[D")
                KeyEvent.KEYCODE_ESCAPE -> onInput?.invoke("\u001b")
                else -> {
                    val c = event.unicodeChar
                    if (c != 0) onInput?.invoke(String(Character.toChars(c)))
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
        override fun commitContent(inputContentInfo: InputContentInfo?, flags: Int, opts: Bundle?): Boolean = false
    }
}

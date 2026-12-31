package io.win

import android.app.Activity
import android.content.Intent
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import android.os.Bundle
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View

/**
 * 首次启动引导（设置向导）：
 *  - 上下键 + 回车 选择（同时支持触摸点按）
 *  - 询问是否安装 Wine 及必要组件；安装时实时输出完整解压日志
 *  - 结束（无论装或不装）后进入 WinShell 并打印彩色 LOGO
 *  - 完成后写入 setup_done；可通过 `wizard` 命令或启动器按钮重新打开
 */
class SetupActivity : Activity() {

    private lateinit var view: WizardView
    private var state = 0 // 0 = 菜单, 1 = 安装中, 2 = 完成
    private var selected = 0
    private val items = arrayOf(
        "安装 Wine 与必要组件（推荐 · 内置包，无需下载）",
        "跳过安装，直接使用基础 Shell",
        "退出向导（下次打开 WinShell 时再询问）"
    )
    private val log = ArrayList<String>()
    private val maxLog = 600

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        view = WizardView(this)
        setContentView(view)
        view.requestFocus()
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if (state == 0) {
            when (keyCode) {
                KeyEvent.KEYCODE_DPAD_UP -> {
                    selected = (selected + items.size - 1) % items.size
                    view.invalidate()
                    return true
                }
                KeyEvent.KEYCODE_DPAD_DOWN -> {
                    selected = (selected + 1) % items.size
                    view.invalidate()
                    return true
                }
                KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> {
                    choose(selected)
                    return true
                }
                KeyEvent.KEYCODE_BACK -> {
                    finish()
                    return true
                }
            }
        } else if (state == 2) {
            if (keyCode == KeyEvent.KEYCODE_ENTER || keyCode == KeyEvent.KEYCODE_DPAD_CENTER ||
                keyCode == KeyEvent.KEYCODE_NUMPAD_ENTER || keyCode == KeyEvent.KEYCODE_BACK
            ) {
                finishWithLogo()
                return true
            }
        }
        return super.onKeyDown(keyCode, event)
    }

    private fun choose(i: Int) {
        selected = i
        view.invalidate()
        when (i) {
            0 -> startInstall()
            1 -> {
                log.clear()
                log.add("已跳过安装，使用基础 Shell。")
                state = 2
                view.invalidate()
            }
            else -> finish()
        }
    }

    private fun startInstall() {
        state = 1
        log.clear()
        log.add("准备安装 Wine 组件...")
        view.invalidate()
        Thread({
            val prefix = Prefix(applicationContext.filesDir)
            prefix.ensure()
            val store = ComponentStore(prefix)
            store.bindAssets(applicationContext.assets)
            val sink: (String) -> Unit = { m -> runOnUiThread { appendLog(m) } }
            try {
                store.install(ComponentStore.WINE, sink)
                runOnUiThread { appendLog("\n安装完成。") }
            } catch (t: Throwable) {
                val msg = "${t.javaClass.simpleName}: ${t.message}"
                runOnUiThread { appendLog("[安装失败] $msg\n可以稍后在终端执行 component 重试。") }
            }
            runOnUiThread {
                state = 2
                view.invalidate()
            }
        }, "wizard-install").start()
    }

    private fun appendLog(m: String) {
        val clean = m.replace("\r", "")
        val parts = clean.split("\n")
        for (p in parts) {
            if (p.isEmpty()) continue
            log.add(p)
            while (log.size > maxLog) log.removeAt(0)
        }
        view.invalidate()
    }

    private fun finishWithLogo() {
        getSharedPreferences("winshell", MODE_PRIVATE).edit().putBoolean("setup_done", true).apply()
        val i = Intent(this, MainActivity::class.java)
        i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        i.putExtra("io.win.CMD", "logo")
        startActivity(i)
        finish()
    }

    // ---------------- 绘制 ----------------

    inner class WizardView(ctx: Activity) : View(ctx) {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            typeface = Typeface.MONOSPACE
            textSize = 15f * resources.displayMetrics.scaledDensity
        }
        private val bold = Paint(paint).apply { typeface = Typeface.create(Typeface.MONOSPACE, Typeface.BOLD) }
        private val bg = Color.parseColor("#07171B")
        private val accent = Color.parseColor("#40E0C8")
        private val dim = Color.parseColor("#7BA3AC")
        private val text = Color.parseColor("#DCEFF3")
        private val warn = Color.parseColor("#FFB4A2")
        private var lineH = 0f
        private var pad = 0f

        init {
            val fm = paint.fontMetrics
            lineH = fm.descent - fm.ascent + fm.leading
            pad = 16f * resources.displayMetrics.density
            setBackgroundColor(bg)
            isFocusable = true
            isFocusableInTouchMode = true
        }

        override fun onTouchEvent(event: MotionEvent?): Boolean {
            if (event == null) return true
            if (event.action == MotionEvent.ACTION_UP) {
                if (state == 0) {
                    val idx = ((event.y - itemTop) / itemH).toInt()
                    if (event.y >= itemTop && idx in items.indices) {
                        choose(idx)
                    }
                } else if (state == 2) {
                    finishWithLogo()
                }
            }
            return true
        }

        private var itemTop = 0f
        private val itemH get() = lineH * 2.4f

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            var y = pad + lineH
            paint.textSize = 19f * resources.displayMetrics.scaledDensity
            paint.color = accent
            canvas.drawText("WINSHELL 首次引导", pad, y, paint)
            y += lineH * 1.5f
            paint.textSize = 15f * resources.displayMetrics.scaledDensity
            paint.color = dim
            canvas.drawText("WinShell " + Version.NAME + " · 选择要执行的操作", pad, y, paint)
            y += lineH * 1.4f

            if (state == 0) {
                paint.color = text
                canvas.drawText("是否安装 Wine 及必要组件？", pad, y, paint)
                y += lineH * 1.3f
                itemTop = y - lineH * 0.9f
                val ih = itemH
                for (i in items.indices) {
                    val top = itemTop + i * ih
                    if (i == selected) {
                        paint.color = Color.parseColor("#123B44")
                        canvas.drawRect(pad * 0.5f, top, width - pad * 0.5f, top + ih - 6f, paint)
                    }
                    paint.color = if (i == selected) accent else text
                    val prefix = if (i == selected) "▸ " else "  "
                    canvas.drawText(prefix + items[i], pad, top + lineH * 1.5f, paint)
                }
                y = itemTop + items.size * ih + lineH * 0.8f
                paint.color = dim
                canvas.drawText("↑ ↓ 选择    ENTER / 回车 确认（也可以直接点按）", pad, y, paint)
            } else {
                // 日志区域
                paint.color = if (state == 1) accent else text
                val titleTxt = if (state == 1) "正在安装并解压 Wine（实时日志）..." else "引导完成"
                canvas.drawText(titleTxt, pad, y, paint)
                y += lineH * 1.3f
                val avail = ((height - y - pad * 2) / lineH).toInt().coerceAtLeast(3)
                val shown = if (log.size > avail) log.subList(log.size - avail, log.size) else log
                paint.textSize = 12.5f * resources.displayMetrics.scaledDensity
                for (l in shown) {
                    paint.color = if (l.startsWith("[安装失败]")) warn else text
                    val cut = if (l.length > 120) l.substring(0, 120) + "…" else l
                    canvas.drawText(cut, pad, y + lineH * 0.9f, paint)
                    y += lineH
                }
                paint.textSize = 15f * resources.displayMetrics.scaledDensity
                if (state == 2) {
                    paint.color = accent
                    canvas.drawText("按 ENTER / 点按屏幕 进入 WinShell 并显示 LOGO", pad, height - pad * 1.2f, paint)
                }
            }
        }
    }
}

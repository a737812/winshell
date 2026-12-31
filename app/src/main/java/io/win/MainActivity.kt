package io.win

import android.app.Activity
import android.content.Intent
import android.graphics.Color
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyEvent
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import java.io.File

class MainActivity : Activity() {

    private lateinit var term: TerminalView
    private lateinit var session: Session
    private lateinit var prefix: Prefix
    private lateinit var ctrlKey: TextView
    private var ctrlDown = false

    private val lineBuf = StringBuilder()
    private val history = ArrayList<String>()
    private var histIdx = -1
    private var histDraft = ""

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        prefix = Prefix(applicationContext.filesDir)
        prefix.ensure()

        // 首次启动进入引导（SetupActivity 完成后带 setup_done 回到这里）
        if (savedInstanceState == null &&
            !getSharedPreferences("winshell", MODE_PRIVATE).getBoolean("setup_done", false)
        ) {
            startActivity(Intent(this, SetupActivity::class.java))
            finish()
            return
        }

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.parseColor("#0B1424"))
        }
        term = TerminalView(this)
        root.addView(term, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        root.addView(buildKeyBar())
        setContentView(root)

        installSink()
        term.onTitle = { t -> runOnUiThread { if (t.isNotEmpty()) title = t } }
        term.feed(prefix.banner())

        session = Session(
            prefix,
            File(applicationInfo.nativeLibraryDir),
            onOutput = { out -> runOnUiThread { term.feed(out) } },
            onExit = { code -> runOnUiThread { term.feed("\r\n[会话结束 exit=$code]\r\n") } }
        )
        session.start()
        term.feed("  shell  : " + session.shellLabel + "\r\n\r\n")
        val store = ComponentStore(prefix)
        store.bindAssets(applicationContext.assets)
        startClipSync()
        if (!store.isWineInstalled()) {
            Thread({
                try {
                    store.install(ComponentStore.WINE) { m -> runOnUiThread { term.feed(m) } }
                } catch (t: Throwable) {
                    val why = buildString {
                        append(t.javaClass.simpleName)
                        if (t.message != null) append(": ").append(t.message)
                        var c = t.cause
                        while (c != null) {
                            append(" <- ").append(c.javaClass.simpleName)
                            if (c.message != null) append(": ").append(c.message)
                            c = c.cause
                        }
                    }
                    runOnUiThread { term.feed("[wine install failed: $why]\r\n") }
                }
            }, "wine-install").start()
        }
        term.requestFocus()
        handleLaunchIntent()
    }

    override fun onNewIntent(intent: android.content.Intent?) {
        super.onNewIntent(intent)
        if (intent != null) setIntent(intent)
        handleLaunchIntent()
    }

    /** component / install 命令：列出并安装组件（wine/fex/dxvk/vkd3d/turnip/xserver） */
    private fun handleComponentCmd(cmd: String) {
        val parts = cmd.trim().split(Regex("\\s+"))
        val store = ComponentStore(prefix)
        store.bindAssets(applicationContext.assets)
        val target: String
        if (parts.size >= 2 && parts[0].equals("component", true) && parts[1].equals("install", true)) {
            target = parts.getOrNull(2) ?: ""
        } else if (parts.size >= 2 && parts[0].equals("component", true)) {
            target = parts[1]
        } else if (parts.size >= 2 && parts[0].equals("install", true)) {
            target = parts[1]
        } else {
            target = ""
        }
        if (target.isEmpty() || target == "list" || target == "ls") {
            term.feed("组件列表：\r\n")
            for (c in ComponentStore.CATALOG) {
                val st = when {
                    store.isInstalled(c) -> "已安装"
                    store.hasBuiltin(c) -> "未安装（内置）"
                    else -> "未安装（下载约 ${c.approxMb} MB）"
                }
                term.feed("  " + c.key.padEnd(10) + " " + c.name + "  [" + st + "]\r\n")
            }
            term.feed("用法: component install <名称>   例如: component install fex\r\n")
            return
        }
        var comp: ComponentStore.Comp? = null
        for (c in ComponentStore.CATALOG) {
            if (c.key.equals(target, true) || c.type.equals(target, true)) comp = c
        }
        if (comp == null && !target.equals("all", true)) {
            term.feed("未知组件: $target（可用: wine fex dxvk vkd3d turnip xserver all）\r\n")
            return
        }
        val c: ComponentStore.Comp = comp ?: ComponentStore.CATALOG[0]
        val list: List<ComponentStore.Comp> = if (target.equals("all", true)) ComponentStore.CATALOG else listOf(c)
        Thread({
            for (x in list) {
                runOnUiThread { term.feed("开始安装组件: ${x.name}\r\n") }
                try {
                    store.install(x) { m -> runOnUiThread { term.feed(m) } }
                } catch (t: Throwable) {
                    runOnUiThread { term.feed("[组件安装失败] ${x.key}: ${t.javaClass.simpleName}: ${t.message}\r\n") }
                }
            }
            runOnUiThread { term.feed("全部组件处理结束。\r\n") }
        }, "component-install").start()
    }

    /** 双向剪贴板：clip 命令写 tmp/clip-uin.bin → 安卓剪贴板；安卓剪贴板 → tmp/clipboard.txt（clipboard 命令可读） */
    private fun startClipSync() {
        Thread({
            val cm = getSystemService(android.content.ClipboardManager::class.java)
            val outFile = File(prefix.tmpDir, "clip-uin.bin")
            val inFile = File(prefix.tmpDir, "clipboard.txt")
            var lastOut = -1L
            var lastIn = ""
            while (true) {
                try {
                    if (outFile.exists()) {
                        val lm = outFile.lastModified()
                        if (lm != lastOut) {
                            lastOut = lm
                            val txt = outFile.readText()
                            runOnUiThread {
                                try {
                                    cm?.setPrimaryClip(android.content.ClipData.newPlainText("winsh", txt))
                                } catch (_: Exception) {
                                }
                            }
                        }
                    }
                    val cur = try {
                        cm?.primaryClip?.getItemAt(0)?.coerceToText(this)?.toString() ?: ""
                    } catch (_: Exception) {
                        ""
                    }
                    if (cur.isNotEmpty() && cur != lastIn) {
                        lastIn = cur
                        try {
                            inFile.writeText(cur)
                        } catch (_: Exception) {
                        }
                    }
                } catch (_: Exception) {
                }
                try {
                    Thread.sleep(800)
                } catch (_: Exception) {
                }
            }
        }, "clip-sync").start()
    }

    /** 由外部启动器（io.win.ui）通过 Intent extra "io.win.CMD" 传入要执行的命令 */
    private fun handleLaunchIntent() {
        val it = intent ?: return
        if (it.getBooleanExtra("io.win.WIZARD", false)) {
            it.removeExtra("io.win.WIZARD")
            startActivity(Intent(this, SetupActivity::class.java))
            return
        }
        val cmd = it.getStringExtra("io.win.CMD")
        it.removeExtra("io.win.CMD")
        if (cmd.isNullOrBlank()) return
        term.postDelayed({
            if (!::session.isInitialized) return@postDelayed
            term.feed(cmd + "\r\n")
            session.write(cmd + "\n")
        }, 500)
    }

    private fun installSink() {
        term.sink = object : TerminalView.InputSink {
            override fun onText(s: String) {
                if (ctrlDown) {
                    ctrlDown = false
                    resetCtrlKey()
                    val c = s.firstOrNull()
                    if (c != null) {
                        ctrlKeyChar(c.lowercaseChar())
                        return
                    }
                }
                for (ch in s) {
                    if (ch == '\n' || ch == '\r') {
                        this@MainActivity.onEnter()
                    } else if (ch >= ' ') {
                        lineBuf.append(ch)
                        term.feed(ch.toString())
                    }
                }
            }

            override fun onBackspace() {
                if (lineBuf.isNotEmpty()) {
                    lineBuf.deleteCharAt(lineBuf.length - 1)
                    term.feed("\b")
                }
            }

            override fun onEnter() {
                this@MainActivity.onEnter()
            }

            override fun onTab() {
                // Tab 补全后续接 winsh 命令表
            }

            override fun onEscape() {
                clearLine()
            }

            override fun onArrow(keyCode: Int) {
                when (keyCode) {
                    KeyEvent.KEYCODE_DPAD_UP -> historyPrev()
                    KeyEvent.KEYCODE_DPAD_DOWN -> historyNext()
                }
            }

            override fun onCtrl(key: Char) {
                ctrlKeyChar(key)
            }
        }
    }

    private fun onEnter() {
        if (!::session.isInitialized) return
        val cmd = lineBuf.toString()
        lineBuf.setLength(0)
        if (cmd.isNotBlank()) {
            if (history.isEmpty() || history[history.size - 1] != cmd) {
                history.add(cmd)
                if (history.size > 300) history.removeAt(0)
            }
        }
        histIdx = -1
        val lowCmd = cmd.trim().lowercase()
        if (lowCmd == "wizard" || lowCmd == "setup") {
            term.feed("\r\n")
            startActivity(Intent(this, SetupActivity::class.java))
            return
        }
        if (lowCmd == "component" || lowCmd.startsWith("component ") || lowCmd.startsWith("install ")) {
            term.feed("\r\n")
            handleComponentCmd(cmd)
            return
        }
        term.feed("\r\n")
        session.write(cmd + "\n")
    }

    private fun clearLine() {
        lineBuf.setLength(0)
        term.feed("\r\u001b[K")
    }

    private fun replaceLine(s: String) {
        lineBuf.setLength(0)
        lineBuf.append(s)
        term.feed("\r" + s + "\u001b[K")
    }

    private fun historyPrev() {
        if (history.isEmpty()) return
        if (histIdx == -1) {
            histDraft = lineBuf.toString()
            histIdx = history.size - 1
        } else if (histIdx > 0) {
            histIdx--
        } else {
            return
        }
        replaceLine(history[histIdx])
    }

    private fun historyNext() {
        if (histIdx == -1) return
        if (histIdx < history.size - 1) {
            histIdx++
            replaceLine(history[histIdx])
        } else {
            histIdx = -1
            replaceLine(histDraft)
        }
    }

    private fun ctrlKeyChar(c: Char) {
        when (c) {
            'c' -> {
                term.feed("^C")
                clearLine()
                term.feed("\r\n")
            }
            'l' -> term.feed("\u001b[2J\u001b[H")
            else -> {
            }
        }
    }

    private fun resetCtrlKey() {
        ctrlKey.setBackgroundColor(Color.parseColor("#1B2A4A"))
    }

    private fun buildKeyBar(): LinearLayout {
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setBackgroundColor(Color.parseColor("#12203A"))
        }
        val labels = listOf("ESC", "CTRL", "TAB", "↑", "↓", "←", "→", "|", "⏎")
        for (lab in labels) {
            val tv = TextView(this).apply {
                text = lab
                setTextColor(Color.parseColor("#DCE9FF"))
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
                gravity = Gravity.CENTER
                setPadding(0, dp(10), 0, dp(10))
                setBackgroundColor(Color.parseColor("#1B2A4A"))
                setOnClickListener { onKey(lab) }
            }
            if (lab == "CTRL") ctrlKey = tv
            val lp = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            lp.setMargins(dp(1), dp(2), dp(1), dp(2))
            bar.addView(tv, lp)
        }
        return bar
    }

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density).toInt()

    private fun onKey(label: String) {
        when (label) {
            "ESC" -> term.sink?.onEscape()
            "CTRL" -> {
                ctrlDown = !ctrlDown
                ctrlKey.setBackgroundColor(
                    Color.parseColor(if (ctrlDown) "#2A4A7A" else "#1B2A4A")
                )
            }
            "TAB" -> term.sink?.onTab()
            "↑" -> term.sink?.onArrow(KeyEvent.KEYCODE_DPAD_UP)
            "↓" -> term.sink?.onArrow(KeyEvent.KEYCODE_DPAD_DOWN)
            "←" -> term.sink?.onArrow(KeyEvent.KEYCODE_DPAD_LEFT)
            "→" -> term.sink?.onArrow(KeyEvent.KEYCODE_DPAD_RIGHT)
            "|" -> term.sink?.onText("|")
            "⏎" -> term.sink?.onEnter()
        }
    }

    override fun onDestroy() {
        super.onDestroy()
        if (::session.isInitialized) session.stop()
    }
}

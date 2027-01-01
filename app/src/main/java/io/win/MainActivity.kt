package io.win

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.Settings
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
    private var fontSp = 14f

    companion object {
        private const val REQ_STORAGE = 3301
    }

    private val lineBuf = StringBuilder()
    private var cursorPos = 0
    private val history = ArrayList<String>()
    private var histIdx = -1
    private var histDraft = ""

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        try {
            onCreateSafe(savedInstanceState)
        } catch (t: Throwable) {
            WinShellApp.report(applicationContext, t)
            finish()
        }
    }

    private fun onCreateSafe(savedInstanceState: Bundle?) {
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
        val prefs = getSharedPreferences("winshell", MODE_PRIVATE)
        fontSp = prefs.getFloat("font_sp", 14f)
        term.setFontSp(fontSp)
        term.onFontChanged = { v ->
            fontSp = v
            prefs.edit().putFloat("font_sp", v).apply()
        }
        term.onTitle = { t -> runOnUiThread { if (t.isNotEmpty()) title = t } }
        term.onLongPress = { showTermMenu() }
        term.feed(prefix.banner())

        session = Session(
            prefix,
            File(applicationInfo.nativeLibraryDir),
            onOutput = { out -> runOnUiThread { term.feed(out) } },
            onExit = { code -> runOnUiThread { term.feed("\r\n[会话结束 exit=$code]\r\n") } }
        )
        session.start()
        term.feed("  shell  : " + session.shellLabel + "\r\n\r\n")
        // 不再在启动时自动安装/自动下载任何组件：只能通过引导页或 `component install` 显式安装
        startClipSync()
        if (!storageReady()) {
            term.feed("\u001b[33m[提示] 尚未授予「所有文件访问权限」，访问 /storage/emulated/0 会失败。输入 perm 授权。\u001b[0m\r\n")
        }
        term.requestFocus()
        handleLaunchIntent()
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQ_STORAGE) {
            val ok = grantResults.isNotEmpty() && grantResults.all { it == PackageManager.PERMISSION_GRANTED }
            term.feed((if (ok) "存储权限已授予\r\n" else "存储权限被拒绝，/storage/emulated/0 将不可访问；输入 perm 重新授权\r\n"))
        }
    }

    /** 长按终端弹出的快捷菜单：复制 / 粘贴 / 字号 / 清屏 / 权限 / 引导 */
    private fun showTermMenu() {
        val items = arrayOf("选择文本（框选复制）", "复制屏幕文本", "粘贴", "字号 +", "字号 -", "重置字号", "清屏", "存储权限", "重新打开引导")
        android.app.AlertDialog.Builder(this)
            .setTitle("WinShell")
            .setItems(items) { _, which ->
                when (which) {
                    0 -> showSelectTextDialog()
                    1 -> {
                        try {
                            val cm = getSystemService(android.content.ClipboardManager::class.java)
                            cm?.setPrimaryClip(android.content.ClipData.newPlainText("winsh", term.allText()))
                            term.feed("\r\n[已复制屏幕文本到剪贴板]\r\n")
                        } catch (_: Throwable) {
                        }
                    }
                    2 -> {
                        val txt = try {
                            val cm = getSystemService(android.content.ClipboardManager::class.java)
                            cm?.primaryClip?.getItemAt(0)?.coerceToText(this)?.toString() ?: ""
                        } catch (_: Throwable) {
                            ""
                        }
                        val clean = txt.replace("\r", "").replace("\n", " ")
                        if (clean.isNotEmpty()) {
                            lineBuf.append(clean)
                            term.feed(clean)
                        }
                    }
                    3 -> setZoom(fontSp + 1.5f)
                    4 -> setZoom(fontSp - 1.5f)
                    5 -> setZoom(14f)
                    6 -> term.clearAll()
                    7 -> ensureStoragePermission()
                    8 -> startActivity(Intent(this, SetupActivity::class.java))
                }
            }
            .show()
    }

    /** 框选文本对话框：可拖动光标/长按选框选取，选中后可复制 */
    private fun showSelectTextDialog() {
        val ed = android.widget.EditText(this).apply {
            setText(term.allText())
            setTextIsSelectable(true)
            isFocusable = true
            isFocusableInTouchMode = true
            typeface = android.graphics.Typeface.MONOSPACE
            textSize = 12.5f
            setPadding(24, 24, 24, 24)
            setBackgroundColor(android.graphics.Color.parseColor("#0B1424"))
            setTextColor(android.graphics.Color.parseColor("#E6F1F7"))
        }
        val scroll = android.widget.ScrollView(this).apply { addView(ed) }
        android.app.AlertDialog.Builder(this)
            .setTitle("框选复制（长按文字调出选择手柄）")
            .setView(scroll)
            .setPositiveButton("复制选中") { _, _ ->
                val sel = ed.selectionStart
                val selEnd = ed.selectionEnd
                val all = ed.text.toString()
                val txt = if (sel >= 0 && selEnd > sel) all.substring(minOf(sel, selEnd), maxOf(sel, selEnd)) else all
                try {
                    val cm = getSystemService(android.content.ClipboardManager::class.java)
                    cm?.setPrimaryClip(android.content.ClipData.newPlainText("winsh", txt))
                    term.feed("\r\n[已复制 ${txt.length} 个字符]\r\n")
                } catch (_: Throwable) {
                }
            }
            .setNegativeButton("关闭", null)
            .show()
    }

    // ---------------- 存储权限 ----------------

    private fun storageReady(): Boolean =
        if (Build.VERSION.SDK_INT >= 30) Environment.isExternalStorageManager()
        else checkSelfPermission(Manifest.permission.READ_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED

    private fun ensureStoragePermission() {
        if (Build.VERSION.SDK_INT >= 30) {
            if (!Environment.isExternalStorageManager()) {
                try {
                    startActivity(
                        Intent(
                            Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                            Uri.parse("package:$packageName")
                        )
                    )
                } catch (_: Exception) {
                    try {
                        startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
                    } catch (_: Exception) {
                    }
                }
            }
        } else {
            val need = ArrayList<String>()
            if (checkSelfPermission(Manifest.permission.READ_EXTERNAL_STORAGE) != PackageManager.PERMISSION_GRANTED)
                need.add(Manifest.permission.READ_EXTERNAL_STORAGE)
            if (Build.VERSION.SDK_INT < 29 &&
                checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) != PackageManager.PERMISSION_GRANTED
            ) need.add(Manifest.permission.WRITE_EXTERNAL_STORAGE)
            if (need.isNotEmpty()) requestPermissions(need.toTypedArray(), REQ_STORAGE)
        }
    }

    private fun storageStatusText(): String = buildString {
        append("内部存储权限: ")
        append(if (storageReady()) "已授权" else "未授权（输入 perm 授权）")
        append("  外部存储: /storage/emulated/0")
    }

    private fun handleZoomCmd(arg: String) {
        val a = arg.trim().lowercase()
        when {
            a == "" || a == "in" || a == "+" -> setZoom(fontSp + 1.5f)
            a == "out" || a == "-" -> setZoom(fontSp - 1.5f)
            a == "reset" -> setZoom(14f)
            else -> {
                val v = a.toFloatOrNull()
                if (v != null) setZoom(v) else term.feed("用法: zoom [in|out|reset|<字号sp>]\r\n")
            }
        }
    }

    private fun setZoom(v: Float) {
        val c = maxOf(8f, minOf(32f, v))
        fontSp = c
        term.setFontSp(c, true)
        getSharedPreferences("winshell", MODE_PRIVATE).edit().putFloat("font_sp", c).apply()
        term.feed("终端字号: ${"%.1f".format(c)} sp\r\n")
    }

    private fun handleShizukuCmd(arg: String) {
        val a = arg.trim()
        when {
            a.isEmpty() || a.equals("status", true) -> {
                val avail = ShizukuBridge.available()
                val ok = ShizukuBridge.hasPermission()
                term.feed("Shizuku: ${if (avail) "服务运行中" else "未运行（请先安装并启动 Shizuku）"}  " +
                    "版本=${ShizukuBridge.version()}  授权=${if (ok) "已授权" else "未授权"}\r\n")
                if (!ok) term.feed("输入 shizuku request 申请授权，或 shizuku <命令> 直接执行（如 shizuku id）\r\n")
            }
            a.equals("request", true) || a.equals("grant", true) -> {
                ShizukuBridge.request(this) { ok ->
                    runOnUiThread { term.feed(if (ok) "Shizuku 授权成功\r\n" else "Shizuku 授权失败/被拒绝 ${ShizukuBridge.lastMessage}\r\n") }
                }
            }
            else -> {
                Thread({
                    val r = ShizukuBridge.exec(listOf("/system/bin/sh", "-c", a))
                    runOnUiThread { term.feed(r ?: "Shizuku 未授权或未运行，先执行 shizuku request\r\n") }
                }, "shizuku-exec").start()
            }
        }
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
        val list: List<ComponentStore.Comp> =
            if (target.equals("all", true)) ComponentStore.CATALOG.filter { store.hasBuiltin(it) || store.isInstalled(it) }
            else listOf(c)
        if (target.equals("all", true)) {
            val skipped = ComponentStore.CATALOG.filter { !(store.hasBuiltin(it) || store.isInstalled(it)) }
            if (skipped.isNotEmpty()) {
                term.feed("跳过未内置的组件: " + skipped.joinToString(" ") { it.key } + "\r\n")
            }
        }
        Thread({
            for (x in list) {
                runOnUiThread { term.feed("开始安装组件: ${x.name}\r\n") }
                try {
                    store.install(x, { m -> runOnUiThread { term.feed(m) } }, allowDownload = true)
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
                        if (cursorPos > lineBuf.length) cursorPos = lineBuf.length
                        lineBuf.insert(cursorPos, ch)
                        cursorPos++
                        term.feed(ch.toString())
                        val rest = lineBuf.substring(cursorPos)
                        if (rest.isNotEmpty()) term.feed(rest + "\b".repeat(rest.length))
                    }
                }
            }

            override fun onBackspace() {
                if (cursorPos > 0 && lineBuf.isNotEmpty()) {
                    cursorPos--
                    lineBuf.deleteCharAt(cursorPos)
                    val rest = lineBuf.substring(cursorPos)
                    // 退格覆盖：回退一格 → 重写剩余字符 → 抹掉末尾多出的字符 → 光标退回
                    term.feed("\b" + rest + " " + "\b".repeat(rest.length + 1))
                }
            }

            override fun onEnter() {
                this@MainActivity.onEnter()
            }

            override fun onTab() {
                // 基于历史记录的 Tab 补全：用最近一条以当前前缀开头的历史命令补全
                val prefix = lineBuf.toString()
                if (prefix.isEmpty()) return
                val low = prefix.lowercase()
                val hit = history.lastOrNull { it.length > prefix.length && it.lowercase().startsWith(low) }
                if (hit != null) replaceLine(hit)
            }

            override fun onEscape() {
                clearLine()
            }

            override fun onArrow(keyCode: Int) {
                when (keyCode) {
                    KeyEvent.KEYCODE_DPAD_UP -> historyPrev()
                    KeyEvent.KEYCODE_DPAD_DOWN -> historyNext()
                    KeyEvent.KEYCODE_DPAD_LEFT -> {
                        if (cursorPos > 0) {
                            cursorPos--
                            term.feed("\u001b[D")
                        }
                    }
                    KeyEvent.KEYCODE_DPAD_RIGHT -> {
                        if (cursorPos < lineBuf.length) {
                            cursorPos++
                            term.feed("\u001b[C")
                        }
                    }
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
        cursorPos = 0
        if (cmd.isNotBlank()) {
            if (history.isEmpty() || history[history.size - 1] != cmd) {
                history.add(cmd)
                if (history.size > 300) history.removeAt(0)
            }
        }
        histIdx = -1
        val lowCmd = cmd.trim().lowercase()
        if (lowCmd == "desktop" || lowCmd.startsWith("desktop ") || lowCmd == "x11" || lowCmd == "xserver") {
            val arg = cmd.trim().split(Regex("\\s+")).drop(1).joinToString(" ")
            term.feed("\r\n[启动 X11 桌面：DISPLAY=:0" + (if (arg.isNotEmpty()) " 分辨率=$arg" else "") + "]\r\n")
            val di = Intent(this, DesktopActivity::class.java)
            if (arg.isNotEmpty()) di.putExtra("geometry", arg)
            startActivity(di)
            return
        }
        if (lowCmd == "wizard" || lowCmd == "setup") {
            term.feed("\r\n")
            startActivity(Intent(this, SetupActivity::class.java))
            return
        }
        if (lowCmd == "perm" || lowCmd == "permissions" || lowCmd == "permission" || lowCmd == "storage") {
            term.feed("\r\n" + storageStatusText() + "\r\n")
            if (!storageReady()) {
                ensureStoragePermission()
                term.feed("已打开授权页面；若为 Android 11+ 请在本应用的「所有文件访问权限」中开启后返回。\r\n")
            }
            return
        }
        if (lowCmd == "zoom" || lowCmd.startsWith("zoom ")) {
            term.feed("\r\n")
            handleZoomCmd(cmd.trim().removePrefix("zoom").let { if (cmd.trim().length > 4) it else "" })
            return
        }
        if (lowCmd == "shizuku" || lowCmd.startsWith("shizuku ")) {
            term.feed("\r\n")
            handleShizukuCmd(cmd.trim().let { if (it.length > 7) it.substring(7) else "" })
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
        cursorPos = 0
        term.feed("\r\u001b[K")
    }

    private fun replaceLine(s: String) {
        lineBuf.setLength(0)
        lineBuf.append(s)
        cursorPos = s.length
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

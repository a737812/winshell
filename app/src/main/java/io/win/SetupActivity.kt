package io.win

import android.app.Activity
import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import java.io.File

/**
 * 首次引导（v0.7.0 全图形界面版）：
 *  - 原生 Android 控件（卡片、按钮、进度条、可滚动日志），不是终端字符画
 *  - 上下键 / 回车 或 直接触摸 选择
 *  - 所有组件已内置在 APK（assets/），安装过程零下载，实时显示解压日志
 *  - 可选「一键安装全部」「仅基础 Shell」「稍后再说」
 *  - 完成后（无论是否安装）进入 WinShell 并打印彩色 LOGO
 *  - 可通过 `wizard` 命令或启动器按钮随时重新打开
 */
class SetupActivity : Activity() {

    private lateinit var root: LinearLayout
    private lateinit var menuPanel: LinearLayout
    private lateinit var installPanel: LinearLayout
    private lateinit var donePanel: LinearLayout
    private lateinit var progress: ProgressBar
    private lateinit var statusText: TextView
    private lateinit var logText: TextView
    private lateinit var logScroll: ScrollView
    private lateinit var doneTitle: TextView
    private lateinit var doneDetail: TextView
    private lateinit var installBtn: Button
    private lateinit var skipBtn: Button
    private lateinit var laterBtn: Button
    private lateinit var enterBtn: Button

    private val logLines = ArrayList<String>()
    private val maxLog = 2000
    private var state = 0 // 0=菜单 1=安装中 2=完成
    private var installedCount = 0
    private var totalCount = 0
    private var failed = 0
    private lateinit var checklist: LinearLayout
    private val compRows = ArrayList<Pair<ComponentStore.Comp, TextView>>()

    private val cBg = Color.parseColor("#0B1424")
    private val cCard = Color.parseColor("#12233A")
    private val cCardBorder = Color.parseColor("#1E3A5C")
    private val cAccent = Color.parseColor("#40E0C8")
    private val cAccentDark = Color.parseColor("#0E7F74")
    private val cText = Color.parseColor("#E6F1F7")
    private val cDim = Color.parseColor("#8FA9BC")
    private val cWarn = Color.parseColor("#FFB4A2")
    private val cOk = Color.parseColor("#7BE495")

    private fun dp(v: Int): Int =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v.toFloat(), resources.displayMetrics).toInt()

    private fun rounded(fill: Int, stroke: Int, radiusDp: Int = 14): GradientDrawable =
        GradientDrawable().apply {
            setColor(fill)
            cornerRadius = dp(radiusDp).toFloat()
            if (stroke != 0) setStroke(dp(1), stroke)
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        try {
            buildUi()
        } catch (t: Throwable) {
            WinShellApp.report(applicationContext, t)
            // 引导页起不来也不能卡死在启动阶段：直接进入主界面
            startActivity(Intent(this, MainActivity::class.java))
            finish()
        }
    }

    private fun buildUi() {
        window.statusBarColor = cBg
        window.navigationBarColor = cBg

        root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(cBg)
            setPadding(dp(20), dp(16), dp(20), dp(16))
            isFocusableInTouchMode = true
        }
        val scroll = ScrollView(this).apply { isFillViewport = true }
        scroll.addView(root, ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        setContentView(scroll)

        buildHeader()
        buildMenuPanel()
        buildInstallPanel()
        buildDonePanel()
        showState(0)
    }

    // ---------------- 顶部 LOGO + 标题 ----------------

    private fun buildHeader() {
        val logo = LogoView(this)
        root.addView(logo, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(132)))

        val sub = TextView(this).apply {
            text = "Windows 兼容环境 · 全部组件已内置 · 离线可用"
            setTextColor(cDim)
            textSize = 13f
            gravity = Gravity.CENTER
            setPadding(0, dp(2), 0, dp(14))
        }
        root.addView(sub)
    }

    private fun card(): LinearLayout = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        background = rounded(cCard, cCardBorder)
        setPadding(dp(16), dp(14), dp(16), dp(14))
        layoutParams = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            LinearLayout.LayoutParams.WRAP_CONTENT
        ).apply { bottomMargin = dp(12) }
    }

    private fun titleView(t: String): TextView = TextView(this).apply {
        text = t
        setTextColor(cText)
        textSize = 17f
        setTypeface(typeface, Typeface.BOLD)
        setPadding(0, 0, 0, dp(8))
    }

    private fun button(t: String, primary: Boolean, onClick: () -> Unit): Button = Button(this).apply {
        text = t
        isAllCaps = false
        textSize = 15f
        setTextColor(if (primary) Color.parseColor("#04211E") else cText)
        background = if (primary) rounded(cAccent, 0) else rounded(Color.parseColor("#1A3252"), cCardBorder)
        stateListAnimator = null
        isFocusable = true
        isFocusableInTouchMode = false
        minHeight = dp(50)
        setOnClickListener { onClick() }
        layoutParams = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            LinearLayout.LayoutParams.WRAP_CONTENT
        ).apply { bottomMargin = dp(10) }
    }

    // ---------------- 菜单页 ----------------

    private fun buildMenuPanel() {
        menuPanel = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

        val intro = card()
        intro.addView(titleView("欢迎使用 WinShell 首次引导"))
        intro.addView(TextView(this).apply {
            text = "WinShell 在你的设备私有目录里还原完整 Windows 目录结构（C:/D:/E:），内置 Wine、FEX、DXVK、VKD3D、Turnip 驱动等全部组件。安装只需一次解压，不消耗流量。"
            setTextColor(cDim)
            textSize = 13.5f
            setLineSpacing(dp(2).toFloat(), 1f)
        })
        menuPanel.addView(intro)

        val compCard = card()
        compCard.addView(titleView("内置组件清单"))
        val store = ComponentStore(Prefix(applicationContext.filesDir)).also { it.bindAssets(assets) }
        for (c in ComponentStore.CATALOG) {
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, dp(4), 0, dp(4))
            }
            val builtin = store.hasBuiltin(c)
            val installed = store.isInstalled(c)
            val mark = TextView(this).apply {
                text = when {
                    installed -> "●"
                    builtin -> "◆"
                    else -> "○"
                }
                setTextColor(if (builtin || installed) cOk else cDim)
                textSize = 13f
                setPadding(0, 0, dp(8), 0)
            }
            val name = TextView(this).apply {
                val sb = SpannableStringBuilder()
                sb.append(c.type.padEnd(8))
                sb.setSpan(StyleSpan(Typeface.BOLD), 0, sb.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                sb.append(" ")
                sb.append(c.name)
                sb.setSpan(ForegroundColorSpan(cDim), c.type.length, sb.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                text = sb
                textSize = 13f
                setTextColor(cText)
            }
            row.addView(mark)
            row.addView(name, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            compCard.addView(row)
        }
        compCard.addView(TextView(this).apply {
            val b = store.builtinCount()
            text = if (b >= ComponentStore.CATALOG.size)
                "全部 ${ComponentStore.CATALOG.size} 个组件均已内置在安装包中（离线可装）。"
            else
                "已内置 $b / ${ComponentStore.CATALOG.size} 个组件；其余组件可在终端用 component 命令获取。"
            setTextColor(cDim)
            textSize = 12f
            setPadding(0, dp(8), 0, 0)
        })
        menuPanel.addView(compCard)

        installBtn = button("一键安装全部内置组件（推荐）", true) { startInstall() }
        skipBtn = button("仅安装基础 Shell（跳过 Wine）", false) { skipInstall() }
        laterBtn = button("稍后再说（下次启动再询问）", false) { finishLater() }
        menuPanel.addView(installBtn)
        menuPanel.addView(skipBtn)
        menuPanel.addView(laterBtn)
        menuPanel.addView(TextView(this).apply {
            text = "支持 ↑ ↓ 方向键选择、回车确认；也可以直接点按按钮。"
            setTextColor(cDim)
            textSize = 12f
            gravity = Gravity.CENTER
            setPadding(0, dp(4), 0, 0)
        })
        root.addView(menuPanel)
    }

    // ---------------- 安装页 ----------------

    private fun buildInstallPanel() {
        installPanel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
        }
        val card = card()
        card.addView(titleView("正在安装内置组件"))
        statusText = TextView(this).apply {
            text = "准备中…"
            setTextColor(cAccent)
            textSize = 14f
            setPadding(0, 0, 0, dp(8))
        }
        card.addView(statusText)
        progress = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply {
            max = 100
            progress = 0
            progressTintList = android.content.res.ColorStateList.valueOf(cAccent)
            progressBackgroundTintList = android.content.res.ColorStateList.valueOf(Color.parseColor("#1A3252"))
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, dp(10)
            ).apply { bottomMargin = dp(6) }
        }
        card.addView(progress)
        checklist = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, dp(8), 0, 0)
        }
        card.addView(checklist)
        installPanel.addView(card)

        val logCard = card()
        logCard.addView(TextView(this).apply {
            text = "解压日志"
            setTextColor(cText)
            textSize = 15f
            setTypeface(typeface, Typeface.BOLD)
            setPadding(0, 0, 0, dp(6))
        })
        logScroll = ScrollView(this).apply {
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, dp(240)
            )
            background = rounded(Color.parseColor("#081221"), cCardBorder, 10)
            setPadding(dp(10), dp(8), dp(10), dp(8))
        }
        logText = TextView(this).apply {
            text = ""
            setTextColor(Color.parseColor("#CDE7EF"))
            textSize = 11.5f
            typeface = Typeface.MONOSPACE
            setLineSpacing(dp(1).toFloat(), 1f)
        }
        logScroll.addView(logText, ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        logCard.addView(logScroll)
        installPanel.addView(logCard)
        root.addView(installPanel)
    }

    // ---------------- 完成页 ----------------

    private fun buildDonePanel() {
        donePanel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
        }
        val card = card()
        doneTitle = TextView(this).apply {
            text = "引导完成"
            setTextColor(cOk)
            textSize = 19f
            setTypeface(typeface, Typeface.BOLD)
            setPadding(0, 0, 0, dp(8))
        }
        card.addView(doneTitle)
        doneDetail = TextView(this).apply {
            setTextColor(cDim)
            textSize = 14f
            setLineSpacing(dp(2).toFloat(), 1f)
        }
        card.addView(doneDetail)
        donePanel.addView(card)
        enterBtn = button("进入 WinShell（显示彩色 LOGO）", true) { finishWithLogo() }
        donePanel.addView(enterBtn)
        root.addView(donePanel)
    }

    private fun showState(s: Int) {
        state = s
        menuPanel.visibility = if (s == 0) View.VISIBLE else View.GONE
        installPanel.visibility = if (s == 1) View.VISIBLE else View.GONE
        donePanel.visibility = if (s == 2) View.VISIBLE else View.GONE
        if (s == 0) installBtn.requestFocus()
        if (s == 2) enterBtn.requestFocus()
    }

    // ---------------- 行为 ----------------

    private fun startInstall() {
        showState(1)
        logLines.clear()
        logText.text = ""
        failed = 0
        installedCount = 0
        val prefix = Prefix(applicationContext.filesDir)
        prefix.ensure()
        val store = ComponentStore(prefix)
        store.bindAssets(applicationContext.assets)
        val todo = ComponentStore.CATALOG.filter { c ->
            store.hasBuiltin(c) && !store.isInstalled(c)
        }
        val extras = ComponentStore.CATALOG.filter { c ->
            !store.hasBuiltin(c) && !store.isInstalled(c)
        }
        totalCount = maxOf(1, todo.size)
        progress.max = totalCount
        progress.progress = 0
        statusText.text = "准备安装 ${todo.size} 个内置组件…"
        appendLog("[向导] 开始安装：${todo.size} 个内置组件，${extras.size} 个未内置（将跳过）")
        if (todo.isEmpty()) {
            if (extras.isNotEmpty()) {
                // APK 里没有任何内置资产：绝不能假装"安装成功 0 个"
                appendLog("[错误] 此 APK 未内置组件资产，无法离线安装")
                statusText.text = "未找到内置组件"
                failed = 1
                doneTitle.text = "此安装包未内置组件"
                doneTitle.setTextColor(cWarn)
                doneDetail.text = "当前 APK 不包含内置组件资产（wine/fex/dxvk/vkd3d/turnip 均未找到）。\n请安装完整的 Release APK（约 227MB），或在终端执行 component install <组件> 联网安装。"
                donePanel.visibility = View.VISIBLE
                installPanel.visibility = View.GONE
                menuPanel.visibility = View.GONE
                state = 2
                enterBtn.requestFocus()
                return
            }
            appendLog("[向导] 所有内置组件均已安装，无需重复解压")
            finishInstall()
            return
        }
        // 组件清单：每个组件一行，实时更新 等待 → 安装中 → 完成/失败
        checklist.removeAllViews()
        compRows.clear()
        for (c in todo) {
            val tv = TextView(this).apply {
                text = "○ ${c.type}  · 等待安装"
                setTextColor(cDim)
                textSize = 13f
                setPadding(0, dp(3), 0, dp(3))
            }
            checklist.addView(tv)
            compRows.add(Pair(c, tv))
        }
        Thread({
            val sink: (String) -> Unit = { m -> runOnUiThread { appendLog(m.trimEnd('\r', '\n')) } }
            for ((idx, c) in todo.withIndex()) {
                val row = compRows.getOrNull(idx)?.second
                runOnUiThread {
                    statusText.text = "正在安装 ${c.type}（${idx + 1}/${todo.size}）…"
                    row?.text = "⏳ ${c.type}  · 正在解压安装…"
                    row?.setTextColor(cAccent)
                }
                appendLog("===== [${idx + 1}/${todo.size}] ${c.name} =====")
                try {
                    store.install(c, sink)
                    installedCount++
                    appendLog("[完成] ${c.key}")
                    runOnUiThread {
                        row?.text = "● ${c.type}  · 已安装"
                        row?.setTextColor(cOk)
                    }
                } catch (t: Throwable) {
                    failed++
                    var why = "${t.javaClass.simpleName}: ${t.message}"
                    var cc = t.cause
                    while (cc != null) {
                        why += " <- ${cc.javaClass.simpleName}: ${cc.message}"
                        cc = cc.cause
                    }
                    appendLog("[失败] ${c.key}: $why")
                    runOnUiThread {
                        row?.text = "✕ ${c.type}  · 安装失败"
                        row?.setTextColor(cWarn)
                    }
                }
                runOnUiThread { progress.progress = idx + 1 }
            }
            runOnUiThread { finishInstall() }
        }, "wizard-install").start()
    }

    private fun finishInstall() {
        statusText.text = "安装完成"
        progress.progress = progress.max
        doneTitle.text = if (failed == 0) "安装完成 ✔" else "安装结束（$failed 个组件失败）"
        doneTitle.setTextColor(if (failed == 0) cOk else cWarn)
        val parts = StringBuilder()
        parts.append("成功安装 $installedCount 个内置组件")
        if (failed > 0) parts.append("，$failed 个失败（可在终端执行 component 重试）")
        parts.append("。\n\n")
        parts.append("C: 盘已就绪；Wine / FEX / DXVK / VKD3D / Turnip 已放入 C:\\Windows\\System32 与 usr/bin。\n")
        parts.append("进入终端后输入 help 查看命令；输入 logo 可再次打印彩色 LOGO。")
        doneDetail.text = parts.toString()
        showState(2)
    }

    private fun skipInstall() {
        doneTitle.text = "已跳过安装"
        doneTitle.setTextColor(cAccent)
        doneDetail.text = "将使用基础 Shell 启动。\n稍后可在终端执行 component install all 安装内置组件，或输入 wizard 重新打开引导。"
        showState(2)
    }

    private fun finishLater() {
        // 不写入 setup_done：下次启动仍会进入引导
        finish()
    }

    private fun finishWithLogo() {
        getSharedPreferences("winshell", MODE_PRIVATE).edit().putBoolean("setup_done", true).apply()
        val i = Intent(this, MainActivity::class.java)
        i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        i.putExtra("io.win.CMD", "logo")
        startActivity(i)
        finish()
    }

    private fun appendLog(m: String) {
        // 安装线程会直接调用这里：非主线程一律转投到 UI 线程，否则
        // TextView.setText 抛 CalledFromWrongThreadException
        if (android.os.Looper.myLooper() != android.os.Looper.getMainLooper()) {
            runOnUiThread { appendLog(m) }
            return
        }
        val clean = m.replace("\r", "")
        if (clean.isEmpty()) return
        for (p in clean.split("\n")) {
            if (p.isEmpty()) continue
            logLines.add(p)
            while (logLines.size > maxLog) logLines.removeAt(0)
        }
        // 只渲染最后 400 行，避免 TextView 过大卡顿；完整日志仍保留在内存里
        val showFrom = maxOf(0, logLines.size - 400)
        logText.text = logLines.subList(showFrom, logLines.size).joinToString("\n")
        logScroll.post { logScroll.fullScroll(View.FOCUS_DOWN) }
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if (keyCode == KeyEvent.KEYCODE_BACK) {
            if (state == 0) {
                finishLater()
                return true
            }
            if (state == 2) {
                finishWithLogo()
                return true
            }
            return true
        }
        if (state == 0) {
            val order = listOf(installBtn, skipBtn, laterBtn)
            when (keyCode) {
                KeyEvent.KEYCODE_DPAD_DOWN -> {
                    val i = order.indexOfFirst { it.isFocused }
                    order[(if (i < 0) 0 else (i + 1) % order.size)].requestFocus()
                    return true
                }
                KeyEvent.KEYCODE_DPAD_UP -> {
                    val i = order.indexOfFirst { it.isFocused }
                    order[(if (i < 0) 0 else (i + order.size - 1) % order.size)].requestFocus()
                    return true
                }
            }
        }
        return super.onKeyDown(keyCode, event)
    }
}

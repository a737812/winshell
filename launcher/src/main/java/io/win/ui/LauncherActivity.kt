package io.win.ui

import android.app.Activity
import android.content.ComponentName
import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast

/**
 * WinShell 启动器（独立插件 APK，包名 io.win.ui）。
 *
 * 不直接触碰主程序私有目录：所有操作都通过显式 Intent 转发给
 * io.win / io.win.MainActivity 的 extra "io.win.CMD"，由 winsh 会话执行。
 */
class LauncherActivity : Activity() {

    private lateinit var statusView: TextView
    private lateinit var input: EditText

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.parseColor("#07171B"))
            setPadding(dp(18), dp(26), dp(18), dp(26))
        }

        root.addView(TextView(this).apply {
            text = "WinShell 启动器"
            textSize = 25f
            setTextColor(Color.parseColor("#7FF6E9"))
            setTypeface(Typeface.DEFAULT_BOLD)
        })
        root.addView(TextView(this).apply {
            text = "WinShell Launcher · io.win.ui · 独立插件"
            textSize = 12f
            setTextColor(Color.parseColor("#5E8891"))
            setPadding(0, dp(4), 0, dp(16))
        })

        statusView = TextView(this).apply {
            textSize = 13f
            setTextColor(Color.parseColor("#BCD9DF"))
            setLineSpacing(dp(3).toFloat(), 1f)
            background = box("#0E252B", "#1E424B")
            setPadding(dp(14), dp(12), dp(14), dp(12))
        }
        root.addView(statusView, matchWidth())

        root.addView(section("快速启动"))
        addButton(root, "首次引导向导", "重新运行安装向导（▲▼ + 回车 选择）", "#17414B") {
            launchWizard()
        }
        addButton(root, "打开 WinShell 终端", "进入 winsh（C: 盘根目录）", "#12303A") {
            launch(null)
        }
        addButton(root, "初始化 Wine 前缀", "wineboot -u（首次运行建议执行）", "#12303A") {
            launch("wineboot -u")
        }
        addButton(root, "Wine 命令提示符", "wine cmd", "#12303A") {
            launch("wine cmd")
        }
        addButton(root, "Wine 配置", "winecfg", "#12303A") {
            launch("winecfg")
        }
        addButton(root, "注册表编辑器", "regedit（由 Wine 提供）", "#12303A") {
            launch("regedit")
        }
        addButton(root, "运行记事本", "wine C:\\Windows\\System32\\notepad.exe", "#12303A") {
            launch("wine C:\\Windows\\System32\\notepad.exe")
        }

        root.addView(section("组件"))
        addButton(root, "组件管理", "component list / component install <wine|fex|dxvk|vkd3d|turnip|xserver>", "#102A2F") {
            launch("component list")
        }
        addButton(root, "安装全部组件", "component install all（wine/fex/dxvk/vkd3d/turnip/xserver 依次安装）", "#102A2F") {
            launch("component install all")
        }
        addButton(root, "PE 映像信息", "peinfo <文件.exe|.dll|.sys>", "#102A2F") {
            launch("peinfo C:\\Windows\\System32\\notepad.exe")
        }

        root.addView(section("子系统"))
        addButton(root, "内核宿主 winkrnl", "winkrnl status / list / load <驱动.sys>", "#102A2F") {
            launch("winkrnl status")
        }
        addButton(root, "驱动列表", "driverquery", "#102A2F") {
            launch("driverquery")
        }
        addButton(root, "网络配置", "ipconfig /all（真实读取系统接口）", "#102A2F") {
            launch("ipconfig /all")
        }
        addButton(root, "计划任务", "schtasks /query", "#102A2F") {
            launch("schtasks /query")
        }
        addButton(root, "服务列表", "sc query", "#102A2F") {
            launch("sc query")
        }

        root.addView(section("诊断"))
        addButton(root, "系统信息", "systeminfo", "#102A2F") {
            launch("systeminfo")
        }
        addButton(root, "检查驱动器 C: D: E:", "dir D:\\ & dir E:\\ & ver", "#102A2F") {
            launch("dir D:\\ & dir E:\\ & ver")
        }

        root.addView(section("自定义命令"))
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        input = EditText(this).apply {
            hint = "例如: dir C:\\Windows  或  wine notepad"
            setHintTextColor(Color.parseColor("#4E6E77"))
            setTextColor(Color.parseColor("#DCEEF2"))
            textSize = 14f
            isSingleLine = true
            background = box("#0E252B", "#1E424B")
            setPadding(dp(12), dp(10), dp(12), dp(10))
        }
        row.addView(input, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        val runBtn = TextView(this).apply {
            text = "运行"
            textSize = 15f
            setTextColor(Color.parseColor("#07171B"))
            setTypeface(Typeface.DEFAULT_BOLD)
            gravity = Gravity.CENTER
            background = box("#40E0C8", "#40E0C8")
            setPadding(dp(18), dp(10), dp(18), dp(10))
        }
        runBtn.setOnClickListener {
            val c = input.text.toString().trim()
            if (c.isNotEmpty()) {
                input.setText("")
                launch(c)
            }
        }
        val rlp = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT,
            LinearLayout.LayoutParams.WRAP_CONTENT
        )
        rlp.leftMargin = dp(8)
        row.addView(runBtn, rlp)
        root.addView(row, matchWidth())

        val scroll = ScrollView(this).apply {
            setBackgroundColor(Color.parseColor("#07171B"))
            isFillViewport = true
            addView(root)
        }
        setContentView(scroll)

        refreshStatus()
    }

    override fun onResume() {
        super.onResume()
        refreshStatus()
    }

    // ---------------- 状态 ----------------

    private fun refreshStatus() {
        val v = hostVersion()
        statusView.text = if (v != null) {
            "主程序 io.win 已安装 · 版本 $v\n命令通过 Intent 转发给 winsh 执行，路径 C: / D: / E: 均已就绪。"
        } else {
            "未检测到主程序 io.win。\n请先安装 WinShell 主程序 APK，再通过本启动器启动。"
        }
        statusView.setTextColor(
            Color.parseColor(if (v != null) "#9FF3E4" else "#FFB4A2")
        )
    }

    private fun hostVersion(): String? {
        return try {
            val pi = packageManager.getPackageInfo("io.win", 0)
            pi.versionName ?: "?"
        } catch (e: Exception) {
            null
        }
    }

    // ---------------- 交互 ----------------

    private fun launchWizard() {
        if (hostVersion() == null) {
            Toast.makeText(this, "未安装 io.win，请先安装 WinShell 主程序", Toast.LENGTH_LONG).show()
            return
        }
        val i = Intent()
        i.component = ComponentName("io.win", "io.win.MainActivity")
        i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        i.putExtra("io.win.WIZARD", true)
        try {
            startActivity(i)
        } catch (e: Exception) {
            Toast.makeText(this, "无法启动向导: ${e.javaClass.simpleName}", Toast.LENGTH_LONG).show()
        }
    }

    private fun launch(cmd: String?) {
        if (hostVersion() == null) {
            Toast.makeText(this, "未安装 io.win，请先安装 WinShell 主程序", Toast.LENGTH_LONG).show()
            return
        }
        val i = Intent()
        i.component = ComponentName("io.win", "io.win.MainActivity")
        i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (!cmd.isNullOrEmpty()) {
            i.putExtra("io.win.CMD", cmd)
        }
        try {
            startActivity(i)
        } catch (e: Exception) {
            Toast.makeText(this, "无法启动 WinShell: ${e.javaClass.simpleName}", Toast.LENGTH_LONG).show()
        }
    }

    // ---------------- UI 工具 ----------------

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density + 0.5f).toInt()

    private fun matchWidth(): LinearLayout.LayoutParams =
        LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            LinearLayout.LayoutParams.WRAP_CONTENT
        ).apply { topMargin = dp(10) }

    private fun box(fill: String, stroke: String): GradientDrawable {
        return GradientDrawable().apply {
            setColor(Color.parseColor(fill))
            setStroke(dp(1), Color.parseColor(stroke))
            cornerRadius = dp(12).toFloat()
        }
    }

    private fun section(title: String): TextView {
        return TextView(this).apply {
            text = title
            textSize = 13f
            setTextColor(Color.parseColor("#5E8891"))
            setPadding(0, dp(22), 0, dp(2))
        }
    }

    private fun addButton(
        root: LinearLayout,
        label: String,
        sub: String,
        fill: String,
        onClick: () -> Unit
    ) {
        val card = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = box(fill, "#1E424B")
            setPadding(dp(14), dp(12), dp(14), dp(12))
            isClickable = true
            isFocusable = true
        }
        card.addView(TextView(this).apply {
            text = label
            textSize = 15f
            setTextColor(Color.parseColor("#DFF3F6"))
            setTypeface(Typeface.DEFAULT_BOLD)
        })
        card.addView(TextView(this).apply {
            text = sub
            textSize = 12f
            setTextColor(Color.parseColor("#7BA3AC"))
            setPadding(0, dp(3), 0, 0)
        })
        card.setOnClickListener(View.OnClickListener { onClick() })
        root.addView(card, matchWidth())
    }
}

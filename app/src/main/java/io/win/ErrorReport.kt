package io.win

import android.app.Activity
import android.app.Application
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.os.Bundle
import android.os.Process
import android.util.Log
import android.util.TypedValue
import android.view.Gravity
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** 进程级异常兜底：任何未捕获异常 → 落盘日志 + 打开错误报告页，绝不闪退。 */
class WinShellApp : Application() {
    override fun onCreate() {
        super.onCreate()
        val prev = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, err ->
            try {
                report(this, err)
            } catch (_: Throwable) {
            }
            // 错误报告页运行在独立进程（:error），主进程稍等它起来后再退出，
            // 这样用户看到的是报告页而不是闪退。
            try {
                Thread.sleep(900)
            } catch (_: Throwable) {
            }
            try {
                Process.killProcess(Process.myPid())
            } catch (_: Throwable) {
            }
            Runtime.getRuntime().exit(10)
        }
    }

    companion object {
        fun report(ctx: Context, err: Throwable) {
            val stack = Log.getStackTraceString(err)
            val ts = SimpleDateFormat("yyyyMMdd-HHmmss", Locale.US).format(Date())
            try {
                val dir = File(ctx.filesDir, "logs")
                dir.mkdirs()
                File(dir, "crash-$ts.txt").writeText(
                    "time: $ts\n" +
                        "device: ${android.os.Build.MANUFACTURER} ${android.os.Build.MODEL}\n" +
                        "android: ${android.os.Build.VERSION.RELEASE} (API ${android.os.Build.VERSION.SDK_INT})\n" +
                        "abi: ${android.os.Build.SUPPORTED_ABIS.joinToString(",")}\n" +
                        "app: ${Version.NAME}\n\n$stack"
                )
            } catch (_: Throwable) {
            }
            try {
                val i = Intent(ctx, ErrorReportActivity::class.java)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
                    .putExtra("stack", stack)
                ctx.startActivity(i)
            } catch (_: Throwable) {
            }
        }
    }
}

/** 错误报告页：不闪退，展示可复制的堆栈与设备信息。 */
class ErrorReportActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val stack = intent?.getStringExtra("stack") ?: ""
        val header = "WinShell ${Version.NAME} 发生错误\n" +
            "设备: ${android.os.Build.MANUFACTURER} ${android.os.Build.MODEL}\n" +
            "系统: Android ${android.os.Build.VERSION.RELEASE} (API ${android.os.Build.VERSION.SDK_INT})\n" +
            "ABI: ${android.os.Build.SUPPORTED_ABIS.joinToString(",")}\n\n"
        val full = header + stack

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.parseColor("#101826"))
            setPadding(dp(14), dp(14), dp(14), dp(14))
        }
        val title = TextView(this).apply {
            text = "错误报告"
            setTextColor(Color.parseColor("#FF6E6E"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
            gravity = Gravity.START
        }
        root.addView(title)

        val scroll = ScrollView(this)
        val body = TextView(this).apply {
            text = full
            setTextColor(Color.parseColor("#DCE9FF"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 11f)
            typeface = android.graphics.Typeface.MONOSPACE
            setTextIsSelectable(true)
            setPadding(dp(8), dp(8), dp(8), dp(8))
        }
        scroll.addView(body)
        root.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))

        val bar = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        for (label in listOf("复制", "重启", "返回")) {
            val btn = TextView(this).apply {
                text = label
                setTextColor(Color.parseColor("#DCE9FF"))
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
                gravity = Gravity.CENTER
                setPadding(0, dp(12), 0, dp(12))
                setBackgroundColor(Color.parseColor("#1B2A4A"))
                setOnClickListener {
                    when (label) {
                        "复制" -> {
                            val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                            cm.setPrimaryClip(ClipData.newPlainText("WinShell crash", full))
                            this.text = "已复制"
                        }
                        "重启" -> startActivity(
                            Intent(this@ErrorReportActivity, MainActivity::class.java)
                                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
                        )
                        else -> finish()
                    }
                }
            }
            val lp = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            lp.setMargins(dp(2), dp(2), dp(2), dp(2))
            bar.addView(btn, lp)
        }
        root.addView(bar)
        setContentView(root)
    }

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density).toInt()
}

package io.win

import android.app.Activity
import android.graphics.Color
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView

class MainActivity : Activity() {

    private lateinit var term: TerminalView
    private lateinit var session: Session
    private lateinit var prefix: Prefix
    private lateinit var ctrlKey: TextView
    private var ctrlDown = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        prefix = Prefix(applicationContext.filesDir)
        prefix.ensure()

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.parseColor("#0B1424"))
        }
        term = TerminalView(this).apply {
            onInput = { s -> sendInput(s) }
        }
        root.addView(term, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        root.addView(buildKeyBar())
        setContentView(root)

        term.feed(prefix.banner())

        session = Session(
            prefix,
            onOutput = { out -> runOnUiThread { term.feed(out) } },
            onExit = { code -> runOnUiThread { term.feed("\r\n[会话结束 exit=$code]\r\n") } }
        )
        session.start()
        term.requestFocus()
    }

    private fun buildKeyBar(): LinearLayout {
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setBackgroundColor(Color.parseColor("#12203A"))
        }
        val labels = listOf("ESC", "CTRL", "TAB", "←", "↑", "↓", "→", "|", "-")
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
            "ESC" -> sendInput("\u001b")
            "CTRL" -> {
                ctrlDown = !ctrlDown
                ctrlKey.setBackgroundColor(
                    Color.parseColor(if (ctrlDown) "#2A4A7A" else "#1B2A4A")
                )
            }
            "TAB" -> sendInput("\t")
            "←" -> sendInput("\u001b[D")
            "↑" -> sendInput("\u001b[A")
            "↓" -> sendInput("\u001b[B")
            "→" -> sendInput("\u001b[C")
            "|" -> sendInput("|")
            "-" -> sendInput("-")
        }
    }

    private fun sendInput(s: String) {
        var out = s
        if (ctrlDown && s.length == 1) {
            val c = s[0]
            if (c in 'a'..'z') out = (c - 'a' + 1).toChar().toString()
            else if (c in 'A'..'Z') out = (c - 'A' + 1).toChar().toString()
            ctrlDown = false
            ctrlKey.setBackgroundColor(Color.parseColor("#1B2A4A"))
        }
        session.write(out)
    }

    override fun onDestroy() {
        super.onDestroy()
        if (::session.isInitialized) session.stop()
    }
}

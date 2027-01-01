package io.win

import android.app.Activity
import android.os.Bundle
import android.view.MotionEvent
import com.winlator.widget.XServerView
import com.winlator.xconnector.UnixSocketConfig
import com.winlator.xconnector.XConnectorEpoll
import com.winlator.xserver.Pointer
import com.winlator.xserver.ScreenInfo
import com.winlator.xserver.XClientConnectionHandler
import com.winlator.xserver.XClientRequestHandler
import com.winlator.xserver.XServer

/**
 * X11 桌面（移植自 Vessel/Winlator 的纯 Java XServer + 原生 libwinlator.so）：
 *  - 真实 X11 服务端监听抽象 socket "@/tmp/.X11-unix/X0"，Wine 程序（DISPLAY=:0）可直接连接
 *  - XServerView 用 GLES 把窗口合成到屏幕
 *  - 单指触摸 → X 指针移动 + 左键点击
 */
class DesktopActivity : Activity() {
    private var xServer: XServer? = null
    private var view: XServerView? = null
    private var connector: XConnectorEpoll? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        try {
            val dm = resources.displayMetrics
            var w = maxOf(640, minOf(1920, dm.widthPixels))
            var h = maxOf(480, minOf(1080, dm.heightPixels))
            val geo = intent?.getStringExtra("geometry")
            if (!geo.isNullOrBlank()) {
                val parts = geo.lowercase().split("x")
                val gw = parts.getOrNull(0)?.toIntOrNull()
                val gh = parts.getOrNull(1)?.toIntOrNull()
                if (gw != null && gh != null && gw >= 320 && gh >= 240 && gw <= 4096 && gh <= 4096) {
                    w = gw
                    h = gh
                }
            }
            val xs = XServer(ScreenInfo(w, h))
            xServer = xs
            val v = XServerView(this, xs)
            view = v
            setContentView(v)
            val c = XConnectorEpoll(
                UnixSocketConfig.createAbstract("/tmp/.X11-unix/X0"),
                XClientConnectionHandler(xs),
                XClientRequestHandler()
            )
            c.setCanReceiveAncillaryMessages(true)
            c.setMultithreadedClients(true)
            c.start()
            connector = c
        } catch (t: Throwable) {
            WinShellApp.report(applicationContext, t)
            finish()
        }
    }

    override fun dispatchTouchEvent(ev: MotionEvent): Boolean {
        val xs = xServer ?: return super.dispatchTouchEvent(ev)
        val v = view ?: return super.dispatchTouchEvent(ev)
        try {
            if (v.width > 0 && v.height > 0) {
                val sx = xs.screenInfo.width.toFloat() / v.width
                val sy = xs.screenInfo.height.toFloat() / v.height
                val x = (ev.x * sx).toInt().coerceIn(0, xs.screenInfo.width - 1)
                val y = (ev.y * sy).toInt().coerceIn(0, xs.screenInfo.height - 1)
                xs.pointer.setPosition(x, y)
                when (ev.actionMasked) {
                    MotionEvent.ACTION_DOWN -> xs.pointer.setButton(Pointer.Button.BUTTON_LEFT, true)
                    MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> xs.pointer.setButton(Pointer.Button.BUTTON_LEFT, false)
                }
            }
        } catch (_: Throwable) {
        }
        return true
    }

    override fun onDestroy() {
        try {
            connector?.destroy()
        } catch (_: Throwable) {
        }
        connector = null
        super.onDestroy()
    }
}

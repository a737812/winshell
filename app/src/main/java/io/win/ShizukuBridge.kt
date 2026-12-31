package io.win

import android.app.Activity
import android.content.pm.PackageManager
import rikka.shizuku.Shizuku
import java.io.InputStream

/**
 * Shizuku 桥（v0.7.0）：
 *  - 检测 Shizuku 服务是否在运行（设备已通过 ADB / root 启动 Shizuku）
 *  - 向 Shizuku 申请授权（与普通运行时权限一致的弹窗流程）
 *  - 授权后可通过 Shizuku.newProcess 执行命令（uid 2000 shell，或 uid 0 root 取决于 Shizuku 启动方式）
 *  - 在终端里以 `shizuku` / `shizuku status` / `shizuku request` / `shizuku <cmd>` 使用
 */
object ShizukuBridge {
    const val REQ_CODE = 4210

    @Volatile
    var lastMessage: String = ""

    fun available(): Boolean = try {
        Shizuku.pingBinder()
    } catch (_: Throwable) {
        false
    }

    fun preV11(): Boolean = try {
        available() && Shizuku.isPreV11()
    } catch (_: Throwable) {
        false
    }

    fun hasPermission(): Boolean = try {
        if (!available()) false
        else if (Shizuku.isPreV11()) true
        else Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED
    } catch (_: Throwable) {
        false
    }

    fun version(): String = try {
        if (!available()) "未运行" else "api=" + Shizuku.getVersion()
    } catch (_: Throwable) {
        "未知"
    }

    fun request(activity: Activity, onResult: (Boolean) -> Unit) {
        if (!available()) {
            onResult(false)
            return
        }
        if (hasPermission()) {
            onResult(true)
            return
        }
        try {
            if (!Shizuku.isPreV11() && Shizuku.shouldShowRequestPermissionRationale()) {
                lastMessage = "请在 Shizuku 应用内为本应用授予权限"
            }
            Shizuku.requestPermission(REQ_CODE)
            listener = Shizuku.OnRequestPermissionResultListener { requestCode, grantResult ->
                if (requestCode == REQ_CODE) {
                    val ok = grantResult == PackageManager.PERMISSION_GRANTED
                    onResult(ok)
                }
            }.also { Shizuku.addRequestPermissionResultListener(it) }
        } catch (t: Throwable) {
            lastMessage = "${t.javaClass.simpleName}: ${t.message}"
            onResult(false)
        }
    }

    @Volatile
    private var listener: Shizuku.OnRequestPermissionResultListener? = null

    /** 执行外部命令，返回 exit=, stdout=, stderr= 的单行文本；无权限返回 null */
    fun exec(args: List<String>): String? {
        if (!hasPermission()) return null
        return try {
            // API 13.1.5 把 newProcess 标成了 private：用反射调用公开过的同一实现
            val m = Shizuku::class.java.getDeclaredMethod(
                "newProcess",
                Array<String>::class.java,
                Array<String>::class.java,
                String::class.java
            )
            m.isAccessible = true
            val p = m.invoke(null, args.toTypedArray(), null, "/") as Process
            val err = StringBuilder()
            val t = Thread {
                try {
                    err.append(readAll(p.errorStream).toString(Charsets.UTF_8))
                } catch (_: Throwable) {
                }
            }
            t.start()
            val out = readAll(p.inputStream).toString(Charsets.UTF_8)
            p.waitFor()
            t.join(800)
            val code = p.exitValue()
            "exit=$code\n" + out + if (err.isNotEmpty()) "\n[stderr]\n$err" else ""
        } catch (t: Throwable) {
            "exit=255\n[Shizuku exec 失败] ${t.javaClass.simpleName}: ${t.message}"
        }
    }

    private fun readAll(i: InputStream): ByteArray {
        val buf = java.io.ByteArrayOutputStream()
        val chunk = ByteArray(4096)
        while (true) {
            val n = i.read(chunk)
            if (n < 0) break
            buf.write(chunk, 0, n)
        }
        return buf.toByteArray()
    }
}

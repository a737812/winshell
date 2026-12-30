package io.win

import java.io.File
import java.io.InputStream
import java.io.InputStreamReader
import java.io.OutputStream

/**
 * 终端会话：优先 exec 打包在 APK 里的自研 winsh（libwinsh.so，实际是 aarch64 可执行文件），
 * 失败则回退到 /system/bin/sh。行编辑在 App 侧做（管道模式没有 tty 回显）。
 */
class Session(
    private val prefix: Prefix,
    private val nativeLibDir: File,
    private val onOutput: (String) -> Unit,
    private val onExit: (Int) -> Unit
) {
    @Volatile private var proc: Process? = null
    @Volatile private var out: OutputStream? = null
    @Volatile private var alive = false
    @Volatile var shellLabel: String = ""

    fun start() {
        val winsh = File(nativeLibDir, "libwinsh.so")
        if (winsh.exists() && tryStart(winsh.absolutePath, "winsh " + Version.NAME)) return
        tryStart("/system/bin/sh", "/system/bin/sh")
    }

    private fun tryStart(exe: String, label: String): Boolean {
        val pb = ProcessBuilder(exe)
        pb.directory(prefix.homeDir)
        pb.redirectErrorStream(true)
        val env = pb.environment()
        env["HOME"] = prefix.homeDir.absolutePath
        env["PREFIX"] = prefix.usrDir.absolutePath
        env["TMPDIR"] = prefix.tmpDir.absolutePath
        env["TERM"] = "xterm-256color"
        env["SHELL"] = exe
        env["WINSHELL_VERSION"] = Version.NAME
        env["PATH"] = prefix.binDir.absolutePath + ":/system/bin:/system/xbin:/vendor/bin"
        return try {
            val p = pb.start()
            proc = p
            out = p.outputStream
            alive = true
            shellLabel = label
            Thread({ readLoop(p.inputStream) }, "winshell-read").start()
            Thread({
                val code = try {
                    p.waitFor()
                } catch (_: Exception) {
                    -1
                }
                alive = false
                onExit(code)
            }, "winshell-wait").start()
            true
        } catch (e: Exception) {
            onOutput("[无法启动 $label: ${e.message}]\r\n")
            false
        }
    }

    private fun readLoop(ins: InputStream) {
        val reader = InputStreamReader(ins, Charsets.UTF_8)
        val buf = CharArray(1024)
        try {
            while (true) {
                val n = reader.read(buf)
                if (n < 0) break
                onOutput(String(buf, 0, n))
            }
        } catch (_: Exception) {
        }
    }

    fun write(s: String) {
        val o = out ?: return
        try {
            o.write(s.toByteArray(Charsets.UTF_8))
            o.flush()
        } catch (_: Exception) {
        }
    }

    fun isAlive(): Boolean = alive

    fun stop() {
        try {
            proc?.destroy()
        } catch (_: Exception) {
        }
    }
}

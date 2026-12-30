package io.win

import java.io.InputStream
import java.io.InputStreamReader
import java.io.OutputStream

/**
 * 一个终端会话：启动进程、转发输出、写入输入。
 * M0 先挂 /system/bin/sh；M1 接 Wine / winsh。
 */
class Session(
    private val prefix: Prefix,
    private val onOutput: (String) -> Unit,
    private val onExit: (Int) -> Unit
) {
    @Volatile private var proc: Process? = null
    @Volatile private var out: OutputStream? = null
    @Volatile private var alive = false

    fun start() {
        val pb = ProcessBuilder("/system/bin/sh")
        pb.directory(prefix.homeDir)
        pb.redirectErrorStream(true)
        val env = pb.environment()
        env["HOME"] = prefix.homeDir.absolutePath
        env["PREFIX"] = prefix.usrDir.absolutePath
        env["TMPDIR"] = prefix.tmpDir.absolutePath
        env["TERM"] = "xterm-256color"
        env["SHELL"] = "/system/bin/sh"
        env["WINSHELL_VERSION"] = Version.NAME
        env["PATH"] = prefix.binDir.absolutePath + ":/system/bin:/system/xbin:/vendor/bin"
        try {
            val p = pb.start()
            proc = p
            out = p.outputStream
            alive = true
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
        } catch (e: Exception) {
            onOutput("无法启动会话: ${e.message}\r\n")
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

package io.win

import android.system.Os
import java.io.File

/**
 * Termux 式私有目录 prefix。
 *
 * /data/data/io.win/files/
 *   usr/         运行时（wine / fex / winsh / prefix 模板）
 *   containers/  多容器 prefix
 *   home/ tmp/ components/
 */
class Prefix(val filesDir: File) {
    val usrDir = File(filesDir, "usr")
    val binDir = File(usrDir, "bin")
    val homeDir = File(filesDir, "home")
    val tmpDir = File(filesDir, "tmp")
    val containersDir = File(filesDir, "containers")
    val compDir = File(filesDir, "components")
    val defaultContainer = File(containersDir, "default")
    val prefixDir = File(defaultContainer, "prefix")
    val driveC = File(prefixDir, "drive_c")

    fun ensure() {
        val dirs = listOf(
            usrDir,
            binDir,
            File(usrDir, "lib/wine"),
            File(usrDir, "share/wine"),
            File(usrDir, "tmp"),
            homeDir,
            tmpDir,
            compDir,
            defaultContainer,
            prefixDir,
            driveC,
            File(driveC, "Windows/System32"),
            File(driveC, "Windows/SysWOW64"),
            File(driveC, "Program Files"),
            File(driveC, "users/winshell"),
            File(prefixDir, "dosdevices"),
        )
        for (d in dirs) {
            if (!d.exists()) d.mkdirs()
        }
        link(File(prefixDir, "dosdevices/c"), "../drive_c")
        link(File(prefixDir, "dosdevices/z"), "/")
    }

    private fun link(link: File, target: String) {
        try {
            Os.symlink(target, link.absolutePath)
        } catch (_: Exception) {
            // 已存在或沙盒不允许，忽略
        }
    }

    fun banner(): String = buildString {
        append("\r\n")
        append("  WinShell ").append(Version.NAME).append("  (").append(Version.PACKAGE).append(")\r\n")
        append("  prefix  : ").append(filesDir.absolutePath).append("\r\n")
        append("  drive_c : ").append(driveC.absolutePath).append("\r\n")
        append("  runtime : M1 接入（Wine ARM64EC + FEX）\r\n")
        append("\r\n")
    }
}

package io.win

import android.system.Os
import java.io.File

/**
 * Termux 式私有目录 + 完全 Windows 目录结构。
 *
 * /data/data/io.win/files/
 *   c/                 C: 盘（完整 Windows 目录树）
 *   d/                 D: 盘
 *   e/                 E: 盘（用户存储）
 *   drive_c -> c       Wine 兼容入口
 *   dosdevices/{c:,d:,e:,z:}
 *   usr/               运行时（wine / fex / winsh / XServer / 组件）
 *   components/        组件仓库（wine / fex / dxvk / vkd3d / turnip / winkrnl）
 *   tmp/  home/  logs/
 */
class Prefix(val filesDir: File) {
    val usrDir = File(filesDir, "usr")
    val binDir = File(usrDir, "bin")
    val tmpDir = File(filesDir, "tmp")
    val homeDir = File(filesDir, "home")
    val logDir = File(filesDir, "logs")
    val compDir = File(filesDir, "components")
    val dosDevices = File(filesDir, "dosdevices")

    val driveC = File(filesDir, "c")
    val driveD = File(filesDir, "d")
    val driveE = File(filesDir, "e")

    val userDir = File(driveC, "Users/Administrator")

    /** Windows 风格路径里的反斜杠子目录（在 Android 下就是普通目录） */
    private val winTree = listOf(
        "Windows",
        "Windows/System32",
        "Windows/System32/drivers",
        "Windows/System32/drivers/etc",
        "Windows/System32/config",
        "Windows/System32/catroot",
        "Windows/System32/catroot2",
        "Windows/System32/spool",
        "Windows/System32/spool/drivers",
        "Windows/System32/spool/SERVERS",
        "Windows/System32/spool/PRINTERS",
        "Windows/System32/Tasks",
        "Windows/System32/LogFiles",
        "Windows/System32/wbem",
        "Windows/System32/DriverStore",
        "Windows/System32/DriverStore/FileRepository",
        "Windows/System32/DriverStore/Temp",
        "Windows/System32/Boot",
        "Windows/System32/Fonts",
        "Windows/System32/Media",
        "Windows/System32/IME",
        "Windows/System32/CodeIntegrity",
        "Windows/System32/Consistency",
        "Windows/System32/Security",
        "Windows/System32/Logs",
        "Windows/System32/Sysnative",
        "Windows/System32/WinSxS",
        "Windows/System32/en-US",
        "Windows/System32/zh-CN",
        "Windows/System32/WindowsPowerShell/v1.0",
        "Windows/SysWOW64",
        "Windows/WinSxS",
        "Windows/WinSxS/Manifests",
        "Windows/assembly",
        "Windows/Microsoft.NET",
        "Windows/Help",
        "Windows/Web",
        "Windows/Web/Wallpaper",
        "Windows/Resources",
        "Windows/servicing",
        "Windows/Temp",
        "Windows/ShellNew",
        "Windows/apppatch",
        "Windows/debug",
        "Windows/Downloaded Program Files",
        "Windows/globalization",
        "Windows/migration",
        "Windows/OCR",
        "Windows/Performance",
        "Windows/PLA",
        "Windows/Policy",
        "Windows/Prefetch",
        "Windows/Registration",
        "Windows/Repair",
        "Windows/schemas",
        "Windows/ServiceProfiles",
        "Windows/setup",
        "Windows/Speech",
        "Windows/systemprofile",
        "Windows/TAPI",
        "Windows/tracing",
        "Windows/twain_32",
        "Windows/WaaS",
        "Windows/IME",
        "Program Files",
        "Program Files/Common Files",
        "Program Files/Windows NT",
        "Program Files/WindowsPowerShell",
        "Program Files (x86)",
        "Program Files (x86)/Common Files",
        "ProgramData",
        "ProgramData/Microsoft",
        "ProgramData/Microsoft/Windows",
        "ProgramData/Microsoft/Windows/Start Menu/Programs",
        "ProgramData/Microsoft/Windows/Start Menu/Programs/Startup",
        "Users",
        "Users/Public",
        "Users/Public/Desktop",
        "Users/Public/Documents",
        "Users/Public/Downloads",
        "Users/Public/Music",
        "Users/Public/Pictures",
        "Users/Public/Videos",
        "Users/Administrator",
        "Users/Administrator/Desktop",
        "Users/Administrator/Documents",
        "Users/Administrator/Downloads",
        "Users/Administrator/Music",
        "Users/Administrator/Pictures",
        "Users/Administrator/Videos",
        "Users/Administrator/Contacts",
        "Users/Administrator/Favorites",
        "Users/Administrator/Links",
        "Users/Administrator/Saved Games",
        "Users/Administrator/Searches",
        "Users/Administrator/AppData",
        "Users/Administrator/AppData/Roaming",
        "Users/Administrator/AppData/Local",
        "Users/Administrator/AppData/LocalLow",
        "Users/Administrator/AppData/Local/Temp",
        "Users/Default",
        "PerfLogs",
        "Recovery",
        "Boot",
        "EFI",
        "EFI/Microsoft",
        "EFI/Microsoft/Boot",
        "\$Recycle.Bin",
        "System Volume Information",
    )

    private val usrTree = listOf(
        usrDir,
        binDir,
        File(usrDir, "lib/wine"),
        File(usrDir, "share/wine"),
        File(usrDir, "lib/x11"),
        File(usrDir, "tmp"),
        File(usrDir, "etc"),
    )

    fun ensure() {
        if (!filesDir.exists()) filesDir.mkdirs()

        for (d in usrTree) if (!d.exists()) d.mkdirs()
        for (d in listOf(tmpDir, homeDir, logDir, compDir, dosDevices, driveC, driveD, driveE)) {
            if (!d.exists()) d.mkdirs()
        }
        for (rel in winTree) {
            val d = File(driveC, rel)
            if (!d.exists()) d.mkdirs()
        }
        // D: / E: 基本骨架
        for (rel in listOf("Program Files", "Program Files (x86)", "ProgramData", "Users", "Temp", "Games", "Download")) {
            val d = File(driveD, rel)
            if (!d.exists()) d.mkdirs()
        }
        for (rel in listOf("Music", "Pictures", "Movies", "Download", "Documents")) {
            val d = File(driveE, rel)
            if (!d.exists()) d.mkdirs()
        }
        // Wine 兼容：drive_c -> c；dosdevices/{c:,d:,e:,z:}
        link(File(filesDir, "drive_c"), "c")
        link(File(dosDevices, "c:"), "../c")
        link(File(dosDevices, "d:"), "../d")
        link(File(dosDevices, "e:"), "../e")
        link(File(dosDevices, "z:"), "/")
    }

    private fun link(link: File, target: String) {
        try {
            Os.symlink(target, link.absolutePath)
        } catch (_: Exception) {
        }
    }

    fun banner(): String = buildString {
        append("\r\n")
        append("  WinShell ").append(Version.NAME).append("  (").append(Version.PACKAGE).append(")\r\n")
        append("  C: ").append(driveC.absolutePath).append("\r\n")
        append("  D: ").append(driveD.absolutePath).append("\r\n")
        append("  E: ").append(driveE.absolutePath).append("\r\n")
    }
}

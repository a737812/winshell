package io.win

import android.content.res.AssetManager
import android.system.Os
import java.io.BufferedInputStream
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.util.zip.GZIPInputStream

/**
 * 组件安装器（类似 Termux 的 pkg）：
 *  1. 优先使用 APK 内内置的 assets/wine.wcp.tar.gz（零下载、秒装）
 *  2. 没有内置时从 GitHub Releases components 仓下载（断点续传 + 进度）
 *  3. 解压优先调用系统 tar（原生速度），否则流式 Java 解压（不整包进内存）
 */
class ComponentStore(private val prefix: Prefix) {

    data class Comp(
        val type: String,
        val name: String,
        val fileName: String,
        val url: String,
        val approxMb: Int,
        val asset: String,
        val key: String,
        val bin: String
    )

    companion object {
        const val BASE = "https://github.com/a737812/winshell/releases/download/components/"
        val WINE = Comp(
            "Wine",
            "Wine proton-exp-11.0 (generic arm64)",
            "wine-proton-exp-11.0-generic.wcp.tar.gz",
            BASE + "wine-proton-exp-11.0-generic.wcp.tar.gz",
            80,
            "wine.wcp.tar.gz",
            "wine",
            "wine"
        )
        val FEX = Comp(
            "FEX",
            "FEX-Emu aarch64（x64 模块转译）",
            "fex-generic-aarch64.wcp.tar.gz",
            BASE + "fex-generic-aarch64.wcp.tar.gz",
            30,
            "fex.tar.gz",
            "fex",
            "libarm64ecfex.dll"
        )
        val DXVK = Comp(
            "DXVK",
            "DXVK（D3D9/10/11 → Vulkan）",
            "dxvk.tar.gz",
            BASE + "dxvk.tar.gz",
            20,
            "dxvk.tar.gz",
            "dxvk",
            "d3d11.dll"
        )
        val VKD3D = Comp(
            "VKD3D",
            "VKD3D-Proton（D3D12 → Vulkan）",
            "vkd3d.tar.gz",
            BASE + "vkd3d.tar.gz",
            15,
            "vkd3d.tar.gz",
            "vkd3d",
            "d3d12.dll"
        )
        val TURNIP = Comp(
            "TURNIP",
            "Mesa Turnip Vulkan 驱动（Adreno）",
            "turnip.tar.gz",
            BASE + "turnip.tar.gz",
            25,
            "turnip.tar.gz",
            "turnip",
            "libvulkan_freedreno.so"
        )
        val XSERVER = Comp(
            "XSERVER",
            "内置 XServer（X11 unix socket）",
            "xserver.tar.gz",
            BASE + "xserver.tar.gz",
            10,
            "xserver.tar.gz",
            "xserver",
            "Xvfb"
        )
        val CATALOG: List<Comp> = listOf(WINE, FEX, DXVK, VKD3D, TURNIP, XSERVER)
    }

    private var assetManager: AssetManager? = null

    fun bindAssets(am: AssetManager) {
        assetManager = am
    }

    fun isWineInstalled(): Boolean = File(prefix.usrDir, "bin/wine").exists()

    fun isInstalled(c: Comp): Boolean {
        // 安装完成标记优先（最可靠），其次按关键文件路径探测
        if (File(prefix.usrDir, ".installed/" + c.key).exists()) return true
        if (File(prefix.usrDir, "bin/" + c.bin).exists()) return true
        if (File(prefix.usrDir, "bin/" + c.key).exists()) return true
        if (File(prefix.driveC, "Windows/System32/" + c.bin).exists()) return true
        if (File(prefix.usrDir, "lib/" + c.bin).exists()) return true
        val w = File(prefix.usrDir, "bin/wine")
        return c.key == "wine" && w.exists()
    }

    /** 内置在 APK assets 里的组件数量（引导页展示用） */
    fun builtinCount(): Int = CATALOG.count { hasBuiltin(it) }

    fun hasBuiltin(c: Comp): Boolean {
        val am = assetManager ?: return false
        // 直接尝试打开资产文件，比 list("") 在各个 ROM 上更可靠
        return try {
            am.open(c.asset).use { _ -> true }
        } catch (_: Exception) {
            false
        }
    }

    /**
     * 安装组件。
     * allowDownload=false 时只允许使用 APK 内置资产，绝不联网下载（避免后台偷偷下载）；
     * 只有用户显式执行 `component install <组件>` 时才传 true。
     */
    fun install(c: Comp, log: (String) -> Unit, allowDownload: Boolean = false) {
        prefix.ensure()
        val dest = prefix.usrDir
        if (hasBuiltin(c)) {
            log("  extracting built-in ${c.name} (no download)...\r\n")
            assetManager!!.open(c.asset).use { ins ->
                extractStream(ins, dest, log)
            }
            finish(c, log)
            return
        }
        if (!allowDownload) {
            throw IOException("${c.name} 未内置在 APK 中，已取消自动下载；需要时请输入 component install ${c.key}")
        }
        val cache = File(prefix.tmpDir, "components").apply { mkdirs() }
        val tgz = File(cache, c.fileName)
        val expect = c.approxMb.toLong() * 1024L * 1024L
        if (!tgz.exists() || (expect > 0 && tgz.length() < expect / 4)) {
            log("  downloading ${c.name} (~${c.approxMb} MB)...\r\n")
            download(c.url, tgz, log)
        } else {
            log("  using cached ${c.fileName} (${tgz.length() / 1024 / 1024} MB)\r\n")
        }
        log("  extracting...\r\n")
        if (!extractSystemTar(tgz, dest, log)) {
            tgz.inputStream().use { ins -> extractStream(ins, dest, log) }
        }
        try {
            tgz.delete()
        } catch (_: Exception) {
        }
        finish(c, log)
    }

    private fun finish(c: Comp, log: (String) -> Unit) {
        val bin = File(prefix.usrDir, "bin")
        try {
            bin.mkdirs()
            // FEX 的 .wcp 是平铺结构：把两个 FEX DLL 放进 bin/（与 wine 同目录，Wine 从那里加载）
            if (c.key == "fex") {
                for (n in listOf("libarm64ecfex.dll", "libwow64fex.dll", "FEXOfflineCompiler64.exe", "FEXOfflineCompiler32.exe")) {
                    val src = File(prefix.usrDir, n)
                    if (src.exists()) {
                        src.copyTo(File(bin, n), overwrite = true)
                        src.delete()
                    }
                }
            }
            // 通用：Vessel .wcp 的 system32/ syswow64/ 子目录与顶层平铺文件都归位
            if (c.key != "fex") {
                val sys32 = File(prefix.driveC, "Windows/System32")
                sys32.mkdirs()
                val wow64 = File(prefix.driveC, "Windows/SysWOW64")
                wow64.mkdirs()
                val lib = File(prefix.usrDir, "lib")
                lib.mkdirs()
                val sub32 = File(prefix.usrDir, "system32")
                if (sub32.isDirectory) {
                    sub32.listFiles()?.forEach { f ->
                        if (f.isFile && f.name.lowercase().endsWith(".dll")) {
                            f.copyTo(File(sys32, f.name), overwrite = true)
                        }
                    }
                    sub32.deleteRecursively()
                }
                val sub64 = File(prefix.usrDir, "syswow64")
                if (sub64.isDirectory) {
                    sub64.listFiles()?.forEach { f ->
                        if (f.isFile && f.name.lowercase().endsWith(".dll")) {
                            f.copyTo(File(wow64, f.name), overwrite = true)
                        }
                    }
                    sub64.deleteRecursively()
                }
                prefix.usrDir.listFiles()?.forEach { f ->
                    if (f.isFile) {
                        val n = f.name.lowercase()
                        if (n.endsWith(".dll")) {
                            f.copyTo(File(sys32, f.name), overwrite = true)
                            f.delete()
                        } else if (n.endsWith(".so")) {
                            f.copyTo(File(lib, f.name), overwrite = true)
                            f.delete()
                        }
                    }
                }
            }
            if (c.key == "turnip") {
                // 生成 Vulkan ICD 描述，Wine 启动时通过 VK_ICD_FILENAMES 指向它
                val lib = File(prefix.usrDir, "lib/libvulkan_freedreno.so")
                if (lib.isFile) {
                    val json = "{\n  \"file_format_version\": \"1.0.0\",\n  \"ICD\": {\n    \"library_path\": \"" +
                        lib.absolutePath + "\",\n    \"api_version\": \"1.4.0\"\n  }\n}\n"
                    File(prefix.usrDir, "lib/vulkan_icd.json").writeText(json)
                }
            }
            bin.listFiles()?.forEach { it.setExecutable(true, false) }
        } catch (_: Exception) {
        }
        try {
            val mark = File(prefix.usrDir, ".installed/" + c.key)
            mark.parentFile?.mkdirs()
            mark.writeText("installed at " + System.currentTimeMillis())
        } catch (_: Exception) {
        }
        log("  ${c.type} installed: ${bin.absolutePath}/${c.bin}\r\n")
    }

    // ---------------- 下载（Range 断点续传 + 进度） ----------------

    private fun download(url: String, dst: File, log: (String) -> Unit) {
        val tmp = File(dst.absolutePath + ".part")
        var have = if (tmp.exists()) tmp.length() else 0L
        var u = URL(url)
        var conn: HttpURLConnection
        var hops = 0
        while (true) {
            conn = (u.openConnection() as HttpURLConnection)
            conn.instanceFollowRedirects = false
            conn.connectTimeout = 30000
            conn.readTimeout = 60000
            conn.setRequestProperty("User-Agent", "WinShell/" + Version.NAME)
            if (have > 0) conn.setRequestProperty("Range", "bytes=$have-")
            val code = conn.responseCode
            if (code in 300..399) {
                val loc = conn.getHeaderField("Location")
                conn.disconnect()
                if (loc == null || hops >= 8) throw IOException("redirect error $code")
                u = URL(loc)
                hops++
                continue
            }
            if (code == 416) {
                conn.disconnect()
                if (!tmp.renameTo(dst)) throw IOException("rename failed")
                return
            }
            if (code != 200 && code != 206) throw IOException("HTTP $code")
            if (code == 200) {
                have = 0L
            }
            break
        }
        val total = conn.contentLengthLong + have
        conn.inputStream.use { ins ->
            val out = FileOutputStream(tmp, have > 0)
            try {
                val buf = ByteArray(1024 * 1024)
                var lastPct = -1
                var done = have
                var lastLog = System.currentTimeMillis()
                while (true) {
                    val n = ins.read(buf)
                    if (n < 0) break
                    out.write(buf, 0, n)
                    done += n
                    val pct = if (total > 0) ((done * 100) / total).toInt() else -1
                    if (pct != lastPct && System.currentTimeMillis() - lastLog > 400) {
                        lastPct = pct
                        lastLog = System.currentTimeMillis()
                        if (pct >= 0) log("  downloading... $pct% (${done / 1024 / 1024}/${total / 1024 / 1024} MB)\r")
                    }
                }
                out.flush()
            } finally {
                out.close()
            }
        }
        if (!tmp.renameTo(dst)) throw IOException("rename failed")
    }

    // ---------------- 解压：系统 tar 优先 ----------------

    private fun extractSystemTar(gz: File, dest: File, log: (String) -> Unit): Boolean {
        val tar = File("/system/bin/tar")
        if (!tar.exists() || !tar.canExecute()) return false
        return try {
            dest.mkdirs()
            val p = ProcessBuilder(tar.absolutePath, "-xzf", gz.absolutePath, "-C", dest.absolutePath)
                .redirectErrorStream(true)
                .start()
            val out = p.inputStream.bufferedReader().readText()
            val rc = p.waitFor()
            if (rc != 0) {
                log("  (system tar exit $rc, fallback)\r\n")
                false
            } else {
                log("  extracted with system tar\r\n")
                true
            }
        } catch (_: Exception) {
            false
        }
    }

    // ---------------- Java 流式解压（大缓冲、不整包进内存、symlink 延后） ----------------

    private fun readFully(ins: InputStream, buf: ByteArray): Boolean {
        var off = 0
        while (off < buf.size) {
            val n = ins.read(buf, off, buf.size - off)
            if (n < 0) return false
            off += n
        }
        return true
    }

    private fun skipFully(ins: InputStream, count: Long) {
        var remain = count
        val buf = ByteArray(64 * 1024)
        while (remain > 0) {
            val n = ins.read(buf, 0, minOf(buf.size.toLong(), remain).toInt())
            if (n < 0) break
            remain -= n
        }
    }

    private fun parseOctal(hdr: ByteArray, off: Int, len: Int): Long {
        var v = 0L
        var i = off
        val end = off + len
        while (i < end) {
            val b = hdr[i].toInt() and 0xFF
            if (b == 0 || b == ' '.code) {
                if (v > 0L) break
                i++
                continue
            }
            if (b < '0'.code || b > '7'.code) break
            v = v * 8 + (b - '0'.code)
            i++
        }
        return v
    }

    private class Symlink(val target: File, val link: String)

    private fun extractStream(raw: InputStream, dest: File, log: (String) -> Unit) {
        dest.mkdirs()
        val rootPath = dest.canonicalPath
        val symlinks = ArrayList<Symlink>()
        var entries = 0
        GZIPInputStream(BufferedInputStream(raw, 1 shl 20), 1 shl 20).use { zin ->
            val hdr = ByteArray(512)
            val buf = ByteArray(1 shl 20)
            var longName: String? = null
            var paxPath: String? = null
            while (true) {
                if (!readFully(zin, hdr)) break
                if (hdr[0].toInt() == 0) break
                val rawName = String(hdr, 0, 100, Charsets.UTF_8).substringBefore('\u0000')
                val prefixField = String(hdr, 345, 155, Charsets.UTF_8).substringBefore('\u0000')
                val size = parseOctal(hdr, 124, 12)
                val type = hdr[156].toInt().toChar()
                val linkName = String(hdr, 157, 100, Charsets.UTF_8).substringBefore('\u0000')
                val hdrName = if (prefixField.isNotEmpty()) "$prefixField/$rawName" else rawName
                val pad = ((512 - (size % 512)) % 512)

                if (type == 'L' || type == 'x' || type == 'g' || type == 'K') {
                    val data = if (size > 0 && size < (1L shl 22)) {
                        val b = ByteArray(size.toInt())
                        var off = 0
                        while (off < b.size) {
                            val n = zin.read(b, off, b.size - off)
                            if (n < 0) break
                            off += n
                        }
                        b
                    } else {
                        skipFully(zin, size)
                        null
                    }
                    if (pad > 0) skipFully(zin, pad)
                    if (data != null) {
                        when (type) {
                            'L' -> longName = String(data, Charsets.UTF_8).substringBefore('\u0000').trim()
                            'x' -> paxPath = parsePaxPath(data)
                            else -> {}
                        }
                    }
                    continue
                }

                val name0 = longName ?: paxPath ?: hdrName
                longName = null
                paxPath = null
                var name = name0
                while (name.startsWith("./")) name = name.substring(2)
                name = name.trimStart('/')
                val safe = name.isNotEmpty() && !name.contains("..")
                val target = File(dest, name)
                val inside = try {
                    target.canonicalPath.startsWith(rootPath)
                } catch (_: Exception) {
                    false
                }

                when (type) {
                    '5' -> {
                        if (safe && inside) target.mkdirs()
                        skipFully(zin, size + pad)
                    }
                    '2' -> {
                        if (safe && inside) symlinks.add(Symlink(target, linkName))
                        skipFully(zin, size + pad)
                    }
                    '0', '\u0000' -> {
                        if (!safe || !inside) {
                            skipFully(zin, size + pad)
                            continue
                        }
                        target.parentFile?.mkdirs()
                        var remain = size
                        val fos = FileOutputStream(target)
                        try {
                            while (remain > 0) {
                                val n = zin.read(buf, 0, minOf(buf.size.toLong(), remain).toInt())
                                if (n < 0) break
                                fos.write(buf, 0, n)
                                remain -= n
                            }
                        } finally {
                            fos.close()
                        }
                        if (pad > 0) skipFully(zin, pad)
                        entries++
                        if (entries % 400 == 0) {
                            log("  extracting... $entries files\r")
                        }
                    }
                    else -> skipFully(zin, size + pad)
                }
            }
        }
        for (s in symlinks) {
            try {
                s.target.parentFile?.mkdirs()
                if (!s.target.exists()) Os.symlink(s.link, s.target.absolutePath)
            } catch (_: Exception) {
            }
        }
        log("  extracted $entries files, ${symlinks.size} symlinks\r\n")
    }

    private fun parsePaxPath(data: ByteArray): String? {
        var i = 0
        while (i < data.size) {
            var sp = i
            while (sp < data.size && data[sp] != ' '.code.toByte()) sp++
            if (sp >= data.size) break
            val lenStr = String(data, i, sp - i, Charsets.US_ASCII)
            val len = lenStr.toIntOrNull() ?: break
            if (len <= 0) break
            val recEnd = minOf(data.size, i + len)
            val rec = String(data, sp + 1, maxOf(0, recEnd - sp - 1), Charsets.UTF_8)
            if (rec.startsWith("path=")) {
                return rec.substring(5).trimEnd('\n', '\u0000')
            }
            i += len
        }
        return null
    }
}

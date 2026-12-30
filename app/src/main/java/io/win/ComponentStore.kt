package io.win

import android.system.Os
import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.util.zip.GZIPInputStream

/**
 * 组件安装器（类似 Termux 的 pkg）：
 * 从 GitHub Releases 的 components 仓下载组件 tar.gz，解到 files/usr（bin / lib / share）。
 */
class ComponentStore(private val prefix: Prefix) {

    data class Comp(val type: String, val name: String, val fileName: String, val url: String, val approxMb: Int)

    companion object {
        const val BASE = "https://github.com/a737812/winshell/releases/download/components/"
        val WINE = Comp(
            "Wine",
            "Wine proton-exp-11.0 (generic arm64)",
            "wine-proton-exp-11.0-generic.wcp.tar.gz",
            BASE + "wine-proton-exp-11.0-generic.wcp.tar.gz",
            80
        )
    }

    fun isWineInstalled(): Boolean = File(prefix.usrDir, "bin/wine").exists()

    fun install(c: Comp, log: (String) -> Unit) {
        prefix.ensure()
        val cache = File(prefix.tmpDir, "components").apply { mkdirs() }
        val tgz = File(cache, c.fileName)
        if (!tgz.exists() || tgz.length() < 1024) {
            log("  downloading ${c.name} (~${c.approxMb} MB)...\r\n")
            download(c.url, tgz)
        }
        log("  extracting...\r\n")
        extractTarGz(tgz, prefix.usrDir)
        val bin = File(prefix.usrDir, "bin")
        bin.listFiles()?.forEach { try { it.setExecutable(true, false) } catch (_: Exception) {} }
        try { tgz.delete() } catch (_: Exception) {}
        log("  wine installed: ${bin.absolutePath}/wine\r\n")
    }

    private fun download(url: String, dst: File) {
        val tmp = File(dst.absolutePath + ".part")
        var u = URL(url)
        var conn: HttpURLConnection
        var hops = 0
        while (true) {
            conn = (u.openConnection() as HttpURLConnection)
            conn.instanceFollowRedirects = false
            conn.connectTimeout = 30000
            conn.readTimeout = 60000
            conn.setRequestProperty("User-Agent", "WinShell/" + Version.NAME)
            val code = conn.responseCode
            if (code in 300..399) {
                val loc = conn.getHeaderField("Location")
                conn.disconnect()
                if (loc == null || hops >= 8) throw IOException("redirect error $code")
                u = URL(loc)
                hops++
                continue
            }
            if (code != 200) throw IOException("HTTP $code")
            break
        }
        conn.inputStream.use { ins ->
            FileOutputStream(tmp).use { out ->
                val buf = ByteArray(64 * 1024)
                while (true) {
                    val n = ins.read(buf)
                    if (n < 0) break
                    out.write(buf, 0, n)
                }
            }
        }
        if (!tmp.renameTo(dst)) throw IOException("rename failed")
    }

    // ---------------- tar.gz 解包（内置 GZIP + 极简 tar 读取） ----------------

    private fun readFully(ins: InputStream, buf: ByteArray): Boolean {
        var off = 0
        while (off < buf.size) {
            val n = ins.read(buf, off, buf.size - off)
            if (n < 0) return false
            off += n
        }
        return true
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

    private fun extractTarGz(gz: File, dest: File) {
        dest.mkdirs()
        val rootPath = dest.canonicalPath
        GZIPInputStream(BufferedInputStream(gz.inputStream(), 65536), 65536).use { zin ->
            val hdr = ByteArray(512)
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

                var data: ByteArray? = null
                if (size > 0) {
                    val bos = ByteArrayOutputStream()
                    var remain = size
                    val buf = ByteArray(64 * 1024)
                    while (remain > 0) {
                        val n = zin.read(buf, 0, minOf(buf.size.toLong(), remain).toInt())
                        if (n < 0) break
                        bos.write(buf, 0, n)
                        remain -= n
                    }
                    val pad = ((512 - (size % 512)) % 512).toInt()
                    if (pad > 0) readFully(zin, ByteArray(pad))
                    data = bos.toByteArray()
                }

                when (type) {
                    'L' -> {
                        if (data != null) longName = String(data, Charsets.UTF_8).substringBefore('\u0000').trim()
                        continue
                    }
                    'x' -> {
                        if (data != null) paxPath = parsePaxPath(data)
                        continue
                    }
                    'g' -> continue
                }

                val name0 = longName ?: paxPath ?: hdrName
                longName = null
                paxPath = null
                var name = name0
                while (name.startsWith("./")) name = name.substring(2)
                name = name.trimStart('/')
                if (name.isEmpty() || name.contains("..")) continue
                val target = File(dest, name)
                if (!target.canonicalPath.startsWith(rootPath)) continue

                when (type) {
                    '5' -> target.mkdirs()
                    '0', '\u0000' -> {
                        if (data != null) {
                            target.parentFile?.mkdirs()
                            FileOutputStream(target).use { it.write(data) }
                        }
                    }
                    '2' -> {
                        try {
                            target.parentFile?.mkdirs()
                            if (!target.exists()) Os.symlink(linkName, target.absolutePath)
                        } catch (_: Exception) {
                        }
                    }
                }
            }
        }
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

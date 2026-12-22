package com.levochkaa.openarc.engine.webview.check

import android.content.res.AssetManager
import android.util.Base64
import java.io.IOException
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketException
import kotlin.concurrent.thread

/** A web server on this device, so the engine is checked over HTTP without a network. */
internal class CheckServer(private val assets: AssetManager) {
    private val socket = ServerSocket(0, 50, InetAddress.getByName("127.0.0.1"))
    val url = "http://127.0.0.1:${socket.localPort}"

    init {
        thread(isDaemon = true) {
            while (true) {
                val client = try {
                    socket.accept()
                } catch (_: SocketException) {
                    return@thread
                }
                thread(isDaemon = true) {
                    try {
                        client.use(::serve)
                    } catch (_: IOException) {
                        // The page or the transfer hung up.
                    }
                }
            }
        }
    }

    fun close() = socket.close()

    private fun serve(client: Socket) {
        val reader = client.getInputStream().bufferedReader()
        val path = reader.readLine()?.split(' ')?.getOrNull(1) ?: return
        val headers = generateSequence { reader.readLine()?.ifEmpty { null } }
            .associate { it.substringBefore(':').lowercase() to it.substringAfter(':').trim() }
        val output = client.getOutputStream()
        fun send(status: String, type: String, body: ByteArray, vararg extra: String, pauseMillis: Long = 0) {
            val head = listOf("HTTP/1.1 $status", "Content-Type: $type", "Content-Length: ${body.size}", "Connection: close") + extra
            output.write((head.joinToString("\r\n") + "\r\n\r\n").toByteArray())
            for (part in body.toList().chunked(64 * 1024)) {
                output.write(part.toByteArray())
                output.flush()
                if (pauseMillis > 0) Thread.sleep(pauseMillis)
            }
        }
        when (path) {
            "/secret" -> {
                val expected = "Basic " + Base64.encodeToString("lev:right".toByteArray(), Base64.NO_WRAP)
                if (headers["authorization"] == expected) send("200 OK", "text/html", "<title>Secret</title>in".toByteArray())
                else send("401 Unauthorized", "text/html", "no".toByteArray(), "WWW-Authenticate: Basic realm=\"Garden\"")
            }
            "/file" -> {
                val from = headers["range"]?.removePrefix("bytes=")?.removeSuffix("-")?.toInt()
                val rest = FILE.copyOfRange(from ?: 0, FILE.size)
                val name = "Content-Disposition: attachment; filename=\"bericht.bin\""
                send(if (from == null) "200 OK" else "206 Partial Content", "application/octet-stream", rest, name, "ETag: \"1\"", pauseMillis = 40)
            }
            "/cookie" -> send("200 OK", "text/html", "<title>${headers["cookie"].orEmpty()}</title>c".toByteArray(), "Set-Cookie: seen=yes; Max-Age=600")
            "/agent" -> send("200 OK", "text/html", "<title>${headers["user-agent"].orEmpty()}</title>a".toByteArray())
            "/icon.svg" -> send("200 OK", "image/svg+xml", SVG.toByteArray())
            "/touch.png", "/ads/pixel.png" -> send("200 OK", "image/png", Base64.decode(PIXEL, Base64.DEFAULT))
            "/popup.html" -> send("200 OK", "text/html", "<title>Popup</title><button onclick=\"window.close()\">Close</button>".toByteArray())
            else -> try {
                send("200 OK", "text/html", assets.open("engine-check$path").use { it.readBytes() })
            } catch (_: IOException) {
                send("404 Not Found", "text/html", "<title>Missing</title>".toByteArray())
            }
        }
    }

    companion object {
        val FILE = ByteArray(2_000_000) { (it * 31 % 251).toByte() }
        private const val SVG = "<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32'><circle cx='16' cy='16' r='16' fill='red'/></svg>"
        private const val PIXEL = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
    }
}

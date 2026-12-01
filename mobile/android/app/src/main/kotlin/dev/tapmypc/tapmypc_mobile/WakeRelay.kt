package dev.tapmypc.tapmypc_mobile

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.RouteInfo
import android.os.Build
import android.os.SystemClock
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import io.flutter.plugin.common.StandardMethodCodec
import java.io.BufferedInputStream
import java.io.IOException
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.URI
import java.util.Locale

/** Small HTTP API transport, restricted to an explicitly routed VPN destination.
 * No process-wide binding, redirects, DNS resolution, proxy, or LAN fallback.
 * Raw sockets keep the app-wide cleartext HTTP policy disabled for WebViews.
 */
internal fun registerWakeRelay(context: Context, engine: FlutterEngine) {
    val messenger = engine.dartExecutor.binaryMessenger
    MethodChannel(messenger, "dev.tapmypc/wake_relay", StandardMethodCodec.INSTANCE,
        messenger.makeBackgroundTaskQueue()).setMethodCallHandler { call, result ->
        if (call.method == "secureRequest") {
            secureWakeRelayRequest(context, call, result)
            return@setMethodCallHandler
        }
        if (call.method != "request") {
            result.notImplemented()
            return@setMethodCallHandler
        }
        var submitted = false
        try {
            val uri = URI(call.argument<String>("endpoint") ?: "")
            val octets = uri.host?.split('.')?.map { it.toIntOrNull() }
            require(uri.scheme == "http" && uri.rawUserInfo == null && uri.rawQuery == null &&
                uri.rawFragment == null && uri.rawPath.orEmpty() in listOf("", "/") &&
                octets?.size == 4 && octets.all { it != null && it in 0..255 } &&
                octets[0] == 100 && octets[1]!! in 64..127)
            val port = if (uri.port == -1) 80 else uri.port
            require(port in 1..65535)
            val path = call.argument<String>("path") ?: ""
            val body = call.argument<String>("body")
            val method = if (body == null) "GET" else "POST"
            require("$method $path" in setOf("GET /api/auth/challenge", "POST /api/auth/login",
                "POST /api/auth/logout", "GET /api/wol", "POST /api/wol/send"))
            val bytes = body?.toByteArray(Charsets.UTF_8) ?: byteArrayOf()
            require(bytes.size <= 1024)
            val cookie = call.argument<String>("cookie")
            require(cookie == null || Regex("ts_session=[A-Za-z0-9_-]{16,128}").matches(cookie))
            val address = InetAddress.getByAddress(octets!!.map { it!!.toByte() }.toByteArray())
            val manager = context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
            val network = manager.activeNetwork
            val caps = manager.getNetworkCapabilities(network)
            val route = manager.getLinkProperties(network)?.routes?.filter { it.matches(address) }
                ?.maxByOrNull { it.destination.prefixLength }
            if (network == null || caps?.hasTransport(NetworkCapabilities.TRANSPORT_VPN) != true ||
                route == null || (Build.VERSION.SDK_INT >= 33 && route.type != RouteInfo.RTN_UNICAST)) {
                result.error("relay_vpn", "Connect Tailscale and allow TapMyPC to use its VPN before contacting the relay.", null)
                return@setMethodCallHandler
            }
            network.socketFactory.createSocket().use { socket ->
                val deadline = SystemClock.elapsedRealtime() + 13000
                fun remaining(): Int {
                    val left = deadline - SystemClock.elapsedRealtime()
                    if (left <= 0) throw IOException("Relay response deadline")
                    return minOf(8000, left.toInt())
                }
                socket.soTimeout = 8000
                socket.connect(InetSocketAddress(address, port), 5000)
                val output = socket.getOutputStream()
                val header = buildString {
                    append("$method $path HTTP/1.1\r\nHost: ${uri.host}:$port\r\n")
                    append("Connection: close\r\nAccept: application/json\r\n")
                    if (cookie != null) append("Cookie: $cookie\r\n")
                    if (body != null) append("Content-Type: application/json\r\nContent-Length: ${bytes.size}\r\n")
                    append("\r\n")
                }
                // From this point a wake operation may have reached the board.
                submitted = path == "/api/wol/send"
                output.write(header.toByteArray(Charsets.US_ASCII))
                output.write(bytes)
                output.flush()
                val input = BufferedInputStream(socket.getInputStream())
                var headerSize = 0
                fun line(): String {
                    val data = StringBuilder()
                    while (true) {
                        socket.soTimeout = remaining()
                        val c = input.read()
                        if (c == -1 || ++headerSize > 8192) throw IOException("Invalid relay headers")
                        if (c == 10) return data.toString().removeSuffix("\r")
                        data.append(c.toChar())
                    }
                }
                val statusLine = line()
                val match = Regex("HTTP/1\\.[01] ([0-9]{3})(?: .*)?").matchEntire(statusLine)
                    ?: throw IOException("Invalid relay status")
                val status = match.groupValues[1].toInt()
                val headers = mutableMapOf<String, String>()
                while (true) {
                    val entry = line()
                    if (entry.isEmpty()) break
                    val colon = entry.indexOf(':')
                    if (colon < 1) throw IOException("Invalid relay header")
                    val key = entry.substring(0, colon).lowercase(Locale.ROOT)
                    if (headers.containsKey(key)) throw IOException("Duplicate relay header")
                    headers[key] = entry.substring(colon + 1).trim()
                }
                // This adapter supports the bounded Content-Length replies of the verified API.
                if (headers.containsKey("transfer-encoding") || headers.containsKey("content-encoding"))
                    throw IOException("Unsupported relay framing")
                val length = headers["content-length"]?.toIntOrNull()
                    ?.takeIf { it in 0..16384 } ?: throw IOException("Invalid relay length")
                val response = ByteArray(length)
                var offset = 0
                while (offset < length) {
                    socket.soTimeout = remaining()
                    val count = input.read(response, offset, length - offset)
                    if (count < 0) throw IOException("Truncated relay response")
                    offset += count
                }
                val session = headers["set-cookie"]?.substringBefore(';')
                result.success(mapOf("status" to status,
                    "body" to response.toString(Charsets.UTF_8), "cookie" to session))
            }
        } catch (_: IllegalArgumentException) {
            result.error("relay_settings", "Check the relay’s numeric Tailscale address and saved settings.", null)
        } catch (_: Exception) {
            result.error("relay_connection", if (submitted)
                "Wake delivery is unknown. The request was not retried. Check the PC before sending again."
                else "Could not reach the relay. Check Tailscale, its address, and access settings.", null)
        }
    }
}

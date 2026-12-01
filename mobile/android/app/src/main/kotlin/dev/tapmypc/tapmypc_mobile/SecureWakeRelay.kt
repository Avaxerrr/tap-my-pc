package dev.tapmypc.tapmypc_mobile

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.RouteInfo
import android.os.Build
import android.os.SystemClock
import android.util.Log
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.BufferedInputStream
import java.io.IOException
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.URI
import java.net.Socket
import java.security.MessageDigest
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.Locale
import java.util.concurrent.ScheduledThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.TrustManager
import javax.net.ssl.X509TrustManager

private val relayDeadlines = ScheduledThreadPoolExecutor(1) { runnable ->
    Thread(runnable, "wake-relay-deadline").apply { isDaemon = true }
}.apply { removeOnCancelPolicy = true }

/** Explicit SPKI enrollment profile. Trust is scoped to one fresh SSLContext.
 * The TLS handshake proves possession of the pinned key before any credential.
 */
internal fun secureWakeRelayRequest(context: Context, call: MethodCall, result: MethodChannel.Result) {
    val identityRejected = AtomicBoolean(false)
    var posting = false
    var responseStarted = false
    var stage = "settings"
    var completedReply: Map<String, Any>? = null
    try {
        val uri = URI(call.argument<String>("endpoint") ?: "")
        val octets = uri.host?.split('.')?.map { it.toIntOrNull() }
        require(uri.scheme == "https" && uri.rawUserInfo == null && uri.rawQuery == null &&
            uri.rawFragment == null && uri.rawPath.orEmpty() in listOf("", "/") &&
            octets?.size == 4 && octets.all { it != null && it in 0..255 } &&
            octets[0]!! in 1..223 && octets[0] != 127)
        val port = if (uri.port == -1) 443 else uri.port
        require(port in 1..65535)
        val token = call.argument<String>("token") ?: ""
        val pin = call.argument<String>("pin") ?: ""
        require(Regex("[A-Za-z0-9._~-]{32,128}").matches(token) && Regex("[0-9a-f]{64}").matches(pin))
        val expectedPin = ByteArray(32) { pin.substring(it * 2, it * 2 + 2).toInt(16).toByte() }
        val body = call.argument<String>("body")
        posting = body != null
        val bytes = body?.toByteArray(Charsets.UTF_8) ?: byteArrayOf()
        require(bytes.size <= 1024)
        val local = call.argument<Boolean>("local") == true
        val address = InetAddress.getByAddress(octets!!.map { it!!.toByte() }.toByteArray())
        val manager = context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
        val tailnet = octets[0] == 100 && octets[1]!! in 64..127
        val network = if (local) {
            manager.allNetworks.firstOrNull { candidate ->
                val caps = manager.getNetworkCapabilities(candidate)
                !tailnet && caps?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true &&
                    !caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN) &&
                    manager.getLinkProperties(candidate)?.routes?.any { route ->
                        route.destination.prefixLength > 0 && route.matches(address) &&
                            (Build.VERSION.SDK_INT < 33 || route.type == RouteInfo.RTN_UNICAST)
                    } == true
            }
        } else manager.activeNetwork?.takeIf { candidate ->
            val caps = manager.getNetworkCapabilities(candidate)
            (!tailnet || caps?.hasTransport(NetworkCapabilities.TRANSPORT_VPN) == true) &&
                manager.getLinkProperties(candidate)?.routes?.any { route ->
                    route.matches(address) && (Build.VERSION.SDK_INT < 33 || route.type == RouteInfo.RTN_UNICAST)
                } == true
        }
        if (network == null) {
            result.error("relay_candidate", if (local) "Relay local address is not on connected Wi-Fi."
                else "Relay remote route is unavailable. Connect Tailscale for a tailnet address.", null)
            return
        }
        val active = manager.activeNetwork
        val splitLocal = local && manager.getNetworkCapabilities(active)
            ?.hasTransport(NetworkCapabilities.TRANSPORT_VPN) == true
        if (splitLocal) {
            val vpnRoute = manager.getLinkProperties(active)?.routes
                ?.filter { it.matches(address) }?.maxByOrNull { it.destination.prefixLength }
            if (vpnRoute != null && (Build.VERSION.SDK_INT < 33 || vpnRoute.type != RouteInfo.RTN_THROW)) {
                result.error("relay_candidate", "The VPN routes this local relay address away from Wi-Fi.", null)
                return
            }
        }
        val trust = object : X509TrustManager {
            override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
            override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) {
                throw CertificateException("Client authentication unsupported")
            }
            override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
                try {
                    if (chain.isEmpty() || chain.size > 8 || chain.any { it.encoded.size > 65536 })
                        throw CertificateException("Invalid relay certificate")
                    chain[0].checkValidity()
                    val actual = MessageDigest.getInstance("SHA-256").digest(chain[0].publicKey.encoded)
                    if (!MessageDigest.isEqual(actual, expectedPin)) throw CertificateException("Different relay key")
                } catch (error: Exception) {
                    identityRejected.set(true)
                    throw CertificateException("Relay key or certificate validity mismatch", error)
                }
            }
        }
        val tlsContext = SSLContext.getInstance("TLS").apply { init(null, arrayOf<TrustManager>(trust), null) }
        stage = "socket"
        // Like direct local WoL, respect Android's split-tunnel routing while
        // a VPN is active. Physical Wi-Fi binding may be forbidden by its policy.
        // Without a VPN, bind explicitly to the verified connected Wi-Fi route.
        (if (splitLocal) Socket() else network.socketFactory.createSocket()).use { raw ->
            val budget = if (posting) 6000L else 4000L
            val deadline = SystemClock.elapsedRealtime() + budget
            val closer = relayDeadlines.schedule({ try { raw.close() } catch (_: Exception) {} }, budget, TimeUnit.MILLISECONDS)
            fun remaining(): Int = (deadline - SystemClock.elapsedRealtime()).takeIf { it > 0 }
                ?.toInt() ?: throw IOException("Relay deadline")
            try {
                stage = "connect"
                raw.connect(InetSocketAddress(address, port), remaining())
                (tlsContext.socketFactory.createSocket(raw, uri.host, port, true) as SSLSocket).use { socket ->
                    socket.enabledProtocols = socket.supportedProtocols.filter { it in listOf("TLSv1.2", "TLSv1.3") }.toTypedArray()
                    socket.soTimeout = remaining()
                    stage = "handshake"
                    socket.startHandshake()
                    // A fresh context plus explicit verification also prevents trusting a
                    // platform-accepted but differently keyed certificate on this profile.
                    trust.checkServerTrusted(socket.session.peerCertificates.map { it as X509Certificate }.toTypedArray(), "")
                    val path = if (posting) "/wake-relay/v1/wake" else "/wake-relay/v1/info"
                    val method = if (posting) "POST" else "GET"
                    val header = "$method $path HTTP/1.1\r\nHost: ${uri.host}:$port\r\n" +
                        "Authorization: Bearer $token\r\nConnection: close\r\nAccept: application/json\r\n" +
                        "Content-Type: application/json\r\nContent-Length: ${bytes.size}\r\n\r\n"
                    val output = socket.getOutputStream()
                    stage = "request"
                    output.write(header.toByteArray(Charsets.US_ASCII)); output.write(bytes); output.flush()
                    val input = BufferedInputStream(socket.getInputStream())
                    var headerSize = 0
                    fun line(): String {
                        val text = StringBuilder()
                        while (true) {
                            socket.soTimeout = remaining()
                            val c = input.read()
                            if (c >= 0) responseStarted = true
                            if (c == -1 || ++headerSize > 8192) throw IOException("Invalid relay headers")
                            if (c == 10) return text.toString().removeSuffix("\r")
                            if (c > 127) throw IOException("Invalid relay headers")
                            text.append(c.toChar())
                        }
                    }
                    val match = Regex("HTTP/1\\.[01] ([0-9]{3})(?: .*)?").matchEntire(line())
                        ?: throw IOException("Invalid relay status")
                    val headers = mutableMapOf<String, String>()
                    while (true) {
                        val entry = line(); if (entry.isEmpty()) break
                        val colon = entry.indexOf(':'); if (colon < 1) throw IOException("Invalid relay header")
                        val key = entry.substring(0, colon).lowercase(Locale.ROOT)
                        if (headers.put(key, entry.substring(colon + 1).trim()) != null) throw IOException("Duplicate relay header")
                    }
                    if (headers.containsKey("transfer-encoding") || headers.containsKey("content-encoding"))
                        throw IOException("Unsupported relay framing")
                    val length = headers["content-length"]?.toIntOrNull()?.takeIf { it in 0..16384 }
                        ?: throw IOException("Invalid relay length")
                    val response = ByteArray(length); var offset = 0
                    while (offset < length) {
                        socket.soTimeout = remaining()
                        val n = input.read(response, offset, length - offset)
                        if (n < 0) throw IOException("Truncated relay response")
                        offset += n
                    }
                    completedReply = mapOf("status" to match.groupValues[1].toInt(), "body" to response.toString(Charsets.UTF_8))
                }
            } finally { closer.cancel(false) }
        }
        result.success(requireNotNull(completedReply))
    } catch (_: IllegalArgumentException) {
        result.error("relay_settings", "Check the HTTPS relay addresses and enrollment credential.", null)
    } catch (error: Exception) {
        // Only stage/type, never exception text, endpoints, headers or credentials.
        val errno = listOf("EACCES", "EPERM", "ECONNREFUSED", "ENETUNREACH", "ETIMEDOUT", "EHOSTUNREACH", "ENONET")
            .firstOrNull { error.message.orEmpty().contains(it) }.orEmpty()
        Log.d("WakeRelay", "secure exchange failed: $stage ${error.javaClass.simpleName} ${error.cause?.javaClass?.simpleName.orEmpty()} $errno")
        val code = if (posting) "relay_unconfirmed" else if (identityRejected.get()) "relay_identity"
            else if (responseStarted) "relay_response" else "relay_candidate"
        result.error(code, if (posting) "Wake delivery is unconfirmed; no retry was sent. Check the PC."
            else if (identityRejected.get()) "Relay identity or certificate validity did not match; no credential sent."
            else if (responseStarted) "Relay returned an unsupported response; no wake sent."
            else "Could not complete the relay check at this address.", null)
    }
}

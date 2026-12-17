package com.mochyy.mochymusic.link

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.mochyy.mochymusic.utils.LanHttpClient
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.json.JSONObject
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.math.ceil

@RunWith(AndroidJUnit4::class)
class DesktopWireInstrumentedTest {
    @Test
    fun signedRequestsAndRangedBytesInBothDirections() {
        val key = "public-mochy-wire-test-fixture-only"
        val credentials = LinkCredentials("android-fixture", key)
        val bytes = "0123456789abcdefghijklmnopqrstuvwxyz".toByteArray()
        val done = CountDownLatch(1)
        val verifier = LinkAuth.Verifier()
        val server = LinkHttpServer("wire-probe") { request ->
            if (verifier.verify(request) { if (it == "desktop-fixture") key else null } == null) {
                LinkResponse.status(401, "fixture refused")
            } else when (request.path) {
                "/state" -> LinkResponse.json(request.bodyText())
                "/file/probe" -> LinkResponse.ranged(request, bytes.size.toLong(), "application/octet-stream") { start, length, out ->
                    out.write(bytes, start.toInt(), length.toInt())
                }
                "/done" -> { done.countDown(); LinkResponse.json("{}") }
                else -> LinkResponse.status(404, "fixture missing")
            }
        }
        assertEquals(47890, server.start(47890))
        try {
            // Android emulator's host alias. No change to cleartext policy or LAN validation.
            val base = "http://10.0.2.2:47889"
            val query = mapOf("fixture" to "wire")
            val body = JSONObject().put("songId", "fixture").put("index", 2).put("position", 12500)
                .put("playing", false).put("shuffle", true).put("repeat", 1).toString().toByteArray()
            val url = "$base/state?fixture=wire"
            fun signed(bodyForSignature: ByteArray = body) =
                LinkAuth.header(credentials, "POST", "/state", query, bodyForSignature)
            fun post(header: String, actual: ByteArray = body) = LanHttpClient.execute(
                "POST", url, mapOf(LinkAuth.Header to header), actual, connectTimeoutMs = 4000, readTimeoutMs = 4000)
            val samples = mutableListOf<Double>()
            repeat(20) {
                val header = signed()
                val t = System.nanoTime()
                post(header).use { response ->
                    assertEquals(200, response.code)
                    val state = JSONObject(response.body.string())
                    assertEquals("fixture", state.getString("songId"))
                    assertEquals(2, state.getInt("index"))
                    assertEquals(12500, state.getInt("position"))
                    assertFalse(state.getBoolean("playing"))
                    assertTrue(state.getBoolean("shuffle"))
                    assertEquals(1, state.getInt("repeat"))
                }
                samples += (System.nanoTime() - t) / 1_000_000.0
            }
            val sorted = samples.sorted()
            val med = (sorted[9]+sorted[10])/2
            android.util.Log.i("MochyWire", "WIRE_ANDROID_TO_DESKTOP n=20 median_ms=$med p95_ms=${sorted[ceil(20*0.95).toInt()-1]} max_ms=${sorted.last()}")
            val h = signed()
            post(h).use { assertEquals(200, it.code) }
            post(h).use { assertEquals(401, it.code) }
            post(signed(), "{}".toByteArray()).use { assertEquals(401, it.code) }
            val signedQuery = LinkAuth.signedQuery(credentials, "/file/probe", System.currentTimeMillis() + 60_000)
            val fileUrl = "$base/file/probe?$signedQuery"
            LanHttpClient.execute("GET", fileUrl, mapOf("Range" to "bytes=5-12")).use {
                assertEquals(206, it.code)
                assertEquals("bytes 5-12/36", it.header("content-range"))
                assertArrayEquals(bytes.copyOfRange(5, 13), it.body.bytes())
            }
            LanHttpClient.execute("GET", fileUrl, mapOf("Range" to "bytes=36-")).use {
                assertEquals(416, it.code)
                assertEquals("bytes */36", it.header("content-range"))
            }
            assertTrue("Desktop did not finish requests", done.await(90, TimeUnit.SECONDS))
            val finish = LinkAuth.header(credentials, "POST", "/finish", emptyMap(), null)
            LanHttpClient.execute("POST", "$base/finish", mapOf(LinkAuth.Header to finish)).use {
                assertEquals(200, it.code)
            }
        } finally {
            server.stop()
        }
    }
}

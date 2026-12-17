package com.mochyy.mochymusic.link

import android.net.Uri
import android.os.SystemClock
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import java.io.DataOutputStream
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.PI
import kotlin.math.sin

@RunWith(AndroidJUnit4::class)
class PlayerHandoffInstrumentedTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()

    private fun <T> onMain(block: () -> T): T {
        val out = AtomicReference<Result<T>>()
        instrumentation.runOnMainSync { out.set(runCatching(block)) }
        return out.get().getOrThrow()
    }

    private fun eventually(check: () -> Boolean): Boolean {
        val end = SystemClock.elapsedRealtime() + 10_000L
        while (SystemClock.elapsedRealtime() < end) {
            if (onMain(check)) return true
            Thread.sleep(10)
        }
        return false
    }

    private fun wav(name: String, hz: Double): File {
        val f = File.createTempFile(name, ".wav", instrumentation.targetContext.cacheDir)
        val rate = 48000
        val n = rate * 60
        DataOutputStream(f.outputStream().buffered()).use { out ->
            fun leInt(v: Int) { out.writeInt(Integer.reverseBytes(v)) }
            fun leShort(v: Int) { out.writeShort(java.lang.Short.reverseBytes(v.toShort()).toInt()) }
            out.writeBytes("RIFF"); leInt(36+n*4)
            out.writeBytes("WAVEfmt "); leInt(16); leShort(1); leShort(2)
            leInt(rate); leInt(rate*4); leShort(4); leShort(16)
            out.writeBytes("data"); leInt(n*4)
            repeat(n) { i ->
                val x = (sin(2.0*PI*hz*i/rate)*12000).toInt()
                leShort(x); leShort(x)
            }
        }
        return f
    }

    @Test
    fun realPlayerHandoffBothDirections() {
        val a = wav("fixture-a",660.0)
        val b = wav("fixture-b",440.0)
        val player = onMain { ExoPlayer.Builder(instrumentation.targetContext).build() }
        val done = CountDownLatch(1)
        val verifier = LinkAuth.Verifier()
        val key = "public-mochy-player-fixture-only"
        fun state() = JSONObject().put("fixture","actual-media3")
            .put("songId",player.currentMediaItem?.mediaId).put("index",player.currentMediaItemIndex)
            .put("queueSize",player.mediaItemCount).put("position",player.currentPosition)
            .put("playing",player.isPlaying).put("playWhenReady",player.playWhenReady)
        fun fail(reason: String) = LinkResponse.json(JSONObject().put("error",reason).toString(),409)
        var lastCycle = -1
        var starts = 0
        var pauses = 0
        // Serialize mutations in the test fixture. Production pause helper runs on the player looper.
        val gate = Any()
        val server = LinkHttpServer("actual-player-handoff") { req ->
            synchronized(gate) {
                if (verifier.verify(req) { if (it == "desktop-player-fixture") key else null } == null) {
                    LinkResponse.json("{}",401)
                } else when (req.path) {
                    "/state" -> LinkResponse.json(onMain { state().toString() })
                    "/start" -> {
                        val args = JSONObject(req.bodyText())
                        val cycle = args.optInt("cycle",-1)
                        val pos = args.optLong("position",-1)
                        if (cycle <= lastCycle || args.optString("songId") != "b" ||
                            args.optInt("index",-1) != 1 || pos !in 0L..58000L ||
                            !onMain { player.mediaItemCount == 2 && !player.playWhenReady }) {
                            fail("stale or invalid start")
                        } else {
                            lastCycle = cycle
                            onMain { player.seekTo(1,pos); player.play() }
                            if (!eventually { player.isPlaying && player.playbackState == Player.STATE_READY &&
                                    player.currentMediaItemIndex == 1 && player.currentMediaItem?.mediaId == "b" &&
                                    player.currentPosition in (pos+50)..(pos+1200) }) {
                                fail("target did not advance from seek")
                            } else {
                                starts++
                                LinkResponse.json(onMain { state().put("cycle",cycle).put("requested",pos).toString() })
                            }
                        }
                    }
                    "/pause" -> {
                        val args = JSONObject(req.bodyText())
                        val token = args.optString("handoff")
                        if (token != "cycle-$lastCycle") fail("stale pause token")
                        else {
                            val snapshot = onMain {
                                pauseForLinkSnapshot(player,args.optString("expectedSong"),
                                    args.optInt("expectedIndex",-1),token,SystemClock.elapsedRealtime()+1500L) { }
                            }
                            if (snapshot == null) fail("source did not acknowledge")
                            else { pauses++; LinkResponse.json(snapshot.toString()) }
                        }
                    }
                    "/done" -> { done.countDown(); LinkResponse.json("{}") }
                    else -> LinkResponse.json("{}",404)
                }
            }
        }
        try {
            onMain {
                player.setMediaItems(listOf(
                    MediaItem.Builder().setMediaId("a").setUri(Uri.fromFile(a)).build(),
                    MediaItem.Builder().setMediaId("b").setUri(Uri.fromFile(b)).build()
                ),1,2000L)
                player.prepare()
                player.pause()
            }
            assertTrue("Media3 prepare",eventually { player.playbackState == Player.STATE_READY && !player.playWhenReady })
            assertEquals(47891,server.start(47891))
            assertTrue("Desktop did not finish 10 transfer pairs",done.await(180,TimeUnit.SECONDS))
            synchronized(gate) { assertEquals(10,starts); assertEquals(10,pauses) }
            Thread.sleep(250) // drain the final response before closing the fixture server
        } finally {
            server.stop()
            onMain { player.release() }
            a.delete(); b.delete()
        }
    }
}

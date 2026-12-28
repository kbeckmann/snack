package org.snack.snack.images

import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.graphics.drawable.AnimatedImageDrawable
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.Drawable
import android.content.res.Resources
import android.os.Handler
import android.os.Looper
import android.util.LruCache
import java.io.File
import java.io.IOException
import java.util.concurrent.Executors
import kotlin.math.max

/**
 * Loads images from the engine's cache folder, scaled down to the size they
 * are shown at. A photo takes 50 MB in full and one or two in the transcript.
 * Main thread only.
 */
class ImageStore {
    /** A wish for an image. Cancelled, it is never answered. */
    class Request internal constructor(internal val done: (Drawable?) -> Unit) {
        @Volatile var isCancelled = false; private set
        fun cancel() { isCancelled = true }
    }

    private val main = Handler(Looper.getMainLooper())
    /** Two at a time: decoding needs memory too. */
    private val decoders = Executors.newFixedThreadPool(2) { Thread(it, "snack-images").apply { isDaemon = true; priority = Thread.NORM_PRIORITY - 1 } }
    private val cache = object : LruCache<String, Bitmap>(24 * 1024 * 1024) {
        override fun sizeOf(key: String, value: Bitmap) = value.allocationByteCount
    }

    fun clear() = cache.evictAll()

    /**
     * Calls [done] on the main thread, at once if the image is there already,
     * and with null if there is no such image. Its longer side has at most
     * [pixels]. Moving images are made anew each time, as each has its own
     * state; only those on screen exist.
     *
     * Large images are not to be kept ([keep]): they belong to the caller, who
     * frees them with [free].
     */
    fun load(path: String, pixels: Int, keep: Boolean = true, done: (Drawable?) -> Unit): Request {
        val request = Request(done)
        val key = "$pixels $path"
        if (keep) cache.get(key)?.let { done(drawable(it)); return request }
        decoders.execute {
            if (request.isCancelled) return@execute
            val image = decode(path, pixels)
            main.post {
                if (keep && image is Bitmap) cache.put(key, image)
                if (!request.isCancelled) request.done(if (image is Bitmap) drawable(image) else image as Drawable?)
                else if (!keep) (image as? Bitmap)?.recycle()
            }
        }
        return request
    }

    /** The image in the size the transcript shows, if it is still loaded. */
    fun preview(path: String): Drawable? = cache.snapshot().entries.lastOrNull { it.key.substringAfter(' ') == path }?.let { drawable(it.value) }

    /** Gives an image's memory back now; the garbage collector may take long. */
    fun free(image: Drawable?) { (image as? BitmapDrawable)?.bitmap?.recycle() }

    // Drawn at exact places, so the screen's density does not matter.
    private fun drawable(bitmap: Bitmap) = BitmapDrawable(null as Resources?, bitmap)

    /** Thrown to stop a decoder that found a moving image. */
    private class Moves : RuntimeException()

    /** A Bitmap, a moving Drawable, or null. The decoder turns photos upright by itself. */
    private fun decode(path: String, pixels: Int): Any? {
        val file = File(path)
        fun prepare(decoder: ImageDecoder, info: ImageDecoder.ImageInfo) {
            val longest = max(info.size.width, info.size.height)
            if (longest > pixels) {
                val scale = pixels.toFloat() / longest
                decoder.setTargetSize(max(1, (info.size.width * scale).toInt()), max(1, (info.size.height * scale).toInt()))
            }
            // The upper part of a cut off image is better than none.
            decoder.setOnPartialImageListener { true }
        }
        try {
            try {
                return ImageDecoder.decodeBitmap(ImageDecoder.createSource(file)) { decoder, info, _ ->
                    if (info.isAnimated && info.size.width.toLong() * info.size.height <= MAX_MOVING) throw Moves()
                    prepare(decoder, info)
                }
            } catch (_: Moves) {
                return ImageDecoder.decodeDrawable(ImageDecoder.createSource(file)) { decoder, info, _ -> prepare(decoder, info) }.also {
                    // Browsers play them for ever, whatever the file says.
                    (it as? AnimatedImageDrawable)?.repeatCount = AnimatedImageDrawable.REPEAT_INFINITE
                }
            }
        } catch (_: IOException) { return null }
        // Damaged files raise all kinds of errors.
        catch (_: RuntimeException) { return null }
        catch (_: OutOfMemoryError) { main.post { clear() }; return null }
    }

    private companion object {
        /** Larger ones stay still: each frame is decoded while it plays. */
        const val MAX_MOVING = 4_000_000L
    }
}

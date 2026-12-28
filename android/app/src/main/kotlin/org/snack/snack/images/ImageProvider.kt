package org.snack.snack.images

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException

/**
 * Hands a shared image to the app the user picked. Android gives that app the
 * right to read this one address, and only pictures in the image cache have
 * one.
 */
class ImageProvider : ContentProvider() {
    override fun onCreate() = true

    private fun file(uri: Uri): File {
        val name = uri.pathSegments.singleOrNull() ?: throw FileNotFoundException()
        val folder = folder(requireNotNull(context))
        val file = File(folder, name)
        val isInside = try { file.canonicalFile.parentFile == folder.canonicalFile } catch (_: IOException) { false }
        if (type(name) == null || !isInside || !file.isFile) throw FileNotFoundException()
        return file
    }

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        if (mode != "r") throw FileNotFoundException()
        return ParcelFileDescriptor.open(file(uri), ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun getType(uri: Uri) = uri.lastPathSegment?.let(::type)

    override fun query(uri: Uri, projection: Array<String>?, selection: String?, arguments: Array<String>?, order: String?): Cursor? {
        val file = try { file(uri) } catch (_: FileNotFoundException) { return null }
        val columns = (projection ?: arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE))
            .filter { it == OpenableColumns.DISPLAY_NAME || it == OpenableColumns.SIZE }
        return MatrixCursor(columns.toTypedArray(), 1).apply {
            addRow(columns.map { if (it == OpenableColumns.SIZE) file.length() else "image.${file.extension}" })
        }
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun update(uri: Uri, values: ContentValues?, selection: String?, arguments: Array<String>?) = 0
    override fun delete(uri: Uri, selection: String?, arguments: Array<String>?) = 0

    companion object {
        private fun folder(context: Context) = File(context.cacheDir, "snack/images")

        private fun type(name: String) = when (name.substringAfterLast('.')) {
            "png" -> "image/png"
            "jpg" -> "image/jpeg"
            "gif" -> "image/gif"
            "webp" -> "image/webp"
            "bmp" -> "image/bmp"
            else -> null
        }

        fun share(context: Context, path: String) {
            val name = File(path).name
            val uri = Uri.Builder().scheme("content").authority("${context.packageName}.images").appendPath(name).build()
            val send = Intent(Intent.ACTION_SEND).setType(type(name) ?: return).putExtra(Intent.EXTRA_STREAM, uri)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            // The right to read goes along with this.
            send.clipData = android.content.ClipData.newRawUri(null, uri)
            context.startActivity(Intent.createChooser(send, null))
        }
    }
}

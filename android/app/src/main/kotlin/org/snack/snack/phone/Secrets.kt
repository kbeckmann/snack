package org.snack.snack.phone

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import org.snack.snack.engine.Services.Answer
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.MessageDigest
import java.security.ProviderException
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Passwords, encrypted with a key that never leaves the phone's Keystore. The
 * files are private to the app and in no backup.
 */
class Secrets(context: Context) {
    private val folder = File(context.noBackupFilesDir, "secrets")

    @Synchronized fun get(service: String, user: String): Answer = answer {
        val file = file(service, user)
        if (!file.exists()) return Answer.NotFound
        val bytes = file.readBytes()
        val key = key()
        if (key == null || bytes.size <= 1 + IV || bytes[0] != FORMAT) return DAMAGED
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, bytes, 1, IV))
        cipher.updateAAD(name(service, user))
        val plain = cipher.doFinal(bytes, 1 + IV, bytes.size - 1 - IV)
        Answer.Done(plain.decodeToString()).also { plain.fill(0) }
    }

    @Synchronized fun set(service: String, user: String, secret: String): Answer = answer {
        val cipher = Cipher.getInstance(CIPHER)
        try { cipher.init(Cipher.ENCRYPT_MODE, key() ?: newKey()) } catch (_: GeneralSecurityException) {
            // The old key no longer works, so neither does what it encrypted.
            cipher.init(Cipher.ENCRYPT_MODE, newKey())
        }
        cipher.updateAAD(name(service, user))
        val plain = secret.toByteArray()
        val encrypted = cipher.doFinal(plain)
        plain.fill(0)
        if (!folder.isDirectory && !folder.mkdirs()) throw IOException()
        // Replaced as a whole, so that there is always a complete one.
        val new = File(folder, "new")
        FileOutputStream(new).use {
            it.write(byteArrayOf(FORMAT))
            it.write(cipher.iv)
            it.write(encrypted)
            it.fd.sync()
        }
        if (cipher.iv.size != IV || !new.renameTo(file(service, user))) throw IOException()
        Answer.Done()
    }

    @Synchronized fun delete(service: String, user: String): Answer {
        val file = file(service, user)
        if (!file.exists()) return Answer.NotFound
        return if (file.delete()) Answer.Done() else Answer.Failed("The saved password could not be deleted.")
    }

    private inline fun answer(work: () -> Answer): Answer = try { work() } catch (_: AEADBadTagException) { DAMAGED }
        catch (error: GeneralSecurityException) { failure(error) }
        // The Keystore also throws this one, which nobody has to catch.
        catch (error: ProviderException) { failure(error) }
        catch (error: IOException) { failure(error) }

    private fun failure(error: Exception) = Answer.Failed("The phone's password store failed (${error.javaClass.simpleName}).")

    private fun key(): SecretKey? = KeyStore.getInstance(STORE).run { load(null); getKey(ALIAS, null) as? SecretKey }

    private fun newKey(): SecretKey = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE).run {
        init(KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).setKeySize(256).build())
        generateKey()
    }

    private fun name(service: String, user: String) = "$service\u0000$user".toByteArray()

    /** The name does not show whose password it is. */
    private fun file(service: String, user: String): File {
        val hash = MessageDigest.getInstance("SHA-256").digest(name(service, user))
        return File(folder, hash.joinToString("") { "%02x".format(it) })
    }

    private companion object {
        const val STORE = "AndroidKeyStore"
        const val ALIAS = "snack passwords"
        const val CIPHER = "AES/GCM/NoPadding"
        const val FORMAT: Byte = 1
        const val IV = 12
        val DAMAGED = Answer.Failed("The saved password is damaged.")
    }
}

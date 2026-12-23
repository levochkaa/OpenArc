package com.levochkaa.openarc.data.ai

import android.content.Context
import android.os.Build
import android.security.KeyStoreException
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.system.ErrnoException
import android.system.OsConstants
import android.util.AtomicFile
import java.io.File
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.ProviderException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Keys and tokens. Values never go to a log, a backup or sync. */
interface SecretStore {
    fun read(name: String): String?

    /** Null removes the value, which never fails. Throws only [IOException], and then the old value stays. */
    fun write(name: String, value: String?)
}

/** Files encrypted by a key that never leaves the Android Keystore, in the folder backups skip. */
class KeystoreSecrets(context: Context) : SecretStore {
    private val folder = File(context.noBackupFilesDir, "secrets")

    @Synchronized
    override fun read(name: String): String? {
        val data = try {
            AtomicFile(File(folder, name)).readFully()
        } catch (_: IOException) {
            return null
        }
        return try {
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, data, 0, IV_SIZE))
            cipher.updateAAD(name.toByteArray())
            String(cipher.doFinal(data, IV_SIZE, data.size - IV_SIZE))
        } catch (_: GeneralSecurityException) {
            // The key went away with a restore or a reset; the person signs in again.
            null
        } catch (_: ProviderException) {
            null
        } catch (_: IllegalArgumentException) {
            null
        }
    }

    @Synchronized
    override fun write(name: String, value: String?) {
        val file = AtomicFile(File(folder, name))
        if (value == null) return file.delete()
        val data = try {
            // The Keystore can be busy for a moment. A new key loses every other secret, so it comes last.
            encrypted(name, value) ?: encrypted(name, value, isLast = true) ?: run {
                KeyStore.getInstance(KEYSTORE).apply { load(null) }.deleteEntry(ALIAS)
                encrypt(name, value)
            }
        } catch (error: GeneralSecurityException) {
            throw IOException(error)
        } catch (error: ProviderException) {
            throw IOException(error)
        }
        folder.mkdirs()
        file.replace(data)
    }

    /** Null when the key is of no use; a failure that passes by itself is thrown the [isLast] time. */
    private fun encrypted(name: String, value: String, isLast: Boolean = false): ByteArray? = try {
        encrypt(name, value)
    } catch (error: GeneralSecurityException) {
        if (isLast && passes(error)) throw error else null
    } catch (error: ProviderException) {
        if (isLast && passes(error)) throw error else null
    }

    private fun passes(error: Exception): Boolean = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
        generateSequence<Throwable>(error) { it.cause }.any { it is KeyStoreException && it.isTransientFailure }

    private fun encrypt(name: String, value: String): ByteArray {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        cipher.updateAAD(name.toByteArray())
        return cipher.iv + cipher.doFinal(value.toByteArray())
    }

    private fun key(): SecretKey {
        val store = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val purposes = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE).run {
            init(
                KeyGenParameterSpec.Builder(ALIAS, purposes)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256)
                    .build(),
            )
            generateKey()
        }
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val ALIAS = "openarc.secrets"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val IV_SIZE = 12
    }
}

internal fun AtomicFile.replace(data: ByteArray) {
    val stream = startWrite()
    try {
        stream.write(data)
        finishWrite(stream)
    } catch (error: IOException) {
        failWrite(stream)
        throw error
    }
}

/** Why [ApiKey] did not save a key. */
enum class KeyProblem {
    /** Too short, or with letters no key has. */
    NOT_A_KEY,
    NO_SPACE,

    /** The device could not encrypt or write it. */
    NOT_STORED,
}

/** A key the person pasted. Once saved, only its last characters are ever shown. */
class ApiKey internal constructor(private val secrets: SecretStore, private val name: String) {
    private val current by lazy { MutableStateFlow(hint(value())) }

    /** `…a1b2` while a key is saved. */
    val hint: StateFlow<String?> get() = current.asStateFlow()

    /** Null once the key is saved; else the old one stays. */
    fun save(key: String): KeyProblem? {
        val value = key.trim()
        if (!isPlausible(value)) return KeyProblem.NOT_A_KEY
        try {
            secrets.write(name, value)
        } catch (error: IOException) {
            val isFull = generateSequence<Throwable>(error) { it.cause }
                .any { it is ErrnoException && (it.errno == OsConstants.ENOSPC || it.errno == OsConstants.EDQUOT) }
            return if (isFull) KeyProblem.NO_SPACE else KeyProblem.NOT_STORED
        }
        current.value = hint(value)
        return null
    }

    fun remove() {
        secrets.write(name, null)
        current.value = null
    }

    internal fun value(): String? = secrets.read(name)

    internal companion object {
        /** Keys are printable ASCII. OkHttp would quote anything else in its error. */
        fun isPlausible(key: String) = key.length >= 8 && key.all { it in '!'..'~' }

        private fun hint(key: String?) = key?.let { "…" + if (it.length >= 20) it.takeLast(4) else "" }
    }
}

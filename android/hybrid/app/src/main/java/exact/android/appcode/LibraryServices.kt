// Android native host bridge for compiled app-code Step 5a services (LLP 1279 step 5, P12).
//
// Wires Android Keystore arbitrary-size secrets + BiometricPrompt custom prompt words,
// StrongBox/TEE P-256 hardware keys (ECDSA-SHA256 + ECDH on API 31+), app folders +
// AssetManager (`app_assets/`) + SAF document picker & persisted URIs with detached fds,
// Activity/process lifecycle, and JobScheduler headless background execution.
package exact.android

import android.app.Activity
import android.app.job.JobInfo
import android.app.job.JobScheduler
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.net.Uri
import android.os.Build
import android.os.CancellationSignal
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
import android.provider.OpenableColumns
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import android.util.Log
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileNotFoundException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.lang.ref.WeakReference
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.StandardCharsets
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.SecureRandom
import java.security.Signature
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import java.security.spec.ECPoint
import java.security.spec.ECPublicKeySpec
import java.security.spec.MGF1ParameterSpec
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import javax.crypto.Cipher
import javax.crypto.KeyAgreement
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.OAEPParameterSpec
import javax.crypto.spec.PSource
import javax.crypto.spec.SecretKeySpec

internal const val LIBRARY_SERVICES = true

private const val TAG = "ExactLibServices"
private const val PICK_REQ_BASE = 0x5A00
private const val PICK_REQ_MASK = 0x01FF
private const val MIN_RECURRING_MS = 900_000L

private const val OP_SECRET_READ = 1
private const val OP_SECRET_WRITE = 2
private const val OP_SECRET_DELETE = 3
private const val OP_KEY_MAKE = 4
private const val OP_KEY_PUBLIC = 5
private const val OP_KEY_SIGN = 6
private const val OP_KEY_AGREE = 7
private const val OP_KEY_DELETE = 8
private const val OP_CANCEL_AUTH = 9
private const val OP_ASSET_READ = 10
private const val OP_PICK_FILES = 11
private const val OP_CANCEL_PICK = 12
private const val OP_OPEN_PICKED = 13
private const val OP_RELEASE_PICKED = 14
private const val OP_BG_REGISTER = 15
private const val OP_BG_REQUEST = 16
private const val OP_BG_UNREGISTER = 17
private const val OP_PLATFORM_MAIN = 18

internal object LibraryServicesNative {
    @JvmStatic
    external fun install(
        handle: Long,
        host: LibraryServicesHost,
        dataDir: String,
        cachesDir: String,
        tempDir: String,
    ): Long

    @JvmStatic
    external fun pushLife(pusher: Long, kind: Int, taskId: Long)

    @JvmStatic
    external fun freeLife(pusher: Long)

    @JvmStatic
    external fun invokeMainClosure(
        closurePtr: Long,
        app: Any?,
        activity: Any?,
        classLoader: Any?,
    )

    @JvmStatic
    external fun dropMainClosure(
        closurePtr: Long,
        code: String,
        message: String,
    )

    @JvmStatic
    external fun bgCancelNew(): Long

    @JvmStatic
    external fun bgCancelTrigger(handle: Long)

    @JvmStatic
    external fun bgCancelFree(handle: Long)

    @JvmStatic
    external fun runBackground(
        source: String,
        classLoader: ClassLoader,
        timeoutMs: Long,
        cancelHandle: Long,
        host: LibraryServicesHost,
        dataDir: String,
        cachesDir: String,
        tempDir: String,
        httpFactory: Any?,
        socketsFactory: Any?,
    ): Int
}

internal fun installLibraryServices(handle: Long, activity: Activity): Any? {
    val host = LibraryServicesHost(activity.applicationContext, activity)
    val pusher = LibraryServicesNative.install(
        handle,
        host,
        host.files.dataDir(),
        host.files.cachesDir(),
        host.files.tempDir(),
    )
    if (pusher == 0L) {
        host.close()
        return null
    }
    host.attachLifePusher(pusher)
    return host
}

internal fun libraryServicesLife(host: Any?, kind: Int) {
    (host as? LibraryServicesHost)?.pushLife(kind)
}

internal fun libraryServicesTrimMemory(host: Any?, level: Int) {
    (host as? LibraryServicesHost)?.onTrimMemory(level)
}

internal fun libraryServicesActivityResult(
    host: Any?,
    requestCode: Int,
    resultCode: Int,
    data: Intent?,
): Boolean = (host as? LibraryServicesHost)?.onActivityResult(requestCode, resultCode, data) == true

internal fun closeLibraryServices(host: Any?) {
    (host as? LibraryServicesHost)?.close()
}

internal data class ScopeKey(val opening: Long, val request: Long)

internal class ServiceCallException(val code: String, message: String) : Exception(message)

/** Result of creating or querying an Android Keystore hardware-backed P-256 key. */
internal data class AndroidKeyInfo(
    val publicKeyX963: ByteArray,
    val hardwareBacked: Boolean,
    val strongBox: Boolean,
)

/** Runs `BiometricPrompt` on the main thread with cancellation tied to `(opening, request)`. */
internal class AndroidPromptController(
    private val appContext: Context,
    private val activityProvider: () -> Activity?,
    private val isClosed: () -> Boolean,
) {
    private data class PendingPrompt(
        val signal: CancellationSignal,
        val future: CompletableFuture<BiometricPrompt.CryptoObject?>,
    )

    private val mainHandler = Handler(Looper.getMainLooper())
    private val active = ConcurrentHashMap<ScopeKey, PendingPrompt>()

    fun cancel(opening: Long, request: Long) {
        if (request != 0L) {
            active.remove(ScopeKey(opening, request))?.let {
                it.signal.cancel()
                it.future.completeExceptionally(
                    ServiceCallException("E_CANCELLED", "authentication cancelled"),
                )
            }
            return
        }
        val keys = active.keys.filter { it.opening == opening }
        for (k in keys) {
            active.remove(k)?.let {
                it.signal.cancel()
                it.future.completeExceptionally(
                    ServiceCallException("E_CANCELLED", "authentication cancelled"),
                )
            }
        }
    }

    fun cancelAll() {
        val entries = ArrayList(active.values)
        active.clear()
        for (entry in entries) {
            entry.signal.cancel()
            entry.future.completeExceptionally(
                ServiceCallException("E_CANCELLED", "session closed"),
            )
        }
    }

    private fun resolveTitle(uiCtx: Context, authenticators: Int, promptWords: String): String {
        if (promptWords.isNotBlank()) return promptWords
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val bm = appContext.getSystemService(BiometricManager::class.java)
            val msg = bm?.getStrings(authenticators)?.promptMessage?.toString()
            if (!msg.isNullOrBlank()) return msg
        }
        val appLabel = uiCtx.applicationInfo?.loadLabel(uiCtx.packageManager)?.toString()
        if (!appLabel.isNullOrBlank()) return appLabel
        return uiCtx.getString(android.R.string.dialog_alert_title)
    }

    fun authenticate(
        scope: ScopeKey,
        unlockPolicy: Int,
        promptWords: String,
        cryptoObject: BiometricPrompt.CryptoObject?,
    ): BiometricPrompt.CryptoObject? {
        if (isClosed()) throw ServiceCallException("E_CANCELLED", "session closed")
        val uiCtx: Context = activityProvider()
            ?: throw ServiceCallException("E_LOCKED", "biometric unlock requires an active foreground activity")
        val future = CompletableFuture<BiometricPrompt.CryptoObject?>()
        val signal = CancellationSignal()
        val pending = PendingPrompt(signal, future)
        active[scope] = pending
        if (isClosed()) {
            active.remove(scope, pending)
            signal.cancel()
            throw ServiceCallException("E_CANCELLED", "session closed")
        }
        val authenticators = when {
            cryptoObject != null -> BiometricManager.Authenticators.BIOMETRIC_STRONG
            unlockPolicy == 2 || unlockPolicy == 3 -> BiometricManager.Authenticators.BIOMETRIC_STRONG
            unlockPolicy == 4 -> BiometricManager.Authenticators.DEVICE_CREDENTIAL
            else -> BiometricManager.Authenticators.BIOMETRIC_STRONG or
                BiometricManager.Authenticators.DEVICE_CREDENTIAL
        }
        val title = resolveTitle(uiCtx, authenticators, promptWords)
        val cancelLabel = uiCtx.getString(android.R.string.cancel)
        mainHandler.post {
            if (isClosed() || signal.isCanceled) {
                future.completeExceptionally(ServiceCallException("E_CANCELLED", "authentication cancelled"))
                return@post
            }
            try {
                val builder = BiometricPrompt.Builder(uiCtx).setTitle(title)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    builder.setAllowedAuthenticators(authenticators)
                    if (authenticators == BiometricManager.Authenticators.BIOMETRIC_STRONG) {
                        builder.setNegativeButton(cancelLabel, appContext.mainExecutor) { _, _ ->
                            future.completeExceptionally(
                                ServiceCallException("E_USER_CANCELLED", "user cancelled authentication"),
                            )
                        }
                    }
                } else {
                    @Suppress("DEPRECATION")
                    if (cryptoObject == null && (unlockPolicy == 1 || unlockPolicy == 4)) {
                        builder.setDeviceCredentialAllowed(true)
                    } else {
                        builder.setNegativeButton(cancelLabel, appContext.mainExecutor) { _, _ ->
                            future.completeExceptionally(
                                ServiceCallException("E_USER_CANCELLED", "user cancelled authentication"),
                            )
                        }
                    }
                }
                val prompt = builder.build()
                val cb = object : BiometricPrompt.AuthenticationCallback() {
                    override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                        future.complete(result.cryptoObject)
                    }

                    override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                        val code = when (errorCode) {
                            BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED,
                            BiometricPrompt.BIOMETRIC_ERROR_CANCELED,
                            -> "E_USER_CANCELLED"
                            BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT,
                            BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT_PERMANENT,
                            -> "E_LOCKED"
                            else -> "E_AUTH_FAILED"
                        }
                        future.completeExceptionally(ServiceCallException(code, errString.toString()))
                    }
                }
                if (cryptoObject != null) {
                    prompt.authenticate(cryptoObject, signal, appContext.mainExecutor, cb)
                } else {
                    prompt.authenticate(signal, appContext.mainExecutor, cb)
                }
            } catch (t: Throwable) {
                future.completeExceptionally(
                    ServiceCallException("E_AUTH_FAILED", t.message ?: t.javaClass.simpleName),
                )
            }
        }
        try {
            return future.get()
        } catch (_: InterruptedException) {
            Thread.currentThread().interrupt()
            signal.cancel()
            throw ServiceCallException("E_CANCELLED", "authentication interrupted")
        } catch (e: java.util.concurrent.ExecutionException) {
            throw (e.cause as? ServiceCallException)
                ?: ServiceCallException("E_AUTH_FAILED", e.cause?.message ?: "authentication failed")
        } finally {
            active.remove(scope, pending)
        }
    }
}

/**
 * Arbitrary-size native secret store in `noBackupFilesDir/exact.app.secrets`, sealed with
 * AES-256-GCM under a random key for each secret. An Android Keystore key wraps that key: AES-GCM
 * (non-interactive), or RSA-2048 OAEP with `BiometricPrompt` custom prompt words for
 * `UserPresence` / `Biometry*` / `DevicePasscode`. The secret itself stays out of the security
 * hardware, which takes tens of milliseconds for 80 KB.
 */
internal class AndroidNativeSecrets(
    context: Context,
    private val prompts: AndroidPromptController,
) {
    private val dir = File(context.noBackupFilesDir, "exact.app.secrets").apply { mkdirs() }
    private val rng = SecureRandom()
    private val keyLocks = ConcurrentHashMap<String, Any>()

    private fun aesAlias(whenUnlocked: Boolean): String =
        if (whenUnlocked) "exact.app.secrets.unlocked" else "exact.app.secrets.default"

    private fun rsaAlias(policy: Int): String = "exact.app.secrets.rsa.p$policy"

    private fun fileFor(key: String): File {
        require(key.matches(Regex("[a-z0-9._-]{1,64}"))) { "invalid secret name: $key" }
        return File(dir, "s-$key")
    }

    private fun getOrCreateAesKey(alias: String, whenUnlocked: Boolean): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(alias, null) as? SecretKey)?.let { return it }
        synchronized(keyLocks.computeIfAbsent(alias) { Any() }) {
            ks.load(null)
            (ks.getKey(alias, null) as? SecretKey)?.let { return it }
            val builder = KeyGenParameterSpec.Builder(
                alias,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
            if (whenUnlocked && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                builder.setUnlockedDeviceRequired(true)
            }
            return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
                .apply { init(builder.build()) }
                .generateKey()
        }
    }

    private fun getOrCreateRsaWrapKey(policy: Int): KeyStore.PrivateKeyEntry {
        val alias = rsaAlias(policy)
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getEntry(alias, null) as? KeyStore.PrivateKeyEntry)?.let { return it }
        synchronized(keyLocks.computeIfAbsent(alias) { Any() }) {
            ks.load(null)
            (ks.getEntry(alias, null) as? KeyStore.PrivateKeyEntry)?.let { return it }
            val builder = KeyGenParameterSpec.Builder(
                alias,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setKeySize(2048)
                .setDigests(KeyProperties.DIGEST_SHA256, KeyProperties.DIGEST_SHA1)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_RSA_OAEP)
                .setUserAuthenticationRequired(true)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                when (policy) {
                    2 -> {
                        builder.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
                        builder.setInvalidatedByBiometricEnrollment(false)
                    }
                    3 -> {
                        builder.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
                        builder.setInvalidatedByBiometricEnrollment(true)
                    }
                    4 -> builder.setUserAuthenticationParameters(15, KeyProperties.AUTH_DEVICE_CREDENTIAL)
                    else -> builder.setUserAuthenticationParameters(
                        15,
                        KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL,
                    )
                }
            } else {
                @Suppress("DEPRECATION")
                builder.setUserAuthenticationValidityDurationSeconds(if (policy == 2 || policy == 3) -1 else 15)
            }
            val gen = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_RSA, "AndroidKeyStore")
            gen.initialize(builder.build())
            gen.generateKeyPair()
            ks.load(null)
            return ks.getEntry(alias, null) as KeyStore.PrivateKeyEntry
        }
    }

    fun write(key: String, value: ByteArray, accessible: Int, unlockPolicy: Int) {
        val whenUnlocked = accessible >= 2
        val blob = if (unlockPolicy == 0) {
            val name = key.toByteArray(StandardCharsets.UTF_8)
            val dek = ByteArray(DEK_BYTES).also { rng.nextBytes(it) }
            val wrapped = seal(getOrCreateAesKey(aesAlias(whenUnlocked), whenUnlocked), name, dek)
            byteArrayOf(1, if (whenUnlocked) 1 else 0) +
                wrapped + seal(SecretKeySpec(dek, "AES"), name, value)
        } else {
            val entry = getOrCreateRsaWrapKey(unlockPolicy)
            val dek = ByteArray(DEK_BYTES).also { rng.nextBytes(it) }
            val oaep = OAEPParameterSpec("SHA-256", "MGF1", MGF1ParameterSpec.SHA1, PSource.PSpecified.DEFAULT)
            val wrap = Cipher.getInstance("RSA/ECB/OAEPWithSHA-256AndMGF1Padding")
            wrap.init(Cipher.ENCRYPT_MODE, entry.certificate.publicKey, oaep)
            val wrapped = wrap.doFinal(dek)
            val sealed =
                seal(SecretKeySpec(dek, "AES"), key.toByteArray(StandardCharsets.UTF_8), value)
            val out = ByteArrayOutputStream(4 + wrapped.size + sealed.size)
            out.write(2)
            out.write(unlockPolicy)
            out.write(wrapped.size and 0xFF)
            out.write((wrapped.size ushr 8) and 0xFF)
            out.write(wrapped)
            out.write(sealed)
            out.toByteArray()
        }
        val target = fileFor(key)
        val tmp = File.createTempFile(".tmp-${target.name}-", ".part", dir)
        try {
            tmp.writeBytes(blob)
            Files.move(
                tmp.toPath(),
                target.toPath(),
                StandardCopyOption.REPLACE_EXISTING,
                StandardCopyOption.ATOMIC_MOVE,
            )
        } catch (t: Throwable) {
            tmp.delete()
            throw t
        }
    }

    fun read(key: String, scope: ScopeKey, unlockPolicy: Int, promptWords: String): ByteArray? {
        val target = fileFor(key)
        if (!target.isFile) return null
        val raw = target.readBytes()
        if (raw.size < 2) return null
        return when (raw[0].toInt()) {
            1 -> {
                val dataOff = 2 + SEALED_DEK_BYTES
                if (raw.size < dataOff + SEAL_BYTES) return null
                val whenUnlocked = raw[1].toInt() == 1
                val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
                val aes = ks.getKey(aesAlias(whenUnlocked), null) as? SecretKey ?: return null
                val name = key.toByteArray(StandardCharsets.UTF_8)
                val dek = open(aes, name, raw, 2, dataOff)
                open(SecretKeySpec(dek, "AES"), name, raw, dataOff, raw.size)
            }
            2 -> {
                if (raw.size < 4 + 12 + 16) return null
                val storedPolicy = raw[1].toInt()
                val effectivePolicy = if (unlockPolicy != 0) unlockPolicy else storedPolicy
                val wrappedLen = (raw[2].toInt() and 0xFF) or ((raw[3].toInt() and 0xFF) shl 8)
                val dataOff = 4 + wrappedLen
                if (dataOff + SEAL_BYTES > raw.size) return null
                val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
                val entry = ks.getEntry(rsaAlias(storedPolicy), null) as? KeyStore.PrivateKeyEntry
                    ?: return null
                val oaep = OAEPParameterSpec("SHA-256", "MGF1", MGF1ParameterSpec.SHA1, PSource.PSpecified.DEFAULT)
                val unwrap = Cipher.getInstance("RSA/ECB/OAEPWithSHA-256AndMGF1Padding")
                val dek = if (storedPolicy == 2 || storedPolicy == 3) {
                    unwrap.init(Cipher.DECRYPT_MODE, entry.privateKey, oaep)
                    val authed = prompts.authenticate(
                        scope,
                        effectivePolicy,
                        promptWords,
                        BiometricPrompt.CryptoObject(unwrap),
                    )
                    val c = authed?.cipher ?: unwrap
                    c.doFinal(raw, 4, wrappedLen)
                } else {
                    prompts.authenticate(scope, effectivePolicy, promptWords, null)
                    unwrap.init(Cipher.DECRYPT_MODE, entry.privateKey, oaep)
                    unwrap.doFinal(raw, 4, wrappedLen)
                }
                open(
                    SecretKeySpec(dek, "AES"),
                    key.toByteArray(StandardCharsets.UTF_8),
                    raw,
                    dataOff,
                    raw.size,
                )
            }
            else -> null
        }
    }

    fun delete(key: String) {
        fileFor(key).delete()
    }

    private fun seal(key: SecretKey, name: ByteArray, plain: ByteArray): ByteArray {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key)
        cipher.updateAAD(name)
        return cipher.iv + cipher.doFinal(plain)
    }

    private fun open(key: SecretKey, name: ByteArray, raw: ByteArray, from: Int, to: Int): ByteArray {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, raw, from, NONCE_BYTES))
        cipher.updateAAD(name)
        return cipher.doFinal(raw, from + NONCE_BYTES, to - from - NONCE_BYTES)
    }

    private companion object {
        const val DEK_BYTES = 32
        const val NONCE_BYTES = 12
        const val SEAL_BYTES = NONCE_BYTES + 16
        const val SEALED_DEK_BYTES = DEK_BYTES + SEAL_BYTES
    }
}

internal data class KeyAuthInfo(
    val required: Boolean,
    val perUseCrypto: Boolean,
    val policy: Int,
)

/**
 * Hardware-backed P-256 keys in `AndroidKeyStore`, preferring StrongBox (`setIsStrongBoxBacked`)
 * with TEE fallback. Queries `KeyInfo` directly so `hardwareBacked`, `strongBox`, and unlock
 * requirements survive restarts.
 */
internal class AndroidHardwareKeys(
    private val prompts: AndroidPromptController,
    private val aliasPrefix: String = "exact.app.key.",
    private val cryptoObjectClass: Class<*> = BiometricPrompt.CryptoObject::class.java,
) {
    private fun alias(name: String): String = "$aliasPrefix$name"

    private fun inspectHardware(priv: PrivateKey): Pair<Boolean, Boolean> = runCatching {
        val kf = KeyFactory.getInstance(priv.algorithm, "AndroidKeyStore")
        val info = kf.getKeySpec(priv, KeyInfo::class.java)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val level = info.securityLevel
            val strongBox = level == KeyProperties.SECURITY_LEVEL_STRONGBOX
            val hw = strongBox || level == KeyProperties.SECURITY_LEVEL_TRUSTED_ENVIRONMENT
            Pair(hw, strongBox)
        } else {
            @Suppress("DEPRECATION")
            Pair(info.isInsideSecureHardware, false)
        }
    }.getOrDefault(Pair(true, false))

    private fun inspectAuth(priv: PrivateKey): KeyAuthInfo? = runCatching {
        val kf = KeyFactory.getInstance(priv.algorithm, "AndroidKeyStore")
        val info = kf.getKeySpec(priv, KeyInfo::class.java)
        if (!info.isUserAuthenticationRequired) {
            return@runCatching KeyAuthInfo(required = false, perUseCrypto = false, policy = 0)
        }
        val perUseCrypto = info.userAuthenticationValidityDurationSeconds <= 0
        val invalidated = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
            info.isInvalidatedByBiometricEnrollment
        } else {
            true
        }
        val policy = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val authType = info.userAuthenticationType
            val bio = (authType and KeyProperties.AUTH_BIOMETRIC_STRONG) != 0
            val cred = (authType and KeyProperties.AUTH_DEVICE_CREDENTIAL) != 0
            when {
                bio && !cred -> if (invalidated) 3 else 2
                cred && !bio -> 4
                else -> 1
            }
        } else {
            if (perUseCrypto) {
                if (invalidated) 3 else 2
            } else {
                1
            }
        }
        KeyAuthInfo(required = true, perUseCrypto = perUseCrypto, policy = policy)
    }.getOrNull()

    private class KeyAgreementCryptoSupport(
        private val ctor: java.lang.reflect.Constructor<*>,
        private val getter: java.lang.reflect.Method,
    ) {
        fun wrap(agreement: KeyAgreement): BiometricPrompt.CryptoObject =
            ctor.newInstance(agreement) as BiometricPrompt.CryptoObject

        fun unwrap(crypto: BiometricPrompt.CryptoObject): KeyAgreement? =
            getter.invoke(crypto) as? KeyAgreement
    }

    private fun keyAgreementCryptoSupport(): KeyAgreementCryptoSupport? = runCatching {
        val ctor = cryptoObjectClass.getConstructor(KeyAgreement::class.java)
        val getter = cryptoObjectClass.getMethod("getKeyAgreement")
        KeyAgreementCryptoSupport(ctor, getter)
    }.getOrNull()

    fun make(name: String, unlockPolicy: Int, requireStrongBox: Boolean): AndroidKeyInfo {
        val keyAlias = alias(name)
        val purposes = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            KeyProperties.PURPOSE_SIGN or KeyProperties.PURPOSE_AGREE_KEY
        } else {
            KeyProperties.PURPOSE_SIGN
        }

        fun generate(strongBox: Boolean): java.security.KeyPair {
            val builder = KeyGenParameterSpec.Builder(keyAlias, purposes)
                .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
                .setDigests(KeyProperties.DIGEST_SHA256)
            if (unlockPolicy != 0) {
                builder.setUserAuthenticationRequired(true)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    when (unlockPolicy) {
                        2 -> {
                            builder.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
                            builder.setInvalidatedByBiometricEnrollment(false)
                        }
                        3 -> {
                            builder.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
                            builder.setInvalidatedByBiometricEnrollment(true)
                        }
                        4 -> builder.setUserAuthenticationParameters(15, KeyProperties.AUTH_DEVICE_CREDENTIAL)
                        else -> builder.setUserAuthenticationParameters(
                            15,
                            KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL,
                        )
                    }
                } else {
                    @Suppress("DEPRECATION")
                    builder.setUserAuthenticationValidityDurationSeconds(
                        if (unlockPolicy == 2 || unlockPolicy == 3) -1 else 15,
                    )
                }
            }
            if (strongBox && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                builder.setIsStrongBoxBacked(true)
            }
            val gen = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, "AndroidKeyStore")
            gen.initialize(builder.build())
            return gen.generateKeyPair()
        }

        var usedStrongBox = false
        val kp = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            try {
                usedStrongBox = true
                generate(true)
            } catch (e: StrongBoxUnavailableException) {
                if (requireStrongBox) throw ServiceCallException("E_UNAVAILABLE", "StrongBox unavailable: ${e.message}")
                usedStrongBox = false
                generate(false)
            }
        } else {
            if (requireStrongBox) throw ServiceCallException("E_UNSUPPORTED", "StrongBox requires Android 9+")
            generate(false)
        }
        val (hw, sb) = inspectHardware(kp.private)
        return AndroidKeyInfo(encodeX963(kp.public as ECPublicKey), hardwareBacked = hw, strongBox = sb || usedStrongBox)
    }

    fun publicKey(name: String): AndroidKeyInfo? {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val entry = ks.getEntry(alias(name), null) as? KeyStore.PrivateKeyEntry ?: return null
        val pub = entry.certificate.publicKey as? ECPublicKey ?: return null
        val (hw, sb) = inspectHardware(entry.privateKey)
        return AndroidKeyInfo(encodeX963(pub), hardwareBacked = hw, strongBox = sb)
    }

    fun sign(name: String, data: ByteArray, scope: ScopeKey, unlockPolicy: Int, promptWords: String): ByteArray {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val entry = ks.getEntry(alias(name), null) as? KeyStore.PrivateKeyEntry
            ?: throw ServiceCallException("E_NOT_FOUND", "key `$name` not found")
        val keyAuth = inspectAuth(entry.privateKey)
        val needPrompt = (keyAuth?.required == true) || unlockPolicy != 0
        val effectivePolicy = if (unlockPolicy != 0) unlockPolicy else (keyAuth?.policy ?: 0)
        val perUseCrypto = keyAuth?.perUseCrypto ?: (unlockPolicy == 2 || unlockPolicy == 3)
        val sig = Signature.getInstance("SHA256withECDSA")
        if (perUseCrypto) {
            sig.initSign(entry.privateKey)
            val authed = prompts.authenticate(scope, effectivePolicy, promptWords, BiometricPrompt.CryptoObject(sig))
            val s = authed?.signature ?: sig
            s.update(data)
            return s.sign()
        }
        if (needPrompt) prompts.authenticate(scope, effectivePolicy, promptWords, null)
        sig.initSign(entry.privateKey)
        sig.update(data)
        return sig.sign()
    }

    fun agree(
        name: String,
        peerPublicKeyX963: ByteArray,
        scope: ScopeKey,
        unlockPolicy: Int,
        promptWords: String,
    ): ByteArray {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            throw ServiceCallException("E_UNSUPPORTED", "Android Keystore ECDH requires Android 12 (API 31) or later")
        }
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val entry = ks.getEntry(alias(name), null) as? KeyStore.PrivateKeyEntry
            ?: throw ServiceCallException("E_NOT_FOUND", "key `$name` not found")
        val keyAuth = inspectAuth(entry.privateKey)
        val needPrompt = (keyAuth?.required == true) || unlockPolicy != 0
        val effectivePolicy = if (unlockPolicy != 0) unlockPolicy else (keyAuth?.policy ?: 0)
        val perUseCrypto = keyAuth?.perUseCrypto ?: (unlockPolicy == 2 || unlockPolicy == 3)
        val ecParams = (entry.certificate.publicKey as ECPublicKey).params
        val peerPub = decodeX963(peerPublicKeyX963, ecParams)
        val agreement = KeyAgreement.getInstance("ECDH", "AndroidKeyStore")
        if (perUseCrypto) {
            // BiometricPrompt.CryptoObject(KeyAgreement) was added in Android 16 QPR2 (API 36.1).
            val support = keyAgreementCryptoSupport()
                ?: throw ServiceCallException(
                    "E_UNSUPPORTED",
                    "Android Keystore ECDH with a biometry-only key requires BiometricPrompt.CryptoObject(KeyAgreement), available on Android 16 QPR2 (API 36.1) or later; create the key with UserPresence or None on earlier Android versions",
                )
            agreement.init(entry.privateKey)
            val authed = prompts.authenticate(scope, effectivePolicy, promptWords, support.wrap(agreement))
            val authedAgreement = authed?.let(support::unwrap) ?: agreement
            authedAgreement.doPhase(peerPub, true)
            return authedAgreement.generateSecret()
        }
        if (needPrompt) prompts.authenticate(scope, effectivePolicy, promptWords, null)
        agreement.init(entry.privateKey)
        agreement.doPhase(peerPub, true)
        return agreement.generateSecret()
    }

    fun delete(name: String) {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val keyAlias = alias(name)
        if (ks.containsAlias(keyAlias)) ks.deleteEntry(keyAlias)
    }

    private fun encodeX963(pub: ECPublicKey): ByteArray {
        val x = fixed32(pub.w.affineX.toByteArray())
        val y = fixed32(pub.w.affineY.toByteArray())
        return byteArrayOf(0x04) + x + y
    }

    private fun decodeX963(bytes: ByteArray, params: java.security.spec.ECParameterSpec): ECPublicKey {
        require(bytes.size == 65 && bytes[0] == 0x04.toByte()) { "expected 65-byte uncompressed X9.63 P-256 public key" }
        val x = java.math.BigInteger(1, bytes.copyOfRange(1, 33))
        val y = java.math.BigInteger(1, bytes.copyOfRange(33, 65))
        val kf = KeyFactory.getInstance("EC")
        return kf.generatePublic(ECPublicKeySpec(ECPoint(x, y), params)) as ECPublicKey
    }

    private fun fixed32(src: ByteArray): ByteArray {
        val out = ByteArray(32)
        if (src.size >= 32) {
            System.arraycopy(src, src.size - 32, out, 0, 32)
        } else {
            System.arraycopy(src, 0, out, 32 - src.size, src.size)
        }
        return out
    }
}

/**
 * App folders (`filesDir`, `cacheDir`, `cacheDir/tmp`), `AssetManager` bundled assets under
 * `app_assets/`, and SAF persisted URI permissions opened as detached POSIX file descriptors.
 */
internal class AndroidAppFiles(private val context: Context) {
    private val nextLease = AtomicLong(0L)
    private val leases = ConcurrentHashMap<Long, Int>()

    fun dataDir(): String = context.filesDir.absolutePath
    fun cachesDir(): String = context.cacheDir.absolutePath
    fun tempDir(): String = File(context.cacheDir, "tmp").apply { mkdirs() }.absolutePath

    fun readAsset(relPath: String): ByteArray {
        val clean = relPath.trimStart('/')
        if (clean.isEmpty() || clean.contains("..") || clean.contains('\\') || clean.contains('\u0000')) {
            throw ServiceCallException("E_INVALID", "invalid asset path: $relPath")
        }
        return try {
            context.assets.open("app_assets/$clean").use { it.readBytes() }
        } catch (_: FileNotFoundException) {
            throw ServiceCallException("E_NOT_FOUND", "asset `$relPath` not found")
        }
    }

    fun persistPickedUri(uri: Uri, writable: Boolean): Pair<String, String> {
        val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or
            if (writable) Intent.FLAG_GRANT_WRITE_URI_PERMISSION else 0
        try {
            context.contentResolver.takePersistableUriPermission(uri, flags)
        } catch (_: SecurityException) {
        }
        val name = queryDisplayName(uri) ?: uri.lastPathSegment?.substringAfterLast('/') ?: "document"
        return Pair(uri.toString(), name)
    }

    private fun queryDisplayName(uri: Uri): String? = runCatching {
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getString(0) else null
        }
    }.getOrNull()

    fun openPickedFd(uriString: String, writable: Boolean): Pair<Long, Int> {
        val mode = if (writable) "rw" else "r"
        val pfd = context.contentResolver.openFileDescriptor(Uri.parse(uriString), mode)
            ?: throw ServiceCallException("E_NOT_FOUND", "cannot open SAF URI: $uriString")
        val fd = pfd.detachFd()
        val lease = nextLease.incrementAndGet()
        leases[lease] = fd
        return Pair(lease, fd)
    }

    fun releaseLease(leaseId: Long) {
        leases.remove(leaseId)
    }

    fun close() {
        leases.clear()
    }
}

/** Per-session Android host bridge for compiled app-code Step 5a services (P12). */
internal class LibraryServicesHost(
    context: Context,
    activity: Activity? = null,
) {
    private data class PendingPick(
        val scope: ScopeKey,
        val isDir: Boolean,
        val writable: Boolean,
        val future: CompletableFuture<ByteArray>,
    )

    private val appContext = context.applicationContext
    private val mainHandler = Handler(Looper.getMainLooper())
    private val closed = AtomicBoolean(false)
    private val lifeLock = Any()
    private var lifePusher: Long = 0L
    private val nextPickSeq = AtomicInteger(0)
    private val activePickers = ConcurrentHashMap<Int, PendingPick>()
    private val pendingMainClosures = ConcurrentHashMap<Long, AtomicBoolean>()
    @Volatile
    private var activityRef: WeakReference<Activity>? = activity?.let { WeakReference(it) }

    val files = AndroidAppFiles(appContext)
    private val prompts = AndroidPromptController(appContext, { activityRef?.get() }, { closed.get() })
    private val secrets = AndroidNativeSecrets(appContext, prompts)
    private val keys = AndroidHardwareKeys(prompts)

    fun attachLifePusher(pusher: Long) {
        val dropNow: Long = synchronized(lifeLock) {
            if (closed.get()) {
                pusher
            } else {
                lifePusher = pusher
                0L
            }
        }
        if (dropNow != 0L) LibraryServicesNative.freeLife(dropNow)
    }

    fun pushLife(kind: Int) {
        synchronized(lifeLock) {
            if (lifePusher != 0L && !closed.get()) {
                LibraryServicesNative.pushLife(lifePusher, kind, 0L)
            }
        }
    }

    @Suppress("DEPRECATION")
    fun onTrimMemory(level: Int) {
        if (level >= android.content.ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW) {
            pushLife(3)
        }
    }

    fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?): Boolean {
        val pending = activePickers.remove(requestCode) ?: return false
        if (resultCode != Activity.RESULT_OK || data == null) {
            pending.future.complete(encodeError("E_CANCELLED", "user cancelled SAF document picker"))
            return true
        }
        val uris = ArrayList<Uri>()
        val clip = data.clipData
        if (clip != null && clip.itemCount > 0) {
            for (i in 0 until clip.itemCount) {
                clip.getItemAt(i)?.uri?.let(uris::add)
            }
        } else {
            data.data?.let(uris::add)
        }
        if (uris.isEmpty()) {
            pending.future.complete(encodeError("E_CANCELLED", "no document selected"))
            return true
        }
        val out = ByteArrayOutputStream()
        out.write(0) // ok
        writeU32(out, uris.size)
        for (uri in uris) {
            val (bm, name) = files.persistPickedUri(uri, pending.writable)
            writeStr(out, bm)
            writeStr(out, name)
            out.write(if (pending.isDir) 1 else 0)
        }
        pending.future.complete(out.toByteArray())
        return true
    }

    fun close() {
        if (!closed.compareAndSet(false, true)) return
        activityRef = null
        prompts.cancelAll()
        files.close()
        val pending = ArrayList(activePickers.values)
        activePickers.clear()
        for (p in pending) {
            p.future.complete(encodeError("E_CANCELLED", "activity closed"))
        }
        for (entry in pendingMainClosures.entries) {
            if (entry.value.compareAndSet(false, true)) {
                pendingMainClosures.remove(entry.key)
                LibraryServicesNative.dropMainClosure(entry.key, "E_CANCELLED", "session closed")
            }
        }
        pendingMainClosures.clear()
        val pusher: Long = synchronized(lifeLock) {
            val p = lifePusher
            lifePusher = 0L
            p
        }
        if (pusher != 0L) LibraryServicesNative.freeLife(pusher)
    }

    /** Single JNI entry point called from Rust (`app_library_services.rs`). */
    fun call(op: Int, opening: Long, request: Long, payload: ByteArray?): ByteArray? = try {
        val scope = ScopeKey(opening, request)
        val buf = ByteBuffer.wrap(payload ?: ByteArray(0)).order(ByteOrder.LITTLE_ENDIAN)
        when (op) {
            OP_SECRET_READ -> {
                val key = readStr(buf)
                buf.get() // accessible
                val unlock = buf.get().toInt() and 0xFF
                val prompt = readStr(buf)
                val bytes = secrets.read(key, scope, unlock, prompt)
                if (bytes == null) byteArrayOf(1) else byteArrayOf(0) + bytes
            }
            OP_SECRET_WRITE -> {
                val key = readStr(buf)
                val acc = buf.get().toInt() and 0xFF
                val unlock = buf.get().toInt() and 0xFF
                readStr(buf) // prompt
                val value = readBytes(buf)
                secrets.write(key, value, acc, unlock)
                byteArrayOf(0)
            }
            OP_SECRET_DELETE -> {
                secrets.delete(readStr(buf))
                byteArrayOf(0)
            }
            OP_KEY_MAKE -> {
                val name = readStr(buf)
                val unlock = buf.get().toInt() and 0xFF
                val reqHw = buf.get().toInt() != 0
                encodeKeyInfo(keys.make(name, unlock, reqHw))
            }
            OP_KEY_PUBLIC -> {
                val info = keys.publicKey(readStr(buf))
                if (info == null) byteArrayOf(1) else encodeKeyInfo(info)
            }
            OP_KEY_SIGN -> {
                val name = readStr(buf)
                val unlock = buf.get().toInt() and 0xFF
                val prompt = readStr(buf)
                val data = readBytes(buf)
                byteArrayOf(0) + keys.sign(name, data, scope, unlock, prompt)
            }
            OP_KEY_AGREE -> {
                val name = readStr(buf)
                val unlock = buf.get().toInt() and 0xFF
                val prompt = readStr(buf)
                val peer = readBytes(buf)
                byteArrayOf(0) + keys.agree(name, peer, scope, unlock, prompt)
            }
            OP_KEY_DELETE -> {
                keys.delete(readStr(buf))
                byteArrayOf(0)
            }
            OP_CANCEL_AUTH -> {
                prompts.cancel(opening, request)
                byteArrayOf(0)
            }
            OP_ASSET_READ -> byteArrayOf(0) + files.readAsset(readStr(buf))
            OP_PICK_FILES -> startSafPick(scope, buf)
            OP_CANCEL_PICK -> {
                cancelPick(opening, request)
                byteArrayOf(0)
            }
            OP_OPEN_PICKED -> {
                val uri = readStr(buf)
                val writable = buf.get().toInt() != 0
                val (lease, fd) = files.openPickedFd(uri, writable)
                val out = ByteBuffer.allocate(1 + 8 + 4).order(ByteOrder.LITTLE_ENDIAN)
                out.put(0)
                out.putLong(lease)
                out.putInt(fd)
                out.array()
            }
            OP_RELEASE_PICKED -> {
                files.releaseLease(opening)
                byteArrayOf(0)
            }
            OP_BG_REGISTER -> handleBgRegister(buf)
            OP_BG_REQUEST -> handleBgRequest(buf)
            OP_BG_UNREGISTER -> handleBgUnregister(buf)
            OP_PLATFORM_MAIN -> handlePlatformMain(opening)
            else -> encodeError("E_INVALID", "unknown Android service op $op")
        }
    } catch (e: ServiceCallException) {
        encodeError(e.code, e.message ?: e.code)
    } catch (t: Throwable) {
        Log.w(TAG, "Android service op $op failed", t)
        encodeError("E_UNAVAILABLE", t.message ?: t.javaClass.simpleName)
    }

    private fun handlePlatformMain(closurePtr: Long): ByteArray {
        if (closurePtr == 0L) return byteArrayOf(0)
        if (closed.get()) {
            LibraryServicesNative.dropMainClosure(closurePtr, "E_CANCELLED", "session closed")
            return byteArrayOf(0)
        }
        val claimed = AtomicBoolean(false)
        pendingMainClosures[closurePtr] = claimed
        if (closed.get()) {
            if (claimed.compareAndSet(false, true)) {
                pendingMainClosures.remove(closurePtr)
                LibraryServicesNative.dropMainClosure(closurePtr, "E_CANCELLED", "session closed")
            }
            return byteArrayOf(0)
        }
        val posted = mainHandler.post {
            if (!claimed.compareAndSet(false, true)) return@post
            pendingMainClosures.remove(closurePtr)
            if (closed.get()) {
                LibraryServicesNative.dropMainClosure(closurePtr, "E_CANCELLED", "session closed")
                return@post
            }
            val app = appContext
            val act = activityRef?.get()
            val loader = appContext.classLoader
            LibraryServicesNative.invokeMainClosure(closurePtr, app, act, loader)
        }
        if (!posted && claimed.compareAndSet(false, true)) {
            pendingMainClosures.remove(closurePtr)
            LibraryServicesNative.dropMainClosure(
                closurePtr,
                "E_UNAVAILABLE",
                "main looper rejected platform closure",
            )
        }
        return byteArrayOf(0)
    }

    private fun startSafPick(scope: ScopeKey, buf: ByteBuffer): ByteArray {
        if (closed.get()) return encodeError("E_CANCELLED", "session closed")
        val activity = activityRef?.get()
            ?: return encodeError("E_UNAVAILABLE", "SAF document picker requires an active Activity")
        val isDir = buf.get().toInt() != 0
        val multiple = buf.get().toInt() != 0
        val writable = buf.get().toInt() != 0
        val typeCount = buf.int
        val mimes = ArrayList<String>(typeCount)
        for (i in 0 until typeCount) {
            val raw = readStr(buf)
            if (raw.contains('/')) mimes.add(raw)
        }
        val reqCode = PICK_REQ_BASE + (nextPickSeq.getAndIncrement() and PICK_REQ_MASK)
        val future = CompletableFuture<ByteArray>()
        val pending = PendingPick(scope, isDir, writable, future)
        activePickers[reqCode] = pending
        if (closed.get()) {
            activePickers.remove(reqCode, pending)
            return encodeError("E_CANCELLED", "session closed")
        }
        mainHandler.post {
            val live = activityRef?.get()
            if (closed.get() || live == null || live.isFinishing || live.isDestroyed) {
                activePickers.remove(reqCode, pending)
                future.complete(encodeError("E_CANCELLED", "activity closed"))
                return@post
            }
            try {
                val intent = Intent(
                    if (isDir) Intent.ACTION_OPEN_DOCUMENT_TREE else Intent.ACTION_OPEN_DOCUMENT,
                ).apply {
                    addFlags(
                        Intent.FLAG_GRANT_READ_URI_PERMISSION or
                            Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION or
                            if (writable) Intent.FLAG_GRANT_WRITE_URI_PERMISSION else 0,
                    )
                    if (!isDir) {
                        addCategory(Intent.CATEGORY_OPENABLE)
                        type = if (mimes.size == 1) mimes[0] else "*/*"
                        if (mimes.size > 1) putExtra(Intent.EXTRA_MIME_TYPES, mimes.toTypedArray())
                        if (multiple) putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
                    }
                }
                @Suppress("DEPRECATION")
                live.startActivityForResult(intent, reqCode)
            } catch (t: Throwable) {
                activePickers.remove(reqCode, pending)
                future.complete(encodeError("E_UNAVAILABLE", t.message ?: "cannot launch document picker"))
            }
        }
        return try {
            future.get()
        } catch (_: InterruptedException) {
            Thread.currentThread().interrupt()
            encodeError("E_CANCELLED", "picker interrupted")
        } finally {
            activePickers.remove(reqCode, pending)
        }
    }

    private fun cancelPick(opening: Long, request: Long) {
        val toCancel = activePickers.entries.filter { (_, p) ->
            p.scope.opening == opening && (request == 0L || p.scope.request == request)
        }
        for ((code, p) in toCancel) {
            if (activePickers.remove(code, p)) {
                p.future.complete(encodeError("E_CANCELLED", "picker cancelled"))
            }
        }
    }

    private fun jobIdFor(taskId: String, oneShot: Boolean): Int {
        var h = 2166136261u
        for (b in taskId.toByteArray(StandardCharsets.UTF_8)) {
            h = (h xor b.toUInt()) * 16777619u
        }
        val base = 0x4558_0000 or (h.toInt() and 0x7FFF)
        return if (oneShot) base or 0x8000 else base
    }

    private fun taskPrefs() = appContext.getSharedPreferences("exact.bg.tasks", Context.MODE_PRIVATE)

    private fun handleBgRegister(buf: ByteBuffer): ByteArray {
        val taskId = readStr(buf)
        val kind = readStr(buf)
        val source = readStr(buf)
        val earliestMs = buf.long
        val reqNet = buf.get().toInt() != 0
        val reqPower = buf.get().toInt() != 0
        taskPrefs().edit().putString("src:$taskId", source).putString("kind:$taskId", kind).apply()
        val scheduler = appContext.getSystemService(Context.JOB_SCHEDULER_SERVICE) as JobScheduler
        val jobId = jobIdFor(taskId, oneShot = false)
        val extras = PersistableBundle().apply {
            putString("task_id", taskId)
            putString("source", source)
            putString("kind", kind)
        }
        val interval = maxOf(MIN_RECURRING_MS, if (earliestMs > 0L) earliestMs else MIN_RECURRING_MS)
        val info = JobInfo.Builder(
            jobId,
            ComponentName(appContext, "exact.android.LibraryBackgroundService"),
        )
            .setExtras(extras)
            .setPeriodic(interval)
            .setRequiredNetworkType(if (reqNet) JobInfo.NETWORK_TYPE_ANY else JobInfo.NETWORK_TYPE_NONE)
            .setRequiresCharging(reqPower)
            .setPersisted(true)
            .build()
        val rc = scheduler.schedule(info)
        if (rc != JobScheduler.RESULT_SUCCESS) {
            return encodeError("E_UNAVAILABLE", "JobScheduler refused task `$taskId` (code $rc)")
        }
        Log.i(TAG, "ExactBg: registered task=$taskId source=$source jobId=$jobId intervalMs=$interval")
        return byteArrayOf(0)
    }

    private fun handleBgRequest(buf: ByteBuffer): ByteArray {
        val taskId = readStr(buf)
        val earliestMs = buf.long
        val reqNet = buf.get().toInt() != 0
        val reqPower = buf.get().toInt() != 0
        val source = taskPrefs().getString("src:$taskId", null)
            ?: return encodeError("E_NOT_FOUND", "background task `$taskId` is not registered")
        val scheduler = appContext.getSystemService(Context.JOB_SCHEDULER_SERVICE) as JobScheduler
        val jobId = jobIdFor(taskId, oneShot = true)
        val extras = PersistableBundle().apply {
            putString("task_id", taskId)
            putString("source", source)
        }
        val builder = JobInfo.Builder(
            jobId,
            ComponentName(appContext, "exact.android.LibraryBackgroundService"),
        )
            .setExtras(extras)
            .setRequiredNetworkType(if (reqNet) JobInfo.NETWORK_TYPE_ANY else JobInfo.NETWORK_TYPE_NONE)
            .setRequiresCharging(reqPower)
            .setPersisted(true)
        if (earliestMs > 0L) builder.setMinimumLatency(earliestMs)
        val rc = scheduler.schedule(builder.build())
        if (rc != JobScheduler.RESULT_SUCCESS) {
            return encodeError("E_UNAVAILABLE", "JobScheduler refused one-shot `$taskId` (code $rc)")
        }
        Log.i(TAG, "ExactBg: requested task=$taskId source=$source jobId=$jobId delayMs=$earliestMs")
        return byteArrayOf(0)
    }

    private fun handleBgUnregister(buf: ByteBuffer): ByteArray {
        val taskId = readStr(buf)
        taskPrefs().edit().remove("src:$taskId").remove("kind:$taskId").apply()
        val scheduler = appContext.getSystemService(Context.JOB_SCHEDULER_SERVICE) as JobScheduler
        scheduler.cancel(jobIdFor(taskId, oneShot = false))
        scheduler.cancel(jobIdFor(taskId, oneShot = true))
        return byteArrayOf(0)
    }
}

private fun encodeKeyInfo(info: AndroidKeyInfo): ByteArray {
    val out = ByteArray(1 + 2 + info.publicKeyX963.size)
    out[0] = 0
    out[1] = if (info.hardwareBacked) 1 else 0
    out[2] = if (info.strongBox) 1 else 0
    System.arraycopy(info.publicKeyX963, 0, out, 3, info.publicKeyX963.size)
    return out
}

private fun encodeError(code: String, message: String): ByteArray {
    val out = ByteArrayOutputStream()
    out.write(2)
    writeStr(out, code)
    writeStr(out, message)
    return out.toByteArray()
}

private fun readBytes(buf: ByteBuffer): ByteArray {
    val len = buf.int
    val arr = ByteArray(len)
    buf.get(arr)
    return arr
}

private fun readStr(buf: ByteBuffer): String = String(readBytes(buf), StandardCharsets.UTF_8)

private fun writeU32(out: ByteArrayOutputStream, v: Int) {
    out.write(v and 0xFF)
    out.write((v ushr 8) and 0xFF)
    out.write((v ushr 16) and 0xFF)
    out.write((v ushr 24) and 0xFF)
}

private fun writeStr(out: ByteArrayOutputStream, s: String) {
    val b = s.toByteArray(StandardCharsets.UTF_8)
    writeU32(out, b.size)
    out.write(b)
}

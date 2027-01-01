// JVM host tests for `LibraryServices.kt` and `LibraryBackgroundService.kt`:
// verifies `BgCancelHandle` concurrency, `lifePusher` lock safety, `AndroidPromptController`
// scoped cancellation without callback hang, SAF picker cancellation, Activity recreation on
// rotation, and asset path validation (`LLP 1279 step 5`, `P12`).
package exact.android

import android.app.Activity
import android.app.job.JobParameters
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.net.Uri
import android.os.Build
import android.os.CancellationSignal
import android.os.Handler
import android.os.PersistableBundle
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import java.io.OutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.StandardCharsets
import java.security.Key
import java.security.KeyFactorySpi
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.KeyPairGeneratorSpi
import java.security.KeyStore
import java.security.KeyStoreSpi
import java.security.PrivateKey
import java.security.Provider
import java.security.PublicKey
import java.security.SecureRandom
import java.security.Security
import java.security.Signature
import java.security.cert.Certificate
import java.security.interfaces.ECPublicKey
import java.security.spec.AlgorithmParameterSpec
import java.security.spec.ECGenParameterSpec
import java.security.spec.KeySpec
import java.util.Collections
import java.util.Date
import java.util.Enumeration
import java.util.IdentityHashMap
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.CyclicBarrier
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import javax.crypto.KeyAgreement
import javax.crypto.KeyAgreementSpi
import javax.crypto.KeyGenerator
import javax.crypto.KeyGeneratorSpi
import javax.crypto.SecretKey
import kotlin.concurrent.thread

private object ProbeNative {
    @JvmStatic external fun lifeNew(): Long
    @JvmStatic external fun lifeFreeCount(): Int
    @JvmStatic external fun lifeUafCount(): Int
    @JvmStatic external fun bgUafCount(): Int
    @JvmStatic external fun bgDoubleFreeCount(): Int
    @JvmStatic external fun bgLiveCount(): Int
    @JvmStatic external fun pmInvokedCount(): Int
    @JvmStatic external fun pmDroppedCount(): Int
    @JvmStatic external fun pmHandlesMask(): Int
    @JvmStatic external fun bgRunHttpCount(): Int
    @JvmStatic external fun bgRunSocketsCount(): Int
    @JvmStatic external fun bgRunStartedCount(): Int
    @JvmStatic external fun bgTriggerCount(): Int
    @JvmStatic external fun bgSetRunDelayMs(ms: Int)
}

private class FakeActivity(rootDir: File) : Activity() {
    private val appCtx = FakeAppContext(rootDir)
    @Volatile var lastRequestCode: Int = -1
    @Volatile var lastIntent: Intent? = null
    @Volatile var launched = CountDownLatch(1)

    override fun getApplicationContext(): Context = appCtx
    override fun getFilesDir(): File = appCtx.filesDir
    override fun getCacheDir(): File = appCtx.cacheDir
    override fun getNoBackupFilesDir(): File = appCtx.noBackupFilesDir
    override fun getContentResolver(): ContentResolver = appCtx.contentResolver
    override fun isFinishing(): Boolean = false
    override fun isDestroyed(): Boolean = false
    override fun getString(resId: Int): String = when (resId) {
        android.R.string.cancel -> "Abbrechen"
        android.R.string.dialog_alert_title -> "Achtung"
        else -> super.getString(resId)
    }
    override fun getApplicationInfo(): ApplicationInfo = ApplicationInfo().apply { label = "MeineApp" }
    override fun <T> getSystemService(serviceClass: Class<T>): T? = appCtx.getSystemService(serviceClass)

    @Deprecated("test double")
    override fun startActivityForResult(intent: Intent?, requestCode: Int) {
        lastIntent = intent
        lastRequestCode = requestCode
        launched.countDown()
    }
}

private class FakeAppContext(private val root: File) : Context() {
    private val files = File(root, "files").apply { mkdirs() }
    private val cache = File(root, "cache").apply { mkdirs() }
    private val noBackup = File(root, "nobackup").apply { mkdirs() }
    private val bioMgr = BiometricManager()
    private val resolver = object : ContentResolver() {
        override fun takePersistableUriPermission(uri: Uri, modeFlags: Int) = Unit
    }

    override fun getApplicationContext(): Context = this
    override fun getFilesDir(): File = files
    override fun getCacheDir(): File = cache
    override fun getNoBackupFilesDir(): File = noBackup
    override fun getContentResolver(): ContentResolver = resolver
    @Suppress("UNCHECKED_CAST")
    override fun <T> getSystemService(serviceClass: Class<T>): T? =
        if (serviceClass == BiometricManager::class.java) bioMgr as T else null
}

private class StubCert(private val pub: PublicKey) : Certificate("X.509") {
    override fun getEncoded(): ByteArray = pub.encoded
    override fun verify(key: PublicKey?) {}
    override fun verify(key: PublicKey?, sigProvider: String?) {}
    override fun toString(): String = "StubCert"
    override fun getPublicKey(): PublicKey = pub
}

private object FakeKeyStoreState {
    val secrets = ConcurrentHashMap<String, SecretKey>()
    val pairs = ConcurrentHashMap<String, KeyPair>()
    val infos: MutableMap<Key, KeyInfo> = Collections.synchronizedMap(IdentityHashMap())
    val genCounts = ConcurrentHashMap<String, AtomicInteger>()
    @Volatile var genDelayMs: Long = 20L

    fun reset() {
        secrets.clear()
        pairs.clear()
        infos.clear()
        genCounts.clear()
        genDelayMs = 20L
    }

    fun recordGen(alias: String) {
        genCounts.computeIfAbsent(alias) { AtomicInteger(0) }.incrementAndGet()
        val d = genDelayMs
        if (d > 0) Thread.sleep(d)
    }

    fun keyInfoOf(spec: KeyGenParameterSpec): KeyInfo = KeyInfo(
        spec.isUserAuthenticationRequired,
        spec.userAuthenticationValidityDurationSeconds,
        spec.userAuthenticationType,
        spec.isInvalidatedByBiometricEnrollment,
        true,
        if (spec.isStrongBoxBacked) {
            KeyProperties.SECURITY_LEVEL_STRONGBOX
        } else {
            KeyProperties.SECURITY_LEVEL_TRUSTED_ENVIRONMENT
        },
    )
}

class FakeAndroidKeyStoreSpi : KeyStoreSpi() {
    override fun engineGetEntry(alias: String, protParam: KeyStore.ProtectionParameter?): KeyStore.Entry? {
        FakeKeyStoreState.pairs[alias]?.let {
            return KeyStore.PrivateKeyEntry(it.private, arrayOf(StubCert(it.public)))
        }
        FakeKeyStoreState.secrets[alias]?.let {
            return KeyStore.SecretKeyEntry(it)
        }
        return null
    }

    override fun engineGetKey(alias: String, password: CharArray?): Key? =
        FakeKeyStoreState.secrets[alias] ?: FakeKeyStoreState.pairs[alias]?.private

    override fun engineGetCertificateChain(alias: String): Array<Certificate>? =
        FakeKeyStoreState.pairs[alias]?.let { arrayOf(StubCert(it.public)) }

    override fun engineGetCertificate(alias: String): Certificate? =
        FakeKeyStoreState.pairs[alias]?.let { StubCert(it.public) }

    override fun engineGetCreationDate(alias: String): Date = Date()
    override fun engineSetKeyEntry(alias: String, key: Key, password: CharArray?, chain: Array<Certificate>?) {}
    override fun engineSetKeyEntry(alias: String, key: ByteArray, chain: Array<Certificate>?) {}
    override fun engineSetCertificateEntry(alias: String, cert: Certificate) {}
    override fun engineDeleteEntry(alias: String) {
        FakeKeyStoreState.secrets.remove(alias)
        FakeKeyStoreState.pairs.remove(alias)
    }
    override fun engineAliases(): Enumeration<String> =
        Collections.enumeration(FakeKeyStoreState.secrets.keys + FakeKeyStoreState.pairs.keys)
    override fun engineContainsAlias(alias: String): Boolean =
        FakeKeyStoreState.secrets.containsKey(alias) || FakeKeyStoreState.pairs.containsKey(alias)
    override fun engineSize(): Int = FakeKeyStoreState.secrets.size + FakeKeyStoreState.pairs.size
    override fun engineIsKeyEntry(alias: String): Boolean = engineContainsAlias(alias)
    override fun engineIsCertificateEntry(alias: String): Boolean = false
    override fun engineGetCertificateAlias(cert: Certificate): String? = null
    override fun engineStore(stream: OutputStream?, password: CharArray?) {}
    override fun engineLoad(stream: InputStream?, password: CharArray?) {}
}

class FakeAesKeyGenSpi : KeyGeneratorSpi() {
    private lateinit var spec: KeyGenParameterSpec
    override fun engineInit(random: SecureRandom?) {}
    override fun engineInit(params: AlgorithmParameterSpec, random: SecureRandom?) {
        spec = params as KeyGenParameterSpec
    }
    override fun engineInit(keysize: Int, random: SecureRandom?) {}
    override fun engineGenerateKey(): SecretKey {
        FakeKeyStoreState.recordGen(spec.keystoreAlias)
        val gen = KeyGenerator.getInstance("AES", "SunJCE")
        gen.init(if (spec.keySize > 0) spec.keySize else 256)
        val key = gen.generateKey()
        FakeKeyStoreState.secrets[spec.keystoreAlias] = key
        FakeKeyStoreState.infos[key] = FakeKeyStoreState.keyInfoOf(spec)
        return key
    }
}

class FakeRsaKeyPairGenSpi : KeyPairGeneratorSpi() {
    private lateinit var spec: KeyGenParameterSpec
    override fun initialize(keysize: Int, random: SecureRandom?) {}
    override fun initialize(params: AlgorithmParameterSpec, random: SecureRandom?) {
        spec = params as KeyGenParameterSpec
    }
    override fun generateKeyPair(): KeyPair {
        FakeKeyStoreState.recordGen(spec.keystoreAlias)
        val gen = KeyPairGenerator.getInstance("RSA", "SunRsaSign")
        gen.initialize(if (spec.keySize > 0) spec.keySize else 2048)
        val kp = gen.generateKeyPair()
        FakeKeyStoreState.pairs[spec.keystoreAlias] = kp
        FakeKeyStoreState.infos[kp.private] = FakeKeyStoreState.keyInfoOf(spec)
        return kp
    }
}

class FakeEcKeyPairGenSpi : KeyPairGeneratorSpi() {
    private lateinit var spec: KeyGenParameterSpec
    override fun initialize(keysize: Int, random: SecureRandom?) {}
    override fun initialize(params: AlgorithmParameterSpec, random: SecureRandom?) {
        spec = params as KeyGenParameterSpec
    }
    override fun generateKeyPair(): KeyPair {
        FakeKeyStoreState.recordGen(spec.keystoreAlias)
        val gen = KeyPairGenerator.getInstance("EC", "SunEC")
        gen.initialize(spec.algorithmParameterSpec ?: ECGenParameterSpec("secp256r1"))
        val kp = gen.generateKeyPair()
        FakeKeyStoreState.pairs[spec.keystoreAlias] = kp
        FakeKeyStoreState.infos[kp.private] = FakeKeyStoreState.keyInfoOf(spec)
        return kp
    }
}

class FakeKeyFactorySpi : KeyFactorySpi() {
    override fun engineGeneratePublic(keySpec: KeySpec): PublicKey =
        throw UnsupportedOperationException()
    override fun engineGeneratePrivate(keySpec: KeySpec): PrivateKey =
        throw UnsupportedOperationException()
    @Suppress("UNCHECKED_CAST")
    override fun <T : KeySpec?> engineGetKeySpec(key: Key, keySpec: Class<T>): T {
        if (keySpec == KeyInfo::class.java) {
            return (FakeKeyStoreState.infos[key] ?: throw IllegalArgumentException("no KeyInfo")) as T
        }
        throw UnsupportedOperationException()
    }
    override fun engineTranslateKey(key: Key): Key = key
}

class FakeEcdhKeyAgreementSpi : KeyAgreementSpi() {
    private val delegate = KeyAgreement.getInstance("ECDH", "SunEC")
    override fun engineInit(key: Key, random: SecureRandom?) = delegate.init(key, random)
    override fun engineInit(key: Key, params: AlgorithmParameterSpec?, random: SecureRandom?) =
        delegate.init(key, params, random)
    override fun engineDoPhase(key: Key, lastPhase: Boolean): Key? = delegate.doPhase(key, lastPhase)
    override fun engineGenerateSecret(): ByteArray = delegate.generateSecret()
    override fun engineGenerateSecret(sharedSecret: ByteArray, offset: Int): Int =
        delegate.generateSecret(sharedSecret, offset)
    override fun engineGenerateSecret(algorithm: String): SecretKey =
        delegate.generateSecret(algorithm)
}

@Suppress("DEPRECATION")
private class FakeAndroidKeyStoreProvider : Provider("AndroidKeyStore", 1.0, "JVM test provider") {
    init {
        put("KeyStore.AndroidKeyStore", FakeAndroidKeyStoreSpi::class.java.name)
        put("KeyGenerator.AES", FakeAesKeyGenSpi::class.java.name)
        put("KeyPairGenerator.RSA", FakeRsaKeyPairGenSpi::class.java.name)
        put("KeyPairGenerator.EC", FakeEcKeyPairGenSpi::class.java.name)
        put("KeyFactory.EC", FakeKeyFactorySpi::class.java.name)
        put("KeyFactory.RSA", FakeKeyFactorySpi::class.java.name)
        put("KeyAgreement.ECDH", FakeEcdhKeyAgreementSpi::class.java.name)
    }
}

private fun check(cond: Boolean, msg: String) {
    if (!cond) throw AssertionError(msg)
}

private fun encodePickPayload(isDir: Boolean = false): ByteArray {
    val buf = ByteBuffer.allocate(3 + 4).order(ByteOrder.LITTLE_ENDIAN)
    buf.put(if (isDir) 1 else 0)
    buf.put(0)
    buf.put(0)
    buf.putInt(0)
    return buf.array()
}

private fun decodeError(reply: ByteArray?): Pair<String, String> {
    check(reply != null && reply.isNotEmpty() && reply[0].toInt() == 2, "expected error reply")
    val bytes = reply!!
    val buf = ByteBuffer.wrap(bytes, 1, bytes.size - 1).order(ByteOrder.LITTLE_ENDIAN)
    val cLen = buf.int
    val code = ByteArray(cLen).also(buf::get).toString(StandardCharsets.UTF_8)
    val mLen = buf.int
    val msg = ByteArray(mLen).also(buf::get).toString(StandardCharsets.UTF_8)
    return code to msg
}

object LibraryServicesTest {
    @JvmStatic
    fun main(args: Array<String>) {
        System.load(args[0])
        if (Security.getProvider("AndroidKeyStore") == null) {
            Security.insertProviderAt(FakeAndroidKeyStoreProvider(), 1)
        }
        val root = File(args[1]).apply { mkdirs() }
        testBgCancelHandleConcurrency()
        testLifePusherSynchronization()
        testPromptControllerScopedCancellation()
        testSafPickerCancellationAndRotation(root)
        testAssetPathValidation(root)

        val failures = ArrayList<String>()
        fun runNew(name: String, block: () -> Unit) {
            try {
                block()
                println("PASS: $name")
            } catch (t: Throwable) {
                println("FAIL: $name -> ${t.javaClass.simpleName}: ${t.message}")
                failures.add("$name: ${t.message}")
            }
        }
        runNew("concurrentKeyCreation") { testConcurrentKeyCreation(root) }
        runNew("concurrentSecretWritesSameKey") { testConcurrentSecretWritesSameKey(root) }
        runNew("hardwareKeySignReadsKeyInfo") { testHardwareKeySignReadsKeyInfo(root) }
        runNew("hardwareKeyAgreeBiometryCryptoObject") { testHardwareKeyAgreeBiometryCryptoObject(root) }
        runNew("promptUsesLocalizedSystemStrings") { testPromptUsesLocalizedSystemStrings(root) }
        runNew("backgroundServiceRejectedStartCleansCancel") { testBackgroundServiceRejectedStartCleansCancel(root) }
        runNew("platformMainDispatchesAndDropsOnceOnClose") { testPlatformMainDispatchesAndDropsOnceOnClose(root) }
        runNew("backgroundServicePassesHttpFactoryAndCancelsOnStopJob") { testBackgroundServicePassesHttpFactoryAndCancelsOnStopJob(root) }
        if (failures.isNotEmpty()) {
            throw AssertionError("Failed checks:\n" + failures.joinToString("\n"))
        }
        println("LibraryServicesTest passed")
    }

    private fun testBgCancelHandleConcurrency() {
        repeat(300) {
            val h = BgCancelHandle(LibraryServicesNative.bgCancelNew())
            val start = CountDownLatch(1)
            val t = thread {
                start.await()
                h.trigger()
            }
            start.countDown()
            h.close()
            h.trigger() // late trigger after close must be a safe no-op
            t.join(2000)
            check(!t.isAlive, "trigger thread hung")
        }
        check(ProbeNative.bgUafCount() == 0, "bgCancelTrigger ran after bgCancelFree")
        check(ProbeNative.bgDoubleFreeCount() == 0, "bgCancelFree ran more than once")
        check(ProbeNative.bgLiveCount() == 0, "BgCancelHandle leaked native handles")
    }

    private fun testLifePusherSynchronization() {
        val dir = File.createTempFile("exact-life-", "").apply {
            delete()
            mkdirs()
        }
        val act = FakeActivity(dir)
        val host = LibraryServicesHost(act.applicationContext, act)
        host.attachLifePusher(ProbeNative.lifeNew())
        val stop = AtomicBoolean(false)
        val pushed = AtomicInteger(0)
        val threads = (0 until 4).map {
            thread {
                while (!stop.get()) {
                    host.pushLife(1)
                    if (pushed.incrementAndGet() > 500) break
                }
            }
        }
        Thread.sleep(5)
        host.close()
        host.close() // idempotent
        stop.set(true)
        threads.forEach { it.join(2000) }
        check(ProbeNative.lifeFreeCount() == 1, "lifePusher must be freed strictly once")
        check(ProbeNative.lifeUafCount() == 0, "pushLife ran after freeLife")
        dir.deleteRecursively()
    }

    private fun testPromptControllerScopedCancellation() {
        val dir = File.createTempFile("exact-prompt-", "").apply {
            delete()
            mkdirs()
        }
        val act = FakeActivity(dir)
        val closed = AtomicBoolean(false)
        val ctrl = AndroidPromptController(act.applicationContext, { act }, { closed.get() })

        fun startPrompt(opening: Long, req: Long): CompletableFuture<Throwable?> {
            val out = CompletableFuture<Throwable?>()
            thread {
                try {
                    ctrl.authenticate(ScopeKey(opening, req), 1, "Unlock", null)
                    out.complete(null)
                } catch (t: Throwable) {
                    out.complete(t)
                }
            }
            return out
        }

        // Wait until all 3 authenticate() calls have posted onto Handler (so they are in `active`).
        val f11 = startPrompt(1, 1)
        val f12 = startPrompt(1, 2)
        val f21 = startPrompt(2, 1)
        Handler.waitPosted(3)

        // Cancel only (1, 1): unblocks immediately even though BiometricPrompt never calls back.
        ctrl.cancel(1, 1)
        val e11 = f11.get(2, TimeUnit.SECONDS) as? ServiceCallException
        check(e11?.code == "E_CANCELLED", "expected E_CANCELLED for (1,1), got $e11")
        check(!f12.isDone && !f21.isDone, "cancelling (1,1) must not cancel sibling prompts")

        // Cancel opening 1 (request=0): unblocks (1, 2) and leaves opening 2 running.
        ctrl.cancel(1, 0)
        val e12 = f12.get(2, TimeUnit.SECONDS) as? ServiceCallException
        check(e12?.code == "E_CANCELLED", "expected E_CANCELLED for (1,2), got $e12")
        check(!f21.isDone, "cancelling opening 1 must not cancel opening 2")

        // Activity destroy / rotation -> cancelAll unblocks opening 2 promptly.
        closed.set(true)
        ctrl.cancelAll()
        val e21 = f21.get(2, TimeUnit.SECONDS) as? ServiceCallException
        check(e21?.code == "E_CANCELLED", "expected E_CANCELLED for (2,1) on cancelAll, got $e21")
        Handler.clearPosted()
        dir.deleteRecursively()
    }

    private fun testSafPickerCancellationAndRotation(root: File) {
        val act1 = FakeActivity(root)
        val host1 = LibraryServicesHost(act1.applicationContext, act1)

        // 1. Single pick call cancelled via OP_CANCEL_PICK (call drop).
        val pick1 = CompletableFuture<ByteArray?>()
        thread { pick1.complete(host1.call(11, 1L, 10L, encodePickPayload())) }
        Handler.runNext()
        check(act1.launched.await(2, TimeUnit.SECONDS), "activity1 did not launch SAF picker")
        host1.call(12, 1L, 10L, ByteArray(0))
        val (code1, _) = decodeError(pick1.get(2, TimeUnit.SECONDS))
        check(code1 == "E_CANCELLED", "OP_CANCEL_PICK must return E_CANCELLED, got $code1")

        // 2. Activity destroy / recreation (rotation) while a SAF picker is open.
        act1.launched = CountDownLatch(1)
        val pick2 = CompletableFuture<ByteArray?>()
        thread { pick2.complete(host1.call(11, 1L, 11L, encodePickPayload())) }
        Handler.runNext()
        check(act1.launched.await(2, TimeUnit.SECONDS), "activity1 did not launch second SAF picker")

        host1.close() // ExactActivity.onDestroy()
        val (code2, _) = decodeError(pick2.get(2, TimeUnit.SECONDS))
        check(code2 == "E_CANCELLED", "close() on rotation must cancel active SAF picker, got $code2")

        // Closed host refuses new picks immediately.
        val (codeClosed, _) = decodeError(host1.call(11, 1L, 12L, encodePickPayload()))
        check(codeClosed == "E_CANCELLED", "closed host must return E_CANCELLED")

        // 3. Recreated Activity creates a fresh LibraryServicesHost and completes a pick cleanly.
        val act2 = FakeActivity(root)
        val host2 = LibraryServicesHost(act2.applicationContext, act2)
        val pick3 = CompletableFuture<ByteArray?>()
        thread { pick3.complete(host2.call(11, 2L, 1L, encodePickPayload())) }
        Handler.runNext()
        check(act2.launched.await(2, TimeUnit.SECONDS), "recreated activity2 did not launch SAF picker")
        val uri = Uri.parse("content://com.android.externalstorage.documents/document/primary%3Ahello.txt")
        val resultIntent = Intent().apply { data = uri }
        val handled = host2.onActivityResult(act2.lastRequestCode, Activity.RESULT_OK, resultIntent)
        check(handled, "recreated host2 must handle its own SAF requestCode")
        val okBytes = pick3.get(2, TimeUnit.SECONDS)
        check(okBytes != null && okBytes.isNotEmpty() && okBytes[0].toInt() == 0, "expected ok SAF reply")
        val raw = okBytes!!
        val buf = ByteBuffer.wrap(raw, 1, raw.size - 1).order(ByteOrder.LITTLE_ENDIAN)
        val count = buf.int
        check(count == 1, "expected 1 picked URI, got $count")
        val bmLen = buf.int
        val bm = ByteArray(bmLen).also(buf::get).toString(StandardCharsets.UTF_8)
        check(bm == uri.toString(), "bookmark mismatch: $bm")
        host2.close()
    }

    private fun testAssetPathValidation(root: File) {
        val act = FakeActivity(root)
        val files = AndroidAppFiles(act.applicationContext)
        for (bad in listOf("../secret", "a\\b", "foo\u0000bar", "")) {
            val threw = try {
                files.readAsset(bad)
                false
            } catch (e: ServiceCallException) {
                e.code == "E_INVALID"
            }
            check(threw, "invalid asset path `$bad` was not rejected with E_INVALID")
        }
    }

    private fun testConcurrentKeyCreation(root: File) {
        FakeKeyStoreState.reset()
        val dir = File(root, "conc-keys").apply {
            deleteRecursively()
            mkdirs()
        }
        val act = FakeActivity(dir)
        val prompts = AndroidPromptController(act.applicationContext, { act }, { false })
        val secrets = AndroidNativeSecrets(act.applicationContext, prompts)

        // 1. Concurrent AES key creation across 8 threads must generate the key once and preserve all values.
        val barrier = CyclicBarrier(8)
        val errs = Collections.synchronizedList(ArrayList<Throwable>())
        val threads = (0 until 8).map { i ->
            thread {
                try {
                    barrier.await(2, TimeUnit.SECONDS)
                    secrets.write("k$i", "val-$i".toByteArray(), accessible = 0, unlockPolicy = 0)
                } catch (t: Throwable) {
                    errs.add(t)
                }
            }
        }
        threads.forEach { it.join(5000) }
        check(errs.isEmpty(), "concurrent AES writes threw: $errs")
        val aesGens = FakeKeyStoreState.genCounts["exact.app.secrets.default"]?.get() ?: 0
        check(aesGens == 1, "AES key must be generated once, was generated $aesGens times")
        for (i in 0 until 8) {
            val got = secrets.read("k$i", ScopeKey(1, i.toLong()), 0, "")
            check(got != null && String(got) == "val-$i", "secret k$i was corrupted or lost")
        }

        // 2. Concurrent RSA wrap key creation across 4 threads must generate the RSA key once.
        val rsaBarrier = CyclicBarrier(4)
        val rsaErrs = Collections.synchronizedList(ArrayList<Throwable>())
        val rsaThreads = (0 until 4).map { i ->
            thread {
                try {
                    rsaBarrier.await(2, TimeUnit.SECONDS)
                    secrets.write("r$i", "rval-$i".toByteArray(), accessible = 0, unlockPolicy = 2)
                } catch (t: Throwable) {
                    rsaErrs.add(t)
                }
            }
        }
        rsaThreads.forEach { it.join(10000) }
        check(rsaErrs.isEmpty(), "concurrent RSA writes threw: $rsaErrs")
        val rsaGens = FakeKeyStoreState.genCounts["exact.app.secrets.rsa.p2"]?.get() ?: 0
        check(rsaGens == 1, "RSA wrap key must be generated once, was generated $rsaGens times")
    }

    private fun testConcurrentSecretWritesSameKey(root: File) {
        FakeKeyStoreState.reset()
        FakeKeyStoreState.genDelayMs = 0L
        val dir = File(root, "conc-same-secret").apply {
            deleteRecursively()
            mkdirs()
        }
        val act = FakeActivity(dir)
        val prompts = AndroidPromptController(act.applicationContext, { act }, { false })
        val secrets = AndroidNativeSecrets(act.applicationContext, prompts)
        // Warm up AES key first so this test isolates concurrent writes to one secret.
        secrets.write("shared", "init".toByteArray(), accessible = 0, unlockPolicy = 0)

        val sameErrs = Collections.synchronizedList(ArrayList<Throwable>())
        val sameBarrier = CyclicBarrier(8)
        val validPayloads = (0 until 8).map { i -> "payload-$i-" + "x".repeat(4096) }.toSet()
        val sameThreads = (0 until 8).map { i ->
            val bytes = ("payload-$i-" + "x".repeat(4096)).toByteArray()
            thread {
                try {
                    sameBarrier.await(2, TimeUnit.SECONDS)
                    repeat(60) {
                        secrets.write("shared", bytes, accessible = 0, unlockPolicy = 0)
                    }
                } catch (t: Throwable) {
                    sameErrs.add(t)
                }
            }
        }
        sameThreads.forEach { it.join(5000) }
        check(sameErrs.isEmpty(), "concurrent writes to one secret collided: ${sameErrs.firstOrNull()}")
        val finalVal = secrets.read("shared", ScopeKey(1, 99), 0, "")?.let { String(it) }
        check(finalVal in validPayloads, "final shared secret value invalid: $finalVal")
        val leftoverTmps = File(act.noBackupFilesDir, "exact.app.secrets")
            .listFiles { f -> f.name.startsWith(".tmp-") }?.size ?: 0
        check(leftoverTmps == 0, "leftover temp files: $leftoverTmps")
    }

    private fun testHardwareKeySignReadsKeyInfo(root: File) {
        FakeKeyStoreState.reset()
        FakeKeyStoreState.genDelayMs = 0L
        BiometricPrompt.resetProbe()
        BiometricPrompt.autoSucceed = true
        Handler.runImmediate = true
        try {
            val act = FakeActivity(File(root, "hw-sign").apply { mkdirs() })
            val prompts = AndroidPromptController(act.applicationContext, { act }, { false })
            val keys = AndroidHardwareKeys(prompts)

            // Biometry-only key (unlockPolicy=2), signed with unlockPolicy=0 -> must read KeyInfo and prompt with CryptoObject(Signature).
            val bioInfo = keys.make("bio_sign", unlockPolicy = 2, requireStrongBox = false)
            val data = "hello-sign".toByteArray()
            val sig = keys.sign("bio_sign", data, ScopeKey(1, 1), unlockPolicy = 0, promptWords = "")
            check(BiometricPrompt.authCalls == 1, "sign with unlockPolicy=0 on auth-bound key must prompt once, got ${BiometricPrompt.authCalls}")
            check(BiometricPrompt.lastCryptoObject?.signature != null, "biometry-only sign must pass CryptoObject(Signature)")
            check(BiometricPrompt.lastAuthenticators == BiometricManager.Authenticators.BIOMETRIC_STRONG, "expected BIOMETRIC_STRONG")
            check(sig.isNotEmpty() && bioInfo.publicKeyX963.size == 65, "expected non-empty signature")

            // Timed UserPresence key (unlockPolicy=1), signed with unlockPolicy=0 -> must read KeyInfo and prompt without CryptoObject.
            BiometricPrompt.resetProbe()
            BiometricPrompt.autoSucceed = true
            keys.make("up_sign", unlockPolicy = 1, requireStrongBox = false)
            val sig2 = keys.sign("up_sign", data, ScopeKey(1, 2), unlockPolicy = 0, promptWords = "")
            check(BiometricPrompt.authCalls == 1, "sign with unlockPolicy=0 on UserPresence key must prompt once, got ${BiometricPrompt.authCalls}")
            check(BiometricPrompt.lastCryptoObject == null, "timed UserPresence sign must not wrap CryptoObject")
            check(
                BiometricPrompt.lastAuthenticators == (BiometricManager.Authenticators.BIOMETRIC_STRONG or BiometricManager.Authenticators.DEVICE_CREDENTIAL),
                "expected BIOMETRIC_STRONG | DEVICE_CREDENTIAL, got ${BiometricPrompt.lastAuthenticators}",
            )
            check(sig2.isNotEmpty(), "expected signature")
        } finally {
            Handler.runImmediate = false
            BiometricPrompt.resetProbe()
        }
    }

    private fun testHardwareKeyAgreeBiometryCryptoObject(root: File) {
        FakeKeyStoreState.reset()
        FakeKeyStoreState.genDelayMs = 0L
        BiometricPrompt.resetProbe()
        BiometricPrompt.autoSucceed = true
        Handler.runImmediate = true
        try {
            val act = FakeActivity(File(root, "hw-agree").apply { mkdirs() })
            val prompts = AndroidPromptController(act.applicationContext, { act }, { false })
            val keys = AndroidHardwareKeys(prompts)

            // Create peer key and biometry-only local key.
            val peerInfo = keys.make("peer_k", unlockPolicy = 0, requireStrongBox = false)
            keys.make("bio_agree", unlockPolicy = 2, requireStrongBox = false)

            // Calling agree with unlockPolicy=0 on a biometry-only key must prompt with CryptoObject(KeyAgreement).
            val shared = keys.agree("bio_agree", peerInfo.publicKeyX963, ScopeKey(1, 1), unlockPolicy = 0, promptWords = "")
            check(BiometricPrompt.authCalls == 1, "agree on biometry-only key must prompt once, got ${BiometricPrompt.authCalls}")
            check(BiometricPrompt.lastCryptoObject?.keyAgreement != null, "biometry-only agree must pass CryptoObject(KeyAgreement)")
            check(shared.size == 32, "expected 32-byte P-256 ECDH secret, got ${shared.size}")

            // On Android versions without BiometricPrompt.CryptoObject(KeyAgreement) (API < 36.1),
            // refuse with E_UNSUPPORTED and a clear message explaining the requirement.
            val legacyKeys = AndroidHardwareKeys(prompts, cryptoObjectClass = Any::class.java)
            val err = try {
                legacyKeys.agree("bio_agree", peerInfo.publicKeyX963, ScopeKey(1, 2), unlockPolicy = 0, promptWords = "")
                null
            } catch (e: ServiceCallException) {
                e
            }
            check(err != null && err.code == "E_UNSUPPORTED", "expected E_UNSUPPORTED without CryptoObject(KeyAgreement), got $err")
            check(
                err!!.message?.contains("36.1") == true && err.message?.contains("KeyAgreement") == true,
                "expected clear API 36.1 KeyAgreement message, got `${err.message}`",
            )
        } finally {
            Handler.runImmediate = false
            BiometricPrompt.resetProbe()
        }
    }

    private fun testPromptUsesLocalizedSystemStrings(root: File) {
        BiometricPrompt.resetProbe()
        BiometricPrompt.autoSucceed = true
        BiometricManager.nextPromptMessage = "Identität bestätigen"
        Handler.runImmediate = true
        try {
            val act = FakeActivity(File(root, "loc-prompt").apply { mkdirs() })
            val ctrl = AndroidPromptController(act.applicationContext, { act }, { false })

            // Blank promptWords + BIOMETRIC_STRONG -> system promptMessage + localized Cancel.
            ctrl.authenticate(ScopeKey(1, 1), unlockPolicy = 2, promptWords = "", cryptoObject = null)
            check(
                BiometricPrompt.lastTitle?.toString() == "Identität bestätigen",
                "expected localized BiometricManager promptMessage, got `${BiometricPrompt.lastTitle}`",
            )
            check(
                BiometricPrompt.lastNegativeText?.toString() == "Abbrechen",
                "expected localized android.R.string.cancel (`Abbrechen`), got `${BiometricPrompt.lastNegativeText}`",
            )
            check(BiometricPrompt.lastDescription == null, "blank promptWords should leave description null")

            // When BiometricManager.getStrings returns null (or older API), fall back to app label (not English literal).
            BiometricPrompt.resetProbe()
            BiometricPrompt.autoSucceed = true
            BiometricManager.nextPromptMessage = null
            ctrl.authenticate(ScopeKey(1, 2), unlockPolicy = 2, promptWords = "", cryptoObject = null)
            check(
                BiometricPrompt.lastTitle?.toString() == "MeineApp",
                "expected localized app label fallback (`MeineApp`), got `${BiometricPrompt.lastTitle}`",
            )
            check(
                BiometricPrompt.lastNegativeText?.toString() == "Abbrechen",
                "expected localized cancel fallback, got `${BiometricPrompt.lastNegativeText}`",
            )

            // Explicit promptWords should not be duplicated into both title and description.
            BiometricPrompt.resetProbe()
            BiometricPrompt.autoSucceed = true
            ctrl.authenticate(ScopeKey(1, 3), unlockPolicy = 2, promptWords = "Sign transfer", cryptoObject = null)
            check(BiometricPrompt.lastTitle?.toString() == "Sign transfer", "expected explicit prompt title")
            check(BiometricPrompt.lastDescription == null, "explicit promptWords must not be duplicated into description")
        } finally {
            Handler.runImmediate = false
            BiometricManager.nextPromptMessage = null
            BiometricPrompt.resetProbe()
        }
    }

    private fun testBackgroundServiceRejectedStartCleansCancel(root: File) {
        val beforeLive = ProbeNative.bgLiveCount()
        val svc = LibraryBackgroundService()
        svc.appContext = FakeAppContext(File(root, "bg-svc").apply { mkdirs() })
        // Shut down executor first, then simulate an incoming onStartJob racing with onDestroy.
        svc.onDestroy()
        val extras = PersistableBundle().apply { putString("source", "sync") }
        val params = JobParameters(42, extras)
        val started = svc.onStartJob(params)
        check(!started, "rejected onStartJob must return false")
        check(svc.finishedCount == 1 && svc.lastWantsReschedule, "rejected onStartJob must call jobFinished(params, true)")
        check(ProbeNative.bgLiveCount() == beforeLive, "rejected onStartJob leaked native BgCancelHandle")
    }

    private fun testPlatformMainDispatchesAndDropsOnceOnClose(root: File) {
        val beforeInvoked = ProbeNative.pmInvokedCount()
        val beforeDropped = ProbeNative.pmDroppedCount()
        val act = FakeActivity(File(root, "pm").apply { mkdirs() })
        val host = LibraryServicesHost(act.applicationContext, act)

        // 1. Queued closure runs on main handler and passes non-null Application, Activity, ClassLoader.
        host.call(18, 1001L, 0L, ByteArray(0))
        Handler.runNext()
        check(
            ProbeNative.pmInvokedCount() == beforeInvoked + 1,
            "expected invokeMainClosure count +1, got ${ProbeNative.pmInvokedCount()}",
        )
        check(
            ProbeNative.pmHandlesMask() == 7,
            "expected Application + Activity + ClassLoader non-null (mask 7), got ${ProbeNative.pmHandlesMask()}",
        )

        // 2. Queued closure when host.close() runs before main handler executes -> dropped strictly once.
        host.call(18, 1002L, 0L, ByteArray(0))
        host.close()
        Handler.runNext() // queued runnable runs after close: must be a no-op
        check(
            ProbeNative.pmDroppedCount() == beforeDropped + 1,
            "expected dropMainClosure count +1 on close, got ${ProbeNative.pmDroppedCount()}",
        )
        check(
            ProbeNative.pmInvokedCount() == beforeInvoked + 1,
            "cancelled platform closure must never run after close",
        )

        // 3. Closure submitted to already-closed host drops immediately once.
        host.call(18, 1003L, 0L, ByteArray(0))
        check(
            ProbeNative.pmDroppedCount() == beforeDropped + 2,
            "expected immediate dropMainClosure on closed host",
        )
    }

    private fun testBackgroundServicePassesHttpFactoryAndCancelsOnStopJob(root: File) {
        val beforeLive = ProbeNative.bgLiveCount()
        val beforeHttp = ProbeNative.bgRunHttpCount()
        val beforeSockets = ProbeNative.bgRunSocketsCount()
        val svc = LibraryBackgroundService()
        svc.appContext = FakeAppContext(File(root, "bg-svc-live").apply { mkdirs() })
        try {
            // 1. Normal completion delivers non-null httpFactory, socketsFactory, folders, and host without reschedule.
            ProbeNative.bgSetRunDelayMs(0)
            val extras = PersistableBundle().apply { putString("source", "sync") }
            val p1 = JobParameters(7, extras)
            check(svc.onStartJob(p1), "onStartJob must accept valid background job")
            val deadline1 = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
            while (svc.finishedCount < 1 && System.nanoTime() < deadline1) {
                Thread.sleep(2)
            }
            check(svc.finishedCount == 1, "background job did not finish")
            check(!svc.lastWantsReschedule, "rc=0 must not request reschedule")
            check(
                ProbeNative.bgRunHttpCount() == beforeHttp + 1,
                "LibraryBackgroundService must pass non-null httpFactory to runBackground",
            )
            check(
                ProbeNative.bgRunSocketsCount() == beforeSockets + 1,
                "LibraryBackgroundService must pass non-null socketsFactory to runBackground",
            )
            check(ProbeNative.bgLiveCount() == beforeLive, "completed job leaked native BgCancelHandle")

            // 2. Stopping mid-flight triggers BgCancelHandle, unblocks runBackground, and requests reschedule.
            val beforeStarted = ProbeNative.bgRunStartedCount()
            val beforeTriggers = ProbeNative.bgTriggerCount()
            ProbeNative.bgSetRunDelayMs(2000)
            val p2 = JobParameters(8, extras)
            check(svc.onStartJob(p2), "second onStartJob must start")
            val deadlineStart = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
            while (ProbeNative.bgRunStartedCount() <= beforeStarted && System.nanoTime() < deadlineStart) {
                Thread.sleep(2)
            }
            check(ProbeNative.bgRunStartedCount() > beforeStarted, "second background job never entered runBackground")
            check(svc.onStopJob(p2), "onStopJob must request reschedule")
            val deadline2 = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
            while (svc.finishedCount < 2 && System.nanoTime() < deadline2) {
                Thread.sleep(2)
            }
            check(svc.finishedCount == 2, "cancelled background job did not finish promptly")
            check(svc.lastWantsReschedule, "cancelled background job must request reschedule")
            check(ProbeNative.bgTriggerCount() > beforeTriggers, "onStopJob did not trigger BgCancelHandle")
            check(
                ProbeNative.bgRunHttpCount() == beforeHttp + 2,
                "second background job must also pass non-null httpFactory",
            )
            check(
                ProbeNative.bgRunSocketsCount() == beforeSockets + 2,
                "second background job must also pass non-null socketsFactory",
            )
            check(ProbeNative.bgLiveCount() == beforeLive, "cancelled job leaked native BgCancelHandle")
            check(ProbeNative.bgUafCount() == 0, "BgCancelHandle UAF during stop")
            check(ProbeNative.bgDoubleFreeCount() == 0, "BgCancelHandle double free during stop")
        } finally {
            ProbeNative.bgSetRunDelayMs(0)
            svc.onDestroy()
        }
    }
}

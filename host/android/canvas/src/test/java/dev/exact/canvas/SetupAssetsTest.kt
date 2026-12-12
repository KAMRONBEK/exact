package dev.exact.canvas

import android.content.Context
import android.content.res.AssetManager
import android.os.ParcelFileDescriptor
import java.io.ByteArrayInputStream
import java.io.File
import java.io.FileNotFoundException
import java.io.InputStream
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.shadows.ShadowArscAssetManager10

/**
 * Cold launch prepares `filesDir/app` without copying APK `assets/app/` on the main thread, clears stale files when
 * the install stamp changes, materializes requested files and local HTML directory trees lazily and atomically, and
 * keeps signed OTA generations strictly isolated from the APK ([AssetRoot], [Setup], [Sources], [Files], [SoundOutput]).
 */
@RunWith(RobolectricTestRunner::class)
@Config(
    sdk = [31],
    manifest = Config.NONE,
    shadows = [SetupAssetsTest.FakeNative::class, SetupAssetsTest.FakeAssets::class],
)
class SetupAssetsTest {
    @Implements(Native::class, isInAndroidSdk = false)
    class FakeNative {
        companion object {
            var otaRoot: String? = null
            /** What `delivery::package_asset` answers by name, under a signed update. */
            var copies: Map<String, String> = emptyMap()
            val asked = ArrayList<String>()
            @JvmStatic @Implementation fun __staticInitializer__() {}
            @JvmStatic @Implementation fun assetRoot(): String? = otaRoot
            @JvmStatic @Implementation fun packageAsset(path: String): String? = copies[path].also { asked += path }
            @JvmStatic @Implementation fun underAgent(name: String): Boolean = false
            @JvmStatic @Implementation fun appFile(path: String): String? = null
            @JvmStatic @Implementation fun openApp(path: String): ParcelFileDescriptor? = null
        }
    }

    @Implements(AssetManager::class)
    class FakeAssets : ShadowArscAssetManager10() {
        companion object {
            val entries = LinkedHashMap<String, ByteArray>()
            val opened = ArrayList<String>()
            val listed = ArrayList<String>()

            fun reset() {
                entries.clear()
                opened.clear()
                listed.clear()
            }
        }

        @Implementation fun open(fileName: String): InputStream = open(fileName, AssetManager.ACCESS_STREAMING)

        @Implementation fun open(fileName: String, accessMode: Int): InputStream {
            opened += fileName
            val bytes = entries[fileName] ?: throw FileNotFoundException(fileName)
            return ByteArrayInputStream(bytes)
        }

        @Implementation fun list(path: String): Array<String> {
            listed += path
            val prefix = if (path.isEmpty()) "" else "${path.trimEnd('/')}/"
            val children = LinkedHashSet<String>()
            for (key in entries.keys) {
                if (!key.startsWith(prefix)) continue
                val rest = key.substring(prefix.length)
                if (rest.isEmpty()) continue
                children.add(rest.substringBefore('/'))
            }
            return children.toTypedArray()
        }
    }

    private val app: Context get() = RuntimeEnvironment.getApplication()
    private val defaultRoot: File get() = File(app.filesDir, "app")

    @Before fun setUp() {
        FakeNative.otaRoot = null
        FakeNative.copies = emptyMap()
        FakeNative.asked.clear()
        FakeAssets.reset()
        Files.removeTree(defaultRoot)
        setPackageStamp(versionCode = 1L, lastUpdateTime = 1000L)
    }

    @After fun tearDown() {
        FakeNative.otaRoot = null
        FakeNative.copies = emptyMap()
        FakeAssets.reset()
        Files.removeTree(defaultRoot)
    }

    private fun setPackageStamp(versionCode: Long, lastUpdateTime: Long) {
        val info = app.packageManager.getPackageInfo(app.packageName, 0)
        info.longVersionCode = versionCode
        info.lastUpdateTime = lastUpdateTime
        shadowOf(app.packageManager).installPackage(info)
    }

    @Test fun setupAssetsDoesNotCopyApkTreeAndClearsStaleFilesOnUpdate() {
        FakeAssets.entries["app/assets/hero.png"] = "hero".toByteArray()
        FakeAssets.entries["app/assets/deck/index.html"] = "<html></html>".toByteArray()
        FakeAssets.entries["app/shaders/main.wgsl"] = "// wgsl".toByteArray()
        FakeAssets.entries["app/assets/sound.wav"] = "RIFF".toByteArray()

        Setup.assets(app)

        assertTrue("launch must not open APK assets", FakeAssets.opened.isEmpty())
        assertTrue("launch must not walk APK asset directories", FakeAssets.listed.isEmpty())
        assertEquals("1-1000", File(defaultRoot, ".done").readText())
        assertEquals(listOf(".done"), defaultRoot.list()?.toList())

        // Lazily materialize one file and plant a stale shader from an earlier install.
        assertNotNull(AssetRoot.materialize(app, "assets/sound.wav"))
        val stale = File(defaultRoot, "shaders/removed.wgsl").apply { parentFile!!.mkdirs(); writeText("old") }
        assertTrue(File(defaultRoot, "assets/sound.wav").isFile)
        assertTrue(stale.isFile)

        // Same install stamp preserves already materialized files without touching the APK.
        FakeAssets.opened.clear()
        FakeAssets.listed.clear()
        Setup.assets(app)
        assertTrue(File(defaultRoot, "assets/sound.wav").isFile)
        assertTrue(FakeAssets.opened.isEmpty())

        // Changing lastUpdateTime clears stale files and writes the new stamp without copying.
        setPackageStamp(versionCode = 1L, lastUpdateTime = 2000L)
        Setup.assets(app)
        assertEquals("1-2000", File(defaultRoot, ".done").readText())
        assertFalse(File(defaultRoot, "assets/sound.wav").exists())
        assertFalse(stale.exists())
        assertEquals(listOf(".done"), defaultRoot.list()?.toList())
        assertTrue(FakeAssets.opened.isEmpty())
        assertTrue(FakeAssets.listed.isEmpty())

        // Changing longVersionCode alone also clears stale files.
        assertNotNull(AssetRoot.materialize(app, "assets/sound.wav"))
        assertTrue(File(defaultRoot, "assets/sound.wav").isFile)
        setPackageStamp(versionCode = 2L, lastUpdateTime = 2000L)
        FakeAssets.opened.clear()
        Setup.assets(app)
        assertEquals("2-2000", File(defaultRoot, ".done").readText())
        assertFalse(File(defaultRoot, "assets/sound.wav").exists())
        assertTrue(FakeAssets.opened.isEmpty())
    }

    @Test fun lazyMaterializeExtractsRequestedFileOrTreeAtomicallyAndRejectsEscapes() {
        FakeAssets.entries["app/assets/clip.mp4"] = "mp4-bytes".toByteArray()
        FakeAssets.entries["app/assets/deck/index.html"] = "<script src='app.js'></script>".toByteArray()
        FakeAssets.entries["app/assets/deck/app.js"] = "console.log(1)".toByteArray()
        FakeAssets.entries["app/assets/deck/sub/style.css"] = "body{}".toByteArray()
        FakeAssets.entries["app/assets/other/big.bin"] = ByteArray(1024) { 7 }
        FakeAssets.entries["app/assets/other/page.html"] = "<p>other</p>".toByteArray()
        Setup.assets(app)

        // Single-file materialization leaves no temp files and touches nothing else.
        val clip = AssetRoot.materialize(app, "assets/clip.mp4")!!
        assertEquals("mp4-bytes", clip.readText())
        assertFalse(File(defaultRoot, "assets/other/big.bin").exists())
        assertTrue(clip.parentFile!!.list().orEmpty().none { it.endsWith(".tmp") })
        assertEquals(listOf("app/assets/clip.mp4"), FakeAssets.opened)

        // Repeated call reuses the extracted file without reopening the APK.
        assertEquals(clip, AssetRoot.materialize(app, "assets/clip.mp4"))
        assertEquals(listOf("app/assets/clip.mp4"), FakeAssets.opened)

        // Escapes, .done, missing files, and symlinks are refused.
        assertNull(AssetRoot.materialize(app, "../secret.txt"))
        assertNull(AssetRoot.materialize(app, ".done"))
        assertNull(AssetRoot.materialize(app, "assets/missing.mp4"))
        val outside = File(app.filesDir, "outside.txt").apply { writeText("keep") }
        java.nio.file.Files.createSymbolicLink(File(defaultRoot, "assets/link.mp4").toPath(), outside.toPath())
        FakeAssets.entries["app/assets/link.mp4"] = "overwrite".toByteArray()
        assertNull(AssetRoot.materialize(app, "assets/link.mp4"))
        assertEquals("keep", outside.readText())

        // Local HTML iframe materializes its page and sibling directory tree, not unrelated folders.
        val frame = Sources.frame("assets/deck/index.html?slide=1#top", AssetRoot.of(app), app)
        assertTrue(frame is Source.Local)
        frame as Source.Local
        assertEquals("?slide=1#top", frame.suffix)
        assertEquals("<script src='app.js'></script>", frame.file.readText())
        assertEquals("console.log(1)", File(defaultRoot, "assets/deck/app.js").readText())
        assertEquals("body{}", File(defaultRoot, "assets/deck/sub/style.css").readText())
        assertFalse(File(defaultRoot, "assets/other/big.bin").exists())

        // Video resolution extracts only the named file.
        val video = Sources.video("assets/clip.mp4#t=5", AssetRoot.of(app), app) { null }
        assertEquals(Source.Local(clip), video)

        // Guest file:// navigation under the asset root materializes its target tree on demand.
        val target = File(defaultRoot, "assets/other/page.html")
        assertTrue(Sources.navigable("file", target.path, AssetRoot.of(app), app))
        assertEquals("<p>other</p>", target.readText())
        assertTrue(File(defaultRoot, "assets/other/big.bin").isFile)
    }

    @Test fun otaAssetRootTakesStrictPrecedenceAndNeverReadsApk() {
        FakeAssets.entries["app/assets/clip.mp4"] = "apk-clip".toByteArray()
        FakeAssets.entries["app/assets/only-in-apk.mp4"] = "apk-only".toByteArray()
        FakeAssets.entries["app/assets/deck/index.html"] = "apk-deck".toByteArray()
        FakeAssets.entries["app/assets/shared.pdf"] = "apk-pdf".toByteArray()

        val otaDir = File(app.noBackupFilesDir, "ota-gen-2").apply {
            Files.removeTree(this)
            File(this, "assets/clip.mp4").apply { parentFile!!.mkdirs(); writeText("ota-clip") }
            File(this, "assets/shared.pdf").writeText("ota-pdf")
        }
        try {
            FakeNative.otaRoot = otaDir.absolutePath
            assertEquals(otaDir, AssetRoot.of(app))

            assertEquals("ota-clip", AssetRoot.materialize(app, "assets/clip.mp4")?.readText())
            assertNull(AssetRoot.materialize(app, "assets/only-in-apk.mp4"))
            assertNull(AssetRoot.materializeTree(app, "assets/deck"))
            assertTrue(Sources.frame("assets/deck/index.html", AssetRoot.of(app), app) is Source.Refused)
            assertTrue(Sources.video("assets/only-in-apk.mp4", AssetRoot.of(app), app) { null } is Source.Refused)
            assertEquals(
                Source.Local(File(otaDir, "assets/clip.mp4").canonicalFile),
                Sources.video("assets/clip.mp4", AssetRoot.of(app), app) { null },
            )

            val provider = Robolectric.setupContentProvider(Files::class.java, "${app.packageName}.exact.files")
            val uri = Files.uri(app, "assets/shared.pdf")!!
            val text = provider.openFile(uri, "r").use {
                ParcelFileDescriptor.AutoCloseInputStream(it).readBytes().decodeToString()
            }
            assertEquals("ota-pdf", text)
            assertNull(Files.uri(app, "assets/only-in-apk.mp4"))

            assertTrue("OTA generation must never open APK assets", FakeAssets.opened.isEmpty())
            assertTrue("OTA generation must never list APK assets", FakeAssets.listed.isEmpty())
        } finally {
            Files.removeTree(otaDir)
        }
    }

    @Test fun contentProviderMaterializesShippedAssetsInColdProcessAndClearsStaleOnUpgrade() {
        FakeAssets.entries["app/assets/brochure.pdf"] = "v1-pdf".toByteArray()
        FakeAssets.entries["app/assets/v1-only.pdf"] = "v1-only".toByteArray()
        val provider = Robolectric.setupContentProvider(Files::class.java, "${app.packageName}.exact.files")

        fun readUri(src: String): String? {
            val uri = Files.uri(app, src) ?: return null
            return provider.openFile(uri, "r").use {
                ParcelFileDescriptor.AutoCloseInputStream(it).readBytes().decodeToString()
            }
        }

        // Cold provider process (Setup.assets never ran) extracts requested files lazily.
        assertEquals("v1-pdf", readUri("assets/brochure.pdf"))
        assertEquals("v1-only", readUri("assets/v1-only.pdf"))

        // Upgrade APK without running Setup.assets: stale v1 files are wiped on the next provider access.
        setPackageStamp(versionCode = 2L, lastUpdateTime = 2000L)
        FakeAssets.entries.clear()
        FakeAssets.entries["app/assets/brochure.pdf"] = "v2-pdf".toByteArray()

        assertEquals("v2-pdf", readUri("assets/brochure.pdf"))
        assertNull("removed APK asset must not linger after upgrade", readUri("assets/v1-only.pdf"))
        assertFalse(File(defaultRoot, "assets/v1-only.pdf").exists())
    }

    @Test fun soundOutputMaterializesSoundAssetsOnExecutorNotMainThread() {
        FakeAssets.entries["app/assets/hit.wav"] = "RIFF-hit".toByteArray()
        Setup.assets(app)

        var openedPaths: List<String> = emptyList()
        val backend = object : SoundBackend {
            override fun open(files: Array<String>, policy: SoundPolicy, decoded: BooleanArray): Long {
                openedPaths = files.toList()
                decoded.fill(true)
                return 1L
            }
            override fun op(handle: Long, op: JSONObject) = true
            override fun counts(handle: Long) = doubleArrayOf(1.0, 0.0, 0.0, 0.01, 48000.0, 1.0, 0.0, 0.0, 0.0)
            override fun close(handle: Long) {}
        }
        val tasks = ArrayDeque<Runnable>()
        val output = SoundOutput(app, { AssetRoot.of(app) }, SoundPolicy.of("playback-mix"), backend, {}, { 100.0 }) {
            tasks.addLast(it)
        }
        try {
            val batch = JSONObject()
                .put("files", JSONArray(listOf("assets/hit.wav")))
                .put("reset", false)
                .put("ops", JSONArray("""[{"kind":1,"id":1,"sound":0,"at":100.0,"gain":1.0,"rate":1.0,"pan":0.0}]"""))
            output.apply(batch)

            assertEquals(1, tasks.size)
            assertTrue("sound materialization must not run on the main thread", FakeAssets.opened.isEmpty())
            assertFalse(File(defaultRoot, "assets/hit.wav").exists())

            tasks.removeFirst().run()

            assertEquals(listOf("app/assets/hit.wav"), FakeAssets.opened)
            assertEquals(1, openedPaths.size)
            assertEquals("RIFF-hit", File(openedPaths[0]).readText())
        } finally {
            output.destroy()
            while (tasks.isNotEmpty()) tasks.removeFirst().run()
        }
    }

    @Test fun extensionContextResolvesAssetsAcrossApkAndSignedUpdates() {
        FakeAssets.entries["app/assets/x.png"] = "apk-x".toByteArray()
        FakeAssets.entries["app/assets/sub/nested.png"] = "apk-nested".toByteArray()
        FakeAssets.entries["app/assets/assets/x.png"] = "apk-double".toByteArray()
        FakeAssets.entries["app/assets/data:,pin"] = "apk-data-url".toByteArray()
        FakeAssets.entries["app/assets/app:/data/pin.png"] = "apk-app-url".toByteArray()
        FakeAssets.entries["app/assets/store:night.png"] = "apk-scheme".toByteArray()
        FakeAssets.entries["app/assets/pins/store:night.png"] = "apk-colon".toByteArray()
        FakeAssets.entries["app/assets/only-in-apk.png"] = "apk-only".toByteArray()
        FakeAssets.entries["app/plans/app.plan"] = "plan-bytes".toByteArray()
        Setup.assets(app)

        val pkg = object : ExactExtension(ExtensionContext(app, "asset-probe")) {
            override fun later(name: String, args: JSONObject, reply: (JSONObject) -> Unit) {
                val resolved = context.asset(args.getString("path"))
                reply(JSONObject().put("path", resolved?.path ?: JSONObject.NULL))
            }
        }
        fun resolve(path: String): File? {
            var out: String? = null
            pkg.later("asset", JSONObject().put("path", path)) { answer ->
                if (!answer.isNull("path")) out = answer.getString("path")
            }
            return out?.let(::File)
        }

        val bare = resolve("x.png")
        val prefixed = resolve("assets/x.png")
        assertNotNull(bare)
        assertEquals(bare, prefixed)
        assertEquals("apk-x", bare!!.readText())

        val nested = resolve("sub/nested.png")
        assertEquals(nested, resolve("assets/sub/nested.png"))
        assertEquals("apk-nested", nested!!.readText())

        val doublePrefixed = resolve("assets/assets/x.png")
        assertNotNull(doublePrefixed)
        assertNotEquals(bare, doublePrefixed)
        assertEquals("apk-double", doublePrefixed!!.readText())
        // Only a first segment's colon is a URL's scheme.
        assertEquals("apk-colon", resolve("pins/store:night.png")!!.readText())

        val rejected = listOf(
            "", "assets/", "../secret", "assets/../x", "assets/sub/../x", "assets/./x",
            "/assets/x.png", "/etc/passwd", "https://example.com/x.png", "data:image/png;base64,AA==",
            "data:,pin", "assets/data:,pin", "app:/data/pin.png", "assets/app:/data/pin.png", "store:night.png",
            "assets\\x.png", "assets/sub", "assets/sub/", "assets/missing.png",
            "plans/app.plan", ".done", "a".repeat(129), "é.png", "a\u0000b",
        )
        for (bad in rejected) assertNull("APK expected null for $bad", resolve(bad))
        // A file written beside an extracted one is not the APK's.
        File(bare.parentFile, "preview.png").writeText("written")
        assertNull(resolve("preview.png"))

        // Under a signed update the answer is the native copy of what its roster lists (`delivery::package_asset`,
        // tested there), only as a regular file, and never the APK's.
        val copies = File(app.cacheDir, "package-copies").apply { mkdirs() }
        val copy = File(copies, "x.png").apply { writeText("ota-x") }
        val link = File(copies, "link.png").toPath()
        java.nio.file.Files.createSymbolicLink(link, copy.toPath())
        FakeNative.otaRoot = File(app.noBackupFilesDir, "entries/e/assets").absolutePath
        FakeNative.copies = mapOf("assets/x.png" to copy.path, "assets/link.png" to link.toString())
        try {
            assertEquals(copy, resolve("x.png"))
            assertEquals(copy, resolve("assets/x.png"))
            assertNull(resolve("assets/link.png"))
            assertNull(resolve("assets/only-in-apk.png"))
            for (bad in rejected) assertNull("OTA expected null for $bad", resolve(bad))
            // Only a path D1 admits reaches the update, in its one spelling.
            assertEquals(listOf("assets/x.png", "assets/x.png", "assets/link.png", "assets/only-in-apk.png"), FakeNative.asked.take(4))
            assertTrue(FakeNative.asked.drop(4).all { it in setOf("assets/sub", "assets/missing.png", "assets/plans/app.plan", "assets/.done") })
        } finally {
            Files.removeTree(copies)
        }
    }
}

/**
 * A suite whose `Native` shadow does not implement `assetRoot` or `packageAsset`, as most here do not, gets
 * Robolectric's `null` from `assetRoot`: a package's asset is then the APK's.
 */
@RunWith(RobolectricTestRunner::class)
@Config(
    sdk = [31],
    manifest = Config.NONE,
    shadows = [UnshadowedNativeAssetTest.MinimalNative::class, SetupAssetsTest.FakeAssets::class],
)
class UnshadowedNativeAssetTest {
    @Implements(Native::class, isInAndroidSdk = false)
    class MinimalNative {
        companion object {
            @JvmStatic @Implementation fun __staticInitializer__() {}
        }
    }

    @Test fun unshadowedNativeFallsBackToApk() {
        val app = RuntimeEnvironment.getApplication()
        SetupAssetsTest.FakeAssets.reset()
        Files.removeTree(File(app.filesDir, "app"))
        try {
            SetupAssetsTest.FakeAssets.entries["app/assets/x.png"] = "apk-minimal".toByteArray()
            val file = ExtensionContext(app, "minimal-probe").asset("assets/x.png")
            assertNotNull(file)
            assertEquals("apk-minimal", file!!.readText())
        } finally {
            SetupAssetsTest.FakeAssets.reset()
            Files.removeTree(File(app.filesDir, "app"))
        }
    }
}

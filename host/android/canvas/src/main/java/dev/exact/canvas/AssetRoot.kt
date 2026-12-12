package dev.exact.canvas

import android.content.Context
import android.graphics.ImageDecoder
import java.io.File
import java.io.IOException
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.LinkOption
import java.nio.file.StandardCopyOption
import java.util.UUID

/**
 * Where the running generation's assets live (LLP 1030.006 D1): a signed update's verified directory
 * ([Native.assetRoot]), else the installed APK's `app/` tree (read directly via `AAssetManager` in native code, and
 * extracted on demand into `filesDir/app` for Android APIs that require a real file path). Asked at each open so an
 * activated update takes effect at once.
 */
object AssetRoot {
    private const val DONE = ".done"
    private val lock = Any()
    private val materializedTrees = HashSet<String>()

    fun of(context: Context): File = otaRoot()?.let(::File) ?: defaultRoot(context)

    /**
     * Prepare `filesDir/app` for this APK install without copying any APK assets. When the install stamp changed
     * (new install or APK upgrade), stale extracted files from any previous APK are deleted and the new stamp is
     * written atomically.
     */
    internal fun prepare(context: Context) {
        val root = defaultRoot(context)
        val stamp = installStamp(context)
        synchronized(lock) {
            if (isCurrent(root, stamp)) return
            resetRoot(root, stamp)
        }
    }

    /**
     * Ensure [relativePath] (for example `assets/clip.mp4`) is present on disk as a regular file and return it, or
     * null if no such asset exists or the path escapes the root.
     *
     * Under a signed update ([Native.assetRoot] != null), resolves strictly inside the update directory and never
     * reads from the APK (LLP 1030.006 D1). Under entry zero, returns an existing regular file under `filesDir/app`
     * or atomically extracts `app/<relativePath>` from the APK on demand.
     */
    fun materialize(context: Context, relativePath: String): File? {
        val clean = normalizeRelative(relativePath) ?: return null
        val ota = otaRoot()?.let(::File)
        if (ota != null) return existingRegularUnder(ota, clean)
        return materializeApk(context, clean)
    }

    /** Resolve a package's app asset under LLP 1067.001 D1 and D5 from the running generation. */
    internal fun packageAsset(context: Context, path: String): File? {
        val rel = path.removePrefix("assets/")
        val parts = rel.split('/')
        if (rel.length > 128 || rel.any { it.code !in 0x20..0x7E || it == '\\' }) return null
        // A colon in the first segment makes it a URL's scheme (`data:`, `app:`), not a relative path (RFC 3986 §4.2).
        if (':' in parts[0] || parts.any { it.isEmpty() || it == "." || it == ".." }) return null
        // `extractFile` answers a file already in place, so only a name the APK ships is looked up there.
        if (otaRoot() == null) return if (inApk(context, "assets/$rel")) materializeApk(context, "assets/$rel") else null
        return (try { Native.packageAsset("assets/$rel") } catch (_: LinkageError) { null })?.let(::File)?.takeIf(Files::regular)
    }

    private fun materializeApk(context: Context, clean: String): File? {
        val root = defaultRoot(context)
        val stamp = installStamp(context)
        synchronized(lock) { prepareIfStaleLocked(root, stamp) }
        return extractFile(context, root, clean)
    }

    /**
     * Materialize every APK asset beneath [dirPath] (for example `assets/deck`) so a local HTML `iframe` can load
     * sibling scripts, stylesheets, images and subpages via `file://`. Under a signed update, returns the existing
     * directory inside the update root without reading from the APK.
     */
    fun materializeTree(context: Context, dirPath: String): File? {
        val clean = normalizeRelative(dirPath) ?: return null
        val ota = otaRoot()?.let(::File)
        if (ota != null) return existingDirUnder(ota, clean)
        val root = defaultRoot(context)
        val stamp = installStamp(context)
        val key = "$stamp:$clean"
        synchronized(lock) {
            prepareIfStaleLocked(root, stamp)
            if (key in materializedTrees) {
                existingDirUnder(root, clean)?.let { return it }
                materializedTrees.remove(key)
            }
        }
        val extracted = extractTree(context, root, clean)
        val dir = if (extracted) existingDirUnder(root, clean) else null
        if (dir != null) synchronized(lock) { materializedTrees.add(key) }
        return dir
    }

    /**
     * Materialize [relativePath] (and its containing subdirectory when [tree] is true) only when [assets] is the
     * entry-zero default root and no signed update is active.
     */
    internal fun materializeUnder(context: Context, assets: File, relativePath: String, tree: Boolean): File? {
        if (otaRoot() != null) return null
        val root = defaultRoot(context)
        if (!sameFile(assets, root)) return null
        val clean = normalizeRelative(relativePath) ?: return null
        val stamp = installStamp(context)
        synchronized(lock) { prepareIfStaleLocked(root, stamp) }
        val file = extractFile(context, root, clean) ?: return null
        if (tree) {
            val dir = clean.substringBeforeLast('/', "")
            if (dir.isNotEmpty()) materializeTree(context, dir)
        }
        return file
    }

    /** Materialize a guest `file://` navigation target under [assets] when running entry zero. */
    internal fun materializeFileUnder(context: Context, assets: File, target: File, tree: Boolean) {
        if (otaRoot() != null) return
        val root = defaultRoot(context)
        if (!sameFile(assets, root)) return
        val base = try { root.canonicalPath.trimEnd(File.separatorChar) + File.separator } catch (_: IOException) { return }
        val resolved = try { target.canonicalPath } catch (_: IOException) { return }
        if (!resolved.startsWith(base)) return
        val relative = resolved.substring(base.length).replace(File.separatorChar, '/')
        materializeUnder(context, assets, relative, tree)
    }

    /** `ImageDecoder` source for op 26 (animated GIF/WebP): either an APK entry-zero asset or a file path. */
    internal fun imageSource(context: Context, path: String): ImageDecoder.Source =
        if (path.startsWith("apk:app/")) ImageDecoder.createSource(context.assets, path.removePrefix("apk:"))
        else ImageDecoder.createSource(File(path))

    private fun inApk(context: Context, clean: String): Boolean =
        try { context.assets.open("app/$clean").close(); true } catch (_: IOException) { false }

    private fun otaRoot(): String? = try { Native.assetRoot() } catch (_: LinkageError) { null }

    private fun defaultRoot(context: Context): File = File(context.filesDir, "app")

    private fun installStamp(context: Context): String {
        val info = context.packageManager.getPackageInfo(context.packageName, 0)
        return "${info.longVersionCode}-${info.lastUpdateTime}"
    }

    private fun isCurrent(root: File, stamp: String): Boolean {
        val done = File(root, DONE)
        return Files.regular(done) && runCatching { done.readText() }.getOrNull() == stamp
    }

    private fun prepareIfStaleLocked(root: File, stamp: String) {
        val done = File(root, DONE)
        if (Files.regular(done)) {
            if (runCatching { done.readText() }.getOrNull() == stamp) return
            resetRoot(root, stamp)
        } else if (!java.nio.file.Files.exists(root.toPath(), LinkOption.NOFOLLOW_LINKS)) {
            resetRoot(root, stamp)
        }
    }

    private fun resetRoot(root: File, stamp: String) {
        materializedTrees.clear()
        Files.removeTree(root)
        val rootPath = root.toPath()
        if (!root.mkdirs() && !java.nio.file.Files.isDirectory(rootPath, LinkOption.NOFOLLOW_LINKS)) return
        val done = File(root, DONE)
        val tmp = File(root, ".$DONE.${UUID.randomUUID()}.tmp")
        try {
            Files.write(tmp, stamp.toByteArray(Charsets.UTF_8))
            moveAtomic(tmp, done)
        } catch (_: IOException) {
            tmp.delete()
        }
    }

    private fun extractFile(context: Context, root: File, clean: String): File? {
        existingRegularUnder(root, clean)?.let { return it }
        val target = File(root, clean)
        if (java.nio.file.Files.exists(target.toPath(), LinkOption.NOFOLLOW_LINKS)) return null
        if (!ancestorsAreRealDirs(root, clean)) return null
        val stream = try { context.assets.open("app/$clean") } catch (_: IOException) { return null }
        stream.use { input ->
            val dir = synchronized(lock) { safeParentLocked(root, clean) } ?: return null
            val tmp = File(dir, ".${target.name}.${UUID.randomUUID()}.tmp")
            try {
                Files.output(tmp).use { out -> input.copyTo(out) }
                synchronized(lock) {
                    existingRegularUnder(root, clean)?.let { tmp.delete(); return it }
                    if (java.nio.file.Files.exists(target.toPath(), LinkOption.NOFOLLOW_LINKS)) {
                        tmp.delete()
                        return null
                    }
                    moveAtomic(tmp, target)
                }
            } catch (_: IOException) {
                tmp.delete()
                return null
            }
        }
        return existingRegularUnder(root, clean)
    }

    private fun extractTree(context: Context, root: File, cleanDir: String): Boolean {
        val names = try { context.assets.list("app/$cleanDir") } catch (_: IOException) { null } ?: return false
        if (names.isEmpty()) return false
        var any = false
        for (name in names) {
            if (name.isEmpty() || name == "." || name == ".." || '/' in name || '\\' in name || '\u0000' in name) continue
            val child = "$cleanDir/$name"
            val sub = try { context.assets.list("app/$child") } catch (_: IOException) { null }
            if (!sub.isNullOrEmpty()) {
                if (extractTree(context, root, child)) any = true
            } else {
                if (extractFile(context, root, child) != null) any = true
            }
        }
        return any
    }

    private fun normalizeRelative(raw: String): String? {
        if (raw.isEmpty() || '\u0000' in raw || '\\' in raw || ':' in raw) return null
        val parts = ArrayList<String>()
        for (segment in raw.trimStart('/').split('/')) {
            when (segment) {
                "", "." -> {}
                ".." -> if (parts.isEmpty()) return null else parts.removeAt(parts.lastIndex)
                else -> parts.add(segment)
            }
        }
        if (parts.isEmpty() || parts[0] == DONE) return null
        return parts.joinToString("/")
    }

    private fun ancestorsAreRealDirs(root: File, clean: String): Boolean {
        val rootPath = root.toPath()
        if (java.nio.file.Files.exists(rootPath, LinkOption.NOFOLLOW_LINKS) &&
            !java.nio.file.Files.isDirectory(rootPath, LinkOption.NOFOLLOW_LINKS)) return false
        val segments = clean.split('/')
        var current = root
        for (i in 0 until segments.lastIndex) {
            current = File(current, segments[i])
            val p = current.toPath()
            if (java.nio.file.Files.exists(p, LinkOption.NOFOLLOW_LINKS) &&
                !java.nio.file.Files.isDirectory(p, LinkOption.NOFOLLOW_LINKS)) return false
        }
        return true
    }

    private fun existingRegularUnder(root: File, clean: String): File? {
        if (!ancestorsAreRealDirs(root, clean)) return null
        val target = File(root, clean)
        if (!Files.regular(target)) return null
        return if (under(target, root)) target.canonicalFile else null
    }

    private fun existingDirUnder(root: File, clean: String): File? {
        if (!ancestorsAreRealDirs(root, clean)) return null
        val target = File(root, clean)
        if (!java.nio.file.Files.isDirectory(target.toPath(), LinkOption.NOFOLLOW_LINKS)) return null
        return if (under(target, root)) target.canonicalFile else null
    }

    private fun safeParentLocked(root: File, clean: String): File? {
        val rootPath = root.toPath()
        if (java.nio.file.Files.exists(rootPath, LinkOption.NOFOLLOW_LINKS)) {
            if (!java.nio.file.Files.isDirectory(rootPath, LinkOption.NOFOLLOW_LINKS)) return null
        } else if (!root.mkdirs() && !java.nio.file.Files.isDirectory(rootPath, LinkOption.NOFOLLOW_LINKS)) {
            return null
        }
        val rootCanonical = try { root.canonicalFile } catch (_: IOException) { return null }
        val segments = clean.split('/')
        var current = root
        for (i in 0 until segments.lastIndex) {
            current = File(current, segments[i])
            val p = current.toPath()
            if (java.nio.file.Files.exists(p, LinkOption.NOFOLLOW_LINKS)) {
                if (!java.nio.file.Files.isDirectory(p, LinkOption.NOFOLLOW_LINKS)) return null
            } else if (!current.mkdir() && !java.nio.file.Files.isDirectory(p, LinkOption.NOFOLLOW_LINKS)) {
                return null
            }
        }
        val parentCanonical = try { current.canonicalFile } catch (_: IOException) { return null }
        val base = rootCanonical.path.trimEnd(File.separatorChar)
        return if (parentCanonical.path == base || parentCanonical.path.startsWith(base + File.separator)) current else null
    }

    private fun moveAtomic(source: File, target: File) {
        try {
            java.nio.file.Files.move(source.toPath(), target.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
        } catch (_: AtomicMoveNotSupportedException) {
            java.nio.file.Files.move(source.toPath(), target.toPath(), StandardCopyOption.REPLACE_EXISTING)
        }
    }

    private fun sameFile(a: File, b: File): Boolean = try {
        a.canonicalFile == b.canonicalFile
    } catch (_: IOException) {
        a.absoluteFile == b.absoluteFile
    }

    private fun under(file: File, root: File): Boolean = try {
        val base = root.canonicalPath
        file.canonicalPath.startsWith(base.trimEnd(File.separatorChar) + File.separator)
    } catch (_: IOException) {
        false
    }
}

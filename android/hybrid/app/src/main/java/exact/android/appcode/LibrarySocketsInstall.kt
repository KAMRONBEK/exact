package exact.android

internal const val LIBRARY_SOCKETS = true

/** Apart from [LibrarySocketsNative], so an app whose sockets are all `dataActor`'s does not carry it. */
internal object LibrarySocketsInstall {
    @JvmStatic external fun install(handle: Long, factory: LibrarySocketsFactory)
}

internal fun createLibrarySocketsFactory() = LibrarySocketsFactory()

internal fun installLibrarySockets(handle: Long) {
    LibrarySocketsInstall.install(handle, createLibrarySocketsFactory())
}

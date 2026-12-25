package exact.android

internal val prohibited = setOf(
    "javascript", "data", "file", "blob", "about", "intent", "content", "chrome",
    "vbscript", "filesystem", "view-source", "jar", "app-settings", "app", "doc",
)
internal const val OPENS_URLS = true
internal val openUrlGrants = prohibited + setOf("editor", "own+app")

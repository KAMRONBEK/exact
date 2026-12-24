package android.net

class Uri private constructor(private val text: String) {
    companion object {
        fun parse(text: String) = Uri(text)
    }
    val scheme = text.substringBefore(':').lowercase()
    val encodedAuthority = text.substringAfter("://", "").takeWhile { it !in "/?#" }
    val host = encodedAuthority.substringAfterLast('@').substringBefore(':')
    fun normalizeScheme() = Uri(scheme + ":" + text.substringAfter(':'))
    override fun toString() = text
}

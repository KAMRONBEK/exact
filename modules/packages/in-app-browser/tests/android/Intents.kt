package android.content

import android.content.pm.PackageManager
import android.net.Uri
import android.os.Bundle

open class Context {
    val packageManager = PackageManager()
}

class Intent(val action: String, val data: Uri? = null) {
    companion object {
        const val ACTION_VIEW = "android.intent.action.VIEW"
        const val CATEGORY_BROWSABLE = "android.intent.category.BROWSABLE"
    }

    var target: String? = null
    var extras: Bundle? = null
    fun setPackage(name: String) = apply { target = name }
    fun putExtras(bundle: Bundle) = apply { extras = bundle }
    fun addCategory(name: String) = apply { check(name == CATEGORY_BROWSABLE) }
}

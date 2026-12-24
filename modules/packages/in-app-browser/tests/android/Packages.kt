package android.content.pm

import android.content.Intent

class ResolveInfo(val packageName: String) {
    val serviceInfo get() = this
    val activityInfo get() = this
}

class PackageManager {
    companion object {
        const val PERMISSION_GRANTED = 0
        const val MATCH_DEFAULT_ONLY = 65536
        const val MATCH_ALL = 131072
    }

    var preferred = "preferred"
    var services = listOf("serviceOnly", "fallback", "preferred", "appLink")
    fun queryIntentServices(intent: Intent, flags: Int): List<ResolveInfo> {
        check(intent.action == "android.support.customtabs.action.CustomTabsService")
        return services.map(::ResolveInfo)
    }

    fun queryIntentActivities(intent: Intent, flags: Int): List<ResolveInfo> {
        check(intent.action == Intent.ACTION_VIEW && flags and MATCH_DEFAULT_ONLY != 0)
        if (preferred != "android" && flags and MATCH_ALL == 0) return listOf(ResolveInfo(preferred))
        return listOf("fallback", "preferred").map(::ResolveInfo)
    }

    fun resolveActivity(intent: Intent, flags: Int): ResolveInfo {
        check(intent.action == Intent.ACTION_VIEW && flags == MATCH_DEFAULT_ONLY)
        return ResolveInfo(if (intent.data?.host.isNullOrEmpty()) preferred else "appLink")
    }
}

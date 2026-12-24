package exact.android

import android.content.res.Configuration
import android.os.Handler
import android.os.Looper

internal fun presentationHandler(looper: Looper): Handler = Handler.createAsync(looper)

internal fun isNightMode(config: Configuration): Boolean =
    (config.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES

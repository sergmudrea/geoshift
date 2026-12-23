package app.geoshift

import android.app.AppOpsManager
import android.app.usage.UsageEvents
import android.app.usage.UsageStatsManager
import android.content.Context
import android.os.Process

/** Which app is on the screen, from Android's usage history. / Какое приложение на экране, по истории использования Android. */
class OpenApp(context: Context) {
    private val stats = context.getSystemService(UsageStatsManager::class.java)
    private var since = System.currentTimeMillis() - 60_000
    private var seen = 0L
    private var app: String? = null

    /** The history is written with a small delay, so recent seconds are read again. / История пишется с небольшой задержкой, поэтому последние секунды читаем повторно. */
    fun name(): String? {
        val now = System.currentTimeMillis()
        val events = stats.queryEvents(since, now + 1000) ?: return app
        val e = UsageEvents.Event()
        while (events.getNextEvent(e)) {
            // 1 is ACTIVITY_RESUMED, called MOVE_TO_FOREGROUND before Android 10. / 1 — ACTIVITY_RESUMED, до Android 10 — MOVE_TO_FOREGROUND.
            if (e.eventType == 1 && e.timeStamp >= seen) {
                seen = e.timeStamp
                app = e.packageName
            }
        }
        since = now - 10_000
        return app
    }

    companion object {
        @Suppress("DEPRECATION")
        fun allowed(context: Context): Boolean {
            val ops = context.getSystemService(AppOpsManager::class.java)
            return ops.checkOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), context.packageName) == AppOpsManager.MODE_ALLOWED
        }
    }
}

package app.geoshift

import android.annotation.SuppressLint
import android.app.AppOpsManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.content.res.Configuration
import android.location.Location
import android.location.LocationManager
import android.location.provider.ProviderProperties
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Process
import android.os.SystemClock
import org.json.JSONObject
import java.util.Locale

/**
 * Feeds Android's own mock location providers, so every app on the phone sees the place.
 * Android marks such locations as simulated, and apps can tell.
 * Передаёт место штатным тестовым источникам Android, поэтому его видят все приложения телефона.
 * Android помечает такое место как заданное, и приложения могут это узнать.
 */
class MockService : Service() {
    private val handler = Handler(Looper.getMainLooper())
    private val manager by lazy { getSystemService(LocationManager::class.java) }
    private val active = mutableListOf<String>()
    private var track: Track? = null
    /** Places of separate apps while they are on the screen. / Места отдельных приложений, пока они на экране. */
    private var tracks = mapOf<String, Track>()
    private var openApp: OpenApp? = null
    private var started = 0L

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action != START) {
            stopSelf()
            return START_NOT_STICKY
        }
        val request = JSONObject(intent.getStringExtra("request") ?: "{}")
        showNotification(request.optString("lang", "en"))
        try {
            track = Track.parse(request)
            val apps = request.optJSONObject("apps") ?: JSONObject()
            tracks = apps.keys().asSequence().associateWith { Track.parse(apps.getJSONObject(it)) }
            openApp = if (tracks.isNotEmpty() && OpenApp.allowed(this)) openApp ?: OpenApp(this) else null
            if (active.isEmpty()) addProviders()
            started = SystemClock.elapsedRealtime()
            State.set(running = true)
            handler.removeCallbacks(tick)
            tick.run()
        } catch (e: SecurityException) {
            fail(null) // not chosen as the mock location app / не выбрано приложением для фиктивных местоположений
        } catch (e: Exception) {
            fail(e.message ?: e.javaClass.simpleName)
        }
        return START_NOT_STICKY
    }

    private fun fail(message: String?) {
        State.set(running = false, error = message)
        stopSelf()
    }

    @SuppressLint("WrongConstant") // the old and new constants are equal / старые и новые константы равны
    private fun addProviders() {
        val names = mutableListOf(LocationManager.GPS_PROVIDER, LocationManager.NETWORK_PROVIDER)
        if (Build.VERSION.SDK_INT >= 31) names += LocationManager.FUSED_PROVIDER
        for (name in names) {
            if (Build.VERSION.SDK_INT >= 31) {
                val properties = ProviderProperties.Builder()
                    .setAccuracy(ProviderProperties.ACCURACY_FINE)
                    .setPowerUsage(ProviderProperties.POWER_USAGE_LOW)
                    .setHasSpeedSupport(true).setHasBearingSupport(true).build()
                manager.addTestProvider(name, properties)
            } else {
                @Suppress("DEPRECATION")
                manager.addTestProvider(
                    name, false, false, false, false, false, true, true,
                    android.location.Criteria.POWER_LOW, android.location.Criteria.ACCURACY_FINE,
                )
            }
            manager.setTestProviderEnabled(name, true)
            active += name
        }
    }

    private val tick = object : Runnable {
        override fun run() {
            val app = openApp?.name()
            val own = tracks[app]
            val fix = (own ?: track)?.at((SystemClock.elapsedRealtime() - started) / 1000.0) ?: return
            try {
                for (name in active) manager.setTestProviderLocation(name, location(name, fix))
                State.set(running = true, fix = fix, app = if (own != null) app else null)
                handler.postDelayed(this, 1000)
            } catch (e: Exception) {
                fail(e.message) // the permission was taken away / разрешение отозвали
            }
        }
    }

    private fun location(name: String, f: Fix) = Location(name).apply {
        latitude = f.lat
        longitude = f.lon
        accuracy = f.accuracy.toFloat()
        time = System.currentTimeMillis()
        elapsedRealtimeNanos = SystemClock.elapsedRealtimeNanos()
        speed = f.speed.toFloat()
        f.heading?.let { bearing = it.toFloat() }
    }

    override fun onDestroy() {
        handler.removeCallbacks(tick)
        for (name in active) runCatching { manager.removeTestProvider(name) }
        active.clear()
        State.set(running = false, error = State.error)
    }

    private fun showNotification(lang: String) {
        // The language chosen in the app, not in the phone. / Язык, выбранный в приложении, а не в телефоне.
        val texts = createConfigurationContext(Configuration(resources.configuration).apply { setLocale(Locale(lang)) }).resources
        val channel = NotificationChannel("mock", texts.getString(R.string.channel), NotificationManager.IMPORTANCE_LOW)
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        val immutable = PendingIntent.FLAG_IMMUTABLE
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), immutable)
        val stop = PendingIntent.getService(this, 1, Intent(this, MockService::class.java).setAction(STOP), immutable)
        val notification = Notification.Builder(this, "mock")
            .setSmallIcon(R.drawable.pin).setContentTitle(texts.getString(R.string.active)).setContentIntent(open).setOngoing(true)
            .addAction(Notification.Action.Builder(null, texts.getString(R.string.stop), stop).build()).build()
        if (Build.VERSION.SDK_INT >= 34) startForeground(1, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        else startForeground(1, notification)
    }

    /** Last known state for the panel. / Последнее состояние для панели. */
    object State {
        var running = false; private set
        var fix: Fix? = null; private set
        var error: String? = null; private set
        /** App whose own place is given now. / Приложение, чьё место отдаётся сейчас. */
        var app: String? = null; private set
        var listener: (() -> Unit)? = null

        fun set(running: Boolean, fix: Fix? = null, error: String? = null, app: String? = null) {
            this.running = running
            this.fix = fix
            this.error = error
            this.app = app
            listener?.invoke()
        }
    }

    companion object {
        const val START = "app.geoshift.START"
        const val STOP = "app.geoshift.STOP"

        fun start(context: Context, request: String) {
            context.startForegroundService(Intent(context, MockService::class.java).setAction(START).putExtra("request", request))
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, MockService::class.java))
        }

        @Suppress("DEPRECATION")
        fun allowed(context: Context): Boolean {
            val ops = context.getSystemService(AppOpsManager::class.java)
            val op = AppOpsManager.OPSTR_MOCK_LOCATION
            return ops.checkOpNoThrow(op, Process.myUid(), context.packageName) == AppOpsManager.MODE_ALLOWED
        }
    }
}

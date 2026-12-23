package app.geoshift

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.view.WindowInsets
import android.webkit.JavascriptInterface
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import org.json.JSONArray
import org.json.JSONObject

class MainActivity : Activity() {
    lateinit var web: WebView
        private set
    @Volatile var ready = false
        private set

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        web = WebView(this)
        web.settings.javaScriptEnabled = true
        web.settings.domStorageEnabled = true
        web.addJavascriptInterface(Bridge(), "GeoshiftAndroid")
        // Only the bundled panel lives here; links open in the browser. / Здесь только своя панель, ссылки открывает браузер.
        web.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                runCatching { startActivity(Intent(Intent.ACTION_VIEW, request.url)) }
                return true
            }
        }
        setContentView(web)
        web.setOnApplyWindowInsetsListener { view, insets ->
            if (Build.VERSION.SDK_INT >= 30) {
                val i = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.ime())
                view.setPadding(i.left, i.top, i.right, i.bottom)
            }
            insets
        }
        // The address identifies the app to the map server. / Адрес представляет приложение серверу карт.
        web.loadDataWithBaseURL("https://sergmudrea.github.io/geoshift/", page(), "text/html", "utf-8", null)
        if (Build.VERSION.SDK_INT >= 33) requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
    }

    private fun page(): String {
        fun asset(name: String) = assets.open(name).bufferedReader().use { it.readText() }
        var html = asset("index.html")
        for (css in listOf("leaflet.css", "style.css"))
            html = html.replace("<link rel=\"stylesheet\" href=\"$css\">", "<style>${asset(css)}</style>")
        for (js in listOf("leaflet.js", "app.js"))
            html = html.replace("<script src=\"$js\"></script>", "<script>${asset(js)}</script>")
        return html
    }

    override fun onResume() {
        super.onResume()
        MockService.State.listener = { runOnUiThread(::show) }
        show()
    }

    override fun onPause() {
        MockService.State.listener = null
        super.onPause()
    }

    private fun show() {
        if (!ready) return
        val s = MockService.State
        val o = JSONObject().put("running", s.running).put("allowed", MockService.allowed(this))
            .put("usage", OpenApp.allowed(this))
        s.fix?.let { o.put("lat", it.lat).put("lon", it.lon) }
        s.app?.let { o.put("app", it) }
        s.error?.let { o.put("error", it) }
        web.evaluateJavascript("onNative($o)", null)
    }

    inner class Bridge {
        @JavascriptInterface
        fun post(message: String) = runOnUiThread {
            val m = JSONObject(message)
            when (m.getString("cmd")) {
                "ready" -> { ready = true; show() }
                "start" -> if (MockService.allowed(this@MainActivity)) MockService.start(this@MainActivity, message) else show()
                "stop" -> MockService.stop(this@MainActivity)
                "settings" -> openSettings()
                "usage" -> open(Settings.ACTION_USAGE_ACCESS_SETTINGS)
                "apps" -> web.evaluateJavascript("onApps(${apps()})", null)
            }
        }
    }

    private fun openSettings() {
        // Developer options are hidden until enabled in "About phone". / Раздел скрыт, пока его не включат в «О телефоне».
        val on = Settings.Global.getInt(contentResolver, Settings.Global.DEVELOPMENT_SETTINGS_ENABLED, 0) == 1
        val action = if (on) Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS else Settings.ACTION_DEVICE_INFO_SETTINGS
        open(action)
    }

    private fun open(action: String) {
        runCatching { startActivity(Intent(action)) }.onFailure { startActivity(Intent(Settings.ACTION_SETTINGS)) }
    }

    /** Apps from the launcher: package and name. / Приложения из меню: пакет и название. */
    private fun apps(): JSONArray {
        val menu = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        val list = packageManager.queryIntentActivities(menu, 0)
            .filter { it.activityInfo.packageName != packageName }
            .distinctBy { it.activityInfo.packageName }
            .map { it.activityInfo.packageName to it.loadLabel(packageManager).toString() }
            .sortedBy { it.second.lowercase() }
        return JSONArray(list.map { JSONArray(listOf(it.first, it.second)) })
    }
}

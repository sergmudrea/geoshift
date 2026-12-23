package app.geoshift

import android.os.ParcelFileDescriptor
import android.os.SystemClock
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Drives the real panel and asks the system what location it reports. / Нажимает кнопки панели и спрашивает место у системы. */
@RunWith(AndroidJUnit4::class)
class MockTest {
    private val tools = InstrumentationRegistry.getInstrumentation()

    private fun shell(command: String) =
        ParcelFileDescriptor.AutoCloseInputStream(tools.uiAutomation.executeShellCommand(command)).bufferedReader().readText()

    private fun waitFor(what: String, check: () -> Boolean) {
        repeat(60) {
            if (check()) return
            SystemClock.sleep(500)
        }
        throw AssertionError("timeout: $what")
    }

    @Test
    fun wholePhoneSeesThePlace() {
        shell("appops set app.geoshift android:mock_location allow")
        shell("pm grant app.geoshift android.permission.POST_NOTIFICATIONS")
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            var ready = false
            waitFor("panel") { scenario.onActivity { ready = it.ready }; ready }
            fun js(code: String) = scenario.onActivity { it.web.evaluateJavascript(code, null) }
            js("choose({name:'Test',lat:52.5,lon:13.4}); document.getElementById('toggle').click()")
            waitFor("running") { MockService.State.running }
            waitFor("system location") {
                val gps = shell("dumpsys location").lineSequence().filter { "last location=Location[gps 52.5" in it }
                gps.any { "13.4" in it }
            }
            js("document.getElementById('toggle').click()")
            waitFor("stopped") { !MockService.State.running }
        }
    }

    /** The system location switches with the app on the screen. / Место системы меняется вместе с приложением на экране. */
    @Test
    fun placeFollowsTheOpenApp() {
        shell("appops set app.geoshift android:mock_location allow")
        shell("appops set app.geoshift android:get_usage_stats allow")
        fun at(lat: String) = shell("dumpsys location").lineSequence().any { "last location=Location[gps $lat" in it }
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            var ready = false
            waitFor("panel") { scenario.onActivity { ready = it.ready }; ready }
            var listed: String? = null
            scenario.onActivity { a ->
                a.web.evaluateJavascript(
                    """localStorage.clear();
                    saved([{name:'Tokyo',lat:35.65,lon:139.7}]);
                    document.getElementById('app').value='com.android.settings';
                    document.getElementById('addAppButton').click();
                    choose({name:'Berlin',lat:52.5,lon:13.4});
                    document.getElementById('toggle').click();
                    document.getElementById('appList').textContent""",
                ) { listed = it }
            }
            waitFor("rule") { listed != null }
            assertTrue(listed, "Tokyo" in listed!!)
            waitFor("own place") { at("52.") }
            shell("am start -a android.settings.SETTINGS")
            waitFor("place of the open app") { at("35.6") && MockService.State.app == "com.android.settings" }
            shell("input keyevent KEYCODE_HOME")
            waitFor("main place again") { at("52.") && MockService.State.app == null }
            MockService.stop(tools.targetContext)
            waitFor("stopped") { !MockService.State.running }
        }
    }

    @Test
    fun movesAlongTheStreet() {
        val t = Track.parse(JSONObject("""{"lat":50,"lon":10,"line":[[50,10],[50,10.01]],"speed":36,"accuracy":0}"""))
        assertTrue(t.at(10.0).lon in 10.0013..10.0015)
        assertTrue(t.at(10.0).heading!! in 89.0..91.0)
        assertTrue(t.at(100.0).heading!! in 269.0..271.0)
    }
}

package app.geoshift

import org.json.JSONObject
import kotlin.math.PI
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin

data class Fix(val lat: Double, val lon: Double, val accuracy: Double, val speed: Double, val heading: Double?)

/** Same model as mobile/www/engine.js. / Та же модель, что в mobile/www/engine.js. */
class Track(
    private val lat: Double,
    private val lon: Double,
    private val line: List<Pair<Double, Double>>,
    private val offset: Double,
    speedKmh: Double,
    private val accuracy: Double,
) {
    private val lengths = line.zipWithNext { a, b ->
        hypot((b.first - a.first) * METERS, (b.second - a.second) * METERS * cos(a.first * RAD))
    }
    private val total = lengths.sum()
    private val speed = if (total > 0) speedKmh / 3.6 else 0.0

    /** Seconds from the start. / Секунды от начала. */
    fun at(t: Double): Fix {
        var point = Triple<Double, Double, Double?>(lat, lon, null)
        if (speed > 0) {
            val m = (offset + speed * t) % (2 * total)
            val back = m > total
            val (a, b, heading) = along(if (back) 2 * total - m else m)
            point = Triple(a, b, if (back) (heading + 180) % 360 else heading)
        }
        val s = accuracy / 2.45
        val north = s * (0.8 * sin(t / 37) + 0.6 * sin(t / 11 + 1))
        val east = s * (0.8 * sin(t / 41 + 2) + 0.6 * sin(t / 13 + 3))
        return Fix(
            point.first + north / METERS,
            point.second + east / (METERS * max(cos(point.first * RAD), 0.01)),
            max(accuracy, 1.0), speed, point.third,
        )
    }

    private fun along(meters: Double): Triple<Double, Double, Double> {
        var m = meters
        for ((i, length) in lengths.withIndex()) {
            if (m <= length || i == lengths.lastIndex) {
                val (a, b) = line[i] to line[i + 1]
                val t = if (length > 0) min(m / length, 1.0) else 0.0
                val heading = atan2((b.second - a.second) * cos(a.first * RAD), b.first - a.first) / RAD
                return Triple(a.first + (b.first - a.first) * t, a.second + (b.second - a.second) * t, (heading + 360) % 360)
            }
            m -= length
        }
        error("empty line")
    }

    companion object {
        private const val METERS = 111195.0
        private const val RAD = PI / 180

        fun parse(json: String): Track {
            val o = JSONObject(json)
            val points = o.optJSONArray("line")
            val line = List(points?.length() ?: 0) { points!!.getJSONArray(it).run { getDouble(0) to getDouble(1) } }
            val (lat, lon) = o.getDouble("lat") to o.getDouble("lon")
            require(lat in -90.0..90.0 && lon in -180.0..180.0)
            return Track(lat, lon, line, o.optDouble("offset", 0.0), o.optDouble("speed", 0.0), o.optDouble("accuracy", 15.0))
        }
    }
}

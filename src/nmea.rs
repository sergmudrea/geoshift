//! Virtual GPS receiver: NMEA 0183 sentences and GPX export.
//! Виртуальный GPS-приёмник: строки NMEA 0183 и экспорт GPX.

use crate::track::Fix;
use time::{format_description::well_known::Rfc3339, macros::format_description, OffsetDateTime};

fn sentence(body: String) -> String {
    let sum = body.bytes().fold(0u8, |a, b| a ^ b);
    format!("${body}*{sum:02X}\r\n")
}

fn dm(v: f64, width: usize, pos: char, neg: char) -> String {
    // Count in ten-thousandths of a minute so rounding never gives 60.0000.
    // Считаем в десятитысячных минуты, чтобы округление не дало 60.0000.
    let units = (v.abs() * 600_000.0).round() as u64;
    let (deg, min) = (units / 600_000, units % 600_000);
    format!("{deg:0width$}{:02}.{:04},{}", min / 10_000, min % 10_000, if v < 0.0 { neg } else { pos })
}

pub fn sentences(f: &Fix, t: OffsetDateTime) -> String {
    let time = t.format(format_description!("[hour][minute][second].00")).unwrap();
    let date = t.format(format_description!("[day][month][year repr:last_two]")).unwrap();
    let pos = format!("{},{}", dm(f.point.lat, 2, 'N', 'S'), dm(f.point.lon, 3, 'E', 'W'));
    let hdop = (f.accuracy / 5.0).clamp(0.6, 20.0);
    let course = f.heading.map(|h| format!("{h:.1}")).unwrap_or_default();
    let knots = f.speed_ms * 1.943844;
    [
        sentence(format!("GPGGA,{time},{pos},1,09,{hdop:.1},50.0,M,0.0,M,,")),
        sentence(format!("GPGSA,A,3,02,05,07,12,15,18,24,29,31,,,,{:.1},{hdop:.1},{:.1}", hdop * 1.6, hdop * 1.25)),
        sentence(format!("GPRMC,{time},A,{pos},{knots:.1},{course},{date},,,A")),
    ]
    .concat()
}

pub fn gpx(points: &[(Fix, OffsetDateTime)]) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<gpx version=\"1.1\" creator=\"geoshift\" xmlns=\"http://www.topografix.com/GPX/1/1\">\n<trk><name>geoshift simulated track</name><trkseg>\n",
    );
    for (f, t) in points {
        s += &format!(
            "<trkpt lat=\"{:.7}\" lon=\"{:.7}\"><time>{}</time></trkpt>\n",
            f.point.lat,
            f.point.lon,
            t.format(&Rfc3339).unwrap()
        );
    }
    s + "</trkseg></trk>\n</gpx>\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::Point;
    use time::macros::datetime;

    #[test]
    fn known_checksum_and_format() {
        assert_eq!(
            sentence("GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,".into()),
            "$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*47\r\n"
        );
        let f = Fix { point: Point { lat: -33.99999999, lon: 151.5 }, accuracy: 5.0, speed_ms: 10.0, heading: Some(90.0) };
        let s = sentences(&f, datetime!(2026-12-22 20:47:05 UTC));
        assert!(s.contains("GPGGA,204705.00,3400.0000,S,15130.0000,E,1"), "{s}");
        assert!(s.contains("GPRMC,204705.00,A,3400.0000,S,15130.0000,E,19.4,90.0,221226"), "{s}");
    }
}

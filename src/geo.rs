//! Address -> point. Geocoding with Nominatim (OpenStreetMap) and street geometry. / Адрес -> точка. Геокодирование через Nominatim (OpenStreetMap) и геометрия улицы.

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, path::PathBuf, thread, time::Duration};

pub const DEFAULT_GEOCODER: &str = "https://nominatim.openstreetmap.org";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub lat: f64,
    pub lon: f64,
}

/// What the user sets: with flags, in the panel or in a scenario file. / Что задаёт пользователь: флагами, в мастере или в файле сценариев.
#[derive(clap::Args, Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Place {
    /// Scenario name (used in scenario files) / Имя сценария (используется в файле сценариев)
    #[arg(skip)]
    pub name: Option<String>,
    /// Country / Страна: «Germany», «Германия»
    #[arg(long)]
    pub country: Option<String>,
    /// City / Город
    #[arg(long)]
    pub city: Option<String>,
    /// Street / Улица
    #[arg(long)]
    pub street: Option<String>,
    /// District: helps when several streets share a name / Район города: помогает, если улиц с таким именем несколько
    #[arg(long)]
    pub district: Option<String>,
    /// Street section: start, middle, end, a percentage (30%) or a range (20-40%) / Участок улицы: start, middle, end, процент («30%») или диапазон («20-40%»)
    #[arg(long)]
    pub section: Option<String>,
    /// House number (more exact than --section) / Номер дома (точнее, чем --section)
    #[arg(long, conflicts_with = "section")]
    pub house: Option<String>,
    /// Coordinates instead of an address / Готовые координаты вместо адреса
    #[arg(long, requires = "lon", allow_hyphen_values = true)]
    pub lat: Option<f64>,
    #[arg(long, requires = "lat", allow_hyphen_values = true)]
    pub lon: Option<f64>,
    /// IANA time zone; by default taken from the coordinates / Часовой пояс IANA; по умолчанию определяется по координатам
    #[arg(long)]
    pub timezone: Option<String>,
    /// Browser languages, e.g. de-DE,de; by default taken from the country / Языки браузера, напр. «de-DE,de»; по умолчанию по стране
    #[arg(long)]
    pub lang: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Resolved {
    pub point: Point,
    /// Street line, if known: movement follows it. / Линия улицы, если она известна: по ней идёт движение.
    pub line: Vec<Point>,
    /// Starting position on the line, metres from its start. / Начальное положение на линии, метры от начала.
    pub offset_m: f64,
    pub country_code: String,
    pub label: String,
}

// ---------- geometry / геометрия ----------

const EARTH_M: f64 = 6_371_008.8;

pub fn distance(a: Point, b: Point) -> f64 {
    let (la, lb) = (a.lat.to_radians(), b.lat.to_radians());
    let dla = lb - la;
    let dlo = (b.lon - a.lon).to_radians();
    let h = (dla / 2.0).sin().powi(2) + la.cos() * lb.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * EARTH_M * h.sqrt().min(1.0).asin()
}

pub fn bearing(a: Point, b: Point) -> f64 {
    let (la, lb) = (a.lat.to_radians(), b.lat.to_radians());
    let dlo = (b.lon - a.lon).to_radians();
    let y = dlo.sin() * lb.cos();
    let x = la.cos() * lb.sin() - la.sin() * lb.cos() * dlo.cos();
    (y.atan2(x).to_degrees() + 360.0) % 360.0
}

/// Shifts a point by metres north and east. / Сдвиг точки на метры к северу и востоку.
pub fn shift(p: Point, north: f64, east: f64) -> Point {
    let lat = p.lat + (north / EARTH_M).to_degrees();
    let lon = p.lon + (east / (EARTH_M * p.lat.to_radians().cos().max(1e-6))).to_degrees();
    Point {
        lat: lat.clamp(-90.0, 90.0),
        lon: (lon + 540.0).rem_euclid(360.0) - 180.0,
    }
}

pub fn length(line: &[Point]) -> f64 {
    line.windows(2).map(|w| distance(w[0], w[1])).sum()
}

/// Point and heading `m` metres from the start of the line. / Точка и направление на расстоянии `m` метров от начала линии.
pub fn along(line: &[Point], m: f64) -> (Point, f64) {
    let mut left = m.max(0.0);
    let mut heading = 0.0;
    for w in line.windows(2) {
        let d = distance(w[0], w[1]);
        if d <= 0.0 {
            continue;
        }
        heading = bearing(w[0], w[1]);
        if left <= d {
            let t = left / d;
            let p = Point {
                lat: w[0].lat + (w[1].lat - w[0].lat) * t,
                lon: w[0].lon + (w[1].lon - w[0].lon) * t,
            };
            return (p, heading);
        }
        left -= d;
    }
    (*line.last().expect(s!("line is not empty", "линия не пуста")), heading)
}

fn nearest_offset(line: &[Point], p: Point) -> f64 {
    let total = length(line);
    let steps = (total / 5.0).ceil().max(1.0) as usize;
    (0..=steps)
        .map(|i| total * i as f64 / steps as f64)
        .min_by(|a, b| distance(along(line, *a).0, p).total_cmp(&distance(along(line, *b).0, p)))
        .unwrap_or(0.0)
}

/// OSM usually splits a street into pieces. Join them from the longest one, adding the nearest end while the gap is within `max_gap` metres.
/// Улица в OSM обычно разбита на куски. Сшиваем их от самого длинного,
/// присоединяя ближайший конец, пока разрыв не больше `max_gap` метров.
fn stitch(mut parts: Vec<Vec<Point>>, max_gap: f64) -> Vec<Point> {
    parts.retain(|p| p.len() > 1);
    parts.sort_by(|a, b| length(b).total_cmp(&length(a)));
    if parts.is_empty() {
        return vec![];
    }
    let mut line = parts.remove(0);
    loop {
        let (head, tail) = (line[0], line[line.len() - 1]);
        let best = parts
            .iter()
            .enumerate()
            .flat_map(|(i, p)| {
                let (a, b) = (p[0], p[p.len() - 1]);
                [
                    (distance(tail, a), i, false, false),
                    (distance(tail, b), i, false, true),
                    (distance(head, b), i, true, false),
                    (distance(head, a), i, true, true),
                ]
            })
            .min_by(|x, y| x.0.total_cmp(&y.0));
        let Some((gap, i, to_head, reverse)) = best else { break };
        if gap > max_gap {
            break;
        }
        let mut part = parts.remove(i);
        // Parallel carriageway: both ends already lie on the line, so do not double the street. / Параллельная проезжая часть: оба конца уже лежат на линии, не удваиваем улицу.
        let on_line = |p: Point| distance(along(&line, nearest_offset(&line, p)).0, p) < 40.0;
        if on_line(part[0]) && on_line(part[part.len() - 1]) {
            continue;
        }
        if reverse {
            part.reverse();
        }
        if to_head {
            part.extend(line);
            line = part;
        } else {
            line.extend(part);
        }
    }
    line
}

/// Street section -> share of length. `random` is within 0..1. / Участок улицы -> доля длины. `random` в диапазоне 0..1.
pub fn parse_section(s: &str, random: f64) -> Result<f64> {
    let s = s.trim().to_lowercase();
    let range = match s.as_str() {
        "start" | "начало" => (0.0, 0.2),
        "middle" | "середина" => (0.4, 0.6),
        "end" | "конец" => (0.8, 1.0),
        "" | "any" | "любой" => (0.0, 1.0),
        other => {
            let nums: Vec<f64> = other
                .trim_end_matches('%')
                .split('-')
                .map(|x| x.trim().trim_end_matches('%').parse::<f64>().map(|v| v / 100.0))
                .collect::<Result<_, _>>()
                .map_err(|_| anyhow!("{}", t!("unknown section \"{other}\": use start, middle, end, 30% or 20-40%", "не понял участок «{other}»: start, middle, end, 30% или 20-40%")))?;
            match nums[..] {
                [a] => (a, a),
                [a, b] => (a, b),
                _ => bail!("{}", t!("unknown section \"{other}\"", "не понял участок «{other}»")),
            }
        }
    };
    if !(0.0..=1.0).contains(&range.0) || !(range.0..=1.0).contains(&range.1) {
        bail!("{}", t!("the section must be within 0-100%, start not after end", "участок должен быть в пределах 0–100%, начало не больше конца"));
    }
    Ok(range.0 + (range.1 - range.0) * random)
}

// ---------- Nominatim ----------

pub struct Geocoder {
    pub base: String,
    pub cache: Option<PathBuf>,
}

impl Geocoder {
    fn get(&self, path: &str, params: &[(&str, &str)]) -> Result<Value> {
        let key = format!("{}/{path}?{params:?}{}", self.base, if crate::lang::ru() { "" } else { "en" });
        let file = self.cache.as_ref().map(|d| d.join(format!("{:016x}.json", fnv(&key))));
        if let Some(text) = file.as_ref().and_then(|f| fs::read_to_string(f).ok()) {
            if let Ok(v) = serde_json::from_str(&text) {
                return Ok(v);
            }
        }
        // Public server policy: at most one request per second. / Правила публичного сервера: не больше одного запроса в секунду.
        thread::sleep(Duration::from_millis(1100));
        #[cfg(any(windows, target_os = "macos"))]
        let provider = ureq::tls::TlsProvider::NativeTls;
        #[cfg(not(any(windows, target_os = "macos")))]
        let provider = ureq::tls::TlsProvider::Rustls;
        let tls = ureq::tls::TlsConfig::builder()
            .provider(provider)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(Duration::from_secs(20)))
            .build()
            .into();
        let mut req = agent
            .get(format!("{}/{path}", self.base.trim_end_matches('/')))
            .header("User-Agent", concat!("geoshift/", env!("CARGO_PKG_VERSION"), " (location test tool)"))
            .header("Accept-Language", if crate::lang::ru() { "ru,en" } else { "en" })
            .query("format", "jsonv2")
            .query("addressdetails", "1");
        for (k, v) in params {
            req = req.query(*k, *v);
        }
        let answer: Value = req
            .call()
            .context(s!("geocoder unavailable (you can set --lat and --lon by hand)", "геокодер недоступен (можно задать --lat и --lon вручную)"))?
            .body_mut()
            .read_json()
            .context(s!("unexpected geocoder answer", "геокодер вернул неожиданный ответ"))?;
        if let (Some(f), false) = (file, answer.as_array().is_some_and(|a| a.is_empty())) {
            let _ = f.parent().map(fs::create_dir_all);
            let _ = fs::write(f, answer.to_string());
        }
        Ok(answer)
    }

    fn search(&self, params: &[(&str, &str)]) -> Result<Vec<Value>> {
        let mut all = vec![("polygon_geojson", "1"), ("dedupe", "0"), ("limit", "40")];
        all.extend_from_slice(params);
        match self.get("search", &all)? {
            Value::Array(a) => Ok(a),
            other => bail!("{}", t!("geocoder: {}", "геокодер: {}", other["error"])),
        }
    }

    fn find(&self, place: &Place, house: Option<&str>) -> Result<Vec<Value>> {
        let street = place.street.as_deref().filter(|s| !s.is_empty());
        let street = street.map(|s| house.map_or(s.to_string(), |h| format!("{h} {s}")));
        // Structured Nominatim queries have no district, so use free text with one. / В структурном запросе Nominatim нет района, поэтому с районом ищем свободной строкой.
        if let Some(d) = place.district.as_deref().filter(|s| !s.is_empty()) {
            let q = [street.as_deref(), Some(d), place.city.as_deref(), place.country.as_deref()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(", ");
            return self.search(&[("q", &q)]);
        }
        let mut p = vec![];
        if let Some(s) = &street {
            p.push(("street", s.as_str()));
        }
        if let Some(c) = place.city.as_deref() {
            p.push(("city", c));
        }
        if let Some(c) = place.country.as_deref() {
            p.push(("country", c));
        }
        self.search(&p)
    }

    /// Free text to places to choose from. The public server forbids search while typing, so only on request.
    /// Свободный текст в список мест. Публичный сервер запрещает поиск при наборе, поэтому только по запросу.
    pub fn suggest(&self, text: &str) -> Result<Vec<Suggestion>> {
        let text: String = text.trim().chars().take(200).collect();
        // Coordinates as copied from a map. / Координаты, как их копируют с карты.
        let pair: Vec<f64> = text.split([',', ';', ' ']).filter(|p| !p.is_empty()).map_while(|p| p.parse().ok()).collect();
        if let ([lat, lon], true) = (&pair[..], text.contains('.')) {
            if (-90.0..=90.0).contains(lat) && (-180.0..=180.0).contains(lon) {
                let place = Place { lat: Some(*lat), lon: Some(*lon), ..Default::default() };
                return Ok(vec![Suggestion { title: format!("{lat}, {lon}"), detail: String::new(), place }]);
            }
        }
        if text.is_empty() {
            bail!("{}", s!("type a city, address or coordinates", "введите город, адрес или координаты"));
        }
        let Value::Array(hits) = self.get("search", &[("q", &text), ("limit", "8")])? else { return Ok(vec![]) };
        let mut list: Vec<Suggestion> = vec![];
        for s in hits.iter().filter_map(suggestion) {
            if !list.iter().any(|o| o.title == s.title && o.detail == s.detail) {
                list.push(s);
            }
        }
        Ok(list)
    }

    /// `random` (0..1) picks a point within the section. / `random` (0..1) выбирает точку внутри заданного участка.
    pub fn resolve(&self, place: &Place, random: f64) -> Result<Resolved> {
        if let (Some(lat), Some(lon)) = (place.lat, place.lon) {
            if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
                bail!("{}", t!("coordinates out of range", "координаты вне допустимого диапазона"));
            }
            // The country sets the language; coordinates still work offline. / Страна нужна для языка; без сети координаты всё равно работают.
            let near = if place.lang.is_none() {
                let (a, b) = (format!("{lat:.6}"), format!("{lon:.6}"));
                self.get("reverse", &[("lat", &a), ("lon", &b)]).unwrap_or_default()
            } else {
                Value::Null
            };
            return Ok(Resolved {
                point: Point { lat, lon },
                line: vec![],
                offset_m: 0.0,
                country_code: near["address"]["country_code"].as_str().unwrap_or("").to_uppercase(),
                label: near["display_name"].as_str().map_or(format!("{lat:.6}, {lon:.6}"), Into::into),
            });
        }
        if place.country.is_none() && place.city.is_none() {
            bail!("{}", t!("set a country and city (and optionally a street), or coordinates", "задайте --country и --city (и при желании --street) либо --lat и --lon"));
        }
        let house = place.house.as_deref().filter(|s| !s.is_empty());
        if (house.is_some() || place.section.is_some()) && place.street.is_none() {
            bail!("{}", t!("house and section need a street", "--house и --section работают только вместе с --street"));
        }

        let house_hit = match house {
            Some(h) => {
                let hits = self.find(place, Some(h))?;
                let hit = hits.into_iter().find(|v| v["address"]["house_number"].is_string());
                Some(hit.ok_or_else(|| anyhow!("{}", t!("house {h} is not in OpenStreetMap; try a street section", "дом {h} не найден в OpenStreetMap; попробуйте --section")))?)
            }
            None => None,
        };

        let hits = self.find(place, None)?;
        let is_road = |v: &&Value| v["category"] == "highway" && v["geojson"]["type"] == "LineString";
        let top = if place.street.is_some() { hits.iter().find(is_road) } else { None };
        let top = match (top, &house_hit) {
            (Some(t), _) => t,
            (None, Some(h)) => h,
            (None, None) if place.street.is_some() => bail!("{}", t!("street not found: check the spelling or add a district", "улица не найдена: проверьте написание или добавьте --district")),
            (None, None) => hits.first().ok_or_else(|| anyhow!("{}", t!("place not found: check the country and city", "место не найдено: проверьте страну и город")))?,
        };

        let mut line = vec![];
        if is_road(&top) {
            let near = house_hit.as_ref().unwrap_or(top);
            let origin = point_of(near)?;
            let parts = hits
                .iter()
                .filter(is_road)
                .filter(|v| v["name"] == top["name"])
                .filter(|v| point_of(v).is_ok_and(|p| distance(p, origin) < 15_000.0))
                .map(coords)
                .collect();
            line = stitch(parts, 150.0);
        }

        let main = house_hit.as_ref().unwrap_or(top);
        let mut point = point_of(main)?;
        let mut offset_m = 0.0;
        if !line.is_empty() {
            if house_hit.is_some() {
                offset_m = nearest_offset(&line, point);
            } else {
                let share = parse_section(place.section.as_deref().unwrap_or(""), random)?;
                offset_m = length(&line) * share;
                point = along(&line, offset_m).0;
            }
        }
        Ok(Resolved {
            point,
            line,
            offset_m,
            country_code: main["address"]["country_code"].as_str().unwrap_or("").to_uppercase(),
            label: main["display_name"].as_str().unwrap_or("").to_string(),
        })
    }
}

#[derive(Serialize)]
pub struct Suggestion {
    pub title: String,
    pub detail: String,
    pub place: Place,
}

fn suggestion(v: &Value) -> Option<Suggestion> {
    let get = |keys: &[&str]| keys.iter().find_map(|k| v["address"][*k].as_str()).map(String::from);
    let city = get(&["city", "town", "village", "municipality", "county"]);
    let (country, street, house) = (get(&["country"]), get(&["road", "pedestrian"]), get(&["house_number"]));
    let full = v["display_name"].as_str()?;
    let name = v["name"].as_str().filter(|n| !n.is_empty()).map(String::from);
    let road = v["category"] == "highway" && street.is_some() && city.is_some() && country.is_some();
    let title = match (&street, &house) {
        (Some(s), Some(h)) => format!("{s} {h}"),
        _ => name.or(street.clone()).unwrap_or_else(|| full.split(", ").next().unwrap_or(full).into()),
    };
    // A street keeps its line, so the point can move along it. Anything else is an exact point.
    // У улицы остаётся линия, и точка может по ней двигаться. Всё остальное — точная точка.
    let place = if road {
        Place { country: country.clone(), city: city.clone(), street, district: get(&["suburb", "city_district"]), ..Default::default() }
    } else {
        let p = point_of(v).ok()?;
        let near = [&city, &country].into_iter().flatten().find(|c| **c != title);
        let name = near.map_or(title.clone(), |c| format!("{title}, {c}"));
        Place { name: Some(name), lat: Some(p.lat), lon: Some(p.lon), ..Default::default() }
    };
    let detail = full.strip_prefix(&title).unwrap_or(full).trim_start_matches(", ").to_string();
    Some(Suggestion { title, detail, place })
}

fn point_of(v: &Value) -> Result<Point> {
    let get = |k: &str| v[k].as_str().and_then(|s| s.parse().ok()).or(v[k].as_f64());
    Ok(Point {
        lat: get("lat").context(s!("no lat in the geocoder answer", "в ответе геокодера нет lat"))?,
        lon: get("lon").context(s!("no lon in the geocoder answer", "в ответе геокодера нет lon"))?,
    })
}

fn coords(v: &Value) -> Vec<Point> {
    let list = v["geojson"]["coordinates"].as_array().cloned().unwrap_or_default();
    list.iter()
        .filter_map(|c| Some(Point { lon: c[0].as_f64()?, lat: c[1].as_f64()? }))
        .collect()
}

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn p(lat: f64, lon: f64) -> Point {
        Point { lat, lon }
    }

    #[test]
    fn distance_and_shift_agree() {
        let a = p(52.52, 13.40);
        let b = shift(a, 300.0, 400.0);
        assert!((distance(a, b) - 500.0).abs() < 0.5);
        assert!((bearing(a, shift(a, 0.0, 10.0)) - 90.0).abs() < 0.1);
        assert!(shift(p(0.0, 179.9999), 0.0, 100.0).lon < -179.9);
    }

    #[test]
    fn suggestions_become_places() {
        let city = serde_json::json!({"lat": "44.43", "lon": "26.10", "name": "Bucharest", "display_name": "Bucharest, Romania", "category": "boundary",
            "address": {"city": "Bucharest", "country": "Romania"}});
        let s = suggestion(&city).unwrap();
        assert_eq!((s.title.as_str(), s.detail.as_str(), s.place.name.as_deref(), s.place.lat), ("Bucharest", "Romania", Some("Bucharest, Romania"), Some(44.43)));
        let road = serde_json::json!({"lat": "44.4", "lon": "26.1", "name": "Calea Victoriei", "display_name": "Calea Victoriei, Sector 1, Bucharest, Romania", "category": "highway",
            "address": {"road": "Calea Victoriei", "suburb": "Sector 1", "city": "Bucharest", "country": "Romania"}});
        let s = suggestion(&road).unwrap();
        assert_eq!((s.place.street.as_deref(), s.place.district.as_deref(), s.place.lat), (Some("Calea Victoriei"), Some("Sector 1"), None));
        let g = Geocoder { base: "http://127.0.0.1:9".into(), cache: None };
        assert_eq!(g.suggest("44.3866, 26.1096").unwrap()[0].place.lon, Some(26.1096));
        assert!(g.suggest("  ").is_err());
    }

    #[test]
    fn sections() {
        assert_eq!(parse_section("30%", 0.9).unwrap(), 0.3);
        assert!((parse_section("20-40%", 0.5).unwrap() - 0.3).abs() < 1e-9);
        assert!(parse_section("конец", 0.0).unwrap() >= 0.8);
        for bad in ["40-20%", "150%", "abc", "1-2-3"] {
            assert!(parse_section(bad, 0.5).is_err(), "{bad}");
        }
    }

    #[test]
    fn stitches_reversed_parts_and_skips_parallel_and_far() {
        let line = stitch(
            vec![
                vec![p(50.0, 10.000), p(50.0, 10.010)],
                vec![p(50.0, 10.015), p(50.0, 10.010)],
                vec![p(50.0001, 10.001), p(50.0001, 10.009)],
                vec![p(50.0, 10.1), p(50.0, 10.105)],
            ],
            150.0,
        );
        let ends = [line[0].lon, line[line.len() - 1].lon];
        assert_eq!(ends, [10.0, 10.015]);
        assert_eq!(line.len(), 4);
    }

    /// Local Nominatim stub: tests parsing without a network. / Локальная заглушка Nominatim: проверяем разбор ответа без сети.
    #[test]
    fn resolves_street_and_house() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        thread::spawn(move || {
            for s in listener.incoming() {
                let mut s = s.unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let road = r#"{"lat":"50.0","lon":"10.005","category":"highway","name":"Teststr","display_name":"Teststr, Stadt","address":{"country_code":"de"},"geojson":{"type":"LineString","coordinates":[[10.0,50.0],[10.01,50.0]]}}"#;
                let house = r#"{"lat":"50.0002","lon":"10.0075","category":"building","name":"","display_name":"7, Teststr, Stadt","address":{"country_code":"de","house_number":"7"},"geojson":{"type":"Point","coordinates":[10.0075,50.0002]}}"#;
                let body = if req.contains("street=7") { format!("[{house}]") } else { format!("[{road}]") };
                write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        let g = Geocoder { base, cache: None };
        let mut place = Place {
            country: Some("Germany".into()),
            city: Some("Stadt".into()),
            street: Some("Teststr".into()),
            section: Some("50%".into()),
            ..Default::default()
        };
        let r = g.resolve(&place, 0.0).unwrap();
        assert!((r.point.lon - 10.005).abs() < 1e-6);
        assert_eq!(r.country_code, "DE");

        place.section = None;
        place.house = Some("7".into());
        let r = g.resolve(&place, 0.0).unwrap();
        assert_eq!(r.point, p(50.0002, 10.0075));
        assert!((r.offset_m / length(&r.line) - 0.75).abs() < 0.02);
    }
}

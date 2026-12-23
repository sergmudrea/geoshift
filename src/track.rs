//! Receiver model: smooth drift instead of a frozen point, and movement along the street.
//! Модель приёмника: плавный дрейф вместо «застывшей» точки и движение вдоль улицы.

use crate::geo::{along, length, shift, Point, Resolved};

/// Small generator (splitmix64): the same seed gives the same run.
/// Небольшой генератор (splitmix64): один и тот же seed даёт один и тот же прогон.
#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed)
    }
    pub fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn normal(&mut self) -> f64 {
        let u = 1.0 - self.unit();
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * self.unit()).cos()
    }
}

#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct Fix {
    pub point: Point,
    pub accuracy: f64,
    pub speed_ms: f64,
    pub heading: Option<f64>,
}

pub struct Track {
    base: Point,
    line: Vec<Point>,
    total: f64,
    pos: f64,
    dir: f64,
    speed_ms: f64,
    accuracy: f64,
    noise: (f64, f64),
    rng: Rng,
}

impl Track {
    /// `accuracy` 0 turns noise off: the point stays exactly in place.
    /// `accuracy` 0 отключает шум: точка стоит ровно на месте.
    pub fn new(r: &Resolved, speed_kmh: f64, accuracy: f64, seed: u64) -> Self {
        let total = length(&r.line);
        let speed_ms = if total > 0.0 { speed_kmh / 3.6 } else { 0.0 };
        Track {
            base: r.point,
            line: r.line.clone(),
            total,
            pos: r.offset_m,
            dir: 1.0,
            speed_ms,
            accuracy,
            noise: (0.0, 0.0),
            rng: Rng::new(seed ^ 0x5EED),
        }
    }

    pub fn next(&mut self, dt: f64) -> Fix {
        let (mut point, mut heading) = (self.base, None);
        if self.speed_ms > 0.0 {
            // Turn back at the ends of the street. / На концах улицы разворачиваемся.
            self.pos += self.dir * self.speed_ms * dt;
            if self.pos > self.total || self.pos < 0.0 {
                let period = 2.0 * self.total;
                let m = self.pos.rem_euclid(period);
                self.dir = -self.dir;
                self.pos = if m > self.total { period - m } else { m };
            }
            let (p, h) = along(&self.line, self.pos);
            point = p;
            heading = Some(if self.dir > 0.0 { h } else { (h + 180.0) % 360.0 });
        }
        let mut accuracy = self.accuracy;
        if self.accuracy > 0.0 {
            // Correlated noise (Ornstein-Uhlenbeck), time constant 30 s. Accuracy is the 95% radius, hence the division by 2.45.
            // Коррелированный шум (процесс Орнштейна — Уленбека), постоянная времени 30 с.
            // accuracy трактуется как радиус 95%, отсюда деление на 2.45.
            let sigma = self.accuracy / 2.45;
            let k = (-dt / 30.0).exp();
            let q = sigma * (1.0 - k * k).sqrt();
            self.noise.0 = self.noise.0 * k + q * self.rng.normal();
            self.noise.1 = self.noise.1 * k + q * self.rng.normal();
            point = shift(point, self.noise.0, self.noise.1);
            accuracy *= 0.9 + 0.2 * self.rng.unit();
        }
        Fix { point, accuracy, speed_ms: self.speed_ms, heading }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::distance;

    fn street() -> Resolved {
        let line = vec![Point { lat: 50.0, lon: 10.0 }, Point { lat: 50.0, lon: 10.01 }];
        Resolved { point: line[0], line, offset_m: 0.0, country_code: "DE".into(), label: String::new() }
    }

    #[test]
    fn standing_drift_matches_accuracy() {
        let r = street();
        let mut t = Track::new(&r, 0.0, 20.0, 7);
        let n = 20_000;
        let inside = (0..n).filter(|_| distance(t.next(5.0).point, r.point) < 20.0).count();
        let share = inside as f64 / n as f64;
        assert!((0.92..0.98).contains(&share), "{share}");
    }

    #[test]
    fn walks_and_turns_back_on_street() {
        let r = street();
        let total = length(&r.line);
        let mut t = Track::new(&r, 36.0, 0.0, 1);
        let mut headings = std::collections::BTreeSet::new();
        for i in 1..=200 {
            let f = t.next(1.0);
            assert!((f.point.lon - 10.0) >= -1e-9 && f.point.lon <= 10.01 + 1e-9);
            headings.insert(f.heading.unwrap().round() as i32);
            if i == 10 {
                assert!((distance(f.point, r.point) - 100.0).abs() < 0.5);
            }
        }
        assert!(total < 2000.0);
        assert_eq!(headings.len(), 2);
    }

    #[test]
    fn same_seed_same_run() {
        let r = street();
        let (mut a, mut b) = (Track::new(&r, 5.0, 10.0, 3), Track::new(&r, 5.0, 10.0, 3));
        for _ in 0..50 {
            assert_eq!(a.next(1.0).point, b.next(1.0).point);
        }
    }
}

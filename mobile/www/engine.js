// Movement model shared by the phone apps: smooth drift and movement along a street.
// Модель движения, общая для телефонов: плавный дрейф и движение вдоль улицы.
// The Android service repeats it in Track.kt. / Служба Android повторяет её в Track.kt.
function geoshiftTrack(p) {
  const R = 111195, rad = Math.PI / 180;
  const meters = (a, b) => Math.hypot((b[0] - a[0]) * R, (b[1] - a[1]) * R * Math.cos(a[0] * rad));
  const line = p.line && p.line.length > 1 ? p.line : null;
  const lengths = line ? line.slice(1).map((b, i) => meters(line[i], b)) : [];
  const total = lengths.reduce((a, b) => a + b, 0);
  const speed = total > 0 ? p.speed / 3.6 : 0;

  function along(m) {
    for (let i = 0; i < lengths.length; i++) {
      if (m <= lengths[i] || i === lengths.length - 1) {
        const a = line[i], b = line[i + 1], t = lengths[i] ? Math.min(m / lengths[i], 1) : 0;
        const east = (b[1] - a[1]) * Math.cos(a[0] * rad), north = b[0] - a[0];
        return { lat: a[0] + (b[0] - a[0]) * t, lon: a[1] + (b[1] - a[1]) * t, heading: (Math.atan2(east, north) / rad + 360) % 360 };
      }
      m -= lengths[i];
    }
  }
  // Seconds from the start -> fix. / Секунды от начала -> точка.
  return t => {
    let at = { lat: p.lat, lon: p.lon, heading: null };
    if (speed > 0) {
      const m = ((p.offset || 0) + speed * t) % (2 * total), back = m > total;
      at = along(back ? 2 * total - m : m);
      if (back) at.heading = (at.heading + 180) % 360;
    }
    const s = p.accuracy / 2.45;
    const north = s * (0.8 * Math.sin(t / 37) + 0.6 * Math.sin(t / 11 + 1));
    const east = s * (0.8 * Math.sin(t / 41 + 2) + 0.6 * Math.sin(t / 13 + 3));
    return {
      lat: at.lat + north / R, lon: at.lon + east / (R * Math.max(Math.cos(at.lat * rad), 0.01)),
      accuracy: Math.max(p.accuracy, 1), speed, heading: at.heading,
    };
  };
}
if (typeof module !== "undefined") module.exports = geoshiftTrack;

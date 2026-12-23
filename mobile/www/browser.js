// Runs only inside the app's own browser, before page scripts. / Работает только в браузере самого приложения, до скриптов страницы.
(config => {
  if (!navigator.geolocation) return;
  const track = geoshiftTrack(config);
  const position = () => {
    const f = track((Date.now() - config.start) / 1000);
    return {
      coords: { latitude: f.lat, longitude: f.lon, accuracy: f.accuracy, altitude: null, altitudeAccuracy: null, heading: f.heading, speed: f.speed || null },
      timestamp: Date.now(),
    };
  };
  const watches = new Map();
  let next = 1;
  const geo = Object.getPrototypeOf(navigator.geolocation);
  geo.getCurrentPosition = ok => { setTimeout(() => ok(position()), 50); };
  geo.watchPosition = ok => {
    const id = next++;
    setTimeout(() => ok(position()), 50);
    watches.set(id, setInterval(() => ok(position()), 1000));
    return id;
  };
  geo.clearWatch = id => { clearInterval(watches.get(id)); watches.delete(id); };
})(/*CONFIG*/);

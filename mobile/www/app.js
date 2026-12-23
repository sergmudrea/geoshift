// Shared panel of the phone apps. The native side does the work. / Общая панель телефонов. Работу делает нативная часть.
let ru = false; // English first, Russian by choice / сначала английский, русский по выбору
try { ru = localStorage.lang === "ru"; } catch {}
const tr = (en, r) => ru ? r : en;
const $ = id => document.getElementById(id);
const native = message => {
  if (window.GeoshiftAndroid) GeoshiftAndroid.post(JSON.stringify(message));
  else window.webkit?.messageHandlers?.geoshift?.postMessage(message);
};
const ios = !!window.webkit?.messageHandlers?.geoshift;
let place = null, running = false;

$("site").hidden = !ios;
$("toggle").hidden = ios;

const map = L.map("map", { zoomControl: false }).setView([50, 15], 4);
L.tileLayer("https://tile.openstreetmap.org/{z}/{x}/{y}.png", {
  maxZoom: 19, attribution: '&copy; <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a>',
}).addTo(map);
const street = L.polyline([], { color: "#0f7a64", weight: 5, opacity: .7 }).addTo(map);
const dot = L.circleMarker([0, 0], { radius: 9, weight: 3, color: "#fff", fillColor: "#c96a00", fillOpacity: 1 });

const meters = (a, b) => map.distance(a, b);
function choose(p, zoom = true) {
  place = p;
  street.setLatLngs(p.line ?? []);
  dot.setLatLng([p.lat, p.lon]).addTo(map);
  $("place").textContent = p.name;
  $("toggle").disabled = $("save").disabled = false;
  if (zoom && p.line?.length > 1) map.fitBounds(street.getBounds(), { padding: [40, 40], maxZoom: 17 });
  else if (zoom) map.setView([p.lat, p.lon], 16);
  if (running) send();
}
map.on("click", e => {
  const at = e.latlng.wrap();
  $("results").hidden = true;
  // A tap near the chosen street moves the start along it. / Касание у выбранной улицы сдвигает начало по ней.
  const near = place?.line?.length > 1 ? snap(place.line, [at.lat, at.lng]) : null;
  if (near && near.gap < 60) return choose({ ...place, lat: near.point[0], lon: near.point[1], offset: near.offset }, false);
  choose({ name: `${at.lat.toFixed(6)}, ${at.lng.toFixed(6)}`, lat: at.lat, lon: at.lng }, false);
});
function snap(line, p) {
  let best = null, walked = 0;
  for (let i = 1; i < line.length; i++) {
    const [a, b] = [line[i - 1], line[i]], k = Math.cos(a[0] * Math.PI / 180);
    const [dx, dy] = [(b[1] - a[1]) * k, b[0] - a[0]];
    const t = Math.max(0, Math.min(1, ((p[1] - a[1]) * k * dx + (p[0] - a[0]) * dy) / (dx * dx + dy * dy || 1)));
    const point = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], gap = meters(point, p), length = meters(a, b);
    if (!best || gap < best.gap) best = { gap, point, offset: walked + length * t };
    walked += length;
  }
  return best;
}

$("search").onsubmit = async e => {
  e.preventDefault();
  $("query").blur();
  const q = $("query").value.trim();
  if (!q) return;
  $("find").disabled = true;
  try {
    const url = `https://nominatim.openstreetmap.org/search?format=jsonv2&polygon_geojson=1&limit=8&accept-language=${ru ? "ru,en" : "en"}&q=${encodeURIComponent(q)}`;
    const list = await (await fetch(url)).json();
    $("results").replaceChildren(...list.map(v => {
      const li = document.createElement("li"), b = document.createElement("button");
      b.type = "button";
      b.textContent = v.display_name;
      b.onclick = () => {
        $("results").hidden = true;
        const line = v.geojson?.type === "LineString" ? v.geojson.coordinates.map(([x, y]) => [y, x]) : null;
        const p = { name: v.display_name, lat: +v.lat, lon: +v.lon, line };
        if (line) { const s = snap(line, [p.lat, p.lon]); Object.assign(p, { lat: s.point[0], lon: s.point[1], offset: s.offset }); }
        choose(p);
      };
      li.append(b);
      return li;
    }));
    $("results").hidden = !list.length;
    if (!list.length) notice(tr("Nothing found. Check the spelling.", "Ничего не найдено. Проверьте написание."));
    else notice("");
  } catch {
    notice(tr("Address search needs the internet. You can still tap the map.", "Для поиска адреса нужен интернет. Точку можно поставить и на карте."));
  }
  $("find").disabled = false;
};

let setup = "settings";
function notice(text, button, cmd = "settings") {
  setup = cmd;
  $("notice").hidden = !text;
  $("notice").firstElementChild.textContent = text;
  $("setup").hidden = !button;
  $("setup").textContent = button ?? "";
}
$("setup").onclick = () => native({ cmd: setup });

const request = () => ({
  lang: ru ? "ru" : "en", name: place.name, lat: place.lat, lon: place.lon, line: place.line ?? [], offset: place.offset ?? 0,
  speed: Math.min(1000, Math.max(0, +$("speed").value || 0)), accuracy: Math.min(10000, Math.max(0, +$("accuracy").value || 0)),
});
// Places of separate apps travel with the main one. / Места отдельных приложений уходят вместе с основным.
function appPlaces() {
  const places = Object.fromEntries(load().map(p => [p.name, p])), out = {};
  for (const r of rules()) if (places[r.place]) out[r.app] = { ...places[r.place], line: places[r.place].line ?? [], speed: request().speed, accuracy: request().accuracy };
  return out;
}
const send = () => native({ cmd: "start", ...request(), apps: ios ? {} : appPlaces() });
$("toggle").onclick = () => running ? native({ cmd: "stop" }) : send();
$("speed").onchange = $("accuracy").onchange = () => { if (running) send(); };
$("site").onsubmit = e => {
  e.preventDefault();
  const v = $("url").value.trim();
  if (!place) return notice(tr("Choose a place first.", "Сначала выберите место."));
  if (!v) return;
  native({ cmd: "open", url: /^https?:\/\//i.test(v) ? v : `https://${v}`, ...request() });
};

const load = () => { try { return JSON.parse(localStorage.places ?? "[]"); } catch { return []; } };
function saved(list) {
  if (list) try { localStorage.places = JSON.stringify(list); } catch {}
  const all = list ?? load();
  $("saved").replaceChildren(...all.map((p, i) => {
    const li = document.createElement("li"), use = document.createElement("button"), del = document.createElement("button");
    use.type = del.type = "button";
    use.textContent = p.name;
    use.onclick = () => choose(p);
    del.textContent = tr("Delete", "Удалить");
    del.onclick = () => {
      saved(load().filter((_, k) => k !== i));
      if (!load().some(q => q.name === p.name)) setRules(rules().filter(r => r.place !== p.name));
    };
    li.append(use, del);
    return li;
  }));
  $("appPlace").replaceChildren(...all.map(p => new Option(p.name)));
  $("addAppButton").disabled = !all.length;
}
$("save").onclick = () => saved([place, ...load().filter(p => p.name !== place.name)].slice(0, 20));

// ---------- place of the open app, Android only / место открытого приложения, только Android ----------
$("apps").hidden = !window.GeoshiftAndroid;
const rules = () => { try { return JSON.parse(localStorage.apps ?? "[]"); } catch { return []; } };
let current = null, usage = true;
function setRules(list) {
  try { localStorage.apps = JSON.stringify(list); } catch {}
  showRules();
  if (running) send();
}
function showRules() {
  $("appList").replaceChildren(...rules().map(r => {
    const li = document.createElement("li"), text = document.createElement("span"), del = document.createElement("button");
    text.textContent = `${r.name}: ${r.place}`;
    li.classList.toggle("now", r.app === current);
    del.type = "button";
    del.textContent = tr("Remove", "Убрать");
    del.onclick = () => setRules(rules().filter(x => x.app !== r.app));
    li.append(text, del);
    return li;
  }));
}
$("addApp").onsubmit = e => {
  e.preventDefault();
  const o = $("app").selectedOptions[0], where = $("appPlace").value;
  if (!o || !where) return;
  setRules([...rules().filter(r => r.app !== o.value), { app: o.value, name: o.textContent, place: where }]);
  if (!usage) native({ cmd: "usage" }); // Android opens the page where the access is given / Android откроет страницу, где дают доступ
};
window.onApps = list => $("app").replaceChildren(...list.map(([id, name]) => new Option(name, id)));

// Called by the native side. / Вызывает нативная часть.
window.onNative = s => {
  last = s;
  running = s.running;
  if (s.usage === true && !usage && running && rules().length) { usage = true; send(); }
  usage = s.usage !== false;
  if (current !== (s.app ?? null)) { current = s.app ?? null; showRules(); }
  $("toggle").textContent = running ? tr("Stop", "Остановить") : tr("Start", "Включить");
  $("toggle").classList.toggle("on", running);
  if (running && s.lat !== undefined) dot.setLatLng([s.lat, s.lon]).addTo(map);
  if (s.allowed === false) notice(tr(
    "Allow Geoshift to set the location: Developer options, then \"Select mock location app\", then Geoshift.",
    "Разрешите Geoshift задавать место: «Для разработчиков», затем «Выбрать приложение для фиктивных местоположений», затем Geoshift."),
    tr("Open settings", "Открыть настройки"));
  else if (s.usage === false && rules().length) notice(tr(
    "To know which app is open, Geoshift needs usage access: find Geoshift in the list and allow it.",
    "Чтобы знать, какое приложение открыто, Geoshift нужен доступ к истории использования: найдите Geoshift в списке и разрешите."),
    tr("Open settings", "Открыть настройки"), "usage");
  else if (s.error) notice(s.error);
  else if (!$("setup").hidden) notice("");
};
// Every fixed text of the page, again after a switch. / Все постоянные надписи, заново после переключения.
let last = { running: false };
function texts() {
  document.documentElement.lang = ru ? "ru" : "en";
  $("lang").innerHTML = ru ? "EN / <b>RU</b>" : "<b>EN</b> / RU";
  $("query").placeholder = tr("Country, city, street", "Страна, город, улица");
  $("find").textContent = tr("Find", "Найти");
  $("speedText").textContent = tr("Speed, km/h", "Скорость, км/ч");
  $("accuracyText").textContent = tr("Accuracy, m", "Точность, м");
  $("openSite").textContent = tr("Open", "Открыть");
  $("save").textContent = tr("Save", "Сохранить");
  if (!place) $("place").textContent = tr("Find an address or tap the map.", "Найдите адрес или коснитесь карты.");
  $("appsTitle").textContent = tr("The place follows the open app", "Место за открытым приложением");
  $("appsText").textContent = tr("While a listed app is on the screen, the phone is at that app's place; otherwise at the place chosen above. Save places first.",
    "Пока приложение из списка на экране, телефон находится в его месте, иначе — в месте, выбранном выше. Сначала сохраните места.");
  $("addAppButton").textContent = tr("Add app", "Добавить приложение");
  $("app").setAttribute("aria-label", tr("App", "Приложение"));
  $("appPlace").setAttribute("aria-label", tr("Place", "Место"));
  saved();
  showRules();
  notice("");
  onNative(last);
}
$("lang").onclick = () => {
  ru = !ru;
  try { localStorage.lang = ru ? "ru" : "en"; } catch {}
  texts();
  if (running) send(); // the notification changes its language too / уведомление тоже меняет язык
};
texts();
if (window.GeoshiftAndroid) native({ cmd: "apps" });
native({ cmd: "ready" });

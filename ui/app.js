const $ = id => document.getElementById(id);
const form = $("form");
let state = { on: false, main: null, places: {}, feeds: [] };
let ext = null;        // ответ расширения или null
let picked = null;     // точка, выбранная на карте
let rev = null;
let version = "";

// ---------- связь ----------
async function api(path, body) {
  let r;
  try {
    r = await fetch(path, body && { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
  } catch {
    throw new Error("Программа geoshift.exe не отвечает. Запустите её снова.");
  }
  const v = await r.json();
  if (!r.ok) throw new Error(v.error ?? `Ошибка ${r.status}`);
  return v;
}

let nextId = 0;
const waiting = new Map();
addEventListener("message", e => {
  if (e.source !== window || e.data?.to !== "geoshift-panel") return;
  waiting.get(e.data.id)?.(e.data.answer);
  waiting.delete(e.data.id);
});
function extension(message, ms = 8000) {
  return new Promise((ok, no) => {
    const id = ++nextId;
    waiting.set(id, a => a?.error ? no(new Error(a.error)) : ok(a));
    setTimeout(() => { if (waiting.delete(id)) no(new Error("расширение не отвечает")); }, ms);
    postMessage({ to: "geoshift-extension", id, message }, location.origin);
  });
}

// ---------- карта ----------
const map = L.map("map").setView([50, 15], 4);
L.tileLayer("https://tile.openstreetmap.org/{z}/{x}/{y}.png", {
  maxZoom: 19, attribution: '&copy; участники <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a>',
}).addTo(map);
const street = L.polyline([], { color: "#0f7a64", weight: 5, opacity: .7 }).addTo(map);
const circle = L.circle([0, 0], { radius: 0, weight: 1, color: "#c96a00", fillColor: "#ffb23e", fillOpacity: .25 });
const dot = L.circleMarker([0, 0], { radius: 8, weight: 3, color: "#fff", fillColor: "#c96a00", fillOpacity: 1 });
const pin = L.circleMarker([0, 0], { radius: 8, weight: 3, color: "#0f5c4d", fillColor: "#fff", fillOpacity: 1 });

map.on("click", e => {
  const p = e.latlng.wrap();
  pick({ lat: +p.lat.toFixed(6), lon: +p.lng.toFixed(6) });
});
function pick(p) {
  picked = p;
  $("address").hidden = !!p;
  $("picked").hidden = !p;
  if (p) {
    $("pickedText").textContent = `${p.lat}, ${p.lon}`;
    pin.setLatLng([p.lat, p.lon]).addTo(map);
  } else pin.remove();
}
$("unpick").onclick = () => pick(null);

// ---------- участок улицы ----------
const [from, to] = [$("from"), $("to")];
function section(e) {
  if (+from.value > +to.value) {
    if (e?.target === from) from.value = to.value; else to.value = from.value;
  }
  const [a, b] = [+from.value, +to.value];
  // У правого края верхним должен быть левый ползунок, иначе его не ухватить.
  from.style.zIndex = a > 50 ? 1 : 0;
  $("fill").style.cssText = `left:${a}%;width:${b - a}%`;
  $("sectionText").textContent = a === 0 && b === 100 ? "Вся улица" : a === b ? `${a}% от начала` : `${a}–${b}% от начала`;
}
from.oninput = to.oninput = section;
form.house.oninput = () => { $("section").disabled = !!form.house.value.trim(); };

// ---------- применить ----------
function read() {
  const place = {};
  const names = picked ? ["timezone", "lang"] : ["country", "city", "street", "district", "house", "timezone", "lang"];
  for (const n of names) if (form[n].value.trim()) place[n] = form[n].value.trim();
  if (picked) Object.assign(place, picked);
  else if (place.street && !place.house) place.section = `${from.value}-${to.value}%`;
  return {
    place, speed: +form.speed.value || 0, accuracy: form.accuracy.value === "" ? 15 : +form.accuracy.value,
    seed: form.seed.value ? +form.seed.value : null,
  };
}
function fill(req) {
  const p = req.place;
  for (const n of ["country", "city", "street", "district", "house", "timezone", "lang"]) form[n].value = p[n] ?? "";
  [from.value, to.value] = p.section?.match(/\d+/g) ?? [0, 100];
  form.speed.value = req.speed;
  form.accuracy.value = req.accuracy;
  form.seed.value = req.seed ?? "";
  pick(p.lat !== undefined ? { lat: p.lat, lon: p.lon } : null);
  form.house.oninput();
  section();
}
const fail = e => { $("error").textContent = e.message; };

async function apply(req) {
  $("error").textContent = "";
  $("apply").disabled = true;
  $("apply").textContent = "Ищу место…";
  try {
    show(await api("/api/start", req));
    remember(req);
    if (ext) await extension({ type: "refresh" });
    await sync();
  } catch (e) { fail(e); }
  $("apply").disabled = false;
  $("apply").textContent = "Применить место";
}
form.onsubmit = e => { e.preventDefault(); apply(read()); };
$("power").onclick = () => act(state.on ? "/api/stop" : "/api/on", {}).then(sync);

// Команда программе, затем расширение сразу перечитывает состояние.
async function act(path, body) {
  $("error").textContent = "";
  try {
    show(await api(path, body));
    if (ext) await extension({ type: "refresh" });
    return true;
  } catch (e) { fail(e); }
}

// ---------- сохранённые места ----------
$("savePlace").onsubmit = async e => {
  e.preventDefault();
  const f = e.target;
  if (await act("/api/places", { name: f.name.value, request: read() })) f.reset();
};
const button = (text, title, click) => {
  const b = document.createElement("button");
  Object.assign(b, { type: "button", className: "link", textContent: text, onclick: click });
  b.setAttribute("aria-label", title);
  return b;
};
const item = (text, ...rest) => {
  const li = document.createElement("li"), n = document.createElement("span");
  n.textContent = text;
  li.append(n, ...rest);
  return li;
};
// Варианты «текущее место + сохранённые»; удалённое место остаётся видно как ошибка.
function choices(select, value, block) {
  const list = [[block ? "fake" : "main", "Текущее место"], ...Object.entries(state.places).map(([id, p]) => [id, p.name])];
  if (block) list.push(["block", "Запретить"]);
  if (value && !list.some(([v]) => v === value)) list.push([value, "Место удалено"]);
  select.replaceChildren(...list.map(([v, t]) => new Option(t, v)));
  if (value) select.value = value;
}
let shownPlaces = "";
function showPlaces() {
  const key = JSON.stringify([Object.entries(state.places).map(([id, p]) => [id, p.name, p.profile?.label]), state.feeds]);
  if (key === shownPlaces) return;
  shownPlaces = key;
  shownRules = "";
  $("placeList").replaceChildren(...Object.entries(state.places).map(([id, p]) => {
    const li = item(p.name,
      button("Включить", `Включить место ${p.name}`, () => { fill(p.request); apply(p.request); }),
      button("Удалить", `Удалить место ${p.name}`, () => act("/api/places/remove", { id })));
    li.title = p.profile?.label ?? "Загружается…";
    return li;
  }));
  choices($("addRule").mode, $("addRule").mode.value, true);
  choices($("addFeed").place, $("addFeed").place.value, false);
  $("feeds").replaceChildren(...state.feeds.map(f => {
    const s = document.createElement("small");
    s.textContent = f.status;
    const place = f.place === "main" ? "Текущее место" : state.places[f.place]?.name;
    return item(`${/^\d+$/.test(f.target) ? `127.0.0.1:${f.target}` : f.target}: ${place}`, s,
      button("Убрать", `Убрать поток ${f.target}`, () => act("/api/feeds/remove", { id: f.target })));
  }));
}
$("addFeed").onsubmit = async e => {
  e.preventDefault();
  const f = e.target;
  if (await act("/api/feeds", { target: f.target.value, place: f.place.value })) f.target.value = "";
};

// ---------- недавние ----------
const load = () => { try { return JSON.parse(localStorage.recent ?? "[]"); } catch { return []; } };
function remember(req) {
  const key = r => JSON.stringify(r.place);
  try { localStorage.recent = JSON.stringify([req, ...load().filter(r => key(r) !== key(req))].slice(0, 6)); } catch {}
  recent();
}
function recent() {
  const list = load();
  $("recent").hidden = !list.length;
  $("recent").querySelector("ul").replaceChildren(...list.map(r => {
    const p = r.place, b = document.createElement("button"), li = document.createElement("li");
    b.type = "button";
    const parts = [p.street && [p.street, p.house].filter(Boolean).join(" "), p.district, p.city, p.country].filter(Boolean);
    b.textContent = p.lat !== undefined ? `${p.lat}, ${p.lon}` : parts.join(", ") + (p.section && p.section !== "0-100%" ? ` · ${p.section}` : "");
    b.onclick = () => { fill(r); apply(r); };
    li.append(b);
    return li;
  }));
}

// ---------- показ ----------
function show(full) {
  state = full;
  const s = full.main, on = full.on && !!s;
  $("power").textContent = full.on ? "Включено" : "Выключено";
  $("power").title = full.on ? "Нажмите, чтобы выключить" : "Нажмите, чтобы включить";
  $("power").disabled = !s && !Object.keys(full.places).length;
  $("power").setAttribute("aria-checked", full.on);
  $("power").classList.toggle("on", full.on);
  $("now").hidden = !on;
  $("sites").hidden = !on || !ext;
  showPlaces();
  if (!on) {
    rev = null;
    street.setLatLngs([]);
    circle.remove();
    dot.remove();
    return;
  }
  const { fix, profile } = s, at = [fix.point.lat, fix.point.lon];
  $("label").textContent = profile.label;
  $("coords").textContent = `${at[0].toFixed(6)}, ${at[1].toFixed(6)} (±${Math.round(fix.accuracy)} м)`;
  $("tz").textContent = profile.timezone;
  $("langs").textContent = profile.languages.join(", ");
  $("seed").textContent = s.seed;
  circle.setLatLng(at).setRadius(fix.accuracy).addTo(map);
  dot.setLatLng(at).addTo(map);
  if (rev !== s.rev) {
    rev = s.rev;
    pin.remove();
    street.setLatLngs(s.line.map(p => [p.lat, p.lon]));
    if (s.line.length) map.fitBounds(street.getBounds(), { padding: [60, 60], maxZoom: 17 });
    else map.setView(at, Math.max(map.getZoom(), 16));
  }
}

// ---------- кто видит ----------
let shownRules = "";
function showRules(rules) {
  const key = JSON.stringify(rules);
  $("siteRules").hidden = !rules;
  if (!rules || key === shownRules) return;
  shownRules = key;
  $("others").value = rules.others;
  $("rules").replaceChildren(...Object.entries(rules.sites).sort().map(([host, mode]) => {
    const select = document.createElement("select");
    select.setAttribute("aria-label", `Что видит ${host}`);
    choices(select, mode, true);
    select.onchange = () => saveRules({ ...rules, sites: { ...rules.sites, [host]: select.value } });
    return item(host, select, button("Убрать", `Убрать правило для ${host}`, () => {
      const { [host]: _, ...sites } = rules.sites;
      saveRules({ ...rules, sites });
    }));
  }));
}
async function saveRules(rules) {
  $("error").textContent = "";
  try { await extension({ type: "rules", rules }); } catch (e) { fail(e); shownRules = ""; }
  sync();
}
$("others").onchange = e => saveRules({ ...ext.rules, others: e.target.value });
$("addRule").onsubmit = e => {
  e.preventDefault();
  const f = e.target, v = f.host.value.trim();
  let host;
  try { host = new URL(/^[a-z]+:\/\//i.test(v) ? v : `https://${v}`).hostname.replace(/^www\./, ""); } catch { return fail(new Error("Не похоже на адрес сайта")); }
  f.host.value = "";
  saveRules({ ...ext.rules, sites: { ...ext.rules.sites, [host]: f.mode.value } });
};

const when = t => t ? new Date(t * 1000).toLocaleString("ru", { dateStyle: "short", timeStyle: "short" }) : "";
function showWindows(w) {
  $("winRules").hidden = !w.supported;
  if (!w.supported) return;
  $("winNote").hidden = !w.managed && w.device !== false;
  $("winNote").textContent = w.managed
    ? "Доступом управляет администратор компьютера, здесь его изменить нельзя."
    : "Геолокация выключена на всём компьютере, поэтому остальные переключатели не действуют.";
  const box = (el, target, on) => {
    el.checked = !!on;
    el.indeterminate = on === null; // Windows ещё не спрашивала
    el.disabled = w.managed || (w.device === false && target !== "device");
    el.onchange = async () => {
      $("error").textContent = "";
      try { showWindows(await api("/api/access", { target, allow: el.checked })); } catch (e) { fail(e); el.checked = !el.checked; }
    };
  };
  for (const el of document.querySelectorAll("[data-target]")) box(el, el.dataset.target, w[el.dataset.target]);
  $("appsBox").hidden = !w.apps.length;
  $("appsBox").querySelector("summary").textContent = `Приложения по отдельности (${w.apps.filter(a => a.allow).length} из ${w.apps.length} разрешены)`;
  $("apps").replaceChildren(...w.apps.map(a => {
    const l = document.createElement("label"), i = document.createElement("input");
    l.className = "check"; i.type = "checkbox";
    box(i, a.id, a.allow);
    l.append(i, a.name + (a.last ? `, ${when(a.last)}` : ""));
    return l;
  }));
  $("recentBox").hidden = !w.recent.length;
  $("asked").replaceChildren(...w.recent.map(a => {
    const li = document.createElement("li"), n = document.createElement("span"), t = document.createElement("small");
    n.textContent = a.name; n.title = a.path; t.textContent = when(a.last);
    li.append(n, t);
    return li;
  }));
}
const loadWindows = () => api("/api/access").then(showWindows, fail);
$("settings").onclick = () => api("/api/settings", {}).catch(fail);
addEventListener("focus", loadWindows); // могли поменять в самих настройках Windows

async function sync() {
  try { ext = await extension({ type: "status" }, 1500); } catch { ext = null; }
  const old = ext && ext.version !== version;
  $("install").hidden = !!ext && !old;
  if (old) $("installTitle").textContent = "Обновите расширение: нажмите ⟳ на его карточке";
  if (ext) {
    $("all").checked = ext.all;
    $("tabs").textContent = ext.count ? `Подмена включена, вкладок: ${ext.count}` : "Пока ни в одной вкладке.";
  }
  try { show(await api("/api/state")); showRules(old ? null : ext?.rules); } catch (e) { fail(e); $("power").textContent = "Нет связи"; $("power").disabled = true; }
}

$("open").onsubmit = async e => {
  e.preventDefault();
  const v = e.target.url.value.trim();
  $("error").textContent = "";
  try { await extension({ type: "open", url: /^[a-z]+:\/\//i.test(v) ? v : `https://${v}` }); } catch (x) { fail(x); }
  sync();
};
$("check").onclick = () => extension({ type: "open", url: `${location.origin}/check/?show` }).then(sync, fail);
$("all").onchange = e => extension({ type: "scope", all: e.target.checked }).then(sync, fail);
for (const b of document.querySelectorAll("[data-copy]")) b.onclick = async () => {
  await navigator.clipboard.writeText($(b.dataset.copy).textContent);
  b.textContent = "Скопировано";
};

(async () => {
  recent();
  section();
  const edge = navigator.userAgent.includes("Edg/"), chrome = !edge && /Chrome\//.test(navigator.userAgent);
  if (edge) {
    $("extPage").textContent = "edge://extensions";
    $("loadText").textContent = "Загрузить распакованное";
  }
  $("installTitle").textContent = edge || chrome ? `Подключите расширение к ${edge ? "Edge" : "Chrome"}` : "Нужен Chrome или Edge";
  $("steps").hidden = $("after").hidden = !(edge || chrome);
  $("wrong").hidden = edge || chrome;
  $("toChrome").hidden = chrome;
  $("toEdge").hidden = edge;
  $("toChrome").onclick = () => api("/api/chrome", {}).catch(fail);
  $("toEdge").onclick = () => api("/api/edge", {}).catch(fail);
  try {
    const info = await api("/api/info");
    version = info.version;
    $("extPath").textContent = info.extension;
    $("ports").replaceChildren(...info.ports.map(p => new Option(p)));
  } catch (e) { fail(e); }
  loadWindows();
  for (;;) {
    await sync();
    await new Promise(r => setTimeout(r, 1000));
  }
})();

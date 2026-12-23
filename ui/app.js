const $ = id => document.getElementById(id);
const form = $("form");
let state = { on: false, main: null, places: {}, feeds: [], capsules: [], fronts: [], routes: [], routing: "" };
let ext = null;        // the extension's answer or null / ответ расширения или null
let picked = null;     // a point picked on the map / точка, выбранная на карте
let rev = null;
let version = "";

// ---------- connection / связь ----------
async function api(path, body) {
  let r;
  try {
    r = await fetch(path, body && { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
  } catch {
    throw new Error(tr("Geoshift is not answering. Start it again.", "Программа Geoshift не отвечает. Запустите её снова."));
  }
  const v = await r.json();
  if (!r.ok) throw new Error(v.error ?? tr(`Error ${r.status}`, `Ошибка ${r.status}`));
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
    setTimeout(() => { if (waiting.delete(id)) no(new Error(tr("the extension is not answering", "расширение не отвечает"))); }, ms);
    postMessage({ to: "geoshift-extension", id, message }, location.origin);
  });
}

// ---------- map / карта ----------
const map = L.map("map", { zoomControl: false }).setView([50, 15], 4);
L.control.zoom({ position: "bottomright" }).addTo(map);
L.tileLayer("https://tile.openstreetmap.org/{z}/{x}/{y}.png", {
  maxZoom: 19, attribution: tr('&copy; <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a> contributors', '&copy; участники <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a>'),
}).addTo(map);
const street = L.polyline([], { color: "#0f7a64", weight: 5, opacity: .7 }).addTo(map);
const circle = L.circle([0, 0], { radius: 0, weight: 1, color: "#c96a00", fillColor: "#ffb23e", fillOpacity: .25 });
const dot = L.circleMarker([0, 0], { radius: 8, weight: 3, color: "#fff", fillColor: "#c96a00", fillOpacity: 1 });
const pin = L.circleMarker([0, 0], { radius: 8, weight: 3, color: "#0f5c4d", fillColor: "#fff", fillOpacity: 1 });

map.on("click", e => {
  const p = e.latlng.wrap();
  pick({ lat: +p.lat.toFixed(6), lon: +p.lng.toFixed(6) });
  const b = document.createElement("button");
  Object.assign(b, { type: "button", className: "primary", textContent: tr("Be here", "Быть здесь") });
  b.onclick = () => { map.closePopup(); apply(read()); };
  L.popup({ closeButton: false, offset: [0, -4] }).setLatLng(e.latlng).setContent(b).openOn(map);
});
function pick(p) {
  picked = p;
  $("address").hidden = !!p;
  $("picked").hidden = !p;
  if (p) {
    $("pickedText").textContent = p.name ?? `${p.lat}, ${p.lon}`;
    pin.setLatLng([p.lat, p.lon]).addTo(map);
  } else pin.remove();
}
$("unpick").onclick = () => pick(null);

// ---------- street section / участок улицы ----------
const [from, to] = [$("from"), $("to")];
function section(e) {
  if (+from.value > +to.value) {
    if (e?.target === from) from.value = to.value; else to.value = from.value;
  }
  const [a, b] = [+from.value, +to.value];
  // Near the right edge the left handle must be on top, or it cannot be grabbed.
  // У правого края верхним должен быть левый ползунок, иначе его не ухватить.
  from.style.zIndex = a > 50 ? 1 : 0;
  $("fill").style.cssText = `left:${a}%;width:${b - a}%`;
  $("sectionText").textContent = a === 0 && b === 100 ? tr("Whole street", "Вся улица") : a === b ? tr(`${a}% from the start`, `${a}% от начала`) : tr(`${a}–${b}% from the start`, `${a}–${b}% от начала`);
}
from.oninput = to.oninput = section;
form.house.oninput = () => { $("section").disabled = !!form.house.value.trim(); };

// ---------- apply / применить ----------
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
  pick(p.lat != null ? { lat: p.lat, lon: p.lon, ...(p.name && { name: p.name }) } : null);
  form.house.oninput();
  section();
}
let hideError;
const fail = e => {
  $("error").textContent = e.message;
  clearTimeout(hideError);
  hideError = setTimeout(() => { $("error").textContent = ""; }, 10000);
};
$("error").onclick = () => { $("error").textContent = ""; };

async function apply(req) {
  $("error").textContent = "";
  $("apply").disabled = true;
  $("apply").textContent = tr("Looking up…", "Ищу место…");
  try {
    show(await api("/api/start", req));
    remember(req);
    if (ext) await extension({ type: "refresh" });
    await sync();
  } catch (e) { fail(e); }
  $("apply").disabled = false;
  $("apply").textContent = tr("Apply place", "Применить место");
}

// ---------- tabs and search / вкладки и поиск ----------
const tabs = [...document.querySelectorAll("[data-view]")];
function view(name, scroll) {
  for (const t of tabs) {
    const on = t.dataset.view === name;
    t.setAttribute("aria-selected", on);
    t.tabIndex = on ? 0 : -1;
    $(`view-${t.dataset.view}`).hidden = !on;
  }
  if (scroll) document.querySelector("nav").scrollIntoView({ block: "start" });
  try { sessionStorage.view = name; } catch {}
}
for (const t of tabs) {
  t.onclick = () => view(t.dataset.view);
  t.onkeydown = e => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (!step) return;
    const next = tabs[(tabs.indexOf(t) + step + tabs.length) % tabs.length];
    view(next.dataset.view);
    next.focus();
  };
}
const searchForm = $("search");
searchForm.onsubmit = async e => {
  e.preventDefault();
  $("error").textContent = "";
  $("find").disabled = true;
  $("find").textContent = tr("Looking…", "Ищу…");
  try {
    const { list } = await api("/api/search", { id: searchForm.q.value });
    if (!list.length) throw new Error(tr("Nothing found. Check the spelling or click the map.", "Ничего не найдено. Проверьте написание или щёлкните по карте."));
    const go = r => {
      $("results").hidden = true;
      const req = { ...read(), place: r.place };
      fill(req);
      apply(read());
    };
    // One answer needs no choice. / Из одного ответа выбирать нечего.
    if (list.length === 1) go(list[0]);
    else {
      $("results").replaceChildren(...list.map(r => {
        const li = document.createElement("li"), b = document.createElement("button"), t = document.createElement("b"), d = document.createElement("small");
        b.type = "button"; t.textContent = r.title; d.textContent = r.detail;
        b.append(t, d);
        b.onclick = () => go(r);
        li.append(b);
        return li;
      }));
      $("results").hidden = false;
    }
  } catch (x) { fail(x); }
  $("find").disabled = false;
  $("find").textContent = tr("Find", "Найти");
};
searchForm.q.oninput = () => { $("results").hidden = true; };

// ---------- what works now / что работает сейчас ----------
let gpsState = null, firefoxOn = false, chromium = true;
const everywhere = on => extension({ type: "scope", all: on }).then(sync, fail);
function summary() {
  const on = state.on && !!state.main, box = $("checks");
  $("hero").classList.toggle("on", on);
  $("heroText").textContent = on ? tr("Your place now", "Ваше место сейчас") : state.main ? tr("Turned off. Your real place is visible", "Выключено, видно ваше настоящее место") : tr("No place chosen yet", "Место ещё не выбрано");
  $("title").textContent = state.main?.title ?? tr("Find a city or click the map", "Найдите город или щёлкните по карте");
  $("sub").textContent = state.main ? `${state.main.profile.timezone} · ${state.main.profile.languages[0]}` : "";
  const rows = [];
  if (on) {
    const row = (zone, good, text, action, click) => rows.push([good, text, action, click, zone]);
    if (!chromium) row("browser", firefoxOn, firefoxOn ? tr("Sites: this browser uses the place", "Сайты: браузер использует это место") : tr("Sites: not turned on in this browser", "Сайты: в этом браузере не включено"), firefoxOn ? "" : tr("Set up", "Настроить"), () => { view("browser", true); $("firefoxBox").open = true; });
    else if (!ext) row("browser", false, tr("Sites: the extension is not connected", "Сайты: расширение не подключено"), tr("Connect", "Подключить"), () => view("browser", true));
    else if (ext.all) row("browser", true, tr("Sites: works in every tab", "Сайты: работает во всех вкладках"));
    else if (ext.count) row("browser", true, tr(`Sites: works in ${ext.count} tab(s)`, `Сайты: работает, вкладок: ${ext.count}`), tr("In every tab", "Во всех вкладках"), () => everywhere(true));
    else row("browser", false, tr("Sites: not used in any tab yet", "Сайты: пока ни в одной вкладке"), tr("In every tab", "Во всех вкладках"), () => everywhere(true));
    if (gpsState?.available) row("programs", gpsState.installed, gpsState.installed ? tr("Programs: see this place", "Программы: видят это место") : tr("Programs: see your real place", "Программы: видят настоящее место"), gpsState.installed ? "" : tr("Set up", "Настроить"), () => view("programs", true));
    const ip = state.routing === "running";
    row("ip", ip ? true : null, ip ? tr(`IP address: changed for ${state.routes.length} program(s)`, `IP-адрес: изменён, программ: ${state.routes.length}`) : tr("IP address: real, it shows your country", "IP-адрес: настоящий, по нему видна страна"), ip ? "" : tr("Change", "Изменить"), () => view("ip", true));
  }
  const key = JSON.stringify(rows);
  if (box.dataset.key === key) return;
  box.dataset.key = key;
  box.replaceChildren(...rows.map(([good, text, action, click, zone]) => {
    const li = document.createElement("li"), t = document.createElement("span");
    li.className = good ? "good" : good === null ? "plain" : "todo";
    li.dataset.zone = zone;
    t.textContent = text;
    li.append(t);
    if (action) li.append(button(action, `${text}. ${action}`, click));
    return li;
  }));
}
form.onsubmit = e => { e.preventDefault(); apply(read()); };
$("power").onclick = () => act(state.on ? "/api/stop" : "/api/on", {}).then(sync);

// Command the program, then make the extension reread the state at once.
// Команда программе, затем расширение сразу перечитывает состояние.
async function act(path, body) {
  $("error").textContent = "";
  try {
    show(await api(path, body));
    if (ext) await extension({ type: "refresh" });
    return true;
  } catch (e) { fail(e); }
}

// ---------- saved places / сохранённые места ----------
$("savePlace").onsubmit = async e => {
  e.preventDefault();
  const f = e.target;
  if (await act("/api/places", { name: f.name.value.trim() || state.main.title, request: state.main.request })) f.reset();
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
// Current place plus saved ones; a deleted place stays visible as an error.
// Варианты «текущее место + сохранённые»; удалённое место остаётся видно как ошибка.
function choices(select, value, block) {
  const list = [[block ? "fake" : "main", tr("Current place", "Текущее место")], ...Object.entries(state.places).map(([id, p]) => [id, p.name])];
  if (block) list.push(["block", tr("Block", "Запретить")]);
  if (value && !list.some(([v]) => v === value)) list.push([value, tr("Deleted place", "Место удалено")]);
  select.replaceChildren(...list.map(([v, t]) => new Option(t, v)));
  if (value) select.value = value;
}
let shownPlaces = "";
function showPlaces() {
  const key = JSON.stringify([Object.entries(state.places).map(([id, p]) => [id, p.name, p.profile?.label]), state.feeds, state.firefox]);
  if (key === shownPlaces) return;
  shownPlaces = key;
  shownRules = "";
  $("placeList").replaceChildren(...Object.entries(state.places).map(([id, p]) => {
    const li = document.createElement("li");
    li.append(button(p.name, tr(`Use place ${p.name}`, `Включить место ${p.name}`), () => { fill(p.request); apply(p.request); }),
      button("×", tr(`Delete place ${p.name}`, `Удалить место ${p.name}`), () => act("/api/places/remove", { id })));
    li.title = p.profile?.label ?? tr("Loading…", "Загружается…");
    return li;
  }));
  choices($("addRule").mode, $("addRule").mode.value, true);
  choices($("firefoxPlace"), state.firefox ?? "main", false);
  choices($("addFeed").place, $("addFeed").place.value, false);
  $("feeds").replaceChildren(...state.feeds.map(f => {
    const s = document.createElement("small");
    s.textContent = f.status;
    const place = f.place === "main" ? tr("Current place", "Текущее место") : state.places[f.place]?.name;
    return item(`${/^\d+$/.test(f.target) ? `127.0.0.1:${f.target}` : f.target}: ${place}`, s,
      button(tr("Remove", "Убрать"), tr(`Remove feed ${f.target}`, `Убрать поток ${f.target}`), () => act("/api/feeds/remove", { id: f.target })));
  }));
}
$("addFeed").onsubmit = async e => {
  e.preventDefault();
  const f = e.target;
  if (await act("/api/feeds", { target: f.target.value, place: f.place.value })) f.target.value = "";
};

// ---------- capsules / капсулы ----------
const webApps = ["web.telegram.org", "web.whatsapp.com", "www.google.com/maps", "discord.com/app", "www.instagram.com", "vk.com"];
const capsuleForm = $("addCapsule");
const hints = list => $("apps-list").replaceChildren(...list.map(v => new Option(v)));
hints(webApps);
capsuleForm.kind.onchange = async () => {
  const kind = capsuleForm.kind.value, web = kind === "web";
  $("targetText").textContent = web ? tr("App address", "Адрес приложения") : tr("Device", "Устройство");
  capsuleForm.target.placeholder = web ? "web.telegram.org" : kind === "android" ? "emulator-5554" : "UDID";
  capsuleForm.target.value = "";
  $("proxyBox").hidden = !web;
  hints(web ? webApps : []);
  if (kind === "program") {
    $("targetText").textContent = tr("Command", "Команда");
    capsuleForm.target.placeholder = "gnome-maps";
  }
  if (web) return;
  const found = await api(`/api/devices/${kind}`).catch(fail);
  if (!found || capsuleForm.kind.value !== kind) return;
  $("apps-list").replaceChildren(...found.list.map(([id, name]) => new Option(name, id)));
  if (found.list.length === 1) capsuleForm.target.value = found.list[0][0];
  if (found.error) fail(new Error(found.error));
};
capsuleForm.onsubmit = async e => {
  e.preventDefault();
  const f = e.target;
  const ok = await act("/api/capsules", {
    name: f.name.value, kind: f.kind.value, target: f.target.value, place: f.place.value, proxy: f.proxy.value,
  });
  if (ok) for (const n of ["name", "target", "proxy"]) f[n].value = "";
};
let shownCapsules = "";
function showCapsules() {
  const key = JSON.stringify([state.capsules, Object.entries(state.places).map(([id, p]) => [id, p.name])]);
  if (key === shownCapsules) return;
  shownCapsules = key;
  choices(capsuleForm.place, capsuleForm.place.value, false);
  $("capsuleList").replaceChildren(...state.capsules.map(c => {
    const place = document.createElement("select"), info = document.createElement("small"), id = c.id;
    choices(place, c.place, false);
    place.setAttribute("aria-label", tr(`Place for ${c.name}`, `Место для ${c.name}`));
    place.onchange = () => act("/api/capsules/place", { id, place: place.value });
    info.textContent = [c.target, c.proxy, c.status].filter(Boolean).join(" · ");
    return item(c.name, info, place,
      c.running ? button(tr("Stop", "Остановить"), tr(`Stop ${c.name}`, `Остановить ${c.name}`), () => act("/api/capsules/stop", { id }))
        : button(tr("Start", "Запустить"), tr(`Start ${c.name}`, `Запустить ${c.name}`), () => act("/api/capsules/start", { id })),
      button(tr("Delete", "Удалить"), tr(`Delete ${c.name}`, `Удалить ${c.name}`), () => {
        const question = tr(`Delete the capsule "${c.name}" with its sign-ins and data?`, `Удалить капсулу «${c.name}» вместе с её входами и данными?`);
        if (confirm(question)) act("/api/capsules/remove", { id });
      }));
  }));
}

// ---------- separate IP / свой IP ----------
$("addRoute").onsubmit = async e => {
  e.preventDefault();
  const f = e.target;
  if (await act("/api/routes", { program: f.program.value, via: f.via.value })) f.reset();
};
let shownRoutes = "";
function showRoutes() {
  const on = state.routing === "running", key = JSON.stringify([state.routes, state.routing]);
  if (key === shownRoutes) return;
  shownRoutes = key;
  $("routing").textContent = on ? tr("Stop routing", "Выключить") : tr("Start routing", "Включить");
  $("routeTitle").hidden = !state.routes.length;
  $("routing").disabled = !on && !state.routes.length;
  $("routing").onclick = () => act(on ? "/api/routes/stop" : "/api/routes/start", {});
  $("routeStatus").textContent = on ? tr("Routing is on. Changes to the list apply after a restart.", "Включено. Изменения в списке применятся после перезапуска.") : state.routing;
  $("routeList").replaceChildren(...state.routes.map(x => {
    const via = document.createElement("small");
    via.textContent = x.via;
    return item(x.program, via, button(tr("Remove", "Убрать"), tr(`Remove ${x.program}`, `Убрать ${x.program}`), () => act("/api/routes/remove", { id: x.id })));
  }));
}

// ---------- place of the active window / место активного окна ----------
$("addFront").onsubmit = async e => {
  e.preventDefault();
  const f = e.target;
  if (await act("/api/fronts", { program: f.program.value, place: f.place.value })) f.program.value = "";
};
$("addFront").program.onfocus = async () => {
  const v = await api("/api/programs").catch(() => null);
  if (v) $("openPrograms").replaceChildren(...v.list.map(p => new Option(p)));
};
let shownFronts = "";
function showFronts() {
  const key = JSON.stringify([state.fronts, state.front, Object.entries(state.places).map(([id, p]) => [id, p.name])]);
  if (key === shownFronts) return;
  shownFronts = key;
  choices($("addFront").place, $("addFront").place.value, false);
  $("fronts").replaceChildren(...state.fronts.map(r => {
    const select = document.createElement("select"), now = document.createElement("small");
    choices(select, r.place, false);
    select.setAttribute("aria-label", tr(`Place for ${r.program}`, `Место для ${r.program}`));
    select.onchange = () => act("/api/fronts", { program: r.program, place: select.value });
    now.textContent = r.id === state.front ? tr("active", "активна") : "";
    return item(r.program, now, select, button(tr("Remove", "Убрать"), tr(`Remove ${r.program}`, `Убрать ${r.program}`), () => act("/api/fronts/remove", { id: r.id })));
  }));
}

// ---------- virtual GPS / виртуальный GPS ----------
function showGps(g) {
  $("gpsBox").hidden = !g.available;
  $("gps").checked = g.installed;
  gpsState = g;
  summary();
  $("gps").disabled = false;
}
const loadGps = () => api("/api/gps").then(showGps, fail);
$("gps").onchange = async e => {
  $("gps").disabled = true;
  try { showGps(await api("/api/gps", { target: "gps", allow: e.target.checked })); } catch (x) { fail(x); loadGps(); }
};

// ---------- recent / недавние ----------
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
    b.className = "link";
    b.textContent = p.lat != null ? p.name ?? `${p.lat}, ${p.lon}` : parts.join(", ") + (p.section && p.section !== "0-100%" ? ` · ${p.section}` : "");
    b.onclick = () => { fill(r); apply(r); };
    li.append(b);
    return li;
  }));
}

// ---------- display / показ ----------
function show(full) {
  state = full;
  const s = full.main, on = full.on && !!s;
  $("power").textContent = full.on ? tr("Turn off", "Выключить") : tr("Turn on", "Включить");
  $("power").hidden = !s;
  $("power").disabled = !s && !Object.keys(full.places).length;
  $("power").setAttribute("aria-checked", full.on);
  $("now").hidden = !on;
  $("sites").hidden = !on || !ext;
  $("placeFirst").hidden = on || !ext;
  $("savePlace").hidden = !s;
  $("places").hidden = !s && !Object.keys(full.places).length;
  if (s && $("savePlace").dataset.rev !== String(s.rev)) {
    $("savePlace").dataset.rev = s.rev;
    $("savePlace").name.placeholder = s.title;
  }
  summary();
  showPlaces();
  showCapsules();
  showRoutes();
  showFronts();
  if (!on) {
    rev = null;
    street.setLatLngs([]);
    circle.remove();
    dot.remove();
    return;
  }
  const { fix, profile } = s, at = [fix.point.lat, fix.point.lon];
  $("label").textContent = profile.label;
  $("coords").textContent = `${at[0].toFixed(6)}, ${at[1].toFixed(6)} (±${Math.round(fix.accuracy)} ${tr("m", "м")})`;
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

// ---------- who sees it / кто видит ----------
let shownRules = "";
function showRules(rules) {
  const key = JSON.stringify(rules);
  $("siteRules").hidden = !rules;
  if (!rules || key === shownRules) return;
  shownRules = key;
  $("others").value = rules.others;
  $("rules").replaceChildren(...Object.entries(rules.sites).sort().map(([host, mode]) => {
    const select = document.createElement("select");
    select.setAttribute("aria-label", tr(`What ${host} sees`, `Что видит ${host}`));
    choices(select, mode, true);
    select.onchange = () => saveRules({ ...rules, sites: { ...rules.sites, [host]: select.value } });
    return item(host, select, button(tr("Remove", "Убрать"), tr(`Remove the rule for ${host}`, `Убрать правило для ${host}`), () => {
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
  try { host = new URL(/^[a-z]+:\/\//i.test(v) ? v : `https://${v}`).hostname.replace(/^www\./, ""); } catch { return fail(new Error(tr("That does not look like a site address", "Не похоже на адрес сайта"))); }
  f.host.value = "";
  saveRules({ ...ext.rules, sites: { ...ext.rules.sites, [host]: f.mode.value } });
};

const when = t => t ? new Date(t * 1000).toLocaleString(document.documentElement.lang, { dateStyle: "short", timeStyle: "short" }) : "";
function showWindows(w) {
  $("winRules").hidden = !w.supported;
  if (!w.supported) return;
  $("winNote").hidden = !w.managed && w.device !== false;
  $("winNote").textContent = w.managed
    ? tr("Access is managed by your administrator and cannot be changed here.", "Доступом управляет администратор компьютера, здесь его изменить нельзя.")
    : tr("Location is off for the whole computer, so the other switches have no effect.", "Геолокация выключена на всём компьютере, поэтому остальные переключатели не действуют.");
  const box = (el, target, on) => {
    el.checked = !!on;
    el.indeterminate = on === null; // Windows has not asked yet / Windows ещё не спрашивала
    el.disabled = w.managed || (w.device === false && target !== "device");
    el.onchange = async () => {
      $("error").textContent = "";
      try { showWindows(await api("/api/access", { target, allow: el.checked })); } catch (e) { fail(e); el.checked = !el.checked; }
    };
  };
  for (const el of document.querySelectorAll("[data-target]")) box(el, el.dataset.target, w[el.dataset.target]);
  $("appsBox").hidden = !w.apps.length;
  $("appsBox").querySelector("summary").textContent = tr(`Individual apps (${w.apps.filter(a => a.allow).length} of ${w.apps.length} allowed)`, `Приложения по отдельности (${w.apps.filter(a => a.allow).length} из ${w.apps.length} разрешены)`);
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
// ---------- Firefox ----------
async function loadFirefox() {
  const f = await api("/api/firefox").catch(fail);
  $("firefoxBox").hidden = !f?.profiles;
  if (f) $("firefoxOn").checked = firefoxOn = f.on;
}
$("firefoxOn").onchange = async e => {
  await act("/api/firefox", { on: e.target.checked });
  loadFirefox();
};
$("firefoxPlace").onchange = e => act("/api/firefox", { place: e.target.value });

const loadWindows = () => api("/api/access").then(showWindows, fail);
$("settings").onclick = () => api("/api/settings", {}).catch(fail);
addEventListener("focus", loadWindows); addEventListener("focus", loadFirefox); // may have been changed in Windows Settings / могли поменять в самих настройках Windows

async function sync() {
  try { ext = await extension({ type: "status" }, 1500); } catch { ext = null; }
  const old = ext && ext.version !== version;
  $("install").hidden = !!ext && !old;
  if (old) $("installTitle").textContent = tr("Update the extension: press ⟳ on its card", "Обновите расширение: нажмите ⟳ на его карточке");
  if (ext) {
    $("all").checked = ext.all;
    $("tabs").textContent = ext.count && !ext.all ? tr(`Override on, tabs: ${ext.count}`, `Подмена включена, вкладок: ${ext.count}`) : "";
  }
  try { show(await api("/api/state")); showRules(old ? null : ext?.rules); } catch (e) { fail(e); $("title").textContent = tr("No connection to Geoshift", "Нет связи с Geoshift"); $("power").disabled = true; }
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
  b.textContent = tr("Copied", "Скопировано");
};

(async () => {
  recent();
  section();
  let start = "place";
  try { start = sessionStorage.view ?? start; } catch {}
  view($(`view-${start}`) ? start : "place");
  // Every Chromium browser has its own name for the extensions page.
  // У каждого браузера на Chromium своё имя страницы расширений.
  const ua = navigator.userAgent;
  const [name, scheme] = ua.includes("Edg/") ? ["Edge", "edge"] : ua.includes("OPR/") ? ["Opera", "opera"]
    : ua.includes("YaBrowser/") ? ["Yandex Browser", "browser"] : ua.includes("Vivaldi/") ? ["Vivaldi", "vivaldi"]
    : navigator.brave ? ["Brave", "brave"] : ["Chrome", "chrome"];
  chromium = /Chrome\//.test(ua);
  $("extPage").textContent = `${scheme}://extensions`;
  $("installTitle").textContent = chromium ? tr(`Connect the extension to ${name}`, `Подключите расширение к ${name}`)
    : tr("A Chromium browser is needed", "Нужен браузер на Chromium");
  $("steps").hidden = $("after").hidden = !chromium;
  $("wrong").hidden = chromium;
  $("quit").onclick = async () => {
    try { await api("/api/quit", {}); } catch {}
    document.body.textContent = tr("Geoshift is closed. You can close this tab.", "Geoshift закрыт. Вкладку можно закрыть.");
    document.body.className = "closed";
  };
  $("folder").onclick = () => api("/api/folder", {}).catch(fail);
  // English first, the current language in bold. / Сначала английский, текущий язык выделен.
  $("lang").innerHTML = isRu ? "EN / <b>RU</b>" : "<b>EN</b> / RU";
  $("lang").onclick = () => api("/api/lang", { id: isRu ? "en" : "ru" }).then(() => location.reload(), fail);
  try {
    const info = await api("/api/info");
    version = info.version;
    $("extPath").textContent = info.extension;
    $("noEngine").hidden = !!info.engine;
    $("routes").hidden = info.os === "freebsd";
    if (info.os !== "linux") capsuleForm.kind.querySelector("[value=program]").remove();
    $("browsers").replaceChildren(...info.browsers.filter(b => b.engine === "chromium").map(b =>
      button(b.name, tr(`Open the panel in ${b.name}`, `Открыть панель в ${b.name}`), () => api("/api/browser", { id: b.exe }).catch(fail))));
    $("ports").replaceChildren(...info.ports.map(p => new Option(p)));
  } catch (e) { fail(e); }
  loadWindows();
  loadFirefox();
  loadGps();
  for (;;) {
    await sync();
    await new Promise(r => setTimeout(r, 1000));
  }
})();

// Override through chrome.debugger: the same commands as DevTools emulation.
// Подмена через chrome.debugger: те же команды, что у режима эмуляции в DevTools.
const API = "http://127.0.0.1:47800";

let wanted = new Set();      // tabs with the override on / вкладки, где подмена включена
let all = false;             // use it in every tab / включать во всех вкладках
let state = { on: false };
// English unless Russian was chosen; the choice is shared with the program. / Английский, если не выбран русский; выбор общий с программой.
let lang = "en";
const tr = (en, ru) => lang === "ru" ? ru : en;
async function setLang(code, tell) {
  lang = code === "ru" ? "ru" : "en";
  await chrome.storage.local.set({ lang });
  if (!tell) return;
  // The program may be closed: then the choice waits here. / Программа может быть закрыта: тогда выбор хранится здесь.
  const body = JSON.stringify({ id: lang });
  await fetch(`${API}/api/lang`, { method: "POST", headers: { "Content-Type": "application/json" }, body, signal: AbortSignal.timeout(2000) }).catch(() => {});
}
let rules = { sites: {}, others: "ask" }; // site -> "block", "fake" (current place) or a saved place id / сайт -> "block" | "fake" (текущее место) | id сохранённого места
let bySite = new Map();      // tab -> place id from a site rule / вкладка -> id места по правилу сайта
let failures = 0;
let timer = null;
const attached = new Map();  // tabId -> Map(sessionId -> type), "" is the tab itself / tabId -> Map(sessionId -> тип), "" — сама вкладка

const ready = Promise.all([
  chrome.storage.session.get({ wanted: [], all: false, bySite: [] }),
  chrome.storage.local.get({ rules, lang }),
]).then(async ([s, l]) => {
  wanted = new Set(s.wanted);
  bySite = new Map(s.bySite);
  all = s.all;
  rules = l.rules;
  lang = l.lang;
  // After a restart the old connections cannot be controlled: reopen them.
  // После перезапуска расширения старые подключения не управляются: открываем заново.
  for (const tabId of [...wanted, ...bySite.keys()]) await chrome.debugger.detach({ tabId }).catch(() => {});
  await poll();
  await applyRules();
});

const save = () => chrome.storage.session.set({ wanted: [...wanted], bySite: [...bySite], all });

// ---------- place of a tab / какое место у вкладки ----------
const placeById = id => {
  if (!state.on) return null;
  const p = id === "main" ? state.main : state.places?.[id];
  return p?.fix ? p : null;
};
const placeOf = tabId => placeById(bySite.get(tabId) ?? "main");

// ---------- who sees the location / кто видит местоположение ----------
const ruleFor = url => {
  let host;
  try { host = new URL(url).hostname; } catch { return; }
  // A rule for example.com covers subdomains; the more exact rule wins.
  // Правило для example.com действует и на поддомены; точнее — главнее.
  for (let h = host; h; h = h.includes(".") ? h.slice(h.indexOf(".") + 1) : "") if (Object.hasOwn(rules.sites, h)) return rules.sites[h];
};
const pattern = host => /^[\d.]+$|^localhost$/.test(host) ? `*://${host}/*` : `*://*.${host}/*`;

async function applyRules() {
  const location = chrome.contentSettings.location;
  await location.clear({});
  if (rules.others === "block") await location.set({ primaryPattern: "<all_urls>", setting: "block" });
  for (const [host, mode] of Object.entries(rules.sites)) {
    // Without an active override the site would get real coordinates, so access is closed.
    // Без активной подмены сайт получил бы настоящие координаты, поэтому доступ закрыт.
    const setting = mode !== "block" && placeById(mode === "fake" ? "main" : mode) ? "allow" : "block";
    await location.set({ primaryPattern: pattern(host), setting });
  }
}

function setRules({ sites, others }) {
  const clean = {};
  for (const [host, mode] of Object.entries(sites ?? {})) {
    if (!/^[a-z0-9.-]+$/.test(host) || !/^(fake|block|p\d+)$/.test(mode)) throw new Error(tr(`bad rule: ${host}`, `неверное правило: ${host}`));
    clean[host] = mode;
  }
  rules = { sites: clean, others: others === "block" ? "block" : "ask" };
  return chrome.storage.local.set({ rules }).then(applyRules);
}

// Attach before the site is requested, so it never sees the real data.
// Подключаемся до запроса к сайту, чтобы он не успел увидеть настоящие данные.
async function navigated({ tabId, frameId, url }) {
  if (frameId !== 0) return;
  await ready;
  const mode = ruleFor(url);
  if (mode && mode !== "block") {
    const before = placeOf(tabId);
    bySite.set(tabId, mode === "fake" ? "main" : mode);
    save();
    const place = placeOf(tabId);
    if (!place) return release(tabId);
    if (!await attach(tabId) || before === place) return;
    applyTab(tabId, true);
  } else if (bySite.delete(tabId)) {
    save();
    if ((all || wanted.has(tabId)) && placeOf(tabId)) applyTab(tabId, true);
    else await release(tabId);
  }
}
chrome.webNavigation.onBeforeNavigate.addListener(navigated);
chrome.webNavigation.onCommitted.addListener(navigated); // the address differs after a redirect / после перенаправления адрес другой
chrome.runtime.onStartup.addListener(() => ready);       // put the rules in order when the browser starts / при старте браузера привести правила в порядок

function send(tabId, sessionId, method, params = {}) {
  const target = sessionId ? { tabId, sessionId } : { tabId };
  // Workers lack some commands, and Chrome rejects a repeat in the same process: not an error.
  // Воркеры поддерживают не все команды, а повтор в том же процессе Chrome отклоняет: это не ошибка.
  return chrome.debugger.sendCommand(target, method, params).catch(() => null);
}

function applyRegion(tabId, sessionId) {
  const place = placeOf(tabId);
  if (!place) return;
  const { timezone, languages } = place.profile;
  return Promise.all([
    send(tabId, sessionId, "Emulation.setTimezoneOverride", { timezoneId: timezone }),
    send(tabId, sessionId, "Emulation.setLocaleOverride", { locale: languages[0] }),
    // An empty userAgent keeps the real one, only the languages change.
    // Пустой userAgent оставляет настоящий, меняется только список языков.
    send(tabId, sessionId, "Emulation.setUserAgentOverride", { userAgent: "", acceptLanguage: languages.join(",") }),
  ]);
}

function applyPosition(tabId, sessionId, type) {
  if (type !== "page" && type !== "iframe") return;
  const place = placeOf(tabId);
  if (!place) return;
  const { point, accuracy, heading, speed_ms } = place.fix;
  const p = { latitude: point.lat, longitude: point.lon, accuracy: Math.max(accuracy, 1) };
  if (heading !== null) Object.assign(p, { heading, speed: speed_ms });
  return send(tabId, sessionId, "Emulation.setGeolocationOverride", p);
}

async function setup(tabId, sessionId, type) {
  await Promise.all([
    send(tabId, sessionId, "Target.setAutoAttach", { autoAttach: true, waitForDebuggerOnStart: true, flatten: true }),
    applyRegion(tabId, sessionId),
    applyPosition(tabId, sessionId, type),
  ]);
}

function applyTab(tabId, region) {
  for (const [id, type] of attached.get(tabId) ?? []) {
    if (region) applyRegion(tabId, id);
    applyPosition(tabId, id, type);
  }
}

async function attach(tabId) {
  if (attached.has(tabId) || !placeOf(tabId)) return attached.has(tabId);
  attached.set(tabId, new Map([["", "page"]]));
  try {
    await chrome.debugger.attach({ tabId }, "1.3");
  } catch (e) {
    attached.delete(tabId); // a chrome:// page, or the tab is already closed / служебная страница chrome:// или вкладка уже закрыта
    return false;
  }
  await setup(tabId, "", "page");
  badge();
  return true;
}

async function release(tabId) {
  attached.delete(tabId);
  await chrome.debugger.detach({ tabId }).catch(() => {}); // detaching clears every override / отключение снимает все подмены
  badge();
}

async function releaseAll() {
  await Promise.all([...attached.keys()].map(release));
}

function badge() {
  chrome.action.setBadgeBackgroundColor({ color: "#c96a00" });
  for (const tabId of attached.keys()) chrome.action.setBadgeText({ tabId, text: "GEO" }).catch(() => {});
}

async function syncTabs() {
  if (!state.on) return;
  const ids = all ? (await chrome.tabs.query({})).map(t => t.id) : [...wanted, ...bySite.keys()];
  await Promise.all(ids.map(attach));
}

// Places available now: site permissions depend on this.
// Какие места сейчас доступны: от этого зависят разрешения сайтов.
const available = s => !s.on ? "" : [s.main ? "main" : "", ...Object.entries(s.places ?? {}).filter(([, p]) => p.fix).map(([id]) => id)].join();

async function poll() {
  clearTimeout(timer);
  const old = state;
  try {
    const r = await fetch(`${API}/api/state`, { signal: AbortSignal.timeout(2000) });
    state = await r.json();
    if (state.lang && state.lang !== lang) await setLang(state.lang);
    failures = 0;
  } catch {
    // The program was closed: return to the real data in a few seconds.
    // Программа закрыта: через несколько секунд возвращаем настоящие данные.
    if (++failures >= 3) state = { on: false };
  }
  if (available(old) !== available(state)) await applyRules();
  if (failures >= 3) {
    wanted.clear();
    all = false;
    await save();
  }
  const revs = p => p && p.rev;
  for (const tabId of [...attached.keys()]) {
    const place = placeOf(tabId);
    if (!place) { await release(tabId); continue; }
    const id = bySite.get(tabId) ?? "main";
    applyTab(tabId, revs(id === "main" ? old.main : old.places?.[id]) !== place.rev);
  }
  await syncTabs();
  clearTimeout(timer);
  await chrome.storage.session.set({ alive: Date.now() }); // an API call keeps Chrome from suspending the extension / вызов API не даёт Chrome усыпить расширение
  if (state.on || wanted.size || all) timer = setTimeout(poll, 1000);
}

chrome.debugger.onEvent.addListener((source, method, params) => {
  const sessions = attached.get(source.tabId);
  if (!sessions) return;
  if (method === "Target.attachedToTarget") {
    const { sessionId, targetInfo } = params;
    sessions.set(sessionId, targetInfo.type);
    // Do not await: a paused worker answers only once it runs, and command order is kept.
    // Не ждём ответов: приостановленный воркер ответит только после запуска, а порядок команд сохраняется.
    setup(source.tabId, sessionId, targetInfo.type);
    send(source.tabId, sessionId, "Runtime.runIfWaitingForDebugger");
  } else if (method === "Target.detachedFromTarget") {
    sessions.delete(params.sessionId);
    reapply();
  }
});

// Time zone and locale are per process: closing one tab may have cleared them for its neighbour.
// Пояс и локаль общие на процесс: закрытие одной вкладки могло снять их у соседней.
function reapply() {
  for (const [tabId, sessions] of attached) for (const id of sessions.keys()) applyRegion(tabId, id);
}

chrome.debugger.onDetach.addListener(({ tabId }, reason) => {
  attached.delete(tabId);
  chrome.action.setBadgeText({ tabId, text: "" }).catch(() => {});
  if (reason === "canceled_by_user") { // "Cancel" was pressed on the debugging bar / нажали «Отмена» на жёлтой полосе
    // Reload sites with a rule so that they do not get real coordinates.
    // Для сайтов с правилом «подменять» закрываем доступ, иначе ушли бы настоящие координаты.
    for (const id of bySite.keys()) chrome.tabs.reload(id).catch(() => {});
    wanted.clear();
    all = false;
    save();
    releaseAll();
  }
  reapply();
});

chrome.tabs.onRemoved.addListener(async tabId => {
  await ready;
  attached.delete(tabId);
  if (wanted.delete(tabId) | bySite.delete(tabId)) save();
});

chrome.tabs.onCreated.addListener(async tab => {
  await ready;
  if (!all && !wanted.has(tab.openerTabId)) return;
  // A tab opened from a test tab is a test tab too. / Вкладка, открытая из тестовой, тоже тестовая.
  if (!all) { wanted.add(tab.id); save(); }
  attach(tab.id);
});

const status = async tabId => ({
  version: chrome.runtime.getManifest().version,
  lang: tr("en", "ru"), all, rules, count: attached.size, active: !!placeOf(tabId), on: attached.has(tabId),
  label: placeOf(tabId)?.profile.label, timezone: placeOf(tabId)?.profile.timezone,
});

async function openTest(url) {
  const u = new URL(url);
  if (!/^https?:$/.test(u.protocol)) throw new Error(tr("an http or https address is needed", "нужен адрес http или https"));
  await poll();
  if (!placeById("main")) throw new Error(tr("apply a place first", "сначала примените место"));
  // Blank tab and override first, then the site: even the first request has the right language.
  // Сначала пустая вкладка и подмена, потом сайт: первый же запрос уходит с нужным языком.
  const tab = await chrome.tabs.create({ url: "about:blank" });
  wanted.add(tab.id);
  await save();
  if (!await attach(tab.id)) throw new Error(tr("could not attach to the tab", "не удалось подключиться к вкладке"));
  await chrome.tabs.update(tab.id, { url: u.href });
  poll(); // starts updating the point every second / запускает ежесекундное обновление точки
}

const actions = {
  lang: m => setLang(m.code, true),
  status: m => status(m.tabId),
  refresh: poll,
  rules: m => setRules(m.rules),
  open: m => openTest(m.url),
  scope: async m => {
    all = !!m.all;
    await save();
    if (!all) await Promise.all([...attached.keys()].filter(id => !wanted.has(id) && !bySite.has(id)).map(release));
    await poll();
  },
  toggle: async m => {
    if (m.on) wanted.add(m.tabId); else { wanted.delete(m.tabId); bySite.delete(m.tabId); await release(m.tabId); }
    await save();
    await poll();
    if (m.on && !attached.has(m.tabId)) {
      wanted.delete(m.tabId);
      await save();
      throw new Error(placeOf(m.tabId) ? tr("this page cannot be overridden", "на этой странице подмена невозможна") : tr("apply a place in the panel first", "сначала примените место в панели"));
    }
    await chrome.tabs.reload(m.tabId);
  },
};

chrome.runtime.onMessage.addListener((m, sender, reply) => {
  if (sender.id !== chrome.runtime.id || !Object.hasOwn(actions, m?.type)) return;
  ready.then(() => actions[m.type](m))
    .then(async r => reply(r ?? await status(m.tabId)))
    .catch(e => reply({ error: e.message }));
  return true;
});

chrome.runtime.onInstalled.addListener(async () => {
  // An open panel notices the extension only after a reload.
  // Открытая панель узнаёт о расширении только после перезагрузки.
  for (const t of await chrome.tabs.query({ url: `${API}/*` })) chrome.tabs.reload(t.id);
});

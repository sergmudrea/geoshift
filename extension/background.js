// Подмена через chrome.debugger: те же команды, что у режима эмуляции в DevTools.
const API = "http://127.0.0.1:47800";

let wanted = new Set();      // вкладки, где подмена включена
let all = false;             // включать во всех вкладках
let state = { on: false };
let rules = { sites: {}, others: "ask" }; // сайт -> "block" | "fake" (текущее место) | id сохранённого места
let bySite = new Map();      // вкладка -> id места по правилу сайта
let failures = 0;
let timer = null;
const attached = new Map();  // tabId -> Map(sessionId -> тип), "" — сама вкладка

const ready = Promise.all([
  chrome.storage.session.get({ wanted: [], all: false, bySite: [] }),
  chrome.storage.local.get({ rules }),
]).then(async ([s, l]) => {
  wanted = new Set(s.wanted);
  bySite = new Map(s.bySite);
  all = s.all;
  rules = l.rules;
  // После перезапуска расширения старые подключения не управляются: открываем заново.
  for (const tabId of [...wanted, ...bySite.keys()]) await chrome.debugger.detach({ tabId }).catch(() => {});
  await poll();
  await applyRules();
});

const save = () => chrome.storage.session.set({ wanted: [...wanted], bySite: [...bySite], all });

// ---------- какое место у вкладки ----------
const placeById = id => {
  if (!state.on) return null;
  const p = id === "main" ? state.main : state.places?.[id];
  return p?.fix ? p : null;
};
const placeOf = tabId => placeById(bySite.get(tabId) ?? "main");

// ---------- кто видит местоположение ----------
const ruleFor = url => {
  let host;
  try { host = new URL(url).hostname; } catch { return; }
  // Правило для example.com действует и на поддомены; точнее — главнее.
  for (let h = host; h; h = h.includes(".") ? h.slice(h.indexOf(".") + 1) : "") if (Object.hasOwn(rules.sites, h)) return rules.sites[h];
};
const pattern = host => /^[\d.]+$|^localhost$/.test(host) ? `*://${host}/*` : `*://*.${host}/*`;

async function applyRules() {
  const location = chrome.contentSettings.location;
  await location.clear({});
  if (rules.others === "block") await location.set({ primaryPattern: "<all_urls>", setting: "block" });
  for (const [host, mode] of Object.entries(rules.sites)) {
    // Без активной подмены сайт получил бы настоящие координаты, поэтому доступ закрыт.
    const setting = mode !== "block" && placeById(mode === "fake" ? "main" : mode) ? "allow" : "block";
    await location.set({ primaryPattern: pattern(host), setting });
  }
}

function setRules({ sites, others }) {
  const clean = {};
  for (const [host, mode] of Object.entries(sites ?? {})) {
    if (!/^[a-z0-9.-]+$/.test(host) || !/^(fake|block|p\d+)$/.test(mode)) throw new Error(`неверное правило: ${host}`);
    clean[host] = mode;
  }
  rules = { sites: clean, others: others === "block" ? "block" : "ask" };
  return chrome.storage.local.set({ rules }).then(applyRules);
}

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
chrome.webNavigation.onCommitted.addListener(navigated); // после перенаправления адрес другой
chrome.runtime.onStartup.addListener(() => ready);       // при старте браузера привести правила в порядок

function send(tabId, sessionId, method, params = {}) {
  const target = sessionId ? { tabId, sessionId } : { tabId };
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
    attached.delete(tabId); // служебная страница chrome:// или вкладка уже закрыта
    return false;
  }
  await setup(tabId, "", "page");
  badge();
  return true;
}

async function release(tabId) {
  attached.delete(tabId);
  await chrome.debugger.detach({ tabId }).catch(() => {}); // отключение снимает все подмены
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

// Какие места сейчас доступны: от этого зависят разрешения сайтов.
const available = s => !s.on ? "" : [s.main ? "main" : "", ...Object.entries(s.places ?? {}).filter(([, p]) => p.fix).map(([id]) => id)].join();

async function poll() {
  clearTimeout(timer);
  const old = state;
  try {
    const r = await fetch(`${API}/api/state`, { signal: AbortSignal.timeout(2000) });
    state = await r.json();
    failures = 0;
  } catch {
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
  await chrome.storage.session.set({ alive: Date.now() }); // вызов API не даёт Chrome усыпить расширение
  if (state.on || wanted.size || all) timer = setTimeout(poll, 1000);
}

chrome.debugger.onEvent.addListener((source, method, params) => {
  const sessions = attached.get(source.tabId);
  if (!sessions) return;
  if (method === "Target.attachedToTarget") {
    const { sessionId, targetInfo } = params;
    sessions.set(sessionId, targetInfo.type);
    // Не ждём ответов: приостановленный воркер ответит только после запуска, а порядок команд сохраняется.
    setup(source.tabId, sessionId, targetInfo.type);
    send(source.tabId, sessionId, "Runtime.runIfWaitingForDebugger");
  } else if (method === "Target.detachedFromTarget") {
    sessions.delete(params.sessionId);
    reapply();
  }
});

// Пояс и локаль общие на процесс: закрытие одной вкладки могло снять их у соседней.
function reapply() {
  for (const [tabId, sessions] of attached) for (const id of sessions.keys()) applyRegion(tabId, id);
}

chrome.debugger.onDetach.addListener(({ tabId }, reason) => {
  attached.delete(tabId);
  chrome.action.setBadgeText({ tabId, text: "" }).catch(() => {});
  if (reason === "canceled_by_user") { // нажали «Отмена» на жёлтой полосе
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
  // Вкладка, открытая из тестовой, тоже тестовая.
  if (!all) { wanted.add(tab.id); save(); }
  attach(tab.id);
});

const status = async tabId => ({
  version: chrome.runtime.getManifest().version,
  all, rules, count: attached.size, active: !!placeOf(tabId), on: attached.has(tabId),
  label: placeOf(tabId)?.profile.label, timezone: placeOf(tabId)?.profile.timezone,
});

async function openTest(url) {
  const u = new URL(url);
  if (!/^https?:$/.test(u.protocol)) throw new Error("нужен адрес http или https");
  await poll();
  if (!placeById("main")) throw new Error("сначала примените место");
  // Сначала пустая вкладка и подмена, потом сайт: первый же запрос уходит с нужным языком.
  const tab = await chrome.tabs.create({ url: "about:blank" });
  wanted.add(tab.id);
  await save();
  if (!await attach(tab.id)) throw new Error("не удалось подключиться к вкладке");
  await chrome.tabs.update(tab.id, { url: u.href });
  poll(); // запускает ежесекундное обновление точки
}

const actions = {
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
      throw new Error(placeOf(m.tabId) ? "на этой странице подмена невозможна" : "сначала примените место в панели");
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
  // Открытая панель узнаёт о расширении только после перезагрузки.
  for (const t of await chrome.tabs.query({ url: `${API}/*` })) chrome.tabs.reload(t.id);
});

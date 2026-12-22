const $ = id => document.getElementById(id);
const tab = chrome.tabs.query({ active: true, currentWindow: true }).then(t => t[0].id);

async function call(message) {
  const r = await chrome.runtime.sendMessage({ ...message, tabId: await tab });
  $("error").textContent = r.error ?? "";
  return r;
}

async function show() {
  const s = await call({ type: "refresh" }).then(() => call({ type: "status" }));
  const tr = (en, ru) => s.lang === "ru" ? ru : en;
  document.documentElement.lang = s.lang;
  $("onText").textContent = tr("Override in this tab", "Подмена в этой вкладке");
  $("panel").textContent = tr("Open the panel", "Открыть панель");
  $("place").textContent = s.active ? `${s.label} (${s.timezone})` : tr("No place set. Start geoshift.exe and apply a place in the panel.", "Место не задано. Запустите geoshift.exe и примените место в панели.");
  $("on").checked = s.on;
  $("on").disabled = !s.active || s.all;
}

$("on").onchange = async e => {
  const r = await call({ type: "toggle", on: e.target.checked });
  if (r.error) e.target.checked = false;
};
show();

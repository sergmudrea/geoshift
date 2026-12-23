const $ = id => document.getElementById(id);
async function show(message) {
  const { lang } = await chrome.runtime.sendMessage(message);
  const tr = (en, ru) => lang === "ru" ? ru : en;
  document.documentElement.lang = lang;
  document.querySelector(`[value=${lang}]`).checked = true;
  $("about").textContent = tr("Sets location, time zone and language in the tabs you choose. The place is set in the Geoshift panel.",
    "Задаёт место, часовой пояс и язык в выбранных вкладках. Само место задаётся в панели Geoshift.");
  $("access").textContent = tr("Why the permissions are wide: the browser lets an extension change location and time zone only through its debugger. Geoshift does not read pages and sends nothing to the internet; it talks only to the program on this computer.",
    "Почему разрешения такие широкие: менять место и пояс браузер позволяет расширению только через отладчик. Geoshift не читает страницы и ничего не отправляет в интернет, он связан только с программой на этом компьютере.");
  $("panel").textContent = tr("Open the panel", "Открыть панель");
}
for (const i of document.querySelectorAll("[name=lang]")) i.onchange = () => show({ type: "lang", code: i.value });
show({ type: "status" });

// Мост между панелью (http://127.0.0.1:47800) и расширением.
if (window === top && location.pathname === "/") {
  addEventListener("message", async e => {
    if (e.source !== window || e.origin !== location.origin || e.data?.to !== "geoshift-extension") return;
    let answer;
    try {
      answer = await chrome.runtime.sendMessage(e.data.message);
    } catch {
      answer = { error: "расширение обновилось, перезагрузите панель" };
    }
    postMessage({ to: "geoshift-panel", id: e.data.id, answer }, location.origin);
  });
}

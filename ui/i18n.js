// The page is written in English; Russian text is substituted before the panel starts.
// Страница написана по-английски; русский текст подставляется до запуска панели.
const RU = {
  "These programs see the real place. Windows cannot give each its own, so access is only allowed or blocked here.": "Эти программы видят настоящее место. Windows не умеет давать каждой своё, поэтому здесь доступ только разрешается или запрещается.",
  "While the override is off, sites with an assigned place are blocked: they never get real coordinates.": "Когда подмена выключена, сайтам с назначенным местом доступ закрыт: настоящие координаты они не получат.",
  "Each program gets its own port and place. In the program, choose a GPS receiver (NMEA) on that port.": "Каждой программе свой порт и своё место. В самой программе выберите GPS-приёмник (NMEA) на этом порту.",
  "A saved place can be assigned to a site or program below.": "Сохранённое место можно назначить отдельному сайту или программе ниже.",
  "Your IP address does not change: by it, a site sees your real country.": "IP-адрес не меняется: по нему сайт видит вашу настоящую страну.",
  "This browser cannot use the extension. Open the panel in one of these:": "Подмена работает только в Chrome и Edge. Откройте панель там:",
  "Location on this computer (needs administrator rights)": "Геолокация на компьютере (нужны права администратора)",
  "Classic programs too (Chrome, Edge and others)": "Классические программы тоже (Chrome, Edge и другие)",
  "You do this once. The panel refreshes by itself.": "Это нужно один раз. Панель обновится сама.",
  "Classic programs that asked for it": "Какие классические программы запрашивали",
  "Apps may access location": "Приложения могут узнавать расположение",
  "Load unpacked": "Загрузить распакованное расширение",
  "Turn on \"Developer mode\".": "Включите «Режим разработчика».",
  "Who sees my location": "Кто видит моё местоположение",
  "Programs with GPS support": "Программы с поддержкой GPS",
  "Open Windows settings": "Открыть настройки Windows",
  "In every browser tab": "Во всех вкладках браузера",
  "Save the address from the form": "Сохранить адрес из формы",
  "Browser settings apply": "Как настроено в браузере",
  "Connect the extension": "Подключите расширение",
  "Sites in this browser": "Сайты в этом браузере",
  "Time zone and language": "Часовой пояс и язык",
  "Back to the address": "Вернуться к адресу",
  "Section start, %": "Начало участка, %",
  "Saved places": "Сохранённые места",
  "Check the override": "Проверить подмену",
  "COM or TCP port": "COM- или TCP-порт",
  "Windows programs": "Программы Windows",
  "Section end, %": "Конец участка, %",
  "Copy path": "Копировать путь",
  "Point on the map:": "Точка на карте:",
  "Apply place": "Применить место",
  "Other sites": "Остальные сайты",
  "Speed, km/h": "Скорость, км/ч",
  "from coordinates": "по координатам",
  "Site to test": "Сайт для теста",
  "What the site sees": "Что видит сайт",
  "COM5 or 10110": "COM5 или 10110",
  "Street section": "Участок улицы",
  "optional": "необязательно",
  "Repeat (seed)": "Повтор (seed)",
  "Berlin office": "Берлин, офис",
  "Where to use it": "Где включить",
  "Accuracy, m": "Точность, м",
  "Copy": "Копировать",
  "Coordinates": "Координаты",
  "Off": "Выключено",
  "Whole street": "Вся улица",
  "from country": "по стране",
  "Block": "Запретить",
  "Germany": "Германия",
  "random": "случайно",
  "Name": "Название",
  "Add": "Добавить",
  "Recent": "Недавние",
  "Open": "Открыть",
  "Country": "Страна",
  "Berlin": "Берлин",
  "Now": "Сейчас",
  "City": "Город",
  "Street": "Улица",
  "District": "Район",
  "Languages": "Языки",
  "Place": "Место",
  "Map": "Карта",
  "Time zone": "Пояс",
  "Site": "Сайт",
  "House": "Дом",
  "Open the page": "Откройте",
  "Press \"Load unpacked\" and choose the folder": "Нажмите «Загрузить распакованное расширение» и укажите папку",
  "Show the folder": "Показать папку",
  "Override location in these browsers": "Подменять место в этих браузерах",
  "Restart the browser after switching. One place for all sites, and only the coordinates change: time zone and language stay real.": "После переключения перезапустите браузер. Место одно на все сайты, меняются только координаты: пояс и язык остаются настоящими."
};
const isRu = document.documentElement.lang === "ru";
const tr = (en, ru) => isRu ? ru : en;
if (isRu) {
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) {
    const n = walk.currentNode, key = n.data.trim().replace(/\s+/g, " ");
    if (Object.hasOwn(RU, key)) n.data = n.data.replace(n.data.trim(), () => RU[key]);
  }
  for (const a of ["placeholder", "aria-label"]) for (const el of document.querySelectorAll(`[${a}]`)) {
    const key = el.getAttribute(a);
    if (Object.hasOwn(RU, key)) el.setAttribute(a, RU[key]);
  }
}

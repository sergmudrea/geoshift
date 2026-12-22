# Geoshift

[Русская версия ниже](#по-русски)

A location simulator for testing on Windows, written in Rust. Set a place by country, city, street and street section, or click the map. Time zone and language follow the place.

## Getting started

1. Unpack the archive and start `geoshift.exe`. The panel opens at `http://127.0.0.1:47800/`. Keep the program window open. The **Русский / English** link at the top switches the language.
2. Connect the extension once. Open your browser's extensions page (`chrome://extensions`, `edge://extensions` and so on), turn on developer mode, press **Load unpacked** and choose the **`extension`** folder next to `geoshift.exe`, not the program folder itself.
3. Set a place, press **Apply place**, then open a site to test.

## Browsers

| Browser | How | What changes |
|---|---|---|
| Chrome, Edge, Brave, Opera, Vivaldi, Yandex Browser and other Chromium browsers | extension | location, time zone and language, with a separate place per site |
| Firefox, LibreWolf, Waterfox, Floorp, Zen | switch in the panel, then restart the browser | location only, one place for all sites |
| Safari | not supported | Safari does not exist for current Windows. On a Mac, use the location setting of the iOS Simulator in Xcode |

In Chromium browsers the override works only in test tabs and on sites you list, other tabs see you as usual. While it is on, the browser shows a debugging bar; **Cancel** on that bar turns the override off.

For Firefox the panel writes two settings to `user.js`, pointing its location service at this program. Turning the switch off removes them; close Firefox first.

## Who sees what

| Who | Options |
|---|---|
| A site (Chromium) | current place, any saved place, or blocked |
| Other sites | browser settings, or blocked |
| A program with GPS support | its own place through its own COM or TCP port (NMEA) |
| A Windows app | allow or block access to the real location |
| The whole computer | location on or off (Windows asks for administrator confirmation) |

The switch at the top right turns everything off. Sites with an assigned place are then blocked and never get real coordinates.

## Limits

- **The IP address does not change.** A site still sees your real country by it. For a run with another IP, use a separate profile: `geoshift browser ... --proxy socks5://host:port`.
- **An ordinary Windows app cannot get its own place.** Windows gives all apps the same one, so access is only allowed or blocked.
- **Classic programs** are allowed or blocked all together.
- **The first request** to a site opened from a link or the address bar may carry your usual language. The panel's **Open** button avoids this.
- Device fingerprint, account history and IP reputation are not masked.
- Rules set by an organisation's administrator are shown, not bypassed.

## Command line

```powershell
.\geoshift.exe check --country Germany --city Berlin --street "Kurfürstendamm" --section middle
.\geoshift.exe batch scenarios.toml --url https://staging.example.com
.\geoshift.exe browser --country Germany --city Berlin --proxy socks5://127.0.0.1:1080 --url https://example.com
.\geoshift.exe nmea --lat 52.5 --lon 13.4 --tcp 127.0.0.1:10110
.\geoshift.exe gpx --country Germany --city Berlin --street "Kurfürstendamm" --speed 5 --out track.gpx
.\geoshift.exe system --lat 52.5 --lon 13.4 --set-timezone --timezone-only
```

`check` and `batch` return 0 when everything matches, 1 on a mismatch and 2 on a failure. If the window of `--set-timezone` was simply closed, `geoshift restore` brings the old time zone back. `GEOSHIFT_LANG=en` or `ru` sets the language.

## Building

```powershell
cargo build --release
cargo test
cargo test -- --ignored   # needs Chrome; briefly changes and restores a Windows location setting
```

Needs Rust 1.85 or later. `src/` is the program and local server, which listens only on `127.0.0.1` and rejects commands from other sites. `extension/` is the browser extension, `ui/` is the panel. Settings and cache are in `%LOCALAPPDATA%\geoshift`.

Address search uses the public Nominatim server, at most one request per second; set your own with `geoshift ui --geocoder https://...`. Address and map data © OpenStreetMap contributors, ODbL. The map uses Leaflet (`ui/leaflet-LICENSE`).

---

# По-русски

Симулятор местоположения для тестирования под Windows, написан на Rust. Место задаётся страной, городом, улицей и участком улицы или щелчком по карте. Под него подстраиваются часовой пояс и язык.

### Запуск

1. Запустите `geoshift.exe`. В браузере откроется панель `http://127.0.0.1:47800/`. Окно программы не закрывайте. Ссылка **Русский / English** вверху меняет язык.
2. Один раз подключите расширение. Откройте страницу расширений браузера (`chrome://extensions`, `edge://extensions` и так далее), включите режим разработчика, нажмите «Загрузить распакованное расширение» и выберите папку **`extension`** рядом с `geoshift.exe`, а не папку самой программы.
3. Задайте место, нажмите «Применить место», затем откройте сайт для теста.

### Браузеры

| Браузер | Как | Что меняется |
|---|---|---|
| Chrome, Edge, Brave, Opera, Vivaldi, Яндекс Браузер и другие на Chromium | расширение | место, пояс и язык, каждому сайту можно своё место |
| Firefox, LibreWolf, Waterfox, Floorp, Zen | переключатель в панели и перезапуск браузера | только место, одно на все сайты |
| Safari | не поддерживается | для современной Windows Safari не выпускается. На Mac есть настройка места в iOS Simulator из Xcode |

В браузерах на Chromium подмена работает только в тестовых вкладках и на сайтах из списка. Пока она включена, браузер показывает полосу об отладке, кнопка «Отмена» на ней выключает подмену.

Для Firefox панель пишет в `user.js` две настройки, которые направляют его службу геолокации в эту программу. Выключение переключателя их убирает, перед этим закройте Firefox.

### Что можно настроить

| Кому | Что |
|---|---|
| Отдельному сайту | текущее место, любое сохранённое или запрет |
| Остальным сайтам | как настроено в браузере или запрет |
| Отдельной программе с поддержкой GPS | своё место через свой COM- или TCP-порт (NMEA) |
| Приложению Windows | разрешить или запретить доступ к настоящему месту |
| Всему компьютеру | включить или выключить геолокацию (подтверждение администратора) |

Переключатель справа вверху выключает всю подмену сразу. Сайты с назначенным местом при этом теряют доступ к геолокации и не получают настоящих координат.

### Ограничения

- **IP-адрес не меняется.** По нему сайт видит настоящую страну. Для прогона с другим IP есть отдельный профиль: `geoshift browser ... --proxy socks5://host:port`.
- **Своё место обычному приложению Windows назначить нельзя.** Система даёт всем одно, поэтому приложению можно только разрешить или запретить доступ.
- **Классические программы** Windows разрешает или запрещает все сразу. Некоторые определяют место в обход этой настройки, например по IP.
- **Первый запрос к сайту,** открытому по ссылке или из адресной строки, может уйти с вашим обычным языком. Геолокация и пояс к загрузке страницы уже подменены, язык исправится после обновления. Кнопка «Открыть» в панели лишена этой проблемы.
- Отпечаток устройства, история аккаунта и репутация IP не маскируются, антифрод на них опирается.
- Если доступом управляет администратор организации, программа это показывает и не обходит.

### Командная строка

```powershell
.\geoshift.exe check --country Germany --city Berlin --street "Kurfürstendamm" --section middle
.\geoshift.exe batch scenarios.toml --url https://staging.example.com
.\geoshift.exe browser --country Germany --city Berlin --proxy socks5://127.0.0.1:1080 --url https://example.com
.\geoshift.exe nmea --lat 52.5 --lon 13.4 --tcp 127.0.0.1:10110
.\geoshift.exe gpx --country Germany --city Berlin --street "Kurfürstendamm" --speed 5 --out track.gpx
.\geoshift.exe system --lat 52.5 --lon 13.4 --set-timezone --timezone-only
```

Полный список параметров: `geoshift --help` и `geoshift <команда> --help`. `check` и `batch` возвращают код 0, если всё сошлось, 1 при расхождении, 2 при ошибке запуска. Если окно с `--set-timezone` закрыли крестиком, прежний пояс вернёт `geoshift restore`.

### Устройство

- `src/` — программа и локальный сервер. Он слушает только `127.0.0.1` и отклоняет команды с чужих сайтов.
- `extension/` — расширение Chrome и Edge на `chrome.debugger`, те же команды, что у эмуляции в DevTools.
- `ui/` — панель. Карта: Leaflet, лицензия в `ui/leaflet-LICENSE`.

Настройки и кеш лежат в `%LOCALAPPDATA%\geoshift`. Адреса ищет публичный Nominatim, не чаще раза в секунду. Свой сервер: `geoshift ui --geocoder https://...`.

### Сборка

```powershell
cargo build --release
cargo test
cargo test -- --ignored   # нужен Chrome; на миг меняет и возвращает настройку расположения Windows
```

Нужен Rust 1.85 или новее.

Адресные данные и карта © участники OpenStreetMap, лицензия ODbL.

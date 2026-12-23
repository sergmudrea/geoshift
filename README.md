# Geoshift

[Русская версия ниже](#по-русски)

A location simulator for testing on Windows, Linux, FreeBSD, macOS, Android and iOS. The desktop program is written in Rust. Set a place by country, city, street and street section, or click the map. Time zone and language follow the place.

**[Full guide: what every control does and why](docs/GUIDE.md)**, with pictures.

<img src="docs/img/overview-en.png" width="360" alt="The Geoshift panel">

## Systems

| System | What you get | File |
|---|---|---|
| Windows 10, 11 | panel, browsers, capsules, GPS feeds, access rules | `geoshift.exe` in the zip |
| Debian, Ubuntu | the same without Windows access rules, plus system location | `.deb` |
| Fedora | same | `.rpm` |
| Arch | same | `.pkg.tar.zst` |
| FreeBSD | panel, browsers, capsules, GPS feeds | `.pkg` |
| macOS 11+ | panel, browsers, capsules, iOS Simulator, connected iPhone | `Geoshift-…-macos.zip` |
| Android 8+ | an app that sets the location of the whole phone | `.apk` |
| iOS 16+ | an app with a built-in browser that has its own place | unsigned `.ipa` |

**Checked by hand** on a Windows 10 PC: a chosen place, a separate IP and capsules. Other systems are covered by automated tests; the virtual GPS driver has not been confirmed on an ordinary Windows 11 PC yet.

**Linux.** `sudo geoshift system --panel` gives the panel's current place to every program that asks GeoClue (2.7 or later); Ctrl+C restores the previous state. The extension is in `~/geoshift-extension`. For virtual GPS over a serial port, make a pair with `socat -d -d pty,raw,echo=0 pty,raw,echo=0` and enter one of the `/dev/pts/…` names. gpsd can read the TCP feed: `gpsd -N tcp://127.0.0.1:10110`.

**macOS.** The app is not notarized: the first time, open it from System Settings > Privacy & Security > Open Anyway. It runs without a window; use **Quit** in the panel to close it. macOS has no way to set the location of the whole Mac.

**Android.** Turn on Developer options, open **Select mock location app** and choose Geoshift. The place then applies to all apps, and works with the screen off. Android marks such a location as simulated, and apps can see that. The APK is signed with a test key.

**iOS.** Apple does not let an app change the location for other apps, so there are two ways:
- the Geoshift app opens sites in its own browser with the chosen place. Sign the `.ipa` with your Apple ID, for example through Xcode or Sideloadly;
- a computer can set the location of the **whole iPhone** through Apple's developer service. Turn on Developer Mode on the iPhone, connect it, run `pip install pymobiledevice3`, `pymobiledevice3 mounter auto-mount` and `sudo pymobiledevice3 remote tunneld`, then create a **Connected iPhone** capsule. iOS 17 or later.

## Getting started

1. Install or unpack Geoshift and start it. The panel opens at `http://127.0.0.1:47800/`. Keep the program window open. The interface is in English; **EN / RU** at the top switches the language.
2. Connect the extension once. Open your browser's extensions page (`chrome://extensions`, `edge://extensions` and so on), turn on developer mode, press **Load unpacked** and choose the **`extension`** folder: next to `geoshift.exe` on Windows, `geoshift-extension` in your home folder elsewhere. The panel shows the exact path.
3. On the **Place** tab find a city or click the map. On the card at the top press **In every tab**, then reload the page you are testing.
4. Check: **Sites** > **Check what sites see**.

Step-by-step instructions are in the [full guide](docs/GUIDE.md#quick-start).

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
| An app with a web or Android version | its own place in a capsule |
| Any program on Windows, macOS or Linux | its own IP address through a proxy or WireGuard |
| An installed Windows program | its own place while its window is active |
| An installed Linux program that asks GeoClue | its own place, several programs at once |
| An Android app | its own place while it is on the screen |
| All programs that ask Windows | the current place, through the virtual GPS driver |
| A Windows app | allow or block access to the real location |
| The whole computer | location on or off (Windows asks for administrator confirmation) |

The switch at the top right turns everything off. Sites with an assigned place are then blocked and never get real coordinates.

## Capsules: a separate place for each app

A capsule runs one app in isolation, and any number of capsules can run at once.

- **Web app.** Its own window without tabs, with a separate profile, sign-in, place, time zone, language and optional proxy. The site loses access to location as soon as Geoshift closes, so it never gets the real one. Needs a Chromium-based browser.
- **iOS Simulator** on a Mac and a **connected iPhone** each get their own place too.
- **Android app.** Each running Android Studio emulator gets its own place through the emulator's `geo fix` command. Install the app in the emulator. Time zone and language are set in the emulator itself.

The place can be changed while a capsule runs. A new language applies after the capsule is restarted.

## A separate IP for each program

Works like a VPN with split tunnelling, so ordinary installed programs need no changes. Windows, macOS and Linux.

1. Download [sing-box](https://github.com/SagerNet/sing-box/releases/latest) 1.14 or later and put it next to Geoshift, or install it from your package manager.
2. In the panel, enter the program file name (`Telegram.exe`) or full path and paste a proxy address (`socks5://`, `http://`, `https://`) or the text of a WireGuard file. You need your own server or a VPN subscription.
3. Press **Start routing** and confirm administrator rights.

If the proxy is down, the program loses its connection instead of going out with the real address. Three limits: an HTTP proxy carries no UDP, so UDP is refused; the system may look up site names over the normal connection; when routing is stopped, programs return to the real address. Passwords and keys are kept in `config.json` in the settings folder and never shown in the panel.

## Virtual GPS for all of Windows

The switch in the panel installs a small driver, and every program that asks Windows for the location gets the current place. It works on 64-bit Windows 11 (build 22000 or later). The driver runs in user mode and is based on Microsoft's GNSS sample (`driver/`, MS-PL).

Windows requires a trusted signature. The installer makes a certificate that exists only on your computer, signs the driver and deletes the private key, so nothing else can be signed with it. Turning the switch off removes the driver and the certificate; so does `driver\geoshift-gps.ps1 remove`. While the override is off, Windows may report the real location from Wi-Fi or IP.

## Limits

- **The IP address** changes only for programs and capsules that you give a proxy or WireGuard server.
- **Windows has one location at a time.** It can follow the active window, but programs in the background see the same place. For different places at the same moment, run web or Android versions in capsules.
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

Needs Rust 1.85 or later. `src/` is the program and local server, which listens only on `127.0.0.1` and rejects commands from other sites. `extension/` is the browser extension, `ui/` is the panel. `mobile/` holds the Android and iOS apps, `packaging/` the packages. Settings and cache are in `%LOCALAPPDATA%\geoshift`, `~/.local/share/geoshift` or `~/Library/Application Support/geoshift`.

Android: `gradle -p mobile/android assembleDebug`. iOS: `cd mobile/ios && xcodegen`, then open the project in Xcode.

Address search uses the public Nominatim server, at most one request per second; set your own with `geoshift ui --geocoder https://...`. Address and map data © OpenStreetMap contributors, ODbL. The map uses Leaflet (`ui/leaflet/leaflet-LICENSE`).

## License

[MIT](LICENSE). The virtual GPS driver in `driver/` is based on Microsoft's sample and stays under [MS-PL](driver/LICENSE).

---

# По-русски

Симулятор местоположения для тестирования в Windows, Linux, FreeBSD, macOS, Android и iOS. Настольная программа написана на Rust. Место задаётся страной, городом, улицей и участком улицы или щелчком по карте. Под него подстраиваются часовой пояс и язык.

**[Полное руководство: что делает каждый элемент и зачем](docs/GUIDE.ru.md)**, со снимками.

<img src="docs/img/overview-ru.png" width="360" alt="Панель Geoshift">

### Системы

| Система | Что есть | Файл |
|---|---|---|
| Windows 10, 11 | панель, браузеры, капсулы, GPS-потоки, правила доступа | `geoshift.exe` в архиве |
| Debian, Ubuntu | то же без правил доступа Windows, плюс системное место | `.deb` |
| Fedora | то же | `.rpm` |
| Arch | то же | `.pkg.tar.zst` |
| FreeBSD | панель, браузеры, капсулы, GPS-потоки | `.pkg` |
| macOS 11+ | панель, браузеры, капсулы, iOS Simulator, подключённый iPhone | `Geoshift-…-macos.zip` |
| Android 8+ | приложение, которое задаёт место всему телефону | `.apk` |
| iOS 16+ | приложение со своим браузером и своим местом в нём | неподписанный `.ipa` |

**Проверено вживую** на компьютере с Windows 10: своё место, свой IP и капсулы. Остальные системы проверяют автоматические тесты, драйвер виртуального GPS на обычном компьютере с Windows 11 ещё не проверен.

**Linux.** `sudo geoshift system --panel` передаёт текущее место из панели всем программам, которые спрашивают GeoClue (версия 2.7 и новее). Ctrl+C возвращает прежнее состояние. Расширение лежит в `~/geoshift-extension`. Для виртуального GPS через порт создайте пару `socat -d -d pty,raw,echo=0 pty,raw,echo=0` и укажите одно из имён `/dev/pts/…`. gpsd читает TCP-поток: `gpsd -N tcp://127.0.0.1:10110`.

**macOS.** Приложение не заверено Apple: в первый раз откройте его через «Системные настройки» → «Конфиденциальность и безопасность» → «Всё равно открыть». Оно работает без окна, закрывается кнопкой «Закрыть программу» в панели. Задать место всему Mac система не позволяет.

**Android.** Включите режим разработчика, откройте «Выбрать приложение для фиктивных местоположений» и укажите Geoshift. Место получат все приложения, в том числе при выключенном экране. Android помечает такое место как заданное, и приложения могут это узнать. APK подписан тестовым ключом.

**iOS.** Apple не даёт приложению менять место для других, поэтому есть два способа:
- приложение Geoshift открывает сайты в своём браузере с выбранным местом. Подпишите `.ipa` своим Apple ID, например через Xcode или Sideloadly;
- компьютер задаёт место **всему iPhone** через службу Apple для разработчиков. Включите на iPhone режим разработчика, подключите его, выполните `pip install pymobiledevice3`, `pymobiledevice3 mounter auto-mount` и `sudo pymobiledevice3 remote tunneld`, затем создайте капсулу «Подключённый iPhone». Нужна iOS 17 или новее.

### Запуск

1. Установите или распакуйте Geoshift и запустите. В браузере откроется панель `http://127.0.0.1:47800/`. Окно программы не закрывайте. Программа начинает на английском, русский включается ссылкой **EN / RU** вверху.
2. Один раз подключите расширение. Откройте страницу расширений браузера (`chrome://extensions`, `edge://extensions` и так далее), включите режим разработчика, нажмите «Загрузить распакованное расширение» и выберите папку **`extension`** — в Windows рядом с `geoshift.exe`, в остальных системах `geoshift-extension` в домашней папке. Точный путь показывает панель.
3. На вкладке «Место» найдите город или щёлкните по карте. На карточке вверху нажмите «Во всех вкладках» и обновите проверяемую страницу.
4. Проверьте: «Сайты» → «Проверить, что видят сайты».

Пошаговая инструкция — в [полном руководстве](docs/GUIDE.ru.md#быстрый-старт).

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
| Приложению с веб- или Android-версией | своё место в капсуле |
| Любой программе в Windows, macOS, Linux | свой IP-адрес через прокси или WireGuard |
| Установленной программе Windows | своё место, пока её окно активно |
| Установленной программе Linux, которая спрашивает GeoClue | своё место, несколько программ одновременно |
| Приложению Android | своё место, пока оно на экране |
| Всем программам, которые спрашивают место у Windows | текущее место через драйвер виртуального GPS |
| Приложению Windows | разрешить или запретить доступ к настоящему месту |
| Всему компьютеру | включить или выключить геолокацию (подтверждение администратора) |

Переключатель справа вверху выключает всю подмену сразу. Сайты с назначенным местом при этом теряют доступ к геолокации и не получают настоящих координат.

### Капсулы: своё место каждому приложению

Капсула запускает одно приложение отдельно от остальных, одновременно может работать сколько угодно капсул.

- **Веб-приложение.** Своё окно без вкладок с отдельным профилем, входом в аккаунт, местом, поясом, языком и при желании прокси. Как только Geoshift закрыт, сайт теряет доступ к геолокации и настоящего места не получает. Нужен браузер на Chromium.
- **iOS Simulator** на Mac и **подключённый iPhone** тоже получают своё место.
- **Android-приложение.** Каждый запущенный эмулятор Android Studio получает своё место штатной командой `geo fix`. Приложение ставится в эмулятор. Пояс и язык задаются в самом эмуляторе.

Место можно менять на ходу. Новый язык применится после перезапуска капсулы.

### Свой IP каждой программе

Работает как VPN с разделением трафика, менять сами программы не нужно. Windows, macOS и Linux.

1. Скачайте [sing-box](https://github.com/SagerNet/sing-box/releases/latest) 1.14 или новее и положите рядом с Geoshift либо поставьте из репозитория системы.
2. В панели укажите имя файла программы (`Telegram.exe`) или полный путь и вставьте адрес прокси (`socks5://`, `http://`, `https://`) или текст файла WireGuard. Нужен свой сервер или подписка на VPN.
3. Нажмите «Включить» и подтвердите права администратора.

Если прокси не отвечает, программа останется без связи, а не выйдет с настоящим адресом. Три ограничения: HTTP-прокси не передаёт UDP, поэтому UDP отклоняется; имена сайтов система может узнавать через обычное подключение; после выключения программы возвращаются к настоящему адресу. Пароли и ключи лежат в `config.json` в папке настроек и в панели не показываются.

### Виртуальный GPS для всей Windows

Переключатель в панели ставит небольшой драйвер, и текущее место получают все программы, которые спрашивают его у Windows. Работает в 64-разрядной Windows 11 (сборка 22000 и новее). Драйвер работает в пользовательском режиме и основан на образце GNSS от Microsoft (`driver/`, лицензия MS-PL).

Windows требует доверенную подпись. Установщик создаёт сертификат только для вашего компьютера, подписывает драйвер и удаляет закрытый ключ, так что подписать им что-то ещё нельзя. Выключение удаляет и драйвер, и сертификат; то же делает `driver\geoshift-gps.ps1 remove`. Когда подмена выключена, Windows может сообщать настоящее место по Wi-Fi или IP.

### Ограничения

- **IP-адрес** меняется только у программ и капсул, которым вы назначили прокси или сервер WireGuard.
- **У Windows в каждый момент одно место.** Оно может следовать за активным окном, но программы в фоне видят его же. Чтобы разные места действовали одновременно, запускайте веб- или Android-версии в капсулах.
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
- `ui/` — панель. Карта: Leaflet, лицензия в `ui/leaflet/leaflet-LICENSE`.

Настройки и кеш лежат в `%LOCALAPPDATA%\geoshift`. Адреса ищет публичный Nominatim, не чаще раза в секунду. Свой сервер: `geoshift ui --geocoder https://...`.

### Сборка

```powershell
cargo build --release
cargo test
cargo test -- --ignored   # нужен Chrome; на миг меняет и возвращает настройку расположения Windows
```

Нужен Rust 1.85 или новее.

Адресные данные и карта © участники OpenStreetMap, лицензия ODbL.

### Лицензия

[MIT](LICENSE). Драйвер виртуального GPS в `driver/` основан на образце Microsoft и остаётся под [MS-PL](driver/LICENSE).

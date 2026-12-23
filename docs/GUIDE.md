# Geoshift: the full guide

[По-русски](GUIDE.ru.md) · [Back to the README](../README.md)

What the program does, what every control is for, and where it stops working. The screenshots use sample data.

**Contents:** [Quick start](#quick-start) · [The panel at a glance](#the-panel-at-a-glance) · [What it is for](#what-it-is-for) · [How it works](#how-it-works) · [Which tool to choose](#which-tool-to-choose) · [Place](#place) · [Sites](#sites) · [Programs](#programs) · [IP address](#ip-address) · [Extension button](#extension-button) · [Phones](#phones) · [Command line](#command-line) · [Files and privacy](#files-and-privacy) · [What can still give you away](#what-can-still-give-you-away) · [If something is wrong](#if-something-is-wrong)

## Quick start

**1. Start it.** Unpack the archive, run `geoshift.exe` (on other systems, Geoshift from the menu). The panel opens in your default browser. Keep the program window open. The language is switched with **EN / RU** at the top.

**2. Choose a place.** On the **Place** tab type a city, street or coordinates and press **Find**, then pick a result. Or click the map and press **Be here**. The green card at the top now shows your place.

**3. Connect the extension, once.** The card says "Sites: the extension is not connected"; press **Connect** and follow the three steps:
   - open the extensions page (`chrome://extensions`, `edge://extensions`);
   - turn on **Developer mode**;
   - press **Load unpacked** and choose the `extension` folder that lies next to `geoshift.exe`.

**4. Turn the place on for sites.** Press **In every tab** on the card and reload the pages that are already open. Or open just one site from the **Sites** tab. Tabs in use have an orange **GEO** label on the extension's button.

**5. Check.** On the **Sites** tab press **Check what sites see**, or open any location test site. The coordinates must match your place to within the accuracy, 15 m by default.

**6. If needed:** programs outside the browser are set up on the **Programs** tab, and your country on the internet on the **IP address** tab.

To return to your real place, press **Turn off** on the card.

## The panel at a glance

<img src="img/overview-en.png" width="420" alt="Geoshift">

The card at the top is always visible and answers one question: who sees what right now.

| On the card | What it means |
|---|---|
| place, time zone, language | what is given out now |
| **Turn off / Turn on** | the override everywhere at once. Sites with an assigned place are blocked while it is off, so they do not get your real location. IP addresses have their own switch |
| ✓ | works |
| **!** and an orange button | not set up yet; the button does it or opens the right tab |
| **i** | for your information: the IP address is real |

Below are four tabs. Each has its own colour, and the same colour marks its line on the card.

| Tab | What it is for |
|---|---|
| **Place** (green) | where you are |
| **Sites** (blue) | which tabs and sites see it |
| **Programs** (purple) | programs outside the browser |
| **IP address** (orange) | your country on the internet |

At the very top: **EN / RU** switches the language of the panel, extension and messages, and the choice is remembered. **Quit** closes the program: capsules close, separate IPs stop, tabs return to real data. The driver and the Firefox setting stay; turn them off first if you no longer need them.

## What it is for

Geoshift lets you see a site or an app the way a person in another place sees it, without travelling. Typical uses:

- check that a shop shows the right currency, language, stores and delivery zones;
- check geofences: enter, leave, walk along the edge;
- repeat a bug that happens only "in Berlin" or "while moving";
- test maps, taxi and fitness apps with a moving point;
- keep your real location from sites and programs that do not need it.

## How it works

A program learns where you are from several independent sources. Geoshift has a separate tool for each, because no single switch covers them all.

| Source | Who uses it | What Geoshift does |
|---|---|---|
| Browser location service | sites | replaces the coordinates, through the extension, a capsule or the Firefox setting |
| Time zone and language | sites | replaces them together with the coordinates in Chromium browsers and capsules |
| System location | installed programs | Windows: virtual GPS driver. Linux: GeoClue. Android: mock location |
| GPS receiver on a port | navigation, marine, GIS and industrial software | sends the same messages as a real receiver (NMEA) |
| IP address | almost every site and program | sends the program's traffic through your proxy or WireGuard server |

The parts are:

| Part | What it does |
|---|---|
| `geoshift` program | finds addresses, moves the point, keeps settings, runs capsules and feeds |
| Panel, `http://127.0.0.1:47800/` | the page where you control everything. It is reachable only from your own computer |
| Browser extension | applies the place to tabs of your normal browser |
| Virtual GPS driver | answers when a program asks Windows for the location |
| sing-box (separate download) | sends chosen programs through chosen servers |

## Which tool to choose

| You need | Use |
|---|---|
| To test a site in your normal browser | the **Sites** tab |
| Different places for different sites | **Sites** > **Different places for different sites** |
| Two accounts of one service in two countries at once | **Programs** > **Several places at the same time**, two capsules |
| An installed Windows program with a false location | **Programs** > **Use this place in Windows programs** |
| A different place for each installed Windows program | **Programs** > **Own place for a program** |
| A different place for each Linux program, all at once | a **Linux program** capsule |
| A different place for each app on an Android phone | **The place follows the open app** in the Android app |
| An Android app with its own place | an Android emulator capsule |
| A whole Android phone in another place | the Geoshift app for Android |
| Software that reads a GPS receiver | **Programs** > **Programs that read a GPS receiver** |
| A program that must have a different IP | the **IP address** tab |
| Place and IP to agree | the tool for the place, plus a server in the same country |
| Automatic checks in CI | the `check` and `batch` commands |

## Place

<img src="img/place-en.png" width="420" alt="Place">

| Control | What it does | Why |
|---|---|---|
| **Where do you want to be?** and **Find** | looks up a city, street, address or a well-known place. Press the right result, and it applies at once | the fastest way. Coordinates such as `44.4361, 26.1027` work too |
| click on the map, **Be here** | puts you at that point | when there is no address |
| **Save the current place as** | keeps the place in use, with speed, accuracy and seed. Leave the name empty to use the suggested one | saved places can be given to separate sites, programs, capsules and ports, all at the same time |
| a saved place | one click moves you there; **×** deletes it | whatever used a deleted place gets no place, and program rules for it are deleted |
| **Recent** | the last six places in this browser | |

On the map the highlighted line is the street found, the orange dot is the point right now, and the circle is the accuracy. **Current place** in any list means "whatever is on the card now"; choose a saved place when it must not change.

### Exact address, movement, time zone

Opens at the bottom of the tab, for precise tests. Fill in the fields and press **Apply place**.

| Control | What it does | Why |
|---|---|---|
| **Country, City** | the smallest useful address. The point is found through OpenStreetMap | also sets time zone and language |
| **Street** | puts the point on the street line | needed for movement along a street |
| **District** | narrows the search | when a city has several streets of the same name |
| **House** | an exact address; the street section is then ignored | delivery and "nearest shop" checks |
| **Street section** | two sliders: from what percentage to what percentage of the street. The point is chosen at random inside the section | long streets cross several zones; you can test one part |
| **Speed, km/h** | the point walks along the street and turns back at its ends. 0 stands still. Works only when a street is set | 5 is walking, 15 cycling, 50 driving. Heading and speed are passed to the site too |
| **Accuracy, m** | the error a site sees and the radius of the natural drift. 0 turns drift off | a real receiver never stands perfectly still. Large values check how an app treats poor GPS |
| **Repeat (seed)** | a number that fixes every random choice | the same number and address give the same run, so a bug can be repeated. Empty means random |
| **Time zone** | overrides the zone found from the coordinates, for example `Asia/Tokyo` | to test a mismatch, such as a traveller whose clock is still at home |
| **Languages** | overrides the languages of the country, for example `en-US,de` | an English-speaking user in Germany |
| **Apply place** | finds the address and makes it the current place | nothing changes until you press it |

**What is given out now**, below the form, shows the address, coordinates, time zone, languages and seed. The coordinates change every second because of drift and movement. Note the seed if you find a bug.

## Sites

### Connecting the extension

Shown until the browser extension is connected, and again when it must be updated. It gives the address of the extensions page and the path of the `extension` folder; **Copy**, **Copy path** and **Show the folder** save typing. The browser names below it open the panel in another Chromium browser you have installed.

Without the extension, capsules, GPS feeds, virtual GPS and separate IPs still work. Only your normal Chromium browser is not affected.

### Turning the place on

<img src="img/sites-en.png" width="420" alt="Sites">

| Control | What it does | Why |
|---|---|---|
| **Use this place in every tab** | turns the place on for all tabs; reload pages that are already open | the simplest mode. While it is on, your bank and mail see the other place too |
| **Or open just one site** and **Open** | opens a site in a new tab with the place already on | the most exact test: even the first request has the right language. Other tabs see you as usual |
| **Check what sites see** | opens a page with the coordinates, time zone and language that a site gets | look here first if something seems wrong |

Tabs opened from such a tab see the place too.

### Different places for different sites

| Control | What it does | Why |
|---|---|---|
| **Site**, list, **Add** | a permanent rule: current place, a saved place or **Block** | the rule also covers subdomains; a more exact one wins. Different sites can have different places at once |
| **Other sites** | leaves your browser's settings, or blocks location for all sites without a rule | |
| **Remove** | deletes the rule | |

### Firefox, LibreWolf, Waterfox, Floorp, Zen

| Control | What it does | Why |
|---|---|---|
| **Override location in these browsers** | writes two settings to the browser profile so that it asks Geoshift for the location | restart the browser after switching |
| **Place** | one place for all sites | |

Only coordinates change here. Time zone and language stay real.

## Programs

<img src="img/programs-en.png" width="420" alt="Programs">

### Use this place in Windows programs

| Control | What it does | Why |
|---|---|---|
| **Use this place in Windows programs** | installs a small driver that acts as a GPS receiver | the only way here to reach ordinary installed programs. Turning it off removes the driver and its certificate |

Needs 64-bit Windows 11. By default the place is the same for all programs; the next section changes that. While the override is off, Windows may give out the real location. Details of the signature are in the [README](../README.md#virtual-gps-for-all-of-windows).

### Own place for a program

Each installed program gets its own place, and Windows switches to it when you switch windows. Needs virtual GPS turned on.

| Control | What it does | Why |
|---|---|---|
| **Program**, place list, **Add** | a rule: a file name (`maps.exe`) or a full path, and a place. Open programs are suggested | a full path wins over a name |
| list in the rule | changes the place at any time | |
| **active** | marks the rule in force now | shows that the program was recognised |
| **Remove** | deletes the rule. Deleting a saved place deletes its rules too | |

When a program that is not listed is in front, Windows gets the current place. Two limits follow from the way Windows works: it does not tell the driver which program asks. So **a program in the background sees the place of the active window**, and right after switching a program may briefly show the previous place. If the places must differ at the same moment, use capsules.

### Several places at the same time: capsules

A capsule is an app running apart from everything else, with its own storage. Its place can differ from all the others, and any number can run at once.

| Control | What it does | Why |
|---|---|---|
| **App name** | your label | |
| **Type** | **Web app**, **Android emulator**, **iOS Simulator**, **Connected iPhone** or, on Linux, **Linux program** | each runs differently, see below |
| **App address**, **Device** or **Command** | the site address, a device from the list, or the command that starts a Linux program; programs from your menu are suggested. Emulators and devices must already be running or connected | |
| **Place** | current or saved. It can be changed while the capsule runs | |
| **Proxy** | web apps only: all traffic of this capsule goes through it | place and IP then agree. A proxy with a password does not work here; use a separate IP for that |
| **Create capsule** | adds it to the list, does not start it | |
| **Start / Stop** | opens or closes it | sign-ins are kept between starts |
| **Delete** | removes the capsule **together with its sign-ins and data** | |

What each type changes:

| Type | Coordinates | Time zone and language | Needs |
|---|---|---|---|
| Web app | yes | yes | any Chromium browser |
| Android emulator | yes, for the whole emulator | set in the emulator | Android Studio (`adb`) |
| iOS Simulator | yes, for the whole simulator | set in the simulator | a Mac with Xcode |
| Connected iPhone | yes, for the whole phone | set on the phone | `pymobiledevice3`, Developer Mode, iOS 17 or later |
| Linux program | yes, if the program asks GeoClue | time zone only | the package `dbus-daemon` (`dbus` on Arch) |

**How a Linux program gets its own place.** Geoshift starts it with a private location service that answers in the same way as the system one. Several programs can be in several places at the same moment, and the place can change while they run. The status shows whether the program has asked for the location. Keep in mind:

- the program must be started from Geoshift; close its other windows first, or the new window joins the old process;
- other system services, such as the network manager, are not visible to it, and some programs then show themselves as offline;
- Flatpak and Snap programs ask for the location in another way and are not covered. Neither are programs that find you by IP or Wi-Fi themselves.

### Programs that read a GPS receiver

For software that asks which port the GPS receiver is on.

| Control | What it does | Why |
|---|---|---|
| **COM or TCP port** | where to send receiver messages. A number such as `10110` opens a port on your own computer; `COM5` writes to a serial port | for a COM port you need a pair of virtual ports: Geoshift writes to one, the program reads the other |
| **Place** | current or saved, separate for each port | several programs can have several places |
| status text | "waiting for a program" or "sending" | shows whether the program has found the port |

### Who may see the location in Windows

The same switches as in Windows Settings, gathered in one place. They allow or forbid; they do not set a place.

| Control | What it does | Why |
|---|---|---|
| **Location on this computer** | turns location off for the whole computer. Needs administrator rights | virtual GPS and the switches below need it on |
| **Apps may access location** | the general permission for your account | |
| **Classic programs too** | ordinary programs, all together. Windows does not separate them | |
| **Individual apps** | Microsoft Store apps one by one, with the time of last use | |
| **Classic programs that asked for it** | a list of who asked and when | find out who has been interested in your location |
| **Open Windows settings** | opens the system page | |

If an administrator manages these settings, the switches are locked and Geoshift does not bypass that.

## IP address

<img src="img/ip-en.png" width="420" alt="IP address">

Works like split tunnelling in a VPN. sing-box adds a virtual network card, sees which program opened a connection and sends it where the rule says. The programs themselves are not modified. Geoshift does not supply servers: you need your own proxy, a WireGuard server or a VPN subscription that gives you one of these.

| Control | What it does | Why |
|---|---|---|
| **Program** | a file name (`Telegram.exe`) or a full path | a name covers every copy, a path covers one exact file. Some apps consist of several programs: add each one that goes online |
| **Proxy address or WireGuard file text** | `socks5://`, `http://` or `https://` with an optional login, or the whole text of a WireGuard `.conf` file | encode special characters in a password: `@` is `%40`, `:` is `%3A` |
| **Add program** | adds a rule. One program has one rule, a new one replaces the old | |
| **Start routing / Stop routing** | starts or stops all rules. Asks for administrator rights each time | a virtual network card cannot be added without them. After changing the list, stop and start again |
| **Remove** | deletes the rule | |

Which kind of server to choose:

| Kind | Traffic | Notes |
|---|---|---|
| WireGuard | everything | best for calls and games |
| SOCKS5 | everything, if the server supports UDP | many cheap proxies carry only TCP; calls then fail |
| HTTP, HTTPS | TCP only | UDP is refused rather than sent with the real address |

If a server stops answering, its program loses the connection and does not fall back to your real address. When you stop routing or Geoshift closes, programs return to the real address within about half a minute.

This is checked automatically with real traffic on Windows and Linux: [routing test](../.github/workflows/routing.yml).

## Extension button

The extension's button in the browser toolbar shows the place of the open tab. **Override in this tab** switches only this tab and reloads it. **Open the panel** opens the control page. The orange **GEO** label marks tabs with the override on. The browser also shows its own debugging bar; **Cancel** on it turns the override off.

## Phones

**Android.** The app sets the place for the whole phone. Search for an address or tap the map, set speed and accuracy, then start. The notification has a **Stop** button. Choose Geoshift under **Select mock location app** in Developer options first. Apps can see that the location is simulated.

**The place follows the open app** (Android). Save places, choose an app and a place, press **Add app**. While that app is on the screen, the phone is at its place; otherwise at the main one. Android will ask you to give Geoshift usage access, which tells it which app is open; this stays on the phone. As on Windows, apps in the background see the place of the open one.

**iOS.** The app is a browser with its own place: choose a point, enter a site address, open it. Apple does not let one app change the location of others. To change it for a whole iPhone, use the **Connected iPhone** capsule.

## Command line

Everything but the panel, for scripts and CI. Each command has `--help`.

| Command | What it does | Example of use |
|---|---|---|
| `ui` | starts the panel, as does running without a command | `--no-open` does not open the browser |
| `browser` | a separate browser window with a place, without the panel | one test run |
| `check` | opens a test page and compares coordinates, time zone and language in the page, frames and workers with what was asked | exit code 0 if all match, 1 if not, 2 on failure. `--ip` also compares the country by IP |
| `batch` | runs `check` for every place in a file; with `--url` saves screenshots of your site | "how our home page looks in twelve countries" |
| `nmea` | a GPS feed to a port without the panel | long tests of navigation software |
| `gpx` | writes a route to a file | load it into an emulator or another tool |
| `system` | sets the system location on Linux, and the system time zone on Windows and Linux, until Ctrl+C | programs that take time from the system |
| `restore` | returns the time zone if the `system` window was simply closed | |
| `resolve` | prints what an address was resolved to | find out why the wrong street was chosen |

## Files and privacy

- Settings are in `%LOCALAPPDATA%\geoshift`, `~/.local/share/geoshift` or `~/Library/Application Support/geoshift`. The file `config.json` there holds proxy passwords and WireGuard keys as plain text. Do not share it.
- The program sends no statistics. It contacts OpenStreetMap to search for addresses and draw the map, `ipinfo.io` only with `--ip`, and the proxies you enter.
- The panel accepts commands only from its own page, not from other sites or computers.

## What can still give you away

Geoshift is a testing tool and does not promise invisibility.

- **IP address**, if you have not set a proxy. For most sites this is the main sign of your country.
- **Signs of a data centre or a known VPN** in the proxy's address.
- **Account history**, payment card, phone number, delivery address.
- **Device fingerprint**: screen, fonts, graphics card. It is not changed.
- **The debugging bar's mechanism** is not hidden, and Android marks the location as simulated.
- **Name lookups** may go over the normal connection even with a separate IP.

## If something is wrong

| What you see | What to do |
|---|---|
| A site still shows your real coordinates | the override is not on in this tab. Press **In every tab** on the card and reload the page. The extension icon must show **GEO** |
| A site still shows your country | it probably goes by IP. Set a proxy or WireGuard server in that country |
| The language is wrong on the first visit | reload the page, or open sites with **Open** |
| "Manifest file is missing" | choose the `extension` folder itself, not the archive or the folder above it |
| The extension stopped after an update | press ⟳ on its card and load the folder from the new archive |
| "sing-box is not installed" | put `sing-box.exe` next to `geoshift.exe`, reload the panel |
| "sing-box 1.14 or later is needed" | download the current version |
| A program has no connection while routing is on | its proxy is down or the password is wrong. This is deliberate: the real address is not used |
| A program still has the real IP | look at its exact file name in Task Manager; restart routing after changing the list |
| Windows still gives the real location | check that the place is on (the card is green), **Use this place in Windows programs** is turned on, and location is allowed in **Who may see the location in Windows** |
| No Android emulator in the list | start it in Android Studio first |

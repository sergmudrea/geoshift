"""Real traffic through the real sing-box. Run as administrator on a disposable machine: it changes network routes.
Настоящий трафик через настоящий sing-box. Запускать от администратора на временной машине: меняются маршруты сети.

    python run.py <folder with geoshift, sing-box and probe>
"""
import json, os, re, shutil, socket, subprocess, sys, threading, time, urllib.request
from pathlib import Path

DIR = Path(sys.argv[1]).resolve()
EXE = ".exe" if os.name == "nt" else ""
PANEL, SITE = "http://127.0.0.1:47800", "api.ipify.org"
failed = []
LOGS = [Path(p) / "geoshift/route/log" for p in (os.environ.get("LOCALAPPDATA", ""), Path.home() / ".local/share", Path.home() / "Library/Application Support")]


class Proxy:
    """SOCKS5 with a password and HTTP CONNECT. Answers port 80 itself, so its answer cannot be mistaken for a direct one."""

    def __init__(self, name):
        self.name, self.open = name, []
        self.server = socket.create_server(("127.0.0.1", 0))
        self.port = self.server.getsockname()[1]
        threading.Thread(target=self.accept, daemon=True).start()

    def accept(self):
        while True:
            try:
                c, _ = self.server.accept()
            except OSError:
                return
            self.open.append(c)
            threading.Thread(target=self.serve, args=(c,), daemon=True).start()

    def close(self):
        # Wakes accept() on every system, then closes. / Будит accept() в любой системе, затем закрывает.
        port, self.port = self.port, 0
        try:
            self.server.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        self.server.close()
        try:
            socket.create_connection(("127.0.0.1", port), 1).close()
        except OSError:
            pass
        for c in self.open:
            c.close()

    def serve(self, c):
        f = c.makefile("rb")
        try:
            first = f.read(1)
            if first == b"\x05":
                f.read(f.read(1)[0])
                c.sendall(b"\x05\x02")
                f.read(1)
                user = f.read(f.read(1)[0])
                password = f.read(f.read(1)[0])
                if (user, password) != (b"us@er", b"p:w"):
                    return c.sendall(b"\x01\x01")
                c.sendall(b"\x01\x00")
                _, command, _, kind = f.read(4)
                host = {1: lambda: socket.inet_ntoa(f.read(4)), 3: lambda: f.read(f.read(1)[0]).decode(),
                        4: lambda: socket.inet_ntop(socket.AF_INET6, f.read(16))}[kind]()
                port = int.from_bytes(f.read(2), "big")
                if command != 1:
                    return c.sendall(b"\x05\x07\x00\x01" + bytes(6))
                ok = b"\x05\x00\x00\x01" + bytes(6)
            else:
                host, port = (first + f.readline()).split()[1].decode().rsplit(":", 1)
                port = int(port)
                while f.readline().strip():
                    pass
                ok = b"HTTP/1.1 200 OK\r\n\r\n"
            if port == 80:
                c.sendall(ok)
                while f.readline().strip():
                    pass
                return c.sendall(f"HTTP/1.0 200 OK\r\nConnection: close\r\n\r\n{self.name}".encode())
            out = socket.create_connection((host.strip("[]"), port), 8)
            c.sendall(ok)
            threading.Thread(target=self.pump, args=(out, c), daemon=True).start()
            while data := f.read1(65536):
                out.sendall(data)
        except (OSError, ValueError, IndexError):
            pass
        finally:
            try:
                f.close(); c.shutdown(socket.SHUT_RDWR); c.close()
            except OSError:
                pass

    @staticmethod
    def pump(a, b):
        try:
            while data := a.recv(65536):
                b.sendall(data)
        except OSError:
            pass


def api(path, body=None):
    data = None if body is None else json.dumps(body).encode()
    r = urllib.request.Request(PANEL + path, data, {"Origin": PANEL, "Content-Type": "application/json"})
    return json.load(urllib.request.urlopen(r, timeout=60))


def ask(program, site=SITE):
    r = subprocess.run([str(DIR / (program + EXE)), site], capture_output=True, text=True, timeout=60)
    return r.stdout.strip() if r.returncode == 0 else "no connection"


def expect(what, got, ok):
    print("ok  " if ok else "FAIL", what, "->", got, flush=True)
    if not ok:
        failed.append(what)
        for log in LOGS:
            if log.is_file():
                print("     sing-box:", *log.read_text(errors="replace").splitlines()[-12:], sep="\n       ", flush=True)


def routing(on):
    api("/api/routes/start" if on else "/api/routes/stop", {})
    for _ in range(40):
        time.sleep(1)
        now = api("/api/state")["routing"]
        if (now == "running") == on:
            time.sleep(6)  # let the adapter settle; an error would show by now / адаптер поднимается; ошибка уже была бы видна
            now = api("/api/state")["routing"]
            break
    print("status:", now or "off", flush=True)
    return now


for name in "one", "two", "three":
    shutil.copy(DIR / ("probe" + EXE), DIR / (name + EXE))


def direct(answer):
    """A proxy always answers EXIT-…, so an ordinary address means a direct connection. It may differ between requests: GitHub's Macs share several.
    Прокси всегда отвечает EXIT-…, поэтому обычный адрес значит прямой выход. Он может меняться: у Mac на GitHub их несколько."""
    return bool(re.fullmatch(r"\d+(\.\d+){3}", answer))


expect("address before the test", "real" if direct(s := ask("three")) else s, direct(s))

a, b = Proxy("EXIT-A"), Proxy("EXIT-B")
panel = subprocess.Popen([str(DIR / ("geoshift" + EXE)), "ui", "--no-open"])
time.sleep(3)
try:
    api("/api/routes", {"program": "one" + EXE, "via": f"socks5://us%40er:p%3Aw@127.0.0.1:{a.port}"})
    api("/api/routes", {"program": str(DIR / ("two" + EXE)), "via": f"http://127.0.0.1:{b.port}"})
    expect("routing starts", s := routing(True), s == "running")
    expect("program one, SOCKS5 with a password", s := ask("one"), s == "EXIT-A")
    expect("program two, by full path, HTTP proxy", s := ask("two"), s == "EXIT-B")
    expect("program three keeps the real address", "real" if direct(s := ask("three")) else s, direct(s))
    a.close()
    expect("program one when its proxy is down", s := ask("one"), s == "no connection")
    expect("program two still works", s := ask("two"), s == "EXIT-B")
    routing(False)
    expect("program one after routing is off", "real" if direct(s := ask("one")) else s, direct(s))

    if len(sys.argv) > 2:  # a WireGuard file and a site reachable only through the tunnel / файл WireGuard и сайт, доступный только через туннель
        site = sys.argv[3]
        api("/api/routes", {"program": "one" + EXE, "via": Path(sys.argv[2]).read_text()})
        expect("routing with WireGuard starts", s := routing(True), s == "running")
        expect("program one, WireGuard", s := ask("one", site), s == "EXIT-WG")
        expect("program three does not reach the tunnel", s := ask("three", site), s == "no connection")
        routing(False)

    api("/api/routes/start", {})
    time.sleep(8)
    panel.kill()
    time.sleep(30)
    expect("routing ends when Geoshift is killed", "real" if direct(s := ask("two")) else s, direct(s))
finally:
    panel.kill()
print("failed:", failed or "nothing")
sys.exit(bool(failed))

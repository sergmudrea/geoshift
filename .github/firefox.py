# Opens real Firefox with the given profile and compares its position with the panel.
# Открывает настоящий Firefox с этим профилем и сверяет его место с панелью.
import os
import sys
from selenium import webdriver
from selenium.webdriver.firefox.service import Service

options = webdriver.FirefoxOptions()
options.add_argument("-headless")
options.add_argument("-profile")
options.add_argument(sys.argv[1])
gecko = os.path.join(os.environ.get("GECKOWEBDRIVER", ""), "geckodriver.exe")
service = Service(gecko) if os.path.exists(gecko) else Service()
driver = webdriver.Firefox(options=options, service=service)
try:
    driver.set_script_timeout(40)
    driver.get("http://127.0.0.1:47800/check/")
    got = driver.execute_async_script("""
        const done = arguments[0];
        navigator.geolocation.getCurrentPosition(
            p => done([p.coords.latitude, p.coords.longitude]), e => done(e.message), { timeout: 30000 });""")
    print("Firefox:", driver.capabilities["browserVersion"], got)
    ok = isinstance(got, list) and abs(got[0] - 52.5) < 0.01 and abs(got[1] - 13.4) < 0.01
finally:
    driver.quit()
sys.exit(0 if ok else 1)

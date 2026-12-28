"""Exercise the opt-in server and the inspector against a loopback fixture."""
import argparse
from contextlib import contextmanager
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import threading


class Fixture(BaseHTTPRequestHandler):
    html = (Path(__file__).resolve().parents[1] / "examples/site/index.html").read_bytes()

    def log_message(self, *args):
        pass

    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.end_headers()
        self.wfile.write(self.html)


@contextmanager
def serve(binary, target, token, *options):
    command = [binary, "serve", "--origin", target, "--port", "0", "--exit-on-eof", *options]
    proc = subprocess.Popen(command, stdin=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                            env={**os.environ, "UNRENDER_SERVER_TOKEN": token})
    try:
        line = proc.stderr.readline()
        address = re.search(r"http://127\.0\.0\.1:(\d+)", line)
        assert address, line
        yield address[0], int(address[1])
    finally:
        proc.stdin.close()
        try:
            code = proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
            raise
        assert code == 0, proc.stderr.read()


def api_checks(port, target, token):
    def request(path, data=None, *, method=None, expected=200, auth=True):
        client = HTTPConnection("127.0.0.1", port, timeout=10)
        headers = {"Content-Type": "application/json"}
        if auth:
            headers["Authorization"] = "Bearer " + token
        try:
            client.request(method or ("GET" if data is None else "POST"), path,
                           None if data is None else json.dumps(data), headers)
            response = client.getresponse()
            body = response.read()
            assert response.status == expected, (path, response.status, body[:200])
            assert response.getheader("cache-control") == "no-store"
            assert response.getheader("x-request-id").isdigit()
            if expected == 200:
                return json.loads(body)
        finally:
            client.close()

    request("/health", expected=401, auth=False)
    assert request("/health")["ok"]
    caps = request("/v1/capabilities")
    assert caps["origins"] == [target] and not caps["writes"] and not caps["chromium"]
    request("/v1/fetch", {"url": "http://other.invalid"}, expected=400)
    request("/v1/fetch", {"url": target, "goal": "click", "selector": "a"}, expected=403)
    request("/v1/fetch", {"url": target, "value": "x" * 65536}, expected=413)
    forced = request("/v1/fetch", {"url": target, "execution": {"mode": "chromium_only"}})
    assert forced["status"] == "unsupported"
    title = request("/v1/extract", {"url": target, "goal": "extract_title"})
    assert title["data"] == "Field journal"
    assert request("/v1/sessions", {"id": "test"})["id"] == "test"
    session = "/v1/sessions/test"
    assert request(session + "/navigate", {"url": target})["status"] == "complete"
    assert request(session + "/snapshot")["revision"] == 1
    assert request(session + "/actions")[0]["text"] == "See notes"
    assert request(session + "/diff")["current_revision"] == 1
    assert request(session, method="DELETE")["closed"]
    request(session, expected=400)
    assert request("/v1/metrics")["pool"]["idle_processes"] == 0
    print("REST defaults, permissions, origin policy, body limit and sessions passed")


def inspector_checks(base, token, chrome):
    from playwright.sync_api import sync_playwright

    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=chrome, headless=True, chromium_sandbox=True)
        page = browser.new_page(viewport={"width": 1360, "height": 900})
        page.set_default_timeout(10000)
        page.goto(base)

        def click(name):
            page.get_by_role("button", name=name, exact=True).click()

        page.locator("#token").fill(token)
        click("Connect")
        click("Run")
        page.locator("article").filter(has_text="12 samples").wait_for()
        page.screenshot(path="target/inspector.png")
        click("Actions")
        page.locator("pre").filter(has_text="See notes").wait_for()
        click("Screenshot")
        page.get_by_role("img", name="Browser capture").wait_for()
        page.locator("footer").filter(has_text="revision 2").wait_for()
        click("Changes")
        page.locator("pre").filter(has_text='"current_revision": 2').wait_for()
        click("Content")
        page.locator("footer").filter(has_text="revision 1").wait_for()
        page.set_viewport_size({"width": 390, "height": 844})
        assert page.evaluate("document.body.scrollWidth<=innerWidth")
        page.screenshot(path="target/inspector-mobile.png", full_page=True)
        click("Close session")
        page.get_by_text("Ready for a request").wait_for()
        click("Disconnect")
        assert page.locator("#token").input_value() == ""
        browser.close()
    print("Inspector content, actions, screenshot revision, diff, mobile layout and disconnect passed")


def smoke(binary, http_only):
    token = secrets.token_urlsafe(32)
    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as fixture:
        threading.Thread(target=fixture.serve_forever, daemon=True).start()
        target = f"http://127.0.0.1:{fixture.server_port}"
        try:
            with serve(binary, target, token) as (_, port):
                api_checks(port, target, token)
            if not http_only:
                chrome = json.loads(subprocess.check_output([binary, "doctor"]))["chromium"]
                assert chrome, "Set UNRENDER_CHROMIUM to an existing local browser for this test"
                with serve(binary, target, token, "--dashboard", "--browser") as (base, _):
                    inspector_checks(base, token, chrome)
        finally:
            fixture.shutdown()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, default=Path(
        "target/release/unrender" + (".exe" if os.name == "nt" else "")))
    parser.add_argument("--http-only", action="store_true")
    args = parser.parse_args()
    smoke(args.binary.resolve(), args.http_only)

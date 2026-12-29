"""Run in an environment containing the built wheel, node addon and release CLI."""
import argparse
import asyncio
from http.server import ThreadingHTTPServer, BaseHTTPRequestHandler
import json
from pathlib import Path
import os
import subprocess
import tempfile
import threading
import time
from unrender import Browser, AsyncBrowser


class Handler(BaseHTTPRequestHandler):
    dynamic = (Path(__file__).resolve().parents[1] / "examples/site/dynamic.html").read_bytes()

    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path == "/slow":
            time.sleep(1)
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Cache-Control", "max-age=3600")
        self.end_headers()
        try:
            if self.path == "/dynamic.html":
                self.wfile.write(self.dynamic)
            else:
                self.wfile.write(b'<title>Local title</title><main><h1>Local title</h1><a href="/">home</a></main>')
        except OSError:
            pass


async def async_check(url):
    async with AsyncBrowser() as browser:
        page = await browser.open(url)
        assert (await page.extract("title")).markdown() == "Local title"


def protocol(url, binary, live):
    server = subprocess.Popen([binary, "mcp", "--stdio"], stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, text=True, encoding="utf8")

    def call(method, params, number=None):
        msg = {"jsonrpc": "2.0", "method": method, "params": params}
        if number:
            msg["id"] = number
        server.stdin.write(json.dumps(msg) + "\n")
        server.stdin.flush()
        if number:
            line = server.stdout.readline()
            reply = json.loads(line)
            assert reply["id"] == number and "result" in reply, reply
            return reply["result"]

    try:
        init = call("initialize", {"protocolVersion": "2025-11-25", "capabilities": {},
                                   "clientInfo": {"name": "unrender-test", "version": "1"}}, 1)
        assert init["serverInfo"]["name"] == "unrender"
        call("notifications/initialized", {})
        tools = call("tools/list", {}, 2)["tools"]
        assert len(tools) == 15
        assert all(t["inputSchema"]["additionalProperties"] is False for t in tools)
        opened = call("tools/call", {"name": "unrender_open", "arguments": {
            "url": url, "session": "test"}}, 3)
        assert "Local title" in opened["content"][0]["text"], opened
        denied = call("tools/call", {"name": "unrender_click", "arguments": {
            "session": "test", "selector": "a", "confirm": True}}, 4)
        assert "allow-actions" in denied["content"][0]["text"]
        closed = call("tools/call", {"name": "unrender_close", "arguments": {"session": "test"}}, 5)
        assert "closed" in closed["content"][0]["text"]
        if live:
            dynamic = call("tools/call", {"name": "unrender_fetch", "arguments": {
                "url": url + "dynamic.html"}}, 6)
            result = json.loads(dynamic["content"][0]["text"])["untrusted_web_data"]
            assert result["strategy"] == "chromium" and result["data"] == "12 samples recorded", result
    finally:
        server.stdin.close()
        assert server.wait(timeout=10) == 0
    print("MCP initialization, 15 tool schemas, calls, permission and shutdown passed")


def check_fallback(binary, url, live):
    with Browser(fallback=None) as http:
        result = http.open(url).result
        assert result["status"] == "partial" and result["metrics"]["browser_fallbacks"] == 0
    blocked = subprocess.run([binary, "fetch", url, "--no-browser", "--format", "json"],
                             capture_output=True, timeout=20)
    assert blocked.returncode == 2 and json.loads(blocked.stdout)["status"] == "partial"
    if not live:
        return []
    info = json.loads(subprocess.check_output([binary, "doctor"]))
    executable = info["chromium"]
    assert executable and executable == info["chromium_candidates"][0], info
    paths = subprocess.check_output([binary, "browsers", "list"]).decode().splitlines()
    assert paths == info["chromium_candidates"]
    with Browser(executable=Path(executable)) as browser:
        page = browser.open(url, goal="by_selector", selector="#samples")
        assert page.result["data"] == ["12 samples recorded"], page.result
        assert page.metrics()["browser_fallbacks"] == 1
    with tempfile.TemporaryDirectory() as tmp:
        # A stale config must not mask a working executable supplied by the user.
        env = {**os.environ, "UNRENDER_CHROMIUM": executable}
        config = Path(tmp) / "local.toml"
        config.write_text("[engine]\nexecutable = " + json.dumps(str(config.with_suffix(".missing"))),
                          encoding="utf-8")
        result = json.loads(subprocess.check_output(
            [binary, "--config", config, "fetch", url, "--format", "json"], env=env, timeout=25))
        assert result["data"] == "12 samples recorded" and result["strategy"] == "chromium", result
        assert any("engine.executable" in w for w in result["warnings"]), result
        assert "browser_launch_failed" not in result["events"], result
        png = Path(tmp) / "samples.png"
        subprocess.run([binary, "screenshot", url, "--executable", executable, "--output", png],
                       check=True, timeout=25, stdout=subprocess.PIPE)
        assert png.read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
    print("Browser discovery, fallback, delayed content and screenshot passed")
    return [executable]


def run(binary, node_package, live):
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{server.server_port}/"
    try:
        with Browser() as browser:
            p = browser.open(url, session="named")
            assert "Local title" in p.markdown() and len(p.links()) == 1
            assert p.extract("title").result["data"] == "Local title"
            assert browser.diff("named")["current_revision"] == 2
            browser.close_session("named")
        asyncio.run(async_check(url))
        print("Python sync and async passed")
        browser_args = check_fallback(binary, url + "dynamic.html", live)
        subprocess.run(["node", Path(__file__).with_name("node.cjs"), url, node_package, *browser_args],
                       check=True, timeout=30)
        protocol(url, binary, live)
        for args in [["fetch",url],["fetch",url,"--format","json"],
                     ["extract",url,"--goal","title"],["fetch",url,"--explain"]]:
            assert "Local title" in subprocess.check_output([binary,*args],text=True,stderr=subprocess.PIPE)
        print("CLI passed")
    finally:
        server.shutdown()
        server.server_close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, default=Path(
        "target/release/unrender" + (".exe" if os.name == "nt" else "")))
    parser.add_argument("--node-package", type=Path, default=Path("bindings/node"))
    parser.add_argument("--browser", action="store_true", help="Test local Chromium fallback")
    args = parser.parse_args()
    run(args.binary.resolve(), args.node_package.resolve(), args.browser)

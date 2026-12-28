"""Run in an environment containing the built wheel, node addon and release CLI."""
import argparse
import asyncio
from http.server import ThreadingHTTPServer, BaseHTTPRequestHandler
import json
from pathlib import Path
import os
import subprocess
import threading
import time
from unrender import Browser, AsyncBrowser


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path == "/slow":
            time.sleep(1)
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Cache-Control", "max-age=3600")
        self.end_headers()
        try:
            self.wfile.write(b'<title>Local title</title><main><h1>Local title</h1><a href="/">home</a></main>')
        except OSError:
            pass


async def async_check(url):
    async with AsyncBrowser() as browser:
        page = await browser.open(url)
        assert (await page.extract("title")).markdown() == "Local title"


def protocol(url, binary):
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
    finally:
        server.stdin.close()
        assert server.wait(timeout=10) == 0
    print("MCP initialization, 15 tool schemas, calls, permission and shutdown passed")


def run(binary, node_package):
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
        subprocess.run(["node", Path(__file__).with_name("node.cjs"), url, node_package],
                       check=True, timeout=30)
        protocol(url, binary)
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
    args = parser.parse_args()
    run(args.binary.resolve(), args.node_package.resolve())

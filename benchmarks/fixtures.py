"""Loopback corpus. Each tuple specifies a page, an execution goal and an oracle."""
import gzip
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import itertools
import threading
import time


def dynamic(js):
    return '<div id="app">Loading…</div><script>const el=document.getElementById("app");' + js + '</script>'


CASES = {
    "small": ("<title>Small</title><p>Good day</p>", "extract_title", "Small"),
    "large": ("<title>Large</title>" + "<p>More data</p>" * 30000, "extract_title", "Large"),
    "news": ("<article><h1>Weather</h1><p>Rain tomorrow</p></article>", "extract_main_content", "Rain tomorrow"),
    "docs": ("<main><h1>API</h1><pre>open(url)</pre></main>", "extract_text", "open(url)"),
    "product": ("<p id=price>USD 13.50</p>", "extract_by_selector", "USD 13.50"),
    "nested": ("<table><tr><td>Outer<table><tr><td>Inner</td></tr></table></td></tr></table>", "extract_tables", "Inner"),
    "forms": ("<form><label>Address</label><input name=street><button>Continue</button></form>", "extract_forms", "Address"),
    "api": ('{"title":"API response","total":91}', "extract_title", "API response"),
    "jsonld": ('<script type="application/ld+json">{"name":"Pencil"}</script>', "extract_structured_data", "Pencil"),
    "appdata": ('<script id="__NEXT_DATA__" type="application/json">{"name":"Chair"}</script>', "extract_by_schema", "Chair"),
    "shell": (dynamic("el.textContent='Hydrated'"), "extract_main_content", "Hydrated"),
    "dynamic": (dynamic("setTimeout(()=>el.textContent='Rendered',30)"), "extract_main_content", "Rendered"),
    "malformed": ("<p>Unclosed <b>word", "extract_text", "Unclosed word"),
    "slow": ("<title>Stream</title><p>Tail</p>", "extract_title", "Stream"),
    "compressed": ("<title>Gzip</title><p>Payload</p>", "extract_title", "Gzip"),
    "redirect": ("", "extract_title", "Small"),
    "empty": ("", "extract_text", None),
    "duplicates": ("<main><p>Once</p><p>Once</p></main>", "extract_main_content", "Once"),
    "navigation": ("<nav>" + "<a href='/'>Top</a>"*300 + "</nav><main><p>Story</p></main>", "extract_main_content", "Story"),
    "changing": ("<p id=revision>Revision NUMBER</p>", "extract_text", "Revision "),
    "cart": (dynamic('el.innerHTML=\'<button id="buy" onclick="this.innerText=\\\'Added\\\'">Buy</button>\''), "click", "Added"),
    "steps": ('<form><button type=button id=next onclick="this.innerText=\'Step two\'">Step one</button></form>', "click", "Step two"),
    "scroll": (dynamic("document.body.style.height='5000px';onscroll=()=>el.textContent='More items';scrollTo(0,600)"), "wait_for_text", "More items"),
    "delayed": (dynamic("setTimeout(()=>el.textContent='Ready',120)"), "wait_for_text", "Ready"),
    "shadow": (dynamic('el.attachShadow({mode:"open"}).innerHTML="<b id=inside>Shadow value</b>"'), "extract_by_selector", "Shadow value"),
    "canvas": ('<canvas id=chart></canvas><script>chart.getContext("2d").fillRect(2,2,90,50)</script>', "screenshot", "iVBOR"),
    "grid": (dynamic("el.innerHTML='<table><tr><td>Cell 42</td></tr></table>'"), "extract_tables", "Cell 42"),
    "storage": (dynamic("localStorage.setItem('key','Remembered');el.textContent=localStorage.getItem('key')"), "extract_text", "Remembered"),
    "socket": (dynamic("new WebSocket('ws://127.0.0.1:PORT').onmessage=e=>el.textContent=e.data"), "wait_for_text", "Update 7"),
    "recovery": (dynamic("el.textContent='Recovered'"), "extract_main_content", "Recovered"),
}
SELECTORS = {"cart": "#buy", "steps": "#next", "product": "#price", "shadow": "#inside"}


def request(base, key, mode):
    _, goal, expected = CASES[key]
    r = {"url": base + key, "goal": goal, "execution": {
        "mode": mode, "timeout_ms": 4000, "allowed_actions": ["click"] if goal == "click" else []}}
    if key in SELECTORS:
        r["selector"] = SELECTORS[key]
    if goal == "wait_for_text":
        r["value"] = expected
    if goal == "extract_by_schema":
        r["schema"] = {"name": "string"}
    return r


class Server(ThreadingHTTPServer):
    request_queue_size = 128
    socket_port = None
    changes = itertools.count()

    def start(self):
        try:
            from websockets.sync.server import serve
            self.ws = serve(lambda conn: conn.send("Update 7"), "127.0.0.1", 0)
            self.socket_port = self.ws.socket.getsockname()[1]
            threading.Thread(target=self.ws.serve_forever, daemon=True).start()
        except ImportError:
            pass
        threading.Thread(target=self.serve_forever, daemon=True).start()
        return f"http://127.0.0.1:{self.server_port}/"

    def close(self):
        self.shutdown()
        self.server_close()
        if self.socket_port:
            self.ws.shutdown()


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def do_GET(self):
        key = self.path.strip("/")
        if key in {"redirect", "hop"}:
            self.send_response(302)
            self.send_header("Location", "/hop" if key == "redirect" else "/small")
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        if key not in CASES:
            self.send_error(404)
            return
        body = CASES[key][0].replace("NUMBER", str(next(self.server.changes))).replace(
            "PORT", str(self.server.socket_port)).encode()
        self.send_response(204 if key == "empty" else 200)
        self.send_header("Content-Type", "application/json" if key == "api" else "text/html; charset=utf-8")
        self.send_header("Cache-Control", "no-store")
        if key == "compressed" and "gzip" in self.headers.get("Accept-Encoding", ""):
            body = gzip.compress(body)
            self.send_header("Content-Encoding", "gzip")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        try:
            if key == "slow":
                self.wfile.write(body[:21])
                self.wfile.flush()
                time.sleep(.15)
                body = body[21:]
            self.wfile.write(body)
        except OSError:
            self.close_connection = True

    def handle(self):
        try:
            super().handle()
        except ConnectionError:
            pass

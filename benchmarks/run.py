"""Run controlled corpus accuracy and independent title throughput measurements."""
import csv
import json
import math
import os
import platform
import re
import statistics
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from importlib import metadata
from pathlib import Path
from fixtures import CASES, Handler, Server, request

try:
    import psutil
except ImportError:
    psutil = None

OUT = Path(__file__).parent
clock = time.perf_counter
EXE, REPS, LEVELS = sys.argv[1:]
REPS = int(REPS)
LEVELS = [int(n) for n in LEVELS.split(",")]
if not (0 < REPS <= 1000 and LEVELS and all(0 < n <= 100 for n in LEVELS)):
    raise ValueError("use 1..1000 repetitions and concurrency 1..100")


def version(name):
    try:
        return metadata.version(name)
    except metadata.PackageNotFoundError:
        return None


class Worker:
    def __init__(self):
        self.proc = subprocess.Popen([EXE, "bench-worker"], stdin=subprocess.PIPE,
                                     stdout=subprocess.PIPE, text=True, encoding="utf8")
        self.peak = 0

    def batch(self, backend, requests):
        payload = [[backend, r] for r in requests]
        self.proc.stdin.write(json.dumps(payload) + "\n")
        self.proc.stdin.flush()
        line = self.proc.stdout.readline()
        if not line:
            raise RuntimeError("benchmark worker quit")
        return json.loads(line)

    def usage(self):
        if psutil is None:
            return None
        root = psutil.Process(self.proc.pid)
        self.peak = max(self.peak, root.memory_info().rss)
        c = root.cpu_times()
        return c.user + c.system

    def close(self):
        self.proc.stdin.close()
        if self.proc.wait(timeout=15):
            raise RuntimeError("benchmark worker failed")


def correct(key, p):
    expected = CASES[key][2]
    if expected is None:
        return p["status"] == "partial" and p["data"] is None
    if p["status"] != "complete":
        return False
    if key == "canvas":
        return p["data"]["png_base64"].startswith(expected)
    if key == "appdata":
        return p["data"].get("name") == expected
    if key == "changing":
        return bool(re.fullmatch(r"Revision [0-9]+", p["data"]))
    if CASES[key][1] == "extract_title":
        return p["data"] == expected
    return expected in json.dumps(p["data"], ensure_ascii=False)


def corpus(server, base, chrome):
    rows = []
    for mode in ["http_only", "chromium_only", "adaptive"]:
        if mode == "chromium_only" and not chrome:
            continue
        worker = Worker()
        try:
            for key in CASES:
                if key == "socket" and not server.socket_port:
                    continue
                if key == "recovery":
                    # A separate Rust integration test owns the process failure.
                    continue
                p = worker.batch(mode, [request(base, key, mode)])[0]
                m = p["metrics"]
                rows.append(dict(fixture=key, mode=mode, accurate=correct(key, p),
                                 strategy=p["strategy"], status=p["status"],
                                 ms=round(m["total_ms"], 4), early=m["early_stop"],
                                 requests=m["requests"], bytes=m["network_bytes"],
                                 tokens=m["token_estimate"], reuse=m["browser_reused"],
                                 startup_ms=m["startup_ms"], fallback=m["browser_fallbacks"]))
        finally:
            worker.close()
    return rows


def median(values):
    return round(statistics.median(values), 4) if values else None


def title_runs(base, chrome, meta):
    stats = []
    # All implementations must return the exact title of /small.
    def record(name, level, ms, passed, wall, cold, cpu=None, rss=None):
        dist = sorted(ms)
        def percentile(p):
            return round(dist[math.ceil(len(dist) * p) - 1], 4)
        stats.append(dict(backend=name, concurrency=level, tasks=len(ms),
                          correct=passed, p50_ms=median(ms), p95_ms=percentile(.95),
                          p99_ms=percentile(.99), correct_per_s=round(passed / wall, 2),
                          cold_ms=round(cold, 3), worker_cpu_s=cpu, worker_max_sampled_rss=rss))

    def extract(text):
        m = re.search("<title>([^<]*)</title>", text)
        return m and m[1] == "Small"

    for mode in ["raw", "http_only", "adaptive"]:
        start = clock()
        worker = Worker()
        r = request(base, "small", "http_only" if mode == "raw" else mode)
        try:
            worker.batch(mode, [r])
            cold = (clock() - start) * 1000
            for level in LEVELS:
                ms, passed = [], 0
                worker.peak = 0
                cpu = worker.usage()
                start = clock()
                for _ in range(REPS):
                    batch = worker.batch(mode, [r] * level)
                    for p in batch:
                        ms.append(p["metrics"]["total_ms"])
                        passed += int(extract(p["data"]) if mode == "raw" else correct("small", p))
                wall = clock() - start
                cpu = worker.usage() - cpu if cpu is not None else None
                record(mode, level, ms, passed, wall, cold, cpu, worker.peak or None)
        finally:
            worker.close()

    if version("httpx"):
        import httpx
        start = clock()
        with httpx.Client(trust_env=False) as client:
            def get(_):
                t = clock()
                valid = extract(client.get(base+"small").text)
                return (clock()-t)*1000, valid
            get(0)
            cold = (clock()-start)*1000
            for level in LEVELS:
                with ThreadPoolExecutor(max_workers=level) as pool:
                    start = clock()
                    results = list(pool.map(get, range(REPS * level)))
                    record("httpx", level, [x[0] for x in results], sum(x[1] for x in results), clock()-start, cold)
    if chrome and version("playwright"):
        from playwright.sync_api import sync_playwright
        start = clock()
        with sync_playwright() as fw:
            browser = fw.chromium.launch(executable_path=chrome, headless=True, chromium_sandbox=True)
            try:
                meta["chromium"] = browser.version
                page = browser.new_page()
                page.goto(base+"small")
                page.title()
                cold = (clock()-start)*1000
                ms, passed = [], 0
                start = clock()
                for _ in range(REPS):
                    t = clock()
                    page.goto(base+"small")
                    passed += int(page.title()=="Small")
                    ms.append((clock()-t)*1000)
                record("playwright", 1, ms, passed, clock()-start, cold)
            finally:
                browser.close()
    return stats


def save(rows, stats, meta):
    adaptive = [r for r in rows if r["mode"]=="adaptive"]
    oracle = {}
    for a in adaptive:
        key = a["fixture"]
        candidates = [r for r in rows if r["mode"]!="adaptive" and r["fixture"]==key and r["accurate"]]
        if candidates:
            winner = min(candidates, key=lambda r:r["ms"])
            oracle[key] = {"fastest": winner["mode"], "matched": a["accurate"] and
                           (a["strategy"]=="chromium") == (winner["mode"]=="chromium_only")}
    report = ["# Local benchmark", "", "## Environment", "", "```json",
              json.dumps(meta, indent=2), "```", "", "## Fixture accuracy", "",
              "|Mode|Correct|Browser fallbacks|Early returns|Wrong early returns|Browser reuse|",
              "|---|---:|---:|---:|---:|---:|"]
    for mode in sorted(set(r["mode"] for r in rows)):
        group = [r for r in rows if r["mode"]==mode]
        report.append(f"|{mode}|{sum(r['accurate'] for r in group)}/{len(group)}|{sum(r['fallback'] for r in group)}|"
                      f"{sum(r['early'] for r in group)}|{sum(r['early'] and not r['accurate'] for r in group)}|"
                      f"{sum(r['reuse'] for r in group)}|")
    errors = ", ".join(r["fixture"] for r in adaptive if not r["accurate"]) or "none"
    report += ["",f"Adaptive failures — {errors}.",
               f"Adaptive execution used no Chromium on {sum(r['strategy']!='chromium' for r in adaptive)} of {len(adaptive)} cases, including negative results.",
               f"The final adaptive backend matched the fastest successful forced backend on {sum(o['matched'] for o in oracle.values())} of {len(oracle)} comparable cases.",
               "", "## Small title workload", "",
               "|Backend|Concurrency|Correct|Median ms|P95 ms|P99 ms|Correct/s|Cold ms|",
               "|---|---:|---:|---:|---:|---:|---:|---:|"]
    for r in stats:
        report.append("|{backend}|{concurrency}|{correct}/{tasks}|{p50_ms}|{p95_ms}|{p99_ms}|{correct_per_s}|{cold_ms}|".format(**r))
    report += ["", "## Interpretation", "",
        "One pass per fixture per mode. The negative empty-response test expects a partial result. The corpus checks expected content, selected fields or a PNG signature. It does not measure visual fidelity. Process-loss recovery runs separately as a Rust test. WebSocket coverage requires websockets.",
        "", "The oracle compares elapsed times from forced HTTP and forced Chromium, with possible cold startup effects. This is a latency comparison, not a full optimization of all seven cost terms.",
        "", "The throughput test returns the exact title of a loopback page. Raw Reqwest times transport and decoding, with a Python title check outside its latency measurement. The engine records internal task time. Throughput includes JSON transport to the worker and result checks. HTTPX uses threads. Playwright reuses one tab at concurrency 1. Cold time includes the first request and worker or browser creation, repeated across rows for each backend.",
        "", "Worker RSS is sampled before and after the title workload. CPU is the change in worker user and system time. Neither includes browser child processes. Unknown metrics are null. No conclusions about general web performance or the engineering targets follow from these fixtures.",
        "", "Lightpanda and Obscura are unavailable in this run. See results.json for fixture observations, dependency versions and comparability details."]
    (OUT/"results.json").write_text(json.dumps(dict(environment=meta, fixtures=rows, title=stats, oracle=oracle),indent=2)+"\n",encoding="utf8")
    with (OUT/"results.csv").open("w",newline="",encoding="utf8") as f:
        writer=csv.DictWriter(f, fieldnames=stats[0].keys())
        writer.writeheader()
        writer.writerows(stats)
    (OUT/"REPORT.md").write_text("\n".join(report)+"\n",encoding="utf8")
    print(f"Saved {len(rows)} fixture observations and {len(stats)} throughput measurements to benchmarks/")


if __name__=="__main__":
    meta = dict(os=platform.platform(), cpu=platform.processor(), logical_cpus=os.cpu_count(),
                available_memory=psutil.virtual_memory().available if psutil else None,
                rust=subprocess.check_output(["rustc","-V"],text=True).strip(),
                python=platform.python_version(), repetitions=REPS, concurrency=LEVELS,
                dependencies={name:version(name) for name in ["httpx","playwright","psutil","websockets"]},
                chromium=None, lightpanda=None, obscura=None)
    if sys.version_info >= (3,11):
        import tomllib
        packages = tomllib.loads(Path("Cargo.lock").read_text(encoding="utf8"))["package"]
        meta["dependencies"].update({p["name"]:p["version"] for p in packages if p["name"] in
            {"scraper","reqwest","tokio","tokio-tungstenite","rusqlite","unrender"}})
    chrome=json.loads(subprocess.check_output([EXE,"doctor"],text=True))["chromium"]
    server=Server(("127.0.0.1",0), Handler)
    try:
        base=server.start()
        observations=corpus(server,base,chrome)
        throughput=title_runs(base,chrome,meta)
        save(observations,throughput,meta)
    finally:
        server.close()

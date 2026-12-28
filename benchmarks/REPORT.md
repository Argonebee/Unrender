# Local benchmark

## Environment

```json
{
  "os": "Windows-11-10.0.26300-SP0",
  "cpu": "Intel64 Family 6 Model 183 Stepping 1, GenuineIntel",
  "logical_cpus": 16,
  "available_memory": 14810865664,
  "rust": "rustc 1.99.1 (58cf8f9c3 2026-10-13)",
  "python": "3.13.12",
  "repetitions": 10,
  "concurrency": [
    1,
    5,
    10,
    25,
    50,
    100
  ],
  "dependencies": {
    "httpx": "0.29.0",
    "playwright": "1.66.1",
    "psutil": "7.2.2",
    "websockets": "17.4",
    "reqwest": "0.12.28",
    "rusqlite": "0.40.2",
    "scraper": "0.29.0",
    "tokio": "1.55.1",
    "tokio-tungstenite": "0.28.0",
    "unrender": "0.1.0"
  },
  "chromium": "159.0.8154.113",
  "lightpanda": null,
  "obscura": null
}
```

## Fixture accuracy

|Mode|Correct|Browser fallbacks|Early returns|Wrong early returns|Browser reuse|
|---|---:|---:|---:|---:|---:|
|adaptive|29/29|5|3|0|10|
|chromium_only|29/29|0|0|0|28|
|http_only|18/29|0|3|0|0|

Adaptive failures — none.
Adaptive execution used no Chromium on 18 of 29 cases, including negative results.
The final adaptive backend matched the fastest successful forced backend on 29 of 29 comparable cases.

## Small title workload

|Backend|Concurrency|Correct|Median ms|P95 ms|P99 ms|Correct/s|Cold ms|
|---|---:|---:|---:|---:|---:|---:|---:|
|raw|1|10/10|0.1362|0.2237|0.2237|4367.38|21.338|
|raw|5|50/50|0.4977|13.8131|13.9198|1694.2|21.338|
|raw|10|100/100|0.8187|1.1329|1.7042|8057.24|21.338|
|raw|25|250/250|3.2009|4.1975|4.9476|5278.6|21.338|
|raw|50|500/500|4.5849|6.6831|13.611|6531.95|21.338|
|raw|100|1000/1000|8.4217|12.4142|23.5704|7053.46|21.338|
|http_only|1|10/10|0.2789|0.4051|0.4051|2116.67|26.315|
|http_only|5|50/50|0.5949|1.1095|1.8707|4195.97|26.315|
|http_only|10|100/100|0.9751|1.3701|1.6094|5376.11|26.315|
|http_only|25|250/250|2.7231|4.83|5.4058|4148.15|26.315|
|http_only|50|500/500|6.3845|12.5345|15.0964|3328.64|26.315|
|http_only|100|1000/1000|7.9758|16.5961|20.4595|5250.36|26.315|
|adaptive|1|10/10|0.2282|0.311|0.311|2584.51|22.14|
|adaptive|5|50/50|0.5028|1.142|1.6286|4818.12|22.14|
|adaptive|10|100/100|0.9411|1.2742|1.3039|5802.82|22.14|
|adaptive|25|250/250|2.0336|3.2121|3.5577|5838.95|22.14|
|adaptive|50|500/500|3.7178|6.418|6.8477|5951.06|22.14|
|adaptive|100|1000/1000|6.3567|11.6331|14.6422|6537.03|22.14|
|httpx|1|10/10|0.4942|0.8444|0.8444|1707.15|64.73|
|httpx|5|50/50|2.5077|5.0874|8.66|1694.28|64.73|
|httpx|10|100/100|5.7125|9.3645|12.7241|1615.98|64.73|
|httpx|25|250/250|15.0236|23.8771|28.6785|1469.38|64.73|
|httpx|50|500/500|34.825|72.9472|95.736|1190.29|64.73|
|httpx|100|1000/1000|61.6786|95.0204|113.1622|1447.3|64.73|
|playwright|1|10/10|24.4353|80.9623|80.9623|32.94|760.261|

## Interpretation

One pass per fixture per mode. The negative empty-response test expects a partial result. The corpus checks expected content, selected fields or a PNG signature. It does not measure visual fidelity. Process-loss recovery runs separately as a Rust test. WebSocket coverage requires websockets.

The oracle compares elapsed times from forced HTTP and forced Chromium, with possible cold startup effects. This is a latency comparison, not a full optimization of all seven cost terms.

The throughput test returns the exact title of a loopback page. Raw Reqwest times transport and decoding, with a Python title check outside its latency measurement. The engine records internal task time. Throughput includes JSON transport to the worker and result checks. HTTPX uses threads. Playwright reuses one tab at concurrency 1. Cold time includes the first request and worker or browser creation, repeated across rows for each backend.

Worker RSS is sampled before and after the title workload. CPU is the change in worker user and system time. Neither includes browser child processes. Unknown metrics are null. No conclusions about general web performance or the engineering targets follow from these fixtures.

Lightpanda and Obscura are unavailable in this run. See results.json for fixture observations, dependency versions and comparability details.

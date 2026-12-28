use crate::{
    cache::{Entry, header},
    *,
};
use async_compression::tokio::bufread::{BrotliDecoder, GzipDecoder};
use futures_util::TryStreamExt;
use reqwest::{Client, header::HeaderMap};
use std::{
    collections::HashMap,
    sync::{
        Arc, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, BufReader},
    sync::{Mutex, Semaphore},
};

pub(crate) struct Transport {
    client: Client,
    origins: Mutex<HashMap<String, Weak<Semaphore>>>,
    per_host: usize,
}
fn network(e: reqwest::Error) -> Error {
    let label = if e.is_timeout() {
        "timeout"
    } else if e.is_connect() {
        "DNS, TLS or connection failure"
    } else {
        "HTTP transport failure"
    };
    Error::Network(format!("{label}: {}", e.without_url()))
}
impl Transport {
    pub fn new(per_host: usize) -> Result<Self> {
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("Unrender/", env!("CARGO_PKG_VERSION")))
            .pool_max_idle_per_host(per_host)
            .build()
            .map_err(network)?;
        Ok(Self {
            client,
            origins: Mutex::default(),
            per_host,
        })
    }
    async fn permit(&self, url: &url::Url) -> Result<tokio::sync::OwnedSemaphorePermit> {
        let mut map = self.origins.lock().await;
        map.retain(|_, s| s.strong_count() > 0);
        let slot = map.entry(url.origin().ascii_serialization()).or_default();
        let sem = slot
            .upgrade()
            .unwrap_or_else(|| Arc::new(Semaphore::new(self.per_host)));
        *slot = Arc::downgrade(&sem);
        drop(map);
        sem.acquire_owned().await.map_err(|_| Error::Cancelled)
    }
    async fn robots(&self, url: &url::Url, e: &Execution, p: &mut Page) -> Result<()> {
        if p.metrics.requests >= e.max_requests {
            return Err(Error::Budget("robots request count"));
        }
        p.metrics.requests += 1;
        let target = url
            .join("/robots.txt")
            .map_err(|_| Error::Invalid("robots URL".into()))?;
        let mut res = self
            .client
            .get(target)
            .header("accept-encoding", "identity")
            .send()
            .await
            .map_err(network)?;
        if matches!(res.status().as_u16(), 404 | 410) {
            return Ok(());
        }
        if !res.status().is_success() || res.headers().contains_key("content-encoding") {
            return Err(Error::Denied("robots policy unavailable"));
        }
        let mut bytes = vec![];
        while let Some(chunk) = res.chunk().await.map_err(network)? {
            p.metrics.network_bytes += chunk.len() as u64;
            if bytes.len() + chunk.len() > e.max_response_bytes.min(512000) {
                return Err(Error::Budget("robots file size"));
            }
            bytes.extend_from_slice(&chunk)
        }
        let policy = String::from_utf8_lossy(&bytes);
        if !robotstxt::DefaultMatcher::default().one_agent_allowed_by_robots(
            &policy,
            "Unrender",
            url.as_str(),
        ) {
            return Err(Error::Denied("robots.txt"));
        }
        Ok(())
    }
    pub async fn fetch(
        &self,
        mut url: url::Url,
        r: &Request,
        mut old: Option<Entry>,
        p: &mut Page,
        start: Instant,
    ) -> Result<(Entry, bool)> {
        let e = &r.execution;
        let mut redirects = 0;
        let mut failures = 0;
        loop {
            let _slot = self.permit(&url).await?;
            if e.respect_robots {
                self.robots(&url, e, p).await?;
            }
            if p.metrics.requests >= e.max_requests {
                return Err(Error::Budget("request count"));
            }
            p.metrics.requests += 1;
            let mut req = self
                .client
                .get(url.clone())
                .header("accept-encoding", "gzip, br");
            if let Some(v) = &old {
                if let Some(tag) = &v.etag {
                    req = req.header("if-none-match", tag)
                }
                if let Some(lm) = &v.modified {
                    req = req.header("if-modified-since", lm)
                }
            }
            let res = match req.send().await {
                Ok(res) => res,
                Err(err) if failures < e.retries && (err.is_timeout() || err.is_connect()) => {
                    delay(failures, None).await;
                    failures += 1;
                    continue;
                }
                Err(err) => return Err(network(err)),
            };
            p.metrics.ttfb_ms.get_or_insert_with(|| ms(start));
            p.events.push("headers_received".into());
            let status = res.status().as_u16();
            let h = res.headers();
            p.final_url = url.to_string();
            if status == 304 {
                let mut entry =
                    old.ok_or_else(|| Error::Network("304 without cached representation".into()))?;
                p.metrics.cache_hit = true;
                let store = entry.policy(h);
                return Ok((entry, store));
            }
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                p.kind = Kind::Redirect;
                if redirects >= e.max_redirects {
                    return Err(Error::Budget("redirects"));
                }
                let to = header(h, "location")
                    .and_then(|s| url.join(&s).ok())
                    .ok_or_else(|| Error::Network("invalid redirect".into()))?;
                if url.scheme() == "https" && to.scheme() != "https" {
                    return Err(Error::Denied("insecure redirect"));
                }
                url = web_url(to.as_str())?;
                redirects += 1;
                old = None;
                continue;
            }
            if matches!(status, 429 | 502 | 503 | 504) && failures < e.retries {
                delay(failures, Some(h)).await;
                failures += 1;
                continue;
            }
            if matches!(status, 401 | 403 | 407 | 429 | 451) {
                p.kind = Kind::AccessDenied;
                return Err(Error::Denied("HTTP access or rate limit"));
            }
            if !(200..300).contains(&status) {
                p.kind = Kind::ErrorResponse;
                return Err(Error::Network(format!("HTTP {status}")));
            }
            let h = h.clone();
            let mime = header(&h, "content-type")
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !mime.is_empty()
                && !mime.starts_with("text/")
                && !mime.contains("json")
                && !mime.contains("xml")
                && !mime.contains("html")
            {
                p.kind = Kind::UnsupportedBinary;
                return Err(Error::Unsupported("binary content".into()));
            }
            let enc = header(&h, "content-encoding")
                .unwrap_or_default()
                .to_ascii_lowercase();
            let limit = e.max_response_bytes.min(e.max_memory_bytes / 8);
            let previous_bytes = p.metrics.network_bytes;
            let wire = Arc::new(AtomicU64::new(0));
            let counter = wire.clone();
            let stream = res
                .bytes_stream()
                .map_err(|err| std::io::Error::other(err.without_url()))
                .and_then(move |b| {
                    let n = counter.fetch_add(b.len() as u64, Ordering::Relaxed) + b.len() as u64;
                    std::future::ready(if n > limit as u64 {
                        Err(std::io::Error::other("encoded limit"))
                    } else {
                        Ok(b)
                    })
                });
            let source = BufReader::new(tokio_util::io::StreamReader::new(stream));
            let mut reader: Box<dyn AsyncRead + Send + Unpin> = match enc.as_str() {
                "gzip" => Box::new(GzipDecoder::new(source)),
                "br" => Box::new(BrotliDecoder::new(source)),
                "" | "identity" => Box::new(source),
                _ => return Err(Error::Unsupported("content encoding".into())),
            };
            let mut buf = [0u8; 16384];
            let mut bytes = Vec::new();
            loop {
                let read = reader.read(&mut buf).await;
                p.metrics.network_bytes = previous_bytes + wire.load(Ordering::Relaxed);
                if wire.load(Ordering::Relaxed) > limit as u64 {
                    return Err(Error::Budget("encoded response"));
                }
                let n = read?;
                if n == 0 {
                    break;
                }
                let offset = bytes.len();
                if n > limit - offset {
                    return Err(Error::Budget("decoded response"));
                }
                bytes.extend_from_slice(&buf[..n]);
                p.metrics.decoded_bytes = bytes.len();
                if mime.contains("html") && offset < 65536 {
                    let chunk = String::from_utf8_lossy(&bytes[offset.saturating_sub(12)..])
                        .to_ascii_lowercase();
                    for tag in ["<meta", "<a ", "<h1", "<script", "</title>"] {
                        if chunk.contains(tag) && p.events.len() < 64 {
                            p.events.push(format!("element_discovered:{tag}"));
                            p.metrics.useful_ms.get_or_insert_with(|| ms(start));
                        }
                    }
                    if r.goal == Goal::ExtractTitle
                        && r.output.format != Format::Html
                        && chunk.contains("</title>")
                        && crate::semantic::closed_title(&decode(&bytes, &mime))
                    {
                        p.metrics.early_stop = header(&h, "content-length")
                            .and_then(|v| v.parse::<u64>().ok())
                            .is_none_or(|length| length > wire.load(Ordering::Relaxed))
                            || !enc.is_empty();
                        break;
                    }
                }
            }
            let mut entry = Entry {
                body: decode(&bytes, &mime),
                mime,
                url: url.to_string(),
                stored: 0,
                expires: 0,
                modified: None,
                etag: None,
                wire: wire.load(Ordering::Relaxed),
                decoded: bytes.len(),
            };
            let store =
                redirects == 0 && status == 200 && !p.metrics.early_stop && entry.policy(&h);
            return Ok((entry, store));
        }
    }
}
fn decode(bytes: &[u8], mime: &str) -> String {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_ascii_lowercase();
    let label = mime
        .split_once("charset=")
        .or_else(|| {
            if mime.contains("html") {
                head.split_once("charset=")
            } else {
                None
            }
        })
        .and_then(|(_, s)| {
            s.trim_start_matches([' ', '\'', '"'])
                .split([' ', ';', '\'', '"', '>'])
                .next()
        })
        .and_then(|s| encoding_rs::Encoding::for_label(s.as_bytes()))
        .unwrap_or(encoding_rs::UTF_8);
    label.decode(bytes).0.into_owned()
}
async fn delay(n: u8, h: Option<&HeaderMap>) {
    let now = SystemTime::now();
    let retry = h.and_then(|v| header(v, "retry-after")).and_then(|s| {
        s.parse::<u64>()
            .ok()
            .map(Duration::from_secs)
            .or_else(|| httpdate::parse_http_date(&s).ok()?.duration_since(now).ok())
    });
    let jitter = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos()
        % 101;
    tokio::time::sleep(
        retry
            .unwrap_or(Duration::from_millis((100 << n.min(6)) + jitter as u64))
            .min(Duration::from_secs(3601)),
    )
    .await
}

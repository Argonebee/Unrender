use axum::{
    Router,
    http::{HeaderMap, StatusCode},
    response::{Html, Redirect},
    routing::get,
};
use serde_json::json;
use std::{io::Write, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use unrender::*;

async fn fixtures() -> String {
    let app=Router::new()
 .route("/robots.txt",get(||async{"User-agent: Unrender\nDisallow: /private\n"}))
 .route("/private",get(||async{"restricted by policy"}))
 .route("/",get(||async{Html("<title>A &amp; B</title><nav>Skip me</nav><main><h1>Fresh</h1><p>Only $15, not $50</p><a href='/x'>Next</a><div hidden>secret</div></main><script>0</script>")}))
 .route("/json",get(||async{axum::Json(json!({"price":19,"name":"Blue"}))}))
 .route("/structured",get(||async{Html(r#"<script type="application/ld+json">{"name":"Desk","price":39.5}</script><div id="root">Loading...</div><script>0</script>"#)}))
 .route("/redirect",get(||async{Redirect::temporary("/")}))
 .route("/denied",get(||async{StatusCode::FORBIDDEN}))
 .route("/empty",get(||async{StatusCode::NO_CONTENT}))
 .route("/delay",get(||async{tokio::time::sleep(Duration::from_secs(2)).await;"late"}))
 .route("/cache",get(||async{([("cache-control","max-age=60")],"cached")}))
 .route("/nostore",get(||async{([("cache-control","no-store, max-age=60")],"private")}))
 .route("/etag",get(|h:HeaderMap|async move{
 if h["host"].to_str().is_ok()&&h.contains_key("if-none-match"){(StatusCode::NOT_MODIFIED,[("etag","\"one\"")],"")}else{(StatusCode::OK,[("etag","\"one\"")],"validated")}
 }))
 .route("/gzip",get(||async{
 let mut z=flate2::write::GzEncoder::new(Vec::new(),flate2::Compression::default());z.write_all(&vec![b'A';32000]).unwrap();
 ([("content-encoding","gzip"),("content-type","text/plain")],z.finish().unwrap())
 }))
 .route("/dynamic",get(||async{Html(r#"<title>Cart</title><div id="app">Loading…</div><script>
 setTimeout(()=>{document.querySelector('#app').innerHTML='<p id="count">'+(localStorage.getItem('cart')||'empty')+'</p><button id="buy">Buy</button><input id="box"><select id="color"><option>Red</option><option>Blue</option></select>';document.querySelector('#buy').onclick=()=>{localStorage.setItem('cart','paid');document.querySelector('#count').innerText='paid'}},50);
 </script>"#)}));
    let sock = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = sock.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(sock, app).await.unwrap() });
    format!("http://{addr}")
}
#[tokio::test]
async fn restricted_origins_require_direct_requests() {
    let allowed = fixtures().await;
    let other = fixtures().await;
    let browser = Builder {
        allowed_origins: vec![allowed.clone()],
        ..Builder::default()
    }
    .build()
    .unwrap();
    let mut request = Request::new(&allowed, Goal::ExtractTitle);
    assert!(matches!(
        browser.execute(request.clone()).await,
        Err(Error::Denied(_))
    ));
    request.execution.max_redirects = 0;
    let page = browser.execute(request.clone()).await.unwrap();
    assert_eq!(page.data, "A & B");
    request.url = format!("{allowed}/redirect");
    let redirect = browser.execute(request.clone()).await.unwrap();
    assert_eq!(redirect.status, Status::BudgetExceeded);
    assert_eq!(redirect.metrics.requests, 1);
    request.url = other;
    assert!(matches!(
        browser.execute(request).await,
        Err(Error::Denied(_))
    ));
    browser.close().await.unwrap();
}

#[tokio::test]
async fn robots_and_queue_budgets() {
    let root = fixtures().await;
    let b = engine();
    let mut r = Request::new(format!("{root}/private"), Goal::ExtractText);
    r.execution.respect_robots = true;
    let p = b.execute(r.clone()).await.unwrap();
    assert_eq!(p.status, Status::AccessDenied);
    assert_eq!(p.metrics.requests, 1);
    r.url = root.clone();
    r.execution.max_requests = 1;
    assert_eq!(
        b.execute(r.clone()).await.unwrap().status,
        Status::BudgetExceeded
    );
    r.execution.max_requests = 2;
    assert!(b.execute(r).await.unwrap().complete());
    let mut builder = Browser::builder();
    builder.max_concurrency = 1;
    builder.max_queue = 0;
    let pool = builder.build().unwrap();
    let mut slow = Request::new(format!("{root}/delay"), Goal::ExtractText);
    slow.execution.timeout_ms = 100;
    let (first, second) = tokio::join!(pool.execute(slow), async {
        tokio::time::sleep(Duration::from_millis(10)).await;
        pool.open(&root).await
    });
    assert_eq!(first.unwrap().status, Status::BudgetExceeded);
    assert!(second.unwrap().errors[0].contains("queue full"));
}

#[tokio::test]
async fn browser_policy_cannot_be_overridden_by_a_dynamic_page() {
    let url = format!("{}/dynamic", fixtures().await);
    let disabled = Browser::builder().browser_fallback(false).build().unwrap();
    assert!(!disabled.browser_available());
    let p = disabled.open(&url).await.unwrap();
    assert_eq!(p.status, Status::Partial);
    assert!(p.warnings.iter().any(|s| s.contains("unrender doctor")));
    let forced = Request::new(&url, Goal::Screenshot);
    assert_eq!(
        disabled.execute(forced).await.unwrap().status,
        Status::Unsupported
    );
    let b = engine();
    for settings in [
        Execution {
            browser_allowed: false,
            ..Execution::default()
        },
        Execution {
            javascript_allowed: false,
            ..Execution::default()
        },
        Execution {
            respect_robots: true,
            ..Execution::default()
        },
        Execution {
            mode: Mode::HttpOnly,
            ..Execution::default()
        },
    ] {
        let mut r = Request::new(&url, Goal::ExtractMainContent);
        r.execution = settings;
        let p = b.execute(r.clone()).await.unwrap();
        assert_eq!(p.status, Status::Partial, "{p:?}");
        assert_eq!(p.metrics.browser_fallbacks, 0);
        r.goal = Goal::Screenshot;
        let p = b.execute(r).await.unwrap();
        assert_eq!(p.status, Status::Unsupported);
        assert_eq!(p.metrics.requests, 0);
    }
    b.close().await.unwrap();
    disabled.close().await.unwrap();
}

#[tokio::test]
async fn capability_policy_and_learning() {
    let root = fixtures().await;
    let b = engine();
    let mut r = Request::new(root, Goal::ExtractText);
    r.execution.mode = Mode::LightweightOnly;
    assert_eq!(
        b.execute(r.clone()).await.unwrap().status,
        Status::Unsupported
    );
    r.execution.mode = Mode::HttpOnly;
    r.execution.required = vec![Capability::Layout];
    assert_eq!(
        b.execute(r.clone()).await.unwrap().status,
        Status::Unsupported
    );
    r.execution.required.clear();
    for _ in 0..4 {
        assert!(b.execute(r.clone()).await.unwrap().complete())
    }
    let next = b.execute(r.clone()).await.unwrap();
    assert_eq!(next.attempts[0].candidates[0].samples, 4);
    b.clear_history().await;
    assert_eq!(
        b.execute(r).await.unwrap().attempts[0].candidates[0].samples,
        0
    );
}

fn engine() -> Browser {
    Browser::builder().build().unwrap()
}
#[tokio::test]
async fn semantic_and_terminal() {
    let root = fixtures().await;
    let b = engine();
    let page = b.open(&root).await.unwrap();
    assert!(page.complete(), "{page:?}");
    assert_eq!(page.strategy, Strategy::Semantic);
    assert!(page.markdown().contains("Only $15, not $50"));
    assert!(!page.markdown().contains("secret"));
    assert_eq!(
        page.actions()[0].target.as_deref(),
        Some(format!("{root}/x").as_str())
    );
    assert_eq!(
        b.execute(Request::new(format!("{root}/redirect"), Goal::ExtractTitle))
            .await
            .unwrap()
            .data,
        "A & B"
    );
    assert_eq!(
        b.open(&format!("{root}/denied")).await.unwrap().status,
        Status::AccessDenied
    );
    assert_eq!(
        b.open(&format!("{root}/empty")).await.unwrap().status,
        Status::Partial
    );
    assert!(b.open("file:///etc/hosts").await.is_err());
    let r = Request::new(&root, Goal::Click);
    assert!(matches!(b.execute(r).await, Err(Error::Denied(_))));
}
#[tokio::test]
async fn schema_and_provenance() {
    let root = fixtures().await;
    let b = engine();
    for path in ["json", "structured"] {
        let mut r = Request::new(format!("{root}/{path}"), Goal::ExtractBySchema);
        r.execution.mode = Mode::HttpOnly;
        r.schema
            .insert("price".into(), json!({"type":"number","minimum":1}));
        let p = b.execute(r.clone()).await.unwrap();
        assert!(p.complete());
        assert_eq!(p.metrics.requests, 1);
        assert!(!p.provenance.is_empty());
        r.schema.insert("currency".into(), json!("string"));
        let p = b.execute(r).await.unwrap();
        assert_eq!(p.missing, ["currency"]);
        assert_eq!(p.completeness, 0.5);
        assert_eq!(p.status, Status::Partial);
    }
}
#[tokio::test]
async fn validators_and_isolation() {
    let root = fixtures().await;
    let b = engine();
    for path in ["cache", "etag", "nostore"] {
        let url = format!("{root}/{path}");
        let a = b.open(&url).await.unwrap();
        let c = b.open(&url).await.unwrap();
        assert_eq!(a.data, c.data);
        assert_eq!(c.metrics.cache_hit, path != "nostore");
        assert_eq!(c.metrics.requests, u32::from(path != "cache"));
        let mut r = Request::new(url, Goal::ExtractText);
        r.session = Some("private".into());
        assert!(!b.execute(r).await.unwrap().metrics.cache_hit);
    }
}
#[tokio::test]
async fn limits_and_cancellation() {
    let root = fixtures().await;
    let b = engine();
    let mut r = Request::new(format!("{root}/delay"), Goal::ExtractText);
    let c = CancellationToken::new();
    c.cancel();
    assert_eq!(
        b.execute_with_cancel(r.clone(), c).await.unwrap().status,
        Status::Cancelled
    );
    r.execution.timeout_ms = 30;
    assert_eq!(b.execute(r).await.unwrap().status, Status::BudgetExceeded);
    for path in ["gzip", "redirect"] {
        let mut r = Request::new(format!("{root}/{path}"), Goal::ExtractText);
        r.execution.max_requests = 1;
        r.execution.max_response_bytes = 500;
        assert_eq!(b.execute(r).await.unwrap().status, Status::BudgetExceeded)
    }
    let mut r = Request::new(root, Goal::ExtractText);
    r.output.max_tokens = 2;
    let p = b.execute(r).await.unwrap();
    assert!(p.truncated);
    assert!(p.metrics.token_estimate <= 2);
}
#[tokio::test]
async fn early_fragmented_title() {
    let sock = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", sock.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut conn, _) = sock.accept().await.unwrap();
        let mut recv = [0; 1024];
        let _ = conn.read(&mut recv).await.unwrap();
        conn.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 50000\r\n\r\n<!-- <title>bad</title> --><title>Caf\xc3").await.unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        conn.write_all(b"\xa9</tit").await.unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
        conn.write_all(b"le>").await.unwrap();
        tokio::time::sleep(Duration::from_secs(3)).await;
    });
    let mut r = Request::new(url, Goal::ExtractTitle);
    r.execution.timeout_ms = 1000;
    let p = engine().execute(r).await.unwrap();
    assert_eq!(p.data, "Café");
    assert!(p.metrics.early_stop);
}
#[cfg(feature = "chromium")]
#[tokio::test]
#[ignore = "requires a local Chromium-family executable"]
async fn live_browser() {
    let url = format!("{}/dynamic", fixtures().await);
    let b = engine();
    let mut r = Request::new(&url, Goal::ExtractMainContent);
    r.session = Some("a".into());
    let p = b.execute(r.clone()).await.unwrap();
    assert!(p.complete(), "{p:?}");
    assert_eq!(p.metrics.browser_fallbacks, 1);
    assert!(p.markdown().contains("empty"));
    r.goal = Goal::Click;
    r.selector = Some("#buy".into());
    r.execution.allowed_actions = vec![Goal::Click];
    let p = b.execute(r.clone()).await.unwrap();
    assert!(p.complete(), "{p:?}");
    assert!(p.metrics.browser_reused);
    assert!(
        b.diff("a").await.unwrap()["updated"]
            .to_string()
            .contains("paid")
    );
    r.revision = Some(1);
    assert!(b.execute(r.clone()).await.is_err());
    r.revision = None;
    for (g, sel, v) in [
        (Goal::Fill, "#box", "hello"),
        (Goal::Select, "#color", "Blue"),
    ] {
        r.goal = g;
        r.selector = Some(sel.into());
        r.value = Some(v.into());
        r.execution.allowed_actions = vec![g];
        assert!(b.execute(r.clone()).await.unwrap().complete());
    }
    r.selector = None;
    r.goal = Goal::Screenshot;
    let shot = b.execute(r.clone()).await.unwrap();
    assert!(
        shot.data["png_base64"]
            .as_str()
            .is_some_and(|s| s.starts_with("iVBOR")),
        "{:?}",
        shot.errors
    );
    r.goal = Goal::ExtractText;
    r.session = Some("b".into());
    let p = b.execute(r).await.unwrap();
    assert!(p.markdown().contains("empty"), "{p:?}");
    assert!(p.metrics.browser_reused);
    b.close_session("a").await.unwrap();
    assert!(b.snapshot("a").await.is_err());
    b.close().await.unwrap();
}
proptest::proptest! {
 #[test] fn foreign_schemes_are_rejected(s in "[a-z]{1,12}"){if s!="http"&&s!="https"{let u=format!("{s}://example.com/");let r=Request::new(u,Goal::ExtractText);let rt=tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();proptest::prop_assert!(rt.block_on(engine().execute(r)).is_err())}}
}

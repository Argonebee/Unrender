use super::*;
use axum::{Router, response::Html, routing::get};

#[tokio::test]
async fn all_launchers_missing_is_a_browser_error_before_navigation() {
    let tmp = tempfile::tempdir().unwrap();
    let mut engine = Browser::builder().build().unwrap();
    // Simulate executables disappearing between discovery and startup.
    let discovery = &mut Arc::get_mut(&mut engine.0).unwrap().pool.discovery;
    discovery.warnings.clear();
    discovery.candidates = vec![
        tmp.path().join("gone.exe"),
        tmp.path().join("also-gone.exe"),
    ];
    let request = Request::new("http://127.0.0.1:1/", Goal::Screenshot);
    let page = engine.execute(request).await.unwrap();
    assert_eq!(page.status, Status::Failed);
    assert_eq!(page.metrics.requests, 0);
    assert_eq!(page.warnings.len(), 1);
    assert!(page.errors[0].contains("2 launch attempt"));
    assert_eq!(engine.pool_metrics().await["idle_processes"], 0);
    engine.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires local Chromium"]
async fn failed_launch_falls_back_before_a_single_navigation_and_action() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let hits = Arc::new(AtomicUsize::new(0));
    let visits = hits.clone();
    let app = Router::new().route("/", get(move || async move {
        visits.fetch_add(1, Ordering::Relaxed);
        Html(r#"<button id="count" onclick="this.textContent=Number(this.textContent)+1">0</button>"#)
    }));
    let sock = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = sock.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(sock, app).await.unwrap() });
    let mut engine = Browser::builder().build().unwrap();
    assert!(engine.browser_available(), "run unrender doctor");
    let tmp = tempfile::tempdir().unwrap();
    let discovery = &mut Arc::get_mut(&mut engine.0).unwrap().pool.discovery;
    discovery.candidates.truncate(1);
    discovery.candidates.insert(0, tmp.path().join("gone.exe"));
    let mut r = Request::new(format!("http://{addr}/"), Goal::Click);
    r.execution.allowed_actions.push(Goal::Click);
    r.selector = Some("#count".into());
    r.session = Some("counter".into());
    let p = engine.execute(r.clone()).await.unwrap();
    assert!(p.complete(), "{p:?}");
    assert_eq!(p.data["text"], "1");
    assert!(
        p.events
            .iter()
            .any(|event| event == "browser_launch_failed")
    );
    assert_eq!(hits.load(Ordering::Relaxed), 1);
    // If a pinned session is lost we must never recreate it to retry a write.
    engine.0.pool.shutdown().await;
    let lost = engine.execute(r).await.unwrap();
    assert_eq!(lost.status, Status::Failed);
    assert!(lost.errors[0].contains("session lost"));
    assert!(!lost.events.iter().any(|e| e == "browser_started"));
    assert_eq!(hits.load(Ordering::Relaxed), 1);
    engine.close().await.unwrap();
    server.abort();
}

#[cfg(windows)]
#[test]
fn profile_cleanup_retries_while_a_file_is_locked() {
    use std::os::windows::fs::OpenOptionsExt;

    let profile = PrivateProfile::new().unwrap();
    let path = profile.path().to_owned();
    let file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .share_mode(0)
        .open(path.join("in-use"))
        .unwrap();
    let holder = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(750));
        drop(file);
    });
    drop(profile);
    holder.join().unwrap();
    assert!(!path.exists(), "temporary profile survived the file lock");
}

#[tokio::test]
#[ignore = "requires local Chromium"]
async fn process_failure_and_cancel_cleanup() {
    let sock = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = sock.local_addr().unwrap();
    let app=Router::new().route("/",get(||async{Html("<div id=app></div><script>document.querySelector('#app').innerText='Recovered'</script>")}));
    let server = tokio::spawn(async move { axum::serve(sock, app).await.unwrap() });
    let engine = Browser::builder().build().unwrap();
    let mut req = Request::new(format!("http://{addr}/"), Goal::ExtractMainContent);
    req.execution.mode = Mode::ChromiumOnly;
    let first = engine.execute(req.clone()).await.unwrap();
    assert!(first.complete(), "{:?}", first.errors);
    let worker = &engine.0.pool.workers[0];
    let first_profile = {
        let mut slot = worker.slot.lock().await;
        let proc = slot.as_mut().unwrap();
        proc.managed.child.kill().await.unwrap();
        proc.managed.profile.path().to_owned()
    };
    let second = engine.execute(req.clone()).await.unwrap();
    assert!(
        !first_profile.exists(),
        "lost browser left a temporary profile"
    );
    assert_eq!(second.data, "Recovered");
    assert!(!second.metrics.browser_reused);
    let profile = worker
        .slot
        .lock()
        .await
        .as_ref()
        .unwrap()
        .managed
        .profile
        .path()
        .to_owned();
    req.goal = Goal::WaitForText;
    req.value = Some("absent".into());
    let token = CancellationToken::new();
    let c = token.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(150)).await;
        c.cancel()
    });
    let p = engine.execute_with_cancel(req, token).await.unwrap();
    assert_eq!(p.status, Status::Cancelled);
    engine.close().await.unwrap();
    assert!(
        !profile.exists(),
        "cancelled session left a temporary profile"
    );
    server.abort();
}

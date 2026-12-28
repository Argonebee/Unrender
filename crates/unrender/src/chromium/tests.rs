use super::*;
use axum::{Router, response::Html, routing::get};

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
        std::thread::sleep(Duration::from_millis(50));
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

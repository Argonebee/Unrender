use super::*;
fn read(markup: &str, r: &Request) -> Page {
    let mut p = Page {
        final_url: "https://example.test/".into(),
        ..Page::default()
    };
    evaluate(r, markup, "text/html", &mut p).unwrap();
    p
}
#[test]
fn conflicts_and_inert_data() {
    let mut r = Request::new("https://example.test", Goal::ExtractBySchema);
    r.schema.insert("price".into(), json!("number"));
    let p = read(
        r#"<script type="application/ld+json">{"price":11}</script>
 <script type="application/json">{"price":21}</script>
 <script>document.title='executed'</script>"#,
        &r,
    );
    assert_eq!(p.missing, ["price"]);
    assert_eq!(p.status, Status::Partial);
    assert!(!p.warnings.is_empty());
}
#[test]
fn hidden_and_unsafe_targets() {
    let p = read(
        "<base href='/docs/'><p>safe <span hidden>hidden</span></p><input type=hidden><a href='javascript:void(0)'>button</a><a href='start'>Start</a>",
        &Request::new("https://example.test", Goal::ExtractText),
    );
    assert!(!p.markdown().contains("hidden"));
    assert_eq!(p.actions.len(), 2);
    assert!(p.actions[0].target.is_none());
    assert_eq!(
        p.actions[1].target.as_deref(),
        Some("https://example.test/docs/start")
    );
}
#[test]
fn utf8_token_boundary() {
    let mut r = Request::default();
    r.output.max_tokens = 1;
    let mut p = Page {
        data: json!("a🥭next"),
        status: Status::Complete,
        ..Page::default()
    };
    compress(&r, &mut p);
    assert_eq!(p.data, "a");
    assert!(p.truncated);
    assert_eq!(p.status, Status::BudgetExceeded);
}
#[test]
fn fragment_without_main() {
    let p = read("<h1>Guide</h1><p>Use 12 kg</p>", &Request::default());
    assert_eq!(p.data, "# Guide\n\nUse 12 kg");
}

#[test]
fn scripted_placeholder_is_not_finished_content() {
    let html = "<title>Journal</title><nav>Journal</nav><main id=samples>Loading…</main><script>load()</script>";
    let mut r = Request::default();
    let p = read(html, &r);
    assert_eq!(p.kind, Kind::ClientRenderedShell);
    assert_eq!(p.status, Status::Partial);
    r.goal = Goal::ExtractBySelector;
    r.selector = Some("#samples".into());
    assert_eq!(read(html, &r).status, Status::Partial);
    // A title, a real selector match and static text are still useful without rendering.
    r.selector = Some("nav".into());
    assert!(read(html, &r).complete());
    r.goal = Goal::ExtractTitle;
    assert!(read(html, &r).complete());
    assert!(read("<main>Loading…</main>", &Request::default()).complete());
}

use crate::*;
use scraper::{ElementRef, Html, Selector};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

fn select<'a>(doc: &'a Html, css: &str) -> Vec<ElementRef<'a>> {
    Selector::parse(css)
        .map(|s| doc.select(&s).collect())
        .unwrap_or_default()
}
fn clean(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
// Keep in sync with the live DOM readiness check in page.js.
fn placeholder(s: &str) -> bool {
    matches!(
        s.trim_end_matches(['.', '…', ' '])
            .to_ascii_lowercase()
            .as_str(),
        "" | "loading" | "please wait" | "loading application"
    )
}
fn ignored(e: ElementRef) -> bool {
    matches!(
        e.value().name(),
        "script" | "style" | "template" | "noscript" | "svg" | "head"
    ) || e.attr("hidden").is_some()
        || e.attr("aria-hidden") == Some("true")
        || e.attr("type") == Some("hidden")
}
fn visible(e: ElementRef) -> bool {
    !ignored(e) && !e.ancestors().filter_map(ElementRef::wrap).any(ignored)
}
fn text(e: ElementRef) -> String {
    clean(
        &e.descendants()
            .filter_map(|n| {
                let t = n.value().as_text()?;
                (!n.ancestors()
                    .filter_map(ElementRef::wrap)
                    .take_while(|v| *v != e)
                    .any(ignored))
                .then_some(t.to_string())
            })
            .collect::<Vec<_>>()
            .join(" "),
    )
}
pub(crate) fn closed_title(s: &str) -> bool {
    let Some((prefix, _)) = s
        .to_ascii_lowercase()
        .rsplit_once("</title>")
        .map(|(a, b)| (a.len(), b.len()))
    else {
        return false;
    };
    let doc = Html::parse_document(&s[..prefix]);
    select(&doc, "head > title")
        .first()
        .is_some_and(|e| !text(*e).is_empty())
}
fn resolve(base: &url::Url, s: &str) -> Option<String> {
    let url = base.join(s).ok()?;
    web_url(url.as_str()).ok().map(Into::into)
}
fn node(e: ElementRef, base: &url::Url, index: usize) -> Node {
    let tag = e.value().name();
    let id = e
        .attr("id")
        .map(|id| format!("#{id}"))
        .unwrap_or_else(|| format!("{tag}-{index}"));
    let target = e
        .attr("href")
        .or_else(|| e.attr("src"))
        .or_else(|| e.attr("action"))
        .and_then(|v| resolve(base, v));
    let mut attributes = BTreeMap::new();
    for key in [
        "name",
        "placeholder",
        "type",
        "role",
        "aria-label",
        "disabled",
        "checked",
        "method",
        "for",
        "alt",
        "title",
        "selected",
        "required",
    ] {
        if let Some(v) = e.attr(key) {
            attributes.insert(key.to_string(), v.to_string());
        }
    }
    let content = e
        .attr("aria-label")
        .or_else(|| e.attr("alt"))
        .or_else(|| e.attr("placeholder"))
        .map(clean)
        .unwrap_or_else(|| text(e));
    Node {
        id,
        role: tag.to_string(),
        text: content,
        target,
        attributes,
    }
}
fn normalize(v: Value) -> Value {
    match v {
        Value::String(s) if s.trim().is_empty() => Value::Null,
        Value::Array(a) if a.is_empty() => Value::Null,
        Value::Object(o) if o.is_empty() => Value::Null,
        v => v,
    }
}
fn satisfies(v: &Value, rule: &Value) -> bool {
    let ty = rule
        .as_str()
        .or_else(|| rule["type"].as_str())
        .unwrap_or("");
    let typed = match ty {
        "string" => v.as_str().is_some_and(|s| !s.trim().is_empty()),
        "number" => v.is_number(),
        "integer" => v.is_i64() || v.is_u64(),
        "boolean" => v.is_boolean(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        _ => false,
    };
    typed
        && rule["minimum"]
            .as_f64()
            .is_none_or(|n| v.as_f64().is_some_and(|x| x >= n))
        && rule["maximum"]
            .as_f64()
            .is_none_or(|n| v.as_f64().is_some_and(|x| x <= n))
        && rule["minLength"]
            .as_u64()
            .is_none_or(|n| v.as_str().is_some_and(|s| s.chars().count() >= n as usize))
        && rule["enum"].as_array().is_none_or(|a| a.contains(v))
}
fn find<'a>(v: &'a Value, key: &str, out: &mut Vec<&'a Value>) {
    if let Some(value) = v.get(key)
        && !out.contains(&value)
        && out.len() < 8
    {
        out.push(value)
    }
    match v {
        Value::Array(a) => {
            for v in a {
                find(v, key, out)
            }
        }
        Value::Object(o) => {
            for v in o.values() {
                find(v, key, out)
            }
        }
        _ => {}
    }
}
fn schema(r: &Request, sources: &[(String, Value)], p: &mut Page) -> Value {
    let mut obj = serde_json::Map::new();
    for (key, rule) in &r.schema {
        let mut values = Vec::new();
        for (path, v) in sources {
            let mut found = Vec::new();
            find(v, key, &mut found);
            for val in found {
                if satisfies(val, rule) && !values.contains(&val) {
                    values.push(val);
                    p.provenance.push(format!("{key} @ {path}"))
                }
            }
        }
        if values.len() == 1 {
            obj.insert(key.clone(), values[0].clone());
        } else {
            if values.len() > 1 {
                p.warnings.push(format!("conflicting values for {key}"))
            }
            p.missing.push(key.clone());
        }
    }
    p.completeness = obj.len() as f64 / r.schema.len() as f64;
    Value::Object(obj)
}
fn structured(doc: &Html, p: &mut Page) -> Vec<(String, Value)> {
    let mut sources = vec![];
    for (i, e) in select(
        doc,
        "script[type='application/ld+json'],script[type='application/json'],script#__NEXT_DATA__",
    )
    .into_iter()
    .enumerate()
    {
        match serde_json::from_str::<Value>(&e.text().collect::<String>()) {
            Ok(v) => {
                if !sources.iter().any(|(_, x)| x == &v) {
                    sources.push((format!("script[{i}]"), v))
                }
            }
            Err(_) => p
                .warnings
                .push(format!("invalid embedded JSON at script[{i}]")),
        }
    }
    for e in select(doc, "[itemprop],meta[property],[data-price],[data-name]") {
        let mut obj = serde_json::Map::new();
        if let Some(k) = e.attr("itemprop").or_else(|| e.attr("property")) {
            let value = e
                .attr("content")
                .or_else(|| e.attr("href"))
                .map(String::from)
                .unwrap_or_else(|| text(e));
            obj.insert(k.to_string(), json!(value));
        }
        for (k, v) in e.value().attrs() {
            if let Some(key @ ("name" | "price" | "currency")) = k.strip_prefix("data-") {
                obj.insert(key.into(), json!(v));
            }
        }
        if !obj.is_empty() {
            sources.push(("HTML attributes".into(), Value::Object(obj)))
        }
    }
    sources
}
fn html(r: &Request, src: &str, p: &mut Page) -> Result<Value> {
    let doc = Html::parse_document(src);
    let url = web_url(&p.final_url)?;
    let base = select(&doc, "base[href]")
        .first()
        .and_then(|e| url.join(e.attr("href")?).ok())
        .unwrap_or(url);
    let title = select(&doc, "head title")
        .first()
        .map(|e| text(*e))
        .unwrap_or_default();
    // A title-only goal can avoid walking the rest of a large document.
    if r.goal == Goal::ExtractTitle
        && !title.is_empty()
        && r.output.format != Format::Html
        && r.session.is_none()
    {
        p.kind = Kind::StaticHtml;
        p.evidence.push("title available in document head".into());
        p.provenance.push("head > title".into());
        return Ok(json!(title));
    }
    let all = select(&doc, "body")
        .first()
        .map(|e| text(*e))
        .unwrap_or_default();
    let scripts = !select(
        &doc,
        "script:not([type='application/json']):not([type='application/ld+json'])",
    )
    .is_empty();
    let main = select(&doc, "main,article,[role=main]").first().copied();
    let root = select(&doc, "#app,#root,#__next,[data-reactroot],app-root")
        .first()
        .copied();
    // Navigation and footer text can surround an app that has not rendered yet.
    let loading = placeholder(&all)
        || (root.is_some() && all.len() < 32 && all.to_ascii_lowercase().starts_with("loading"))
        || (scripts && main.or(root).is_some_and(|e| placeholder(&text(e))));
    let embedded=!select(&doc,"script[type='application/json'],script[type='application/ld+json'],#__NEXT_DATA__,[itemprop],meta[property],[data-price],[data-name]").is_empty();
    let shell = scripts && loading;
    p.kind = if shell {
        Kind::ClientRenderedShell
    } else if scripts && embedded {
        Kind::HybridApplication
    } else if scripts {
        Kind::ServerRenderedHtml
    } else {
        Kind::StaticHtml
    };
    p.evidence.push(format!(
        "text_bytes={} scripts={scripts} app_root={} placeholder={loading} structured={embedded}",
        all.len(),
        root.is_some()
    ));
    let mut snap = Snapshot {
        title: title.clone(),
        url: p.final_url.clone(),
        ..Snapshot::default()
    };
    let mut ids = HashSet::new();
    let mut markdown = vec![];
    let mut seen = HashSet::new();
    let tags = "h1,h2,h3,h4,h5,h6,p,li,pre,blockquote,a[href],img,table,form,input,button,select,textarea,label,nav,[role]";
    let mut semantic_bytes = 0usize;
    for (i, e) in select(&doc, tags).into_iter().enumerate() {
        if !visible(e) {
            continue;
        }
        if i >= 20000 {
            return Err(Error::Budget("semantic elements"));
        }
        let mut n = node(e, &base, i);
        semantic_bytes = semantic_bytes.saturating_add(
            n.text.len() + n.attributes.values().map(String::len).sum::<usize>() + 256,
        );
        if semantic_bytes > r.execution.max_memory_bytes / 8 {
            return Err(Error::Budget("semantic memory estimate"));
        }
        if !ids.insert(n.id.clone()) {
            n.id = format!("{}-{i}", n.role)
        }
        let t = n.role.as_str();
        if matches!(t, "a" | "input" | "button" | "textarea" | "form" | "select")
            || e.attr("role") == Some("button")
        {
            n.attributes.insert(
                "action".into(),
                match t {
                    "a" if n.target.is_some() => "navigate",
                    "form"
                        if e.attr("method")
                            .is_none_or(|m| m.eq_ignore_ascii_case("get")) =>
                    {
                        "get_form"
                    }
                    "input" | "textarea" => "fill",
                    "select" => "select",
                    _ => "browser_click",
                }
                .into(),
            );
            snap.actions.push(n.clone())
        }
        if matches!(
            t,
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "li" | "pre" | "blockquote"
        ) && !n.text.is_empty()
            && main.is_none_or(|m| e.ancestors().any(|a| a.id() == m.id()))
            && !e
                .ancestors()
                .filter_map(ElementRef::wrap)
                .any(|a| matches!(a.value().name(), "nav" | "footer" | "aside"))
        {
            let line = match t {
                "li" => format!("- {}", n.text),
                _ if t.starts_with('h') => format!(
                    "{} {}",
                    "#".repeat((t.as_bytes()[1] - b'0') as usize),
                    n.text
                ),
                _ => n.text.clone(),
            };
            if r.output.compression == Compression::Lossless || seen.insert(line.clone()) {
                markdown.push(line)
            }
        }
        snap.nodes.push(n)
    }
    p.actions = snap.actions.clone();
    p.snapshot = snap;
    p.provenance
        .push("HTML5 document, visibility estimated without layout".into());
    if r.output.format == Format::Html {
        return Ok(json!(src));
    }
    let group = |name: &str| {
        json!(
            p.snapshot
                .nodes
                .iter()
                .filter(|n| n.role == name)
                .collect::<Vec<_>>()
        )
    };
    Ok(match r.goal {
        Goal::ExtractTitle => json!(title),
        Goal::ExtractText if !shell => json!(all),
        Goal::ExtractMainContent | Goal::Navigate if !shell => {
            let content = main.map(text).unwrap_or(all);
            if r.output.format == Format::Markdown
                && !markdown.is_empty()
                && markdown.iter().map(String::len).sum::<usize>()
                    >= content.len().saturating_mul(2) / 3
            {
                json!(markdown.join("\n\n"))
            } else {
                json!(content)
            }
        }
        Goal::ExtractMetadata => {
            let mut map = BTreeMap::new();
            if !title.is_empty() {
                map.insert("title".to_owned(), title);
            }
            for e in select(&doc, "meta[content]") {
                if let (Some(k), Some(v)) = (
                    e.attr("name").or_else(|| e.attr("property")),
                    e.attr("content"),
                ) {
                    map.insert(k.into(), v.into());
                }
            }
            json!(map)
        }
        Goal::ExtractLinks => group("a"),
        Goal::ExtractImages => group("img"),
        Goal::ExtractForms => group("form"),
        Goal::ExtractTables => {
            let rows =
                Selector::parse("tr").map_err(|_| Error::Invalid("table selector".into()))?;
            let tables: Vec<_> = select(&doc, "table")
                .into_iter()
                .map(|e| {
                    e.select(&rows)
                        .map(|row| {
                            row.child_elements()
                                .filter(|c| matches!(c.value().name(), "td" | "th"))
                                .map(text)
                                .collect::<Vec<_>>()
                        })
                        .collect::<Vec<_>>()
                })
                .collect();
            json!(tables)
        }
        Goal::DiscoverActions => json!(p.actions),
        Goal::ExtractBySelector => {
            let css = Selector::parse(r.selector.as_deref().unwrap_or_default())
                .map_err(|_| Error::Invalid("CSS selector".into()))?;
            json!(
                doc.select(&css)
                    .map(text)
                    .filter(|s| !s.is_empty() && !(scripts && placeholder(s)))
                    .collect::<Vec<_>>()
            )
        }
        Goal::ExtractBySchema | Goal::ExtractStructuredData => {
            let sources = structured(&doc, p);
            if r.goal == Goal::ExtractBySchema {
                schema(r, &sources, p)
            } else {
                for (s, _) in &sources {
                    p.provenance.push(s.clone())
                }
                json!(sources.into_iter().map(|(_, v)| v).collect::<Vec<_>>())
            }
        }
        Goal::SearchWithinPage => search(&all, r),
        Goal::Snapshot if !shell => json!(p.snapshot),
        g if g.browser() => json!({"performed":g,"title":title,"text":all}),
        _ => Value::Null,
    })
}
fn search(s: &str, r: &Request) -> Value {
    let q = r.value.as_deref().unwrap_or_default().to_lowercase();
    json!(
        s.lines()
            .filter(|l| l.to_lowercase().contains(&q))
            .collect::<Vec<_>>()
    )
}
pub(crate) fn evaluate(r: &Request, body: &str, mime: &str, p: &mut Page) -> Result<()> {
    p.missing.clear();
    p.completeness = 0.;
    p.confidence = 0.;
    p.actions.clear();
    p.provenance.clear();
    p.snapshot = Snapshot::default();
    let s = body.trim();
    let data = if s.is_empty() {
        p.kind = Kind::EmptyResponse;
        Value::Null
    } else if mime.contains("json")
        || (mime.is_empty() && (s.starts_with('{') || s.starts_with('[')))
    {
        p.kind = Kind::Json;
        p.provenance.push("JSON response".into());
        let v: Value = serde_json::from_str(s)?;
        match r.goal {
            Goal::ExtractBySchema => schema(r, &[("$".into(), v)], p),
            Goal::SearchWithinPage => search(s, r),
            Goal::ExtractTitle => v["title"].clone(),
            Goal::ExtractMainContent
            | Goal::ExtractStructuredData
            | Goal::Navigate
            | Goal::ExtractText => v,
            _ => Value::Null,
        }
    } else if mime.contains("html")
        || (mime.is_empty() && s.starts_with('<') && !s.starts_with("<?xml"))
    {
        html(r, s, p)?
    } else {
        p.kind = if mime.contains("xml") || s.starts_with("<?xml") {
            Kind::Xml
        } else {
            Kind::PlainText
        };
        p.provenance.push("decoded response".into());
        match r.goal {
            Goal::ExtractText | Goal::ExtractMainContent | Goal::Navigate => json!(s),
            Goal::SearchWithinPage => search(s, r),
            _ => Value::Null,
        }
    };
    p.data = normalize(data);
    if r.goal != Goal::ExtractBySchema {
        p.completeness = if p.data.is_null() { 0. } else { 1. }
    }
    if p.data.is_null() && p.missing.is_empty() {
        p.missing.push(format!("{:?}", r.goal))
    }
    p.confidence = p.completeness * if p.provenance.is_empty() { 0. } else { 1. };
    p.status = if p.completeness > 0. && p.completeness >= r.execution.min_completeness {
        Status::Complete
    } else {
        Status::Partial
    };
    p.events
        .extend(["content_classified".into(), "data_extracted".into()]);
    Ok(())
}
pub(crate) fn compress(r: &Request, p: &mut Page) {
    if r.goal == Goal::Screenshot && p.complete() {
        p.actions.clear();
        return;
    }
    let max = r.output.max_tokens.saturating_mul(4);
    let size = |v: &Value| v.as_str().map_or_else(|| v.to_string().len(), str::len);
    if r.output.compression == Compression::Minimal || r.goal == Goal::DiscoverActions {
        if r.goal != Goal::DiscoverActions {
            p.omitted += p.actions.len();
        }
        p.actions.clear()
    }
    while !p.actions.is_empty()
        && size(&p.data) + serde_json::to_vec(&p.actions).map_or(0, |b| b.len()) > max
    {
        let n = p.actions.len().div_ceil(2);
        p.omitted += n;
        p.actions.truncate(p.actions.len() - n);
    }
    if size(&p.data) > max && !p.data.is_null() {
        p.truncated = true;
        match &mut p.data {
            Value::String(s) => {
                let mut end = max.min(s.len());
                while !s.is_char_boundary(end) {
                    end -= 1
                }
                s.truncate(end);
                p.omitted += 1
            }
            Value::Array(a) => {
                let mut used = 2;
                let n = a
                    .iter()
                    .take_while(|x| {
                        used += x.to_string().len() + 1;
                        used <= max
                    })
                    .count();
                p.omitted += a.len() - n;
                a.truncate(n)
            }
            _ => {
                p.data = Value::Null;
                p.omitted += 1
            }
        }
        if matches!(p.status, Status::Complete | Status::Partial) {
            p.status = Status::BudgetExceeded
        }
    }
    if p.omitted > 0 {
        p.truncated = true;
        p.warnings.push("content omitted by output settings; request a larger budget or retrieve the session snapshot".into());
    }
    p.metrics.token_estimate = (if p.data.is_null() { 0 } else { size(&p.data) }
        + if p.actions.is_empty() {
            0
        } else {
            serde_json::to_vec(&p.actions).map_or(0, |v| v.len())
        })
    .div_ceil(4)
}

#[cfg(test)]
mod tests;

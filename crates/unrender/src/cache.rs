use crate::*;
use reqwest::header::HeaderMap;
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
pub fn data_dir() -> Result<PathBuf> {
    directories::ProjectDirs::from("org", "Unrender", "Unrender")
        .map(|p| p.data_local_dir().to_owned())
        .ok_or_else(|| Error::Storage("no application directory".into()))
}
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub body: String,
    pub mime: String,
    pub url: String,
    pub etag: Option<String>,
    pub modified: Option<String>,
    pub stored: u64,
    pub expires: u64,
    pub wire: u64,
    pub decoded: usize,
}
pub(crate) fn header(h: &HeaderMap, name: &str) -> Option<String> {
    h.get(name)?.to_str().ok().map(str::to_owned)
}
impl Entry {
    pub fn policy(&mut self, h: &HeaderMap) -> bool {
        let directives = h
            .get_all("cache-control")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .collect::<Vec<_>>()
            .join(",")
            .to_ascii_lowercase();
        let mut ttl = 0;
        let mut revalidate = false;
        for d in directives.split(',').map(str::trim) {
            if d.starts_with("private") || d == "no-store" {
                return false;
            }
            if d.starts_with("no-cache") {
                revalidate = true
            }
            if let Some(v) = d.strip_prefix("max-age=") {
                ttl = v.trim_matches('"').parse::<u64>().unwrap_or_default()
            }
        }
        let age = header(h, "age").and_then(|s| s.parse().ok()).unwrap_or(0);
        self.stored = now();
        self.expires = self.stored.saturating_add(if revalidate {
            0
        } else {
            ttl.saturating_sub(age)
        });
        if let Some(tag) = header(h, "etag") {
            self.etag = Some(tag)
        }
        if let Some(date) = header(h, "last-modified") {
            self.modified = Some(date)
        }
        !h.contains_key("set-cookie")
            && !h.contains_key("vary")
            && (self.expires > self.stored || self.etag.is_some() || self.modified.is_some())
    }
}
pub struct Cache {
    entries: VecDeque<(String, Entry)>,
    limit: usize,
    #[cfg(feature = "sqlite")]
    db: Option<rusqlite::Connection>,
}
#[cfg(feature = "sqlite")]
fn storage(e: rusqlite::Error) -> Error {
    Error::Storage(e.to_string())
}
impl Cache {
    #[cfg(feature = "sqlite")]
    fn open_db(path: &std::path::Path) -> Result<rusqlite::Connection> {
        let c = rusqlite::Connection::open(path).map_err(storage)?;
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS entries (key TEXT PRIMARY KEY, body BLOB, stamp INTEGER)",
        )
        .map_err(storage)?;
        Ok(c)
    }
    pub fn new(persistent: bool, limit: usize) -> Result<Self> {
        #[cfg(not(feature = "sqlite"))]
        if persistent {
            return Err(Error::Unsupported("sqlite feature disabled".into()));
        }
        #[cfg(feature = "sqlite")]
        let db = if persistent {
            let path = data_dir()?;
            std::fs::create_dir_all(&path)?;
            Some(Self::open_db(&path.join("cache-v1.sqlite"))?)
        } else {
            None
        };
        Ok(Self {
            entries: VecDeque::new(),
            limit,
            #[cfg(feature = "sqlite")]
            db,
        })
    }
    pub(crate) fn get(&self, key: &str) -> Option<Entry> {
        if self.limit == 0 {
            return None;
        }
        if let Some((_, v)) = self.entries.iter().find(|(k, _)| k == key) {
            return Some(v.clone());
        }
        #[cfg(feature = "sqlite")]
        if let Some(db) = &self.db {
            let bytes: Vec<u8> = db
                .query_row(
                    "SELECT body FROM entries WHERE key=?1 AND length(body)<=?2",
                    rusqlite::params![key, self.limit as i64],
                    |r| r.get(0),
                )
                .ok()?;
            return serde_json::from_slice(&bytes).ok();
        }
        None
    }
    pub(crate) fn put(&mut self, key: String, value: Option<Entry>) -> Result<()> {
        if self.limit == 0 {
            return Ok(());
        }
        self.entries.retain(|(k, _)| k != &key);
        #[cfg(feature = "sqlite")]
        if let Some(db) = &mut self.db {
            let tx = db.transaction().map_err(storage)?;
            tx.execute("DELETE FROM entries WHERE key=?1", [&key])
                .map_err(storage)?;
            if let Some(e) = &value {
                let bytes = serde_json::to_vec(e)?;
                if bytes.len() <= self.limit {
                    tx.execute(
                        "INSERT INTO entries VALUES (?1,?2,?3)",
                        rusqlite::params![&key, bytes, now() as i64],
                    )
                    .map_err(storage)?;
                    tx.execute("DELETE FROM entries WHERE key IN (SELECT key FROM (SELECT key,sum(length(body)) OVER(ORDER BY stamp DESC,rowid DESC) total FROM entries) WHERE total>?1)",[self.limit as i64]).map_err(storage)?;
                }
            }
            tx.commit().map_err(storage)?;
        }
        if let Some(v) = value {
            self.entries.push_back((key, v))
        }
        while self.entries.len() > 128
            || self
                .entries
                .iter()
                .map(|(_, v)| v.body.len())
                .sum::<usize>()
                > self.limit
        {
            self.entries.pop_front();
        }
        Ok(())
    }
    pub fn stats(&self) -> Result<serde_json::Value> {
        #[cfg(feature = "sqlite")]
        if let Some(db) = &self.db {
            let (count, bytes): (i64, i64) = db
                .query_row(
                    "SELECT count(*),coalesce(sum(length(body)),0) FROM entries",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(storage)?;
            return Ok(
                serde_json::json!({"disk_entries":count,"disk_bytes":bytes,"memory_entries":self.entries.len()}),
            );
        }
        Ok(serde_json::json!({"memory_entries":self.entries.len()}))
    }
    pub fn clear(&mut self) -> Result<()> {
        self.entries.clear();
        #[cfg(feature = "sqlite")]
        if let Some(db) = &self.db {
            db.execute_batch("DELETE FROM entries; VACUUM;")
                .map_err(storage)?
        }
        Ok(())
    }
}

#[cfg(all(test, feature = "sqlite"))]
mod tests {
    use super::*;
    #[test]
    fn disk_roundtrip_and_purge() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.sqlite");
        let open = || Cache {
            db: Some(Cache::open_db(&file).unwrap()),
            entries: Default::default(),
            limit: 2048,
        };
        let mut cache = open();
        let entry = Entry {
            body: "body".into(),
            mime: "text/plain".into(),
            url: "https://fixture.invalid/".into(),
            etag: None,
            modified: None,
            stored: 1,
            expires: 2,
            wire: 4,
            decoded: 4,
        };
        cache.put("v1:key".into(), Some(entry)).unwrap();
        drop(cache);
        let mut cache = open();
        assert_eq!(cache.get("v1:key").unwrap().body, "body");
        cache.clear().unwrap();
        assert!(open().get("v1:key").is_none());
    }
}

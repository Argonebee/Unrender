use crate::*;
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Default, Clone)]
pub(crate) struct Session {
    pub current: Snapshot,
    pub previous: Snapshot,
    pub history: Vec<String>,
    pub pinned: bool,
    pub metrics: Metrics,
}
impl Session {
    pub fn save(&mut self, p: &mut Page) {
        p.revision = self.current.revision + 1;
        p.snapshot.revision = p.revision;
        p.snapshot.url = p.final_url.clone();
        if self.history.last() != Some(&p.final_url) {
            self.history.push(p.final_url.clone())
        }
        if self.history.len() > 100 {
            self.history.remove(0);
        }
        self.previous = std::mem::replace(&mut self.current, p.snapshot.clone());
        self.metrics = p.metrics.clone();
        self.pinned |= p.strategy == Strategy::Chromium;
    }
    pub fn diff(&self) -> Value {
        let a = &self.previous;
        let b = &self.current;
        let old: HashMap<_, _> = a.nodes.iter().map(|n| (&n.id, n)).collect();
        let new: HashMap<_, _> = b.nodes.iter().map(|n| (&n.id, n)).collect();
        let mut added = vec![];
        let mut updated = vec![];
        let mut removed = vec![];
        for n in &b.nodes {
            match old.get(&n.id) {
                Some(v) if a.url == b.url && v.role == n.role => {
                    if *v != n {
                        updated.push(json!({"id":n.id,"previous":v,"current":n}))
                    }
                }
                _ => added.push(n),
            }
        }
        for n in &a.nodes {
            if a.url != b.url || new.get(&n.id).is_none_or(|v| v.role != n.role) {
                removed.push(n)
            }
        }
        json!({"previous_revision":a.revision,"current_revision":b.revision,"added":added,"updated":updated,"removed":removed,"previous_url":a.url,"current_url":b.url,"actions_changed":a.actions!=b.actions,"title_changed":a.title!=b.title})
    }
}

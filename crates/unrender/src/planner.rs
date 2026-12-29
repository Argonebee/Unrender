use crate::*;
use std::collections::HashMap;
#[derive(Default)]
struct Sample {
    n: u64,
    ms: f64,
    success: f64,
    stamp: u64,
}
#[derive(Default)]
pub(crate) struct Planner {
    stats: HashMap<(String, Goal, Strategy), Sample>,
}
impl Planner {
    pub fn record(&mut self, origin: &str, g: Goal, s: Strategy, elapsed: f64, success: bool) {
        if self.stats.len() >= 2048 {
            self.stats.clear()
        }
        let a = self.stats.entry((origin.into(), g, s)).or_default();
        let w = if a.n == 0 { 1. } else { 0.25 };
        a.ms = a.ms * (1. - w) + elapsed * w;
        a.success = a.success * (1. - w) + f64::from(success) * w;
        a.n += 1;
        a.stamp = cache::now();
    }
    pub fn options(&self, r: &Request, origin: &str, candidates: &[Strategy]) -> Vec<Estimate> {
        let e = &r.execution;
        let weights = e.weights.unwrap_or(match e.mode {
            Mode::LowLatency => [8., 1., 1., 1., 1., 3., 2.],
            Mode::LowMemory => [1., 10., 1., 1., 1., 2., 1.],
            Mode::LowBandwidth => [1., 1., 1., 10., 1., 2., 1.],
            Mode::LowToken => [1., 1., 1., 1., 10., 2., 1.],
            Mode::MaximumCompatibility => [1., 1., 1., 1., 1., 50., 3.],
            _ => [2., 1., 1., 1., 1., 4., 2.],
        });
        let mut estimates = vec![];
        for &strategy in candidates {
            let [
                mut latency_ms,
                memory_mb,
                cpu_ms,
                network_kb,
                tokens,
                mut success,
            ]: [f64; 6] = match strategy {
                Strategy::Cache => [1., 1., 1., 0., 500., 0.99],
                Strategy::Http => [100., 2., 3., 100., 500., 0.82],
                Strategy::Semantic => [5., 6., 5., 0., 500., 0.9],
                Strategy::Embedded => [8., 8., 7., 0., 300., 0.9],
                Strategy::Chromium => [850., 192., 150., 900., 600., 0.97],
                _ => continue,
            };
            if memory_mb * 1048576. > e.max_memory_bytes as f64 {
                continue;
            }
            let mut samples = 0;
            if let Some(a) = self.stats.get(&(origin.to_string(), r.goal, strategy)) {
                samples = a.n;
                if samples >= 4 {
                    let w =
                        0.9 * 0.5_f64.powf(cache::now().saturating_sub(a.stamp) as f64 / 86400.);
                    latency_ms += w * (a.ms - latency_ms);
                    success += w * (a.success - success);
                }
            }
            if success < e.min_success {
                continue;
            }
            let fallback = if strategy == Strategy::Chromium {
                0.
            } else {
                (1. - success) * 0.85
            };
            let terms = [
                latency_ms / 1000.,
                memory_mb / 256.,
                cpu_ms / 200.,
                network_kb / 1024.,
                tokens / 4000.,
                1. - success,
                fallback,
            ];
            let cost = terms.into_iter().zip(weights).map(|(x, w)| x * w).sum();
            estimates.push(Estimate {
                strategy,
                latency_ms,
                memory_mb,
                cpu_ms,
                network_kb,
                tokens,
                success,
                fallback,
                cost,
                samples,
            })
        }
        estimates.sort_by(|a, b| a.cost.total_cmp(&b.cost));
        estimates
    }
}
pub(crate) fn browser_unavailable(r: &Request, available: bool) -> Option<&'static str> {
    let e = &r.execution;
    if e.respect_robots {
        Some("robots.txt checks require HTTP-only execution")
    } else if e.mode == Mode::HttpOnly || !e.browser_allowed || !e.javascript_allowed {
        Some("browser or JavaScript disabled by request settings")
    } else if !available {
        Some("Chromium disabled or missing; run unrender doctor and check UNRENDER_CHROMIUM")
    } else {
        None
    }
}
pub(crate) fn eligible(
    r: &Request,
    pinned: bool,
    installed: bool,
    fresh: bool,
) -> Result<Vec<Strategy>> {
    let e = &r.execution;
    if e.mode == Mode::LightweightOnly {
        return Err(Error::Unsupported("lightweight backend unavailable".into()));
    }
    let needs = pinned
        || r.goal.browser()
        || matches!(e.mode, Mode::ChromiumOnly | Mode::BrowserOnly)
        || e.required
            .iter()
            .any(|c| !matches!(c, Capability::Network | Capability::Dom));
    let unavailable = browser_unavailable(r, installed);
    let mut list = vec![];
    if !needs {
        if fresh {
            list.push(Strategy::Cache)
        }
        if e.max_requests > 0 {
            list.push(Strategy::Http)
        }
    }
    if unavailable.is_none() && e.max_requests > 0 {
        list.push(Strategy::Chromium)
    }
    if list.is_empty() {
        return Err(if e.max_requests == 0 {
            Error::Budget("request count")
        } else {
            Error::Unsupported(unavailable.unwrap_or("browser required").into())
        });
    }
    Ok(list)
}

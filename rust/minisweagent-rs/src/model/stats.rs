use std::sync::{Arc, LazyLock, Mutex};

#[derive(Clone, Debug, Default)]
pub struct ModelStats {
    pub cost: f64,
    pub calls: u64,
    pub cost_limit: f64,
    pub call_limit: u64,
}

pub type SharedModelStats = Arc<Mutex<ModelStats>>;

impl ModelStats {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads `MSWEA_GLOBAL_COST_LIMIT` and `MSWEA_GLOBAL_CALL_LIMIT`, as Python's
    /// `GlobalModelStats` does at import time.
    pub fn from_env() -> Self {
        Self {
            cost: 0.0,
            calls: 0,
            cost_limit: std::env::var("MSWEA_GLOBAL_COST_LIMIT")
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(0.0),
            call_limit: std::env::var("MSWEA_GLOBAL_CALL_LIMIT")
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(0),
        }
    }

    pub fn record(&mut self, cost: f64) -> anyhow::Result<()> {
        self.cost += cost;
        self.calls += 1;
        if (self.cost_limit > 0.0 && self.cost_limit < self.cost)
            || (self.call_limit > 0 && self.call_limit < self.calls + 1)
        {
            anyhow::bail!(
                "Global cost/call limit exceeded: ${:.4} / {}",
                self.cost,
                self.calls
            );
        }
        Ok(())
    }
}

/// The process-wide model stats (Python's `GLOBAL_MODEL_STATS`), shared by every model and
/// benchmark worker so the global cost/call limits apply across the whole run.
pub fn shared_stats() -> SharedModelStats {
    static GLOBAL: LazyLock<SharedModelStats> = LazyLock::new(|| {
        let stats = ModelStats::from_env();
        let silent = std::env::var("MSWEA_SILENT_STARTUP")
            .map(|value| !value.is_empty())
            .unwrap_or(false);
        if (stats.cost_limit > 0.0 || stats.call_limit > 0) && !silent {
            println!(
                "Global cost/call limit: ${:.4} / {}",
                stats.cost_limit, stats.call_limit
            );
        }
        Arc::new(Mutex::new(stats))
    });
    GLOBAL.clone()
}

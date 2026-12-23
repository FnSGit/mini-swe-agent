use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Default)]
pub struct ModelStats {
    pub cost: f64,
    pub calls: u64,
}

pub type SharedModelStats = Arc<Mutex<ModelStats>>;

impl ModelStats {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&mut self, cost: f64) {
        self.cost += cost;
        self.calls += 1;
    }
}

pub fn shared_stats() -> SharedModelStats {
    Arc::new(Mutex::new(ModelStats::new()))
}

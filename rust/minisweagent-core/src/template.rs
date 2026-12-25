use anyhow::Result;
use serde_json::Value;

pub trait TemplateRenderer: Send + Sync {
    fn render(&self, template: &str, vars: &Value) -> Result<String>;
}

use async_trait::async_trait;
use minisweagent_rs::CoreModel;
use minisweagent_rs::model::deterministic::DeterministicModel;
use minisweagent_rs::model::provider::ProviderModel;
use minisweagent_rs::model::sextant::SextantModel;
use minisweagent_rs::model::stats::SharedModelStats;
use minisweagent_rs::model::{LegacyModelAdapter, Model};
use minisweagent_rs::trajectory::Message;
use serde_json::{Map, Value, json};
use std::sync::Arc;

struct CustomModel;

#[async_trait]
impl Model for CustomModel {
    async fn query(&self, _messages: &[Message], _kwargs: &Value) -> anyhow::Result<Message> {
        Ok(
            Message::new("assistant", json!("")).with_extra(Map::from_iter([(
                "actions".into(),
                json!([{"command": "echo hi", "tool_call_id": "call_1"}]),
            )])),
        )
    }

    async fn query_text(&self, _messages: &[Message]) -> anyhow::Result<Message> {
        Ok(Message::new("assistant", json!("summary")))
    }

    fn format_message(&self, role: &str, content: Value, _extra: Map<String, Value>) -> Message {
        Message::new(role, content)
            .with_extra(Map::from_iter([("custom_format".into(), json!(true))]))
    }

    fn context_window(&self) -> usize {
        1000
    }

    fn get_template_vars(&self) -> Value {
        json!({})
    }

    fn serialize(&self) -> Value {
        json!({})
    }
}

#[test]
fn legacy_model_module_paths_remain_available() {
    let _: Option<ProviderModel> = None;
    let _: Option<SextantModel> = None;
    let _: Option<DeterministicModel> = None;
    let _: Option<SharedModelStats> = None;
}

#[tokio::test]
async fn legacy_adapter_forwards_format_message_and_normalizes_actions() {
    let adapter = LegacyModelAdapter::new(Arc::new(CustomModel));
    let message = CoreModel::format_message(&adapter, "system", json!("sys"), Map::new());
    assert_eq!(message.extra["custom_format"], true);
    let message = CoreModel::query(&adapter, &[], &json!({})).await.unwrap();
    assert_eq!(message.extra["tool_calls"][0]["function"]["name"], "bash");
}

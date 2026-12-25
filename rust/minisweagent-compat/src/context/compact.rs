use crate::context::{
    ContextInput, ContextManager, ContextResult, estimate_context_tokens, preserved_prefix,
};
use crate::trajectory::{JsonMap, Message};
use anyhow::{Context, Result};
use minijinja::{Environment, UndefinedBehavior};
use minisweagent_core::Model;
use serde_json::{Value, json};

pub const DEFAULT_PROMPT_TEMPLATE: &str = "Your context window is almost full, so the conversation so far will be replaced by a summary that you write now.\nWrite a detailed summary that allows you to continue working on the task without repeating any work that has already been done. It should be detailed enough to answer specific questions about what you did, what you found out, and why.\n\nOrganize your summary into these sections:\n\n1. Task: what you were asked to do, including all requirements and constraints.\n2. Approach: your overall plan and how you have gone about it so far.\n3. Key decisions: important choices you made, alternatives you considered, and why you rejected them.\n4. Files: every file you created, modified, or inspected (with full paths) and what changed in each.\n5. Code details: relevant functions, classes, variables, and commands, and what they do.\n6. Important outputs: command outputs, test results, and other observations you will need later.\n7. Errors: problems you ran into and how you resolved them (or that they are still unresolved).\n8. Current state and next steps: where you are now, what remains to be done, and what to do next.\n\nRespond with the summary only. Do not call any tools.";

pub const DEFAULT_SUMMARY_TEMPLATE: &str = "[Context compaction] Your earlier work on this task was replaced by the summary below to free up context space. The task description above still applies, and the state of the environment (files, installed packages, etc.) is unchanged. Continue working on the task from where you left off.\n\n<summary>\n{{ summary }}\n</summary>";

fn render(template: &str, context: &Value) -> Result<String> {
    let mut env = Environment::new();
    env.set_undefined_behavior(UndefinedBehavior::Strict);
    env.add_template_owned("template", template.to_string())
        .context("invalid template")?;
    env.get_template("template")?
        .render(context)
        .context("template rendering failed")
}

pub async fn prepare(
    manager: &mut ContextManager,
    input: &ContextInput<'_>,
    model: &dyn Model,
) -> Result<ContextResult> {
    let messages = {
        let mut messages = preserved_prefix(input.messages);
        if manager.start < input.messages.len() {
            messages.extend(input.messages[manager.start..].iter().cloned());
        }
        messages
    };
    let tokens = estimate_context_tokens(&messages);
    let threshold = manager.config.threshold * input.context_window as f64;
    if tokens.is_none() || (tokens.unwrap() as f64) < threshold {
        return Ok(ContextResult::unchanged(messages));
    }
    let prompt = render(&manager.config.prompt_template, input.template_vars)?;
    let request = model.format_message("user", Value::String(prompt), JsonMap::new());
    let mut query_messages = messages.clone();
    query_messages.push(request.clone());
    let response = model.query_text(&query_messages).await?;
    let summary = response
        .content
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_string();
    if summary.is_empty() {
        return Ok(ContextResult {
            messages,
            new_message: None,
            summary_response: Some(response),
            truncated: false,
            compacted: false,
        });
    }
    let mut summary_context = input.template_vars.as_object().cloned().unwrap_or_default();
    summary_context.insert("summary".into(), Value::String(summary));
    let content = render(
        &manager.config.summary_template,
        &Value::Object(summary_context),
    )?;
    let mut extra = JsonMap::new();
    extra.insert(
        "compaction".into(),
        json!({
            "replaced_messages": [manager.start, input.messages.len()],
            "request": request.to_value(),
            "response": response.to_value()
        }),
    );
    let new_message = Message::new("user", Value::String(content)).with_extra(extra);
    manager.start = input.messages.len();
    manager.n_compactions += 1;
    Ok(ContextResult {
        messages,
        new_message: Some(new_message),
        summary_response: Some(response),
        truncated: false,
        compacted: true,
    })
}

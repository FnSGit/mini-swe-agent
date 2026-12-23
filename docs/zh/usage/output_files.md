# 输出文件

!!! abstract "概览"

    mini-SWE-agent 以 JSON 格式保存运行结果。本页说明这些输出文件的结构。

## Trajectory 文件（`.traj.json`）

!!! warning "v2.0 格式变更"

    输出格式在 v2.0 中发生了变化（`trajectory_format: mini-swe-agent-1.1`）。更多信息请参阅 [v2 迁移指南](../advanced/v2_migration.md)。

!!! tip "查看 trajectory 文件"

    使用 [inspector](inspector.md) 可以交互式地浏览 trajectory 文件。

Trajectory 文件包含一次 agent 运行的完整历史，包括所有消息、配置和元数据。

### 结构

```json
{
  "info": {
    "model_stats": {
      "instance_cost": 0.05,  // total cost of API calls for this run
      "api_calls": 12  // number of API calls made
    },
    "config": {
      "agent": { ... },  // agent configuration
      "agent_type": "minisweagent.agents.default.DefaultAgent",
      "model": { ... },  // model configuration
      "model_type": "minisweagent.models.litellm_model.LitellmModel",
      "environment": { ... },  // environment configuration
      "environment_type": "minisweagent.environments.local.LocalEnvironment"
    },
    "mini_version": "2.0.0",  // version of mini-SWE-agent used
    "exit_status": "Submitted",  // final status (Submitted, LimitsExceeded, etc.)
    "submission": "..."  // final output/patch submitted by the agent (if any)
  },
  "messages": [  // full conversation history
    {"role": "system", "content": "..."},
    {"role": "user", "content": "..."},
    {"role": "assistant", "content": "..."},
    ...
  ],
  "trajectory_format": "mini-swe-agent-1.1"  // format version identifier
}
```


消息遵循 [OpenAI chat 格式](https://platform.openai.com/docs/api-reference/chat)，并额外增加了一个 `extra` 字段用于存放 mini-SWE-agent 的元数据。model 也可能在消息中添加其他字段（例如 `tool_calls`、`reasoning_content`）。

!!! note "支持 toolcall 的 model"
    使用基于 toolcall 的 model（例如 `LitellmToolcallModel`）时，role 会略有不同：assistant 消息用 `tool_calls` 代替 content，而 observation 消息使用 `role: "tool"` 并带有 `tool_call_id` 字段。

```json
// System message (agent instructions)
{"role": "system", "content": "You are a helpful assistant..."}

// User message (task description)
{"role": "user", "content": "Please solve this issue: ..."}

// Assistant message (model response with parsed actions)
{
  "role": "assistant",
  "content": "Let me check the files...\n\n```mswea_bash_command\nls -la\n```",
  "extra": {
    "actions": [{"command": "ls -la"}],  // parsed actions to execute
    "cost": 0.003,  // cost of this API call
    "timestamp": 1706000000.0,  // unix timestamp of when this message was created
    "response": { ... }  // raw API response
  }
}

// Observation message (execution result)
{
  "role": "user",
  "content": "<returncode>0</returncode>\n<output>\nfile1.py\nfile2.py\n</output>",
  "extra": {
    "returncode": 0,
    "timestamp": 1706000001.0
  }
}

// Final message (when agent submits)
{
  "role": "user",
  "content": "",
  "extra": {
    "exit_status": "Submitted",
    "submission": "diff --git a/file.py..."
  }
}
```


## `preds.json` 格式

predictions 文件以兼容 SWE-bench 评测的格式汇总所有 instance 的结果：

```json
{
  "owner__repo__123": {  // keyed by instance_id
    "model_name_or_path": "anthropic/claude-sonnet-4-5-20250929",  // model used
    "instance_id": "owner__repo__123",  // SWE-bench instance identifier
    "model_patch": "diff --git a/file.py b/file.py\n..."  // generated patch (unified diff)
  },
  ...
}
```

{% include-markdown "zh/_footer.md" %}

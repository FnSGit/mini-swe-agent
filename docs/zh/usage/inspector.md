# Inspector：浏览 agent trajectory

!!! abstract "概览"

    * `inspector` 是一个用于浏览 `.traj.json` 文件的工具，这些文件记录了 mini-SWE-agent 运行的历史。
    * 可以用 `mini-e i` 或 `mini-extra inspector` 快速启动它。
    * trajectory 文件格式参见[输出文件](output_files.md)。
    * 替代方案：[jless](https://jless.io/) 是一款出色的命令行 JSON 查看器，可用于浏览 trajectory。

<figure markdown="span">
  <div class="gif-container gif-container-styled" data-glightbox-disabled>
    <img src="https://github.com/SWE-agent/swe-agent-media/blob/main/media/mini/png/inspector.png?raw=true"
         data-gif="https://github.com/SWE-agent/swe-agent-media/blob/main/media/mini/gif/inspector.gif?raw=true"
         alt="inspector" data-glightbox="false" width="600" />
  </div>
</figure>

## 用法

```bash
# Find all .traj.json files recursively from current directory
mini-extra inspector
# or shorter
mini-e i
# Open the inspector for a specific file
mini-e i <path_to_traj.json>
# Search for trajectory files in a specific directory
mini-e i <path_to_directory>
```

## 按键绑定

- `q`：退出 inspector
- `h`/`LEFT`：上一步
- `l`/`RIGHT`：下一步
- `j`/`DOWN`：向下滚动
- `k`/`UP`：向上滚动
- `H`：上一条 trajectory
- `L`：下一条 trajectory
- `e`：在 [jless](https://jless.io/) 中打开当前步骤

### 常见问题

> 如何在屏幕上选择/复制文本？

按住 `Alt`/`Option` 键，然后用鼠标选择文本。

## 实现

inspector 基于 [textual](https://textual.textualize.io/) 实现。

??? note "实现"

    - [在 GitHub 上阅读](https://github.com/swe-agent/mini-swe-agent/blob/main/src/minisweagent/run/utilities/inspector.py)

    ```python linenums="1"
    --8<-- "src/minisweagent/run/utilities/inspector.py"
    ```

{% include-markdown "zh/_footer.md" %}

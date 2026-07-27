# fxxkai

[English](README.md) | [简体中文](README.zh-CN.md)

`fxxkai` 是一个本地规则优先的命令行助手，可纠正失败的 Shell 命令，也可把自然语言请求转换为可审查的命令。编译后的管理程序名为 `fxxkai`；安装 Shell 集成后，对外使用的函数名为 `fuck`。

当前版本支持 macOS 和 Linux，以及 Bash、Zsh、Fish。

> 本仓库目前未授予开源许可证。项目所有者有意暂缓选择许可证和发布软件包。

## 工作方式

`fuck` 有两种模式：

```sh
fuck
fuck 列出今天修改过的所有 JSON 文件
```

- 不带参数时，`fuck` 读取上一条命令及其退出状态，先运行项目自带的确定性本地规则；只有没有唯一且符合条件的本地结果时，才调用 AI。
- 带参数时，`fuck` 按原有顺序连接所有参数，作为自然语言意图交给已配置的 AI 提供商。

工具**绝不会为了获取输出而重新执行失败命令**。需要错误输出的规则会在输出不可用时跳过。

### 执行策略

风险完全由本地分类器判断。模型不能把命令标记为安全，也不能降低风险级别。

| 候选来源 | 普通风险 | 高风险 |
| --- | --- | --- |
| 唯一且符合条件的本地规则 | 不确认，直接授权 | 1 次风险确认 |
| AI | 1 次执行确认 | 2 次独立确认；第二次是最终高风险警告 |

这就是固定的 `0/1/1/2` 确认矩阵（依次为本地普通、AI 普通、本地高风险、AI 高风险）。

当 AI 返回多个候选时，候选选择与执行确认是两个独立步骤。每次确认都是“确认 / 取消”选择，并默认取消；高风险确认不要求输入或匹配固定短语。取消、模型输出无效、控制终端不可用或任何错误都会让授权命令 stdout 保持为空。

确认机制只能减少误执行，**不是沙箱，也不能证明命令安全**。

## 前置条件与构建

- 使用 [mise](https://mise.jdx.dev/) 安装项目固定的 Rust 工具链
- 运行时使用 `curl` 请求 OpenAI 兼容的 HTTPS 端点
- Bash、Zsh 或 Fish
- 仅在启用可选输出提供器时需要 `tmux`

```sh
mise trust
mise install
mise exec -- cargo build --release
install -m 755 target/release/fxxkai ~/.local/bin/fxxkai
```

确认 `~/.local/bin` 已加入 `PATH`，然后检查：

```sh
fxxkai doctor
```

Rust crate 刻意保持零第三方依赖。

## Shell 集成

以下命令只输出集成脚本，不修改文件：

```sh
fxxkai init bash
fxxkai init zsh
fxxkai init fish
```

自动安装并重新进入 Shell：

```sh
fxxkai shell install zsh
exec zsh
```

可将 `zsh` 换成 `bash` 或 `fish`。受管理的安装位置为：

- Bash：macOS 使用 `~/.bash_profile`，Linux 使用 `~/.bashrc`
- Zsh：`~/.zshrc`
- Fish：`$XDG_CONFIG_HOME/fish/conf.d/fxxkai.fish`，未设置 XDG 时位于 `~/.config` 下

Bash 和 Zsh 使用可精确识别的受管理区块，修改现有文件前会创建带时间戳的备份。Fish 使用一个由工具完全拥有的 `conf.d` 文件。安装可重复执行，并拒绝覆盖现有 `fuck` 函数、别名、被编辑的区块或冲突的 Fish 文件。

仅移除 fxxkai 管理的内容：

```sh
fxxkai shell uninstall zsh
```

卸载在修改现有启动文件前也会备份。若受管理内容被编辑，自动卸载会安全失败并要求人工检查。

生成的 Bash、Zsh、Fish 代码与交互语言无关。包装器只在二进制成功返回一条非空、单行、无控制字符的命令后才执行 `eval`。若 stdout 被污染，包装器调用内部的本地化错误渲染入口、执行零条命令并返回 `125`。

## 配置

配置路径为：

```text
$XDG_CONFIG_HOME/fxxkai/config.toml
~/.config/fxxkai/config.toml
```

创建并查看配置：

```sh
fxxkai config init
fxxkai config path
fxxkai config show
```

`show` 绝不会输出密钥。通过关闭回显的 TTY 提示保存密钥：

```sh
fxxkai config set-key
```

使用 `fxxkai config unset-key` 可移除保存在配置文件中的密钥。

普通命令行参数会进入 Shell 历史或进程列表，因此程序拒绝从 argv 接受 API 密钥。也可使用环境变量：

```sh
export FXXKAI_API_KEY='...'
```

示例配置：

```toml
version = 1
base_url = "https://api.openai.com/v1"
model = "your-provider-model"
structured_output = "auto"
timeout_seconds = 30
ai_enabled = true
tmux_capture = false
max_output_bytes = 16384
max_output_lines = 200
language = "auto"
```

设置非敏感值：

```sh
fxxkai config set model your-model
fxxkai config set base_url https://provider.example/v1
fxxkai config set structured_output auto
fxxkai config set ai_enabled false
fxxkai config set language zh-CN
```

专用环境变量覆盖项为：

- `FXXKAI_API_KEY`
- `FXXKAI_BASE_URL`
- `FXXKAI_MODEL`
- `FXXKAI_STRUCTURED_OUTPUT`
- `FXXKAI_TIMEOUT_SECONDS`
- `FXXKAI_AI_ENABLED`
- `FXXKAI_TMUX_CAPTURE`
- `FXXKAI_LANG`

### 交互语言

`language` 仅接受 `auto`、`zh-CN`、`en`，默认值为 `auto`。`FXXKAI_LANG` 可覆盖单次调用。有效语言按以下顺序解析：

1. `FXXKAI_LANG`
2. 配置文件中的 `language`
3. `LC_ALL`
4. `LC_MESSAGES`
5. `LANG`
6. 英文回退

`auto` 会规范化系统 locale；`zh_CN.UTF-8` 等中文 locale 选择简体中文，其他、缺失或无法识别的 locale 选择英文。显式但无效的 `FXXKAI_LANG` 或配置值会报错，不会静默继续回退。`fxxkai config show` 显示 `language`、`effective_language`、`language_source`，`fxxkai doctor` 也显示配置的语言设置、有效语言及来源。通过 `config set` 修改语言后，下一次调用生效。

Unix 上含密钥的配置必须仅允许所有者读写（`0600`）。除回环开发服务器外，程序拒绝明文 HTTP 端点。请求不跟随重定向，避免把凭据转发到另一个来源。

`structured_output = "auto"` 先尝试一次 JSON Schema；仅当提供商明确拒绝该能力时，才重试一次严格 JSON 模式。`"required"` 会直接安全失败；`"disabled"` 从严格 JSON 模式开始。所有模式仍使用相同的严格本地解码器和风险分类器。

设置 `ai_enabled = false` 后仍可使用确定性的本地纠正。自然语言生成或本地规则未命中时会返回清晰的“无操作”错误。

## 上一条命令与错误输出

Shell 函数在执行任何其他命令前保存上一条命令的状态，并从 Shell 历史读取命令。人类可读的候选、警告、提示和错误只写入控制终端或 stderr。完成所有确认后，二进制 stdout 恰好包含一条经过验证的单行授权命令，且末尾没有换行。包装器在当前父 Shell 中执行该命令，因此 `cd`、`export`、函数和别名可以影响当前会话。

错误输出是可选且有界的，来源顺序如下：

1. 内部 `fxxkai fix` 接口显式传入的输出文件或 stdin
2. 选择启用且有界的 `tmux capture-pane`
3. 无输出

高级集成调用者可将 `FXXKAI_OUTPUT_FILE` 指向上一条命令的输出文件。调用者负责文件生命周期，不能复用陈旧输出。

评估隐私影响后再启用 tmux 捕获：

```sh
fxxkai config set tmux_capture true
```

一个 pane 可能包含无关的敏感文本，因此该功能默认关闭。提供器失败只会变成“输出不可用”，绝不会触发命令重放。

## 本地规则

初始规则覆盖：

- 程序名与 Git 子命令拼写错误
- Git 缺失上游分支时输出的建议
- 相邻 `cd` 目标拼写纠正，以及显式的“创建后进入”候选
- 重复的命令词
- 部分软件包管理器权限错误
- 本地程序缺少可执行权限
- Git、Cargo、Docker、apt、npm 输出的有界精确建议

规则遇到命令替换、不支持的引号或复杂命令链时会跳过，而不是不确定地改写。依赖输出的规则会集中声明该要求。规则说明按当前交互语言渲染，但命令文本、资格判定、排名和风险提示与语言无关。

## AI、自带密钥与隐私边界

适配器面向 OpenAI 兼容的 Chat Completions，使用用户自己的 API 密钥（BYOK）。发送内容仅为最小化投影：当前模式、请求意图或失败命令、退出状态、Shell/OS、隐藏 HOME 的工作目录、相关程序名、软件包管理器，以及有界且脱敏的错误输出。

不会发送完整环境、完整 Shell 历史、任意文件内容或目录列表。API 密钥、类似授权头的行、常见敏感标签和密钥形状的 token 会从诊断与模型上下文中移除。默认不记录日志。

模型会被要求使用有效交互语言编写候选说明和拒绝原因，并被明确要求绝不翻译 Shell 命令源码。

响应必须是符合应用自有结构的严格 JSON：

```json
{
  "status": "ok",
  "candidates": [
    {
      "command": "ls -la",
      "explanation": "列出所有条目。"
    }
  ]
}
```

散文、代码围栏、拒绝、截断、未知字段、候选过多、字段过长、控制字符、多行命令或与当前 Shell 不兼容的语法都不可执行。

## 诊断

```sh
fxxkai doctor
```

Doctor 检查：

- `PATH` 中是否存在 `fxxkai`
- 当前 Shell 是否受支持
- 集成是已安装、缺失、冲突还是被编辑
- 配置是否有效，以及是否存在已脱敏的凭据
- 配置的语言设置、当前有效语言及其来源
- 已启用的可选 tmux 提供器是否可用

## 开发与测试

项目工具链固定在 [`mise.toml`](mise.toml)。

```sh
mise install
mise exec -- cargo fmt --all -- --check
mise exec -- cargo clippy --all-targets --all-features -- -D warnings
mise exec -- cargo test --all
git diff --check
```

测试覆盖策略与风险表、全部本地规则、凭据和配置权限、语言优先级与回退、严格响应解码、回环 mock HTTP 服务器、启动文件往返，以及每个已安装 Bash/Zsh/Fish 的真实 Shell 冒烟测试。环境中缺失的 Shell 会被报告为跳过。

## 卸载

先移除 Shell 集成：

```sh
fxxkai shell uninstall bash
fxxkai shell uninstall zsh
fxxkai shell uninstall fish
```

根据安装方式删除二进制，例如：

```sh
rm ~/.local/bin/fxxkai
```

如不再需要配置，可在人工确认路径与内容后删除 `$XDG_CONFIG_HOME/fxxkai` 或 `~/.config/fxxkai`。卸载命令本身只修改 fxxkai 精确管理的 Shell 内容。

## 架构

- `context`、`output`：有界的本地输入获取
- `rules`：确定性匹配、资格判定和排名
- `ai`、`json`：提供商传输和严格响应边界
- `candidate`、`risk`、`policy`：集中式执行契约
- `i18n`：locale 解析和英文/简体中文目录
- `ui`、`protocol`、`workflow`：呈现、确认与操作授权
- `shell`、`cli`：父 Shell 适配与管理命令

核心工作流依赖 AI 与 UI trait，因此测试可以在不执行候选命令的情况下证明调用次数、取消行为和 stdout 操作通道不变量。

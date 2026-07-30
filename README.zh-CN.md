# fxxkai

[English](README.md) | [简体中文](README.zh-CN.md)

`fxxkai` 是一个本地规则优先的命令行助手，可纠正失败的 Shell 命令，也可把自然语言请求转换为可审查的命令。编译后的管理程序名为 `fxxkai`；安装 Shell 集成后，对外使用的函数名为 `fuck`。

当前版本支持 x86_64 和 arm64 架构的 macOS、Linux，以及 Bash、Zsh、Fish。

> **发布状态：**分发机制目前仅在本地验证，尚无公开的 GitHub Release 或 Homebrew Tap。下文无需 Rust 的 curl 和 Homebrew 命令是计划中的公开接口，只有另行授权发布后才能使用。在此之前请使用[从源码构建](#从源码构建贡献者)。

本项目可由你选择按 MIT 或 Apache-2.0 许可证使用，详见
[`LICENSE-MIT`](LICENSE-MIT) 和 [`LICENSE-APACHE`](LICENSE-APACHE)。

## 工作方式

`fuck` 有两种确定的模式：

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

当 AI 返回多个候选时，候选选择与执行确认是两个独立步骤。每次确认都是“确认 / 取消”选择，并默认取消；高风险确认不要求输入或匹配固定短语。取消、模型输出无效、控制终端不可用或任何错误都会让授权命令通道保持为空。

确认机制只能减少误执行，**不是沙箱，也不能证明命令安全**。

## 无需 Rust 的安装方式（等待发布）

以下计划中的二进制安装方式都不需要 Rust、Cargo 或 mise。安装需要受支持的 macOS/Linux 主机、`curl`，以及 `sha256sum` 或 `shasum`。这里提前列出命令是为了审查已经过本地测试的发布接口；首次公开发布前，相关 URL 和 Tap 均不可用。

### 经校验的 curl 安装器

发布后，可用以下命令安装最新稳定版：

```sh
curl --disable --proto '=https' --proto-redir '=https' --tlsv1.2 \
  --location --fail --silent --show-error \
  https://github.com/NI7I3MN3HS/fxxkai/releases/latest/download/fxxkai-bootstrap.sh |
  sh
```

要固定安装某个稳定版本，请把精确的 `vX.Y.Z` 值设置在 `sh` 进程上：

```sh
curl --disable --proto '=https' --proto-redir '=https' --tlsv1.2 \
  --location --fail --silent --show-error \
  https://github.com/NI7I3MN3HS/fxxkai/releases/latest/download/fxxkai-bootstrap.sh |
  FXXKAI_VERSION=v0.1.0 sh
```

默认安装到当前用户可写的 `~/.local/bin`。必要时可在不使用 `sudo` 的情况下覆盖安装位置：

```sh
curl --disable --proto '=https' --proto-redir '=https' --tlsv1.2 \
  --location --fail --silent --show-error \
  https://github.com/NI7I3MN3HS/fxxkai/releases/latest/download/fxxkai-bootstrap.sh |
  FXXKAI_INSTALL_DIR="$HOME/bin" sh
```

curl 渠道的更新方式是重新运行同一条、安装最新稳定版的校验命令。引导脚本会把生成的安装器下载到私有临时目录，强制进行 SHA-256 校验，以原子方式安装，并在成功或失败时清理临时文件。它不会修改 `PATH` 或任何 Shell 启动文件。

### Homebrew

公开 Tap 建立后，可在 macOS 或 Linux 安装稳定公式：

```sh
brew install NI7I3MN3HS/tap/fxxkai
```

通过 Homebrew 更新：

```sh
brew upgrade fxxkai
```

稳定版会更新公式，预发布版不会。

### PATH 与安装验证

如果安装器提示目标目录不在 `PATH` 中，请把它报告的精确目录加入当前会话。使用 curl 默认目录时：

```sh
export PATH="$HOME/.local/bin:$PATH"
fxxkai --version
fxxkai doctor
```

确认内容后，再自行把 `PATH` 变更写入你拥有的启动文件。安装器有意把这个决定留给用户。

### Shell 集成

以下命令只输出全部生成的集成脚本，不修改文件：

```sh
fxxkai init bash
fxxkai init zsh
fxxkai init fish
```

为实际使用的 Shell 安装集成：

```sh
fxxkai shell install bash
fxxkai shell install zsh
fxxkai shell install fish
```

安装后启动新的 Shell。受管理的位置为：

- Bash：macOS 使用 `~/.bash_profile`，Linux 使用 `~/.bashrc`；
- Zsh：`~/.zshrc`；
- Fish：`$XDG_CONFIG_HOME/fish/conf.d/fxxkai.fish`，未设置 XDG 时位于
  `~/.config` 下。

Bash 和 Zsh 使用可精确识别的受管理区块，修改现有文件前会创建带时间戳的备份。Fish 使用一个由工具完全拥有的 `conf.d` 文件。安装可重复执行，并拒绝覆盖现有 `fuck` 函数、别名、被编辑的区块或冲突的 Fish 文件。

如果只想移除某一个受管理的 Shell 集成，同时保留 fxxkai：

```sh
fxxkai shell uninstall zsh
```

可将 `zsh` 换成 `bash` 或 `fish`。移除前也会备份现有启动文件；若受管理内容被编辑，操作会安全失败。

### 完整卸载

对于受支持的 curl 或 Homebrew 安装，请在 `fxxkai` 可执行文件仍存在时运行：

```sh
fxxkai uninstall
```

命令会先预检全部受管理的 Bash、Zsh、Fish 集成、安装收据、配置、带所有权标记的能力缓存，以及已识别的软件包或可执行文件。它会预览精确操作并只请求一次确认，默认选择取消。默认卸载会移除：

- 精确的 fxxkai 受管理 Shell 集成；
- 已识别渠道拥有的可执行文件或 Homebrew 软件包；
- 精确的 cargo-dist 安装收据；
- 仅在所有权标记与条目验证通过时删除
  `$XDG_CACHE_HOME/fxxkai/capabilities-v1`（或 `~/.cache` 回退路径）；
- 配置文件，包括其中保存的 API 密钥。

如需保留配置和已保存密钥，以便以后重新安装：

```sh
fxxkai uninstall --keep-config
```

`--keep-config` 仍会删除可丢弃的能力缓存。缓存中存在符号链接、未知条目、无效标记，或预览后快照发生变化时，整个卸载会安全失败。

Shell 备份和无关文件始终保留。对于 Homebrew，`fxxkai uninstall` 才是完整卸载路径，因为它会先移除 fxxkai 拥有的状态，再调用 Homebrew。以下命令只移除软件包，会留下配置与 Shell 集成：

```sh
brew uninstall fxxkai
```

### 安装与卸载故障排查

- **发布 URL 返回 404，或 Homebrew 找不到 Tap：**公开发布仍未完成。请从源码构建，不要换用未经审查的 URL。
- **出现 `fxxkai: command not found`：**把安装器报告的精确目录加入 `PATH`，打开新 Shell，再运行 `fxxkai doctor`。
- **缺少校验工具：**安装提供 `sha256sum` 的软件包，或使用受支持 macOS 自带的 `shasum`。两者都不存在时，引导脚本会拒绝安装；校验值不匹配时也会拒绝。
- **平台不受支持：**公开产物仅覆盖 x86_64 和 arm64 架构的 macOS 与 Linux。
- **完整卸载报告不支持的安装渠道或收据不匹配：**复制的二进制、源码构建、缺失或不匹配的收据，以及有歧义的可执行文件都绝不会自行删除。请对每个已安装的 Shell 运行 `fxxkai shell uninstall`，检查报告的路径，并仅在确认所有权后手动删除二进制。
- **完整卸载报告内容被编辑、路径是符号链接或存在未知文件：**预检会在任何变更前失败。请检查或恢复精确的受管理状态后重试；不要在未经检查时删除整个 fxxkai 目录。
- **后续卸载步骤失败：**fxxkai 会尝试恢复本次运行已做的变更；如果回滚不完整，会报告精确恢复路径。带时间戳的 Shell 备份不会被删除。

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
adaptive_enabled = true
adaptive_completions = true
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
fxxkai config set adaptive_enabled false
fxxkai config set adaptive_completions false
fxxkai config set language zh-CN
```

专用环境变量覆盖项为：

- `FXXKAI_API_KEY`
- `FXXKAI_BASE_URL`
- `FXXKAI_MODEL`
- `FXXKAI_STRUCTURED_OUTPUT`
- `FXXKAI_TIMEOUT_SECONDS`
- `FXXKAI_AI_ENABLED`
- `FXXKAI_ADAPTIVE_ENABLED`
- `FXXKAI_ADAPTIVE_COMPLETIONS`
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

`auto` 会规范化系统 locale；`zh_CN.UTF-8` 等中文 locale 选择简体中文，其他、缺失或无法识别的 locale 选择英文。显式但无效的环境变量或配置值会报错。`fxxkai config show` 和 `fxxkai doctor` 都会报告配置偏好、有效语言及来源。

Unix 上含密钥的配置必须仅允许所有者读写（`0600`）。除回环开发服务器外，程序拒绝明文 HTTP 端点。请求不跟随重定向，避免把凭据转发到另一个来源。

`structured_output = "auto"` 先尝试一次 JSON Schema；仅当提供商明确拒绝该能力时，才重试一次不带 Schema 的请求。`"required"` 会直接失败；`"disabled"` 从严格 JSON 模式开始。所有模式仍使用相同的严格本地解码器和风险分类器。

设置 `ai_enabled = false` 后仍可使用确定性的本地纠正。自然语言生成或本地规则未命中时会返回清晰的“无操作”错误。

## 上一条命令与错误输出

Shell 函数在执行任何其他命令前保存上一条命令的状态，并从 Shell 历史读取命令。人类可读界面只写入终端或 stderr。完成所有确认后，二进制 stdout 只包含一条经过验证的单行操作。包装器在当前 Shell 中执行它，因此 `cd`、`export`、函数和别名可以影响父会话。

即使有故障的二进制报告成功，包装器也会拒绝空值、多行值或带控制字符的 stdout。

错误输出是可选且有界的，来源顺序如下：

1. 内部 `fxxkai fix` 接口显式传入的输出文件或 stdin。
2. 选择启用且有界的 `tmux capture-pane`。
3. 无输出。

高级集成调用者可将 `FXXKAI_OUTPUT_FILE` 指向上一条命令的输出文件。调用者负责文件生命周期，不能复用陈旧输出。

评估隐私影响后再启用 tmux 捕获：

```sh
fxxkai config set tmux_capture true
```

一个 pane 可能包含无关的敏感文本，因此该功能默认关闭。提供器失败只会变成“输出不可用”，绝不会触发命令重放。

## 自适应本地纠正

失败的简单命令会先经过已审查的语义规则和版本感知的自适应引擎。引擎只检查失败命令涉及的可执行文件，依次尝试有效本地缓存、Usage KDL v2 和有界的常规 `--help`。它可以机械纠正程序名、子命令和选项拼写、选项位置、缺失分隔符、通过语法验证的重复 token、经过验证的错误输出建议，以及上下文参数。

清单按可执行文件身份和 locale 缓存在
`$XDG_CACHE_HOME/fxxkai/capabilities-v1` 或
`~/.cache/fxxkai/capabilities-v1`。依赖当前目录的结果绝不缓存。发现过程使用固定 argv、空 stdin、受控环境和严格的时间/输出上限；失败或歧义只会继续到现有的一次 AI 回退。

Bash 和 Zsh 使用静态 Usage/help 证据。当失败调用来自 Fish 且静态证据没有合格的唯一结果时，Fish 可针对这一条命令运行 `complete -C`。这与按下 Tab 类似，可能执行机器上已安装的补全代码。该过程有界，不接收 fxxkai 凭据变量，结果不持久化，并可通过 `adaptive_completions = false` 单独关闭。

设置 `adaptive_enabled = false`（或
`FXXKAI_ADAPTIVE_ENABLED=false`）可整体回退到已审查规则加 AI 的路径。`adaptive_completions = false` 会保留静态自适应发现，只关闭动态 Fish 求值。

### 保留的已审查规则

与自适应引擎并行保留的语义规则覆盖：

- 程序名与 Git 子命令拼写错误；
- Git 缺失上游分支时输出的建议；
- 相邻 `cd` 目标拼写纠正，以及显式的“创建后进入”候选；
- 部分软件包管理器权限错误；
- 本地程序缺少可执行权限；
- Git、Cargo、Docker、apt、npm 输出的有界精确建议。

规则遇到命令替换、不支持的引号或复杂命令链时会跳过，而不是不确定地改写。依赖输出的规则会集中声明该要求。说明按当前交互语言渲染；命令文本、资格判定、排名和风险分类不随语言改变。

## AI 与隐私边界

适配器面向 OpenAI 兼容的 Chat Completions，使用用户自己的 API 密钥（BYOK）。发送内容仅为最小化投影：当前模式、请求意图或失败命令、退出状态、Shell/OS、隐藏 HOME 的工作目录、相关程序名、软件包管理器，以及有界且脱敏的错误输出。

不会发送完整环境、完整 Shell 历史、任意文件内容或目录列表。API 密钥、类似授权头的行、常见敏感标签和密钥形状的 token 会从诊断与模型上下文中移除。发现的 Usage/help 清单、补全结果、缓存内容和原始本地路径不会加入 AI 请求。能力发现本身不会发起网络请求。默认不记录日志。

模型会被要求使用有效交互语言编写候选说明和拒绝原因。Shell 命令源码明确保持语言中立，绝不会翻译。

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

散文、代码围栏、拒绝、截断、未知字段、重复字段、候选过多、字段过长、控制字符、多行命令或与当前 Shell 不兼容的语法都不可执行。

## 诊断

```sh
fxxkai doctor
```

Doctor 检查：

- `PATH` 中是否存在 `fxxkai`；
- 当前 Shell 是否受支持；
- 集成是已安装、缺失、冲突还是被编辑；
- 配置是否有效，以及是否存在已脱敏的凭据；
- 配置的语言偏好、当前有效语言及其来源；
- 自适应/补全设置及其来源（默认值、配置或环境变量）；
- Usage、常规 help 与 Fish 补全来源是否可用；
- 隐藏 HOME/XDG 的能力缓存路径及有效、无效、临时条目数量；
- 已启用的可选 tmux 提供器是否可用。

## 从源码构建（贡献者）

源码构建需要 [`Cargo.toml`](Cargo.toml) 中 `rust-version` 指定的标准 Rust 工具链，并在运行时使用 `curl`。Rustup 是安装 Rust 的一种方式；不要求 mise。

```sh
cargo build --release
install -d "$HOME/.local/bin"
install -m 755 target/release/fxxkai "$HOME/.local/bin/fxxkai"
```

确认目标目录在 `PATH` 中，运行 `fxxkai doctor`，然后显式安装所需的 Shell 集成。

源码构建或手动复制的二进制没有受支持的分发收据，因此 `fxxkai uninstall` 会拒绝猜测自己拥有该可执行文件。请先用 `fxxkai shell uninstall` 移除受管理集成，再检查二进制的精确路径并手动删除。

### 开发检查

贡献者基线使用标准 Cargo 命令：

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all
git diff --check
```

安装了 Bash、Zsh、Fish 时，还应检查生成的集成脚本语法：

```sh
cargo run --quiet -- init bash | bash -n
cargo run --quiet -- init zsh | zsh -n
cargo run --quiet -- init fish | fish -n
```

运行时只有一个聚焦的解析依赖：关闭默认 feature 的 `kdl` 6.7.x，仅用于本地 Usage KDL v2。它采用 Apache-2.0 许可证，Rust 1.95 的 MSRV 低于本项目 Rust 1.97.1 的下限。严格的项目内 JSON 解析器仍负责缓存与 AI 协议边界。测试覆盖执行策略、本地/自适应规则、配置与凭据权限、本地化、严格响应解码、回环 HTTP 传输、受管理启动文件往返、完整卸载，以及环境中存在相应 Shell 时的真实 Shell 冒烟路径。

[`mise.toml`](mise.toml) 只是维护者本机安装固定 Rust 版本并运行相同 Cargo 检查的可选便利工具：

```sh
mise install
mise run check
```

贡献者和 CI 都不要求 mise。

## 维护者发布候选与正式发布

### 本地发布候选门禁

本仓库固定使用 `dist` 0.32.0。执行任何公开操作前：

1. 同步更新 Cargo 版本与 `CHANGELOG.md`；
2. 运行标准 Cargo 检查、生成的 Shell 语法检查、POSIX 引导安装器测试，以及完整卸载测试；
3. 检查生成的发布文件并审查不含敏感信息的计划：

   ```sh
   dist generate --check
   dist plan
   ```

4. 构建本机或 CI 构建器支持的全部目标；
5. 检查归档成员、两份许可证、各 SHA-256 值、统一的 `sha256.sum`、生成安装器的校验行为，以及 Homebrew 公式元数据；
6. 记录无法进行的物理平台检查，然后停止：不推送分支或标签，不创建 GitHub Release 或 Tap，不保存 Secret，也不发布公式。

本地门禁可以准备文件，但有意不执行任何发布操作。

### 延后的正式发布

正式发布是需要重新授权的独立任务，执行手册为：

1. 推送已审查的实现分支并通过非发布 CI；
2. 创建公开的 `NI7I3MN3HS/homebrew-tap`；
3. 配置 `HOMEBREW_TAP_TOKEN`，使用仅限写入该 Tap 的细粒度凭据，且不在源码或日志中暴露；
4. 确认发布提交、Cargo 版本与变更日志，然后创建带说明且不可变的 `vX.Y.Z` 标签；
5. 只推送该标签一次，由生成的工作流发布 GitHub Release、证明、产物和稳定版 Homebrew 公式；
6. 检查四个平台归档、安装器、校验值、许可证、发布说明、证明和公式，并在可用主机上执行无需 Rust 的 curl 与 Homebrew 全生命周期冒烟测试。

同一不可变提交的工作流失败后可以重试。产品或产物缺陷必须通过新的补丁版本修复；绝不移动已发布标签，也不替换已发布产物。预发布标签可以创建 GitHub 预发布版本，但不得更新稳定版 Homebrew 公式。

## 架构

- `context`、`output`：有界的本地输入获取
- `rules`：确定性匹配、资格判定和排名
- `ai`、`json`：提供商传输和严格响应边界
- `candidate`、`risk`、`policy`：集中式执行契约
- `i18n`：locale 解析和英文/简体中文目录
- `ui`、`protocol`、`workflow`：呈现、确认与操作授权
- `shell`、`cli`、`uninstall`：父 Shell 适配、管理命令和安全失败的完整卸载

核心工作流依赖 AI 与 UI trait，因此测试可以在不执行候选命令的情况下证明调用次数、取消行为和操作通道不变量。

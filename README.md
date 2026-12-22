# NextAI Translator · Windows

用纯 Rust 和 [Native Shell（NSH）](https://github.com/longbridge/nsh) 编写的 [NextAI Translator](https://github.com/nextai-translator/nextai-translator) 桌面翻译器，由 GPUI Fast 渲染。无需 JavaScript 运行时、WebView 或浏览器，不内置翻译大模型或 API 密钥，也不含浏览器插件、OCR、TTS 或划词监听。

![Windows 上的 NSH 翻译窗口，GPUI 离屏渲染，使用本地模拟译文](docs/translator-dark.png)

## 安装与更新

从 [GitHub Releases](https://github.com/JamesFlare1212/nextai-translator-rust/releases/latest) 下载 Windows x64 版本。安装版选 `*-setup.exe`；便携版选 `*-portable.exe`，放在有写权限的目录中运行。

从 v0.2.2 起，应用从 GitHub Releases 的 `latest.json` 检查稳定版更新，不使用匿名 GitHub REST API。可在设置中手动检查；旧版本若遇到 403，可从上方链接手动升级一次。更新包通过大小和 SHA-256 校验后，保存设置和草稿，再选择「重启并更新」。便携版使用 `self-replace` 替换原 EXE，无需 PowerShell；安装版调用 Inno Setup。旧版若没有更新器，需手动升级。更新校验不等同于 Authenticode 签名，Windows 仍可能显示 SmartScreen 提示。

## 开始翻译

1. 按 `Ctrl+,` 打开设置，填写 API 密钥，选择协议和模型并保存。自定义渠道的默认服务为 `https://api.openai.com`，默认模型为 `gpt-6-luna`。
2. 输入原文，按 **Enter** 翻译，**Shift+Enter** 换行。输入停顿后在本地预览语言方向，提交时重新确认（检测最多取前 4,096 个字符）。默认译成设定的目标语言；原文与目标语言相同时反向翻译。手动选择语言优先。
3. 译文流式显示，可停止、重试或交换方向。单词释义用 [Comrak](https://github.com/kivikakk/comrak) 解析 Markdown，结构可识别的词条会突出词头、音标和词性，分组展示例句和词源。整段复制和历史记录保留模型返回的原始文本。拖动分隔线可调整编辑区，右下角可恢复或清空历史。

### 语言与模型设置

- **语言：**在「源语言列表」中按地区或逐项勾选 22 种语言，默认启用简体中文、繁体中文、日语、韩语和英语。保存后，源语言和目标语言菜单都只列出已启用的语言，源语言另有「自动检测」。[GlotLID v4](https://huggingface.co/cis-lmu/glotlid) 完整量化版离线识别，只比较已启用语言的得分；简繁共享中文标签，再用汉字变体表区分。安装版和便携版都内含权重，无需运行时下载。识别后，选择框和菜单中的自动检测选项都显示识别结果（如「自动检测 - 英文」），仍会随输入重新检测。无法判定时只显示「自动检测」，候选外的文本仍有可能误识别。全部关闭时，需先启用至少一种语言才能翻译。
- **模型：**各提供商分别保存配置。可以刷新模型列表，也可以输入自定义模型名。应用按 Rig 返回的模型类型和[模型目录](https://docs.rs/rig-core/0.47.2/rig_core/catalog/)过滤已知的向量、图像生成等非翻译模型，也会过滤目录尚未收录的 `gpt-image-*` 图像生成型号；能力未知的模型仍可选。
- **OpenRouter：**选择 [OpenRouter](https://openrouter.ai/docs/quickstart) 预设，填写对应密钥。预设使用 Chat Completions（SSE）和 `openai/gpt-6-luna`，也可填写其他 `提供商/模型` 标识。
- **思考模型：**强度选择器保留在固定位置；开启思考后，可选 Rig 确认当前模型和协议支持的强度；按 token 预算控制的档位会显示预算。未手动选择时，直接选中模型注明的强度；没有注明或该协议不支持时，选中第一个可用档位。没有可用档位则交给服务端决定。思考过程不显示为译文。

### 协议与隐私

翻译和模型列表使用 [Rig](https://rig.rs/docs/integrations/model_providers)。OpenAI 及兼容服务可选 Chat Completions（SSE）、Responses（SSE）或 Responses（WebSocket），不会自动切换协议。Ollama 使用[原生 API](https://rig.rs/docs/integrations/model_providers/local_models)（`/api/tags` 和 `/api/chat`）；Gemini 使用 `streamGenerateContent`。自定义 OpenAI 兼容配置沿用原协议。

- 草稿不会发送。提交翻译、重试或交换方向时才会发送原文。连接失败、可重试的网关错误和传输中断共用一次同协议自动重试机会，可能再次计费；协议错误不自动重试。
- 远程服务要求 HTTPS，仅本机回环地址允许 HTTP。[HTTP 传输](https://docs.rs/rig-reqwest/0.47.2/rig_reqwest/struct.ReqwestClient.html)禁用重定向，避免把原文或密钥转发到其他地址。
- 设置和最近 100 条成功翻译保存在 `%APPDATA%\NextAI Translator Rust\`；密钥和历史正文由当前 Windows 用户的 DPAPI 保护。

## 本地开发与打包

在 Windows x64 上安装 Rust 1.100 或更新的稳定版（MSVC）、Visual Studio C++ Build Tools 的「使用 C++ 的桌面开发」和 Windows SDK（含 `fxc.exe`）。在仓库根目录打开 PowerShell。

### 日常开发：复用编译缓存

**首次从源码构建，先运行 `./packaging/prepare-glotlid.ps1`。** 它从固定的官方版本下载 `model_v4.ftz`（约 101 MB）到 `assets/` 并校验 SHA-256；已有正确文件时不会联网。Cargo 构建会再次校验，不会静默下载或替换模型。

**日常开发直接运行应用，不用执行 `build.ps1`：**

```powershell
cargo run --locked --release --target x86_64-pc-windows-msvc
```

首次运行需要编译依赖。之后使用相同工具链、目标和构建配置时，Cargo 会复用 `target/` 中仍有效的编译产物，并按需重编译改动；未提交的源码修改也会生效。只编译不启动时，把 `run` 换成 `build`。如需离线编译，先联网运行 `cargo fetch --locked`，再给构建命令加 `--offline`。

### 本地识别权重

使用 `model_v4.ftz`，不是 `small` 版。21 个基础标签对应 22 个菜单项。权重在首次识别含文字的输入时解析；切换候选复用已加载的模型，不会随每次击键重新分配。减少候选只减少打分开销，不会按比例减少模型内存；全部关闭后释放已解析的模型（进行中的识别结束后生效）。

### 生成安装版和便携版

```powershell
.\build.ps1
```

脚本默认构建 Windows x64 MSVC Release，在 `dist/` 生成 `nextai-translator-<版本>-windows-x64-setup.exe` 和 `nextai-translator-<版本>-windows-x64-portable.exe`。使用 GNU 工具链时，运行 `.\build.ps1 -Target x86_64-pc-windows-gnu`。

**为什么打包比 `cargo run` 慢？** `build.ps1` 每次都把 `--target-dir` 指向新的临时目录，结束时删除它。因此即使源码没变，也会从当前工作区全量编译，不复用上次打包或仓库 `target/` 的编译产物。这不等于重新下载所有 Rust 依赖：Cargo 的依赖下载缓存与编译目录是分开的。如果本机未安装 Inno Setup 6，脚本还会在每次打包时下载并校验打包工具。

### 测试与发布

常规检查不需要 API 密钥：

```powershell
cargo fmt --all -- --check
cargo clippy --locked --release --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo test --locked --release --all-targets --target x86_64-pc-windows-msvc
```

实网测试仅使用 `https://new-api.jamesflare.com` 和 `gpt-6-luna`。通过 T3 密钥卡获取临时文件，将**文件路径**设为 `NEXTAI_TEST_KEY_FILE`，不要把密钥写入命令行。然后运行：

```powershell
cargo test --locked --release --target x86_64-pc-windows-msvc new_api_gpt_6_luna -- --ignored
```

可用同一密钥文件单独运行词典实网回归。测试会为四个英语变形词请求词条并消耗 API 额度，常规测试和 CI 默认不运行此项。

```powershell
cargo test --locked --release --target x86_64-pc-windows-msvc -- --ignored --exact ui::dictionary::tests::live_dictionary_inflections
```

[GitHub Actions](.github/workflows/windows.yml) 运行常规检查并验证安装与卸载。PR 不使用密钥；默认分支的非发布推送或手动 CI 另用仓库 Secret `NEW_API_KEY` 运行实网测试。实机布局和协议检查见 [Windows x64 验收标准](docs/verification.md)。发布时同步更新 `Cargo.toml` 和 `Cargo.lock` 的版本号，再推送对应的稳定版标签，例如 `v0.1.10`。

## 来源与许可

界面、操作、简繁体识别字符表和图标参照上游 [`3621e59`](https://github.com/nextai-translator/nextai-translator/tree/3621e591681de518718cc5bc9a1acf18ecd74b16)。本项目是独立定制版本，采用 [AGPL-3.0](LICENSE)。

本地语言识别使用 [GlotLID v4 量化权重](https://huggingface.co/cis-lmu/glotlid/tree/e9592e0a9bc3b6f2a946de94faaa188d1dd6f522)（[Apache-2.0 及附加声明](docs/glotlid-LICENSE.txt)）与 [fasttext 0.8.1](https://docs.rs/fasttext/0.8.1/)（[许可](docs/fasttext-LICENSE.txt)）。

翻译、设置和历史页使用 NSH 的 Rust 组件。`nsh-platform-gpui` 和 [GPUI Kit](https://github.com/longbridge/gpui-kit) 共用 [GPUI Fast](https://github.com/longbridge/gpui-fast)，窗口和标题栏由 GPUI Kit 提供。依赖由 Cargo 从 crates.io 获取，无需 NSH CLI 或前端构建工具。参见[界面依赖和图标声明](docs/ui-NOTICES.txt)及 [Apache 2.0 许可](docs/gpui-component-LICENSE.txt)。

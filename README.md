<p align="center"><img src="src-tauri/icons/icon.png" width="88" alt="FurtherMail"></p>

# FurtherMail

[English](README.en.md) · [下载最新版本](https://github.com/furtherhm/FurtherMail/releases/latest) · [贡献指南](CONTRIBUTING.md) · [隐私说明](PRIVACY.md)

FurtherMail 是一款本地优先的桌面邮件客户端，使用 Rust、Tauri 2、Vue 3 和 SQLite 构建。支持 Windows x64 和 Apple Silicon Mac。当前版本为 0.2.1，界面为简体中文。

![收件箱、连续滚动列表和邮件阅读区，使用虚构示例邮件](docs/inbox.png)

## 安装与连接

| 平台 | 从 Releases 下载 | 使用说明 |
| --- | --- | --- |
| Windows x64 | `FurtherMail_0.2.1_x64-setup.exe` | 运行安装程序，需要 WebView2 Runtime |
| macOS Apple Silicon | `FurtherMail_0.2.1_aarch64.dmg` | 打开映像，将 FurtherMail.app 复制到有写入权限的应用程序目录后启动 |

Mac 安装包为临时签名，未经 Apple 公证。Windows 安装包未使用 Authenticode 证书。系统可能阻止打开或提示来源未验证。可按下方说明自行构建。

点击“添加邮箱账户”，填写邮箱地址、登录名、IMAP 和 SMTP 参数。按服务商要求使用密码或应用专用授权码。点击“保存并同步”才会保存账户。“测试连接”仅测试。当前支持单账户，收发共用凭据，暂不支持 OAuth。首次同步可能下载大量邮件和附件，请留足磁盘空间。

## 日常使用

- 收件箱支持实时、定时和手动同步。可在设置中配置通知、免打扰及开机启动。
- 按日期分组的邮件列表会自动加载更早的邮件。可筛选未读、星标、附件、收发件人和日期，支持本地全文搜索及保存搜索。
- 写信支持富文本、表格、图片、附件、签名及草稿。支持 PDF、图片、文档、表格和文本预览，复杂排版可能与原文件不同。
- 使用本地文件夹和规则整理邮件。已读、星标和删除操作可能同步至服务器，永久删除前请确认选择范围。
- 可选翻译支持 OpenAI 兼容接口。启用前请阅读[数据流说明](PRIVACY.md)。

## 本地 MCP 服务

在「设置 → MCP 服务」中启用，按需授权并复制 Codex 或 Claude Code 配置。建议先将发送策略设为「禁止发送」，用「请总结收件箱最近十封邮件」验证读取。配置中包含私密令牌，请勿提交到仓库。详见 [接入与验证](docs/mcp.md)。

## 从 FMail 导入

请先退出 FMail 并备份旧数据。在同一台电脑上首次打开 FurtherMail，若检测到已有账户，可选择复制配置、邮件、联系人和草稿。选择“稍后导入”后，可在添加邮箱账户前从欢迎页继续导入。两个应用独立存储。复制期间可以取消。校验完成后默认保留原数据，建议先核对邮件和草稿。若确认永久删除原数据，历史备份仍保留在原目录。导入后请重新输入密码和可选的翻译 API 密钥。旧客户端尚未写回服务器的标记操作不会重放。窗口布局和开机启动需重新设置。

## 更新

设置 → 关于与更新可手动检查、查看说明、下载和取消下载。默认启动时检查，可选自动下载。安装前会要求确认，请先保存设置并关闭写信窗口。客户端校验更新签名和版本。应用版本变化时，在迁移表结构前将原 SQLite 数据库备份到数据目录的 backups 中。备份不含邮件原文文件、草稿附件或系统凭据。

## 从源码构建

准备 Node.js 24、npm 和稳定版 Rust。Mac 安装 Xcode Command Line Tools。Windows 使用 MSVC 工具链、Visual Studio C++ Build Tools 和 WebView2。

```sh
npm ci
npm run build
cargo test --release --locked --manifest-path src-tauri/Cargo.toml
npm run desktop
```

在 Mac 上运行 `npm run build:mac`。Windows 上构建前端后运行 `npx tauri build --bundles nsis --config '{"bundle":{"active":true}}'`（PowerShell 7）。产物位于 `src-tauri/target/release/bundle/`。本地构建无需发布私钥。

[自动发布说明](CONTRIBUTING.md#发布) · [Apache License 2.0](LICENSE)

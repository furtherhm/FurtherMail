# FurtherMail

[简体中文](README.md) · [Download](https://github.com/furtherhm/FurtherMail/releases/latest) · [Privacy](PRIVACY.md) · [Apache 2.0](LICENSE)

FurtherMail is a local-first desktop mail client built with Rust, Tauri 2, Vue 3 and SQLite. The current version is 0.2.0. The interface is in Simplified Chinese.

![FurtherMail inbox with fictional messages](docs/inbox.png)

## Get started

On Windows x64, download the NSIS setup executable. WebView2 is required. On Apple Silicon Macs, download the DMG and copy FurtherMail.app to a writable Applications folder. The Mac build is ad-hoc signed and has not been notarized. The Windows installer has no Authenticode signature. Your OS may block the installer or warn about its source.

Add one IMAP account and configure SMTP with the same credentials. Use an app password if required. OAuth is not supported. Choose 保存并同步 to save and sync. Initial sync can download substantial mail and attachments. Read flags, stars and deletions can affect the server.

Browse by date, search locally, save filters, organize with rules and folders, compose rich text, preview attachments and optionally translate individual messages. Before importing an existing FMail account, quit FMail and back up its data. Import copies local data to a separate directory and requires re-entering credentials. You can defer import and return from the welcome screen before adding an account. You can cancel copying. Keep the originals until you verify your messages and drafts. Permanently deleting the originals leaves existing backups in their original directory.

Under 设置 → 关于与更新 you can disable startup checks or download a signed release. Close compose windows and confirm before installation. The updater verifies the package signature and version. Database snapshots exclude raw messages, draft attachments and system credentials.

## Local MCP server

Open 设置 → MCP 服务 to enable the loopback server. Select permissions and copy the Codex or Claude Code configuration into your private client settings. The configuration includes a secret token. Start with sending disabled and try “Summarize my ten most recent inbox messages.” See the [MCP guide](docs/mcp.md#english).

## Build

Install Node.js 24, stable Rust and the platform toolchain (Xcode Command Line Tools or MSVC C++ Build Tools with WebView2).

```sh
npm ci
npm run build
cargo test --release --locked --manifest-path src-tauri/Cargo.toml
npm run desktop
```

See [Contributing](CONTRIBUTING.md) for release instructions. Never include real mail or credentials in a contribution.

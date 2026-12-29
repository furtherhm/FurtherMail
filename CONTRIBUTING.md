# 贡献指南 / Contributing

欢迎提交 Issue 和 Pull Request。请说明平台、版本、复现步骤与预期行为。使用虚构邮件和 example.com 地址，移除个人路径、密码、令牌、邮件原文和附件。请勿在公开 Issue 披露未修复漏洞或用户数据。

Use synthetic fixtures and redact private data. Run the build and tests in [README.en.md](README.en.md). Include platform details, a minimal reproduction and test results. UI changes should include a screenshot with fictional data.

## 发布

1. 维护者更新 package.json、package-lock.json、src-tauri/Cargo.toml、src-tauri/Cargo.lock 和 src-tauri/tauri.conf.json，并新增 `releases/vX.Y.Z.md`。提交到 main。
2. 仅向受信任的发布者授予写入权限。核对发布提交后，单独推送对应的 `vX.Y.Z` 标签。普通分支推送和外部 PR 不触发发布。必要时可在 Actions → Release FurtherMail 手动选择已有标签。
3. 工作流在 macOS 和 Windows 上测试、构建、验签，随后生成 latest.json 并发布 GitHub Release。核对下载和更新清单。
4. 仅在 Actions Secrets 配置 TAURI_SIGNING_PRIVATE_KEY（私钥文件内容）及 TAURI_SIGNING_PRIVATE_KEY_PASSWORD。离线备份密钥，切勿提交到仓库。Fork 发布时请先使用自己的应用标识、密钥对和更新地址，避免连接到上游更新源。

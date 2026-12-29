# 数据与隐私 / Privacy

- 默认目录为 macOS 的 `~/Library/Application Support/com.furthermail.client` 或 Windows 的 `%LOCALAPPDATA%\com.furthermail.client`。可在设置中更改。数据库、索引、邮件、附件与备份没有应用层加密。密码与翻译密钥使用系统凭据存储。
- 收发和同步会连接你配置的邮件服务器。系统通知可能显示未读数量。翻译测试会向指定服务发送测试请求。点击翻译会向配置的接口发送邮件主题、发件人和正文文本，请先确认有权发送这些内容。
- 启动时默认访问 GitHub Releases 检查版本，可在“关于与更新”关闭。GitHub 和下载服务可以看到 IP 地址等请求信息。更新请求不包含邮箱、密码或邮件正文。
- 卸载应用后本地文件和系统凭据可能仍保留。清理前请退出程序，并确认已备份尚未同步的邮件和草稿。

Mail, indexes, database snapshots and attachments are stored locally without app-level encryption. Credentials use the system credential store. Mail operations contact the configured mail servers. Optional translation sends the subject, sender and message text to the configured endpoint. Startup update checks contact GitHub by default and can be disabled. The release service can see request metadata such as your IP address. Uninstalling may leave local files and credentials behind.

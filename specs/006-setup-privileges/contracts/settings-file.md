# Settings file

- **Path**: `/Library/Application Support/sig-comm/settings.toml`
- **Protection**: Owner root, group `_sigcomm`, mode 0640. No parent folder may be writable by others.
- **Size**: At most 256 KiB. Unknown and repeated entries are refused.

```toml
data_budget_mb = 50
sender_messages_per_minute = 20
status_max_connections = 4

[apps.agent]
user_id = 502
chats = ["alex"]

[apps.terminal]
user_id = 503
chats = ["sam"]
```

| Setting | Allowed | Default |
| --- | --- | --- |
| `data_budget_mb` | At least the current use plus 5 | 50 |
| `sender_messages_per_minute` | 1 to 1,000 | 20 |
| `status_max_connections` | 1 to 16 simultaneous read-only status requests | 4 |
| `apps.<name>` | 1 to 32 lowercase letters, digits or hyphens. At most 16 apps | None |
| `user_id` | An existing ordinary account, used by one app only | Required |
| `chats` | Trusted short names, each assigned to one app only | Empty |

Before 014 the `apps` section is checked but has no effect.
`sudo sig-comm reload` applies the complete file or refuses it and names the first problem.

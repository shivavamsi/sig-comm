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
receive_own_messages = false
```

| Setting | Allowed | Default |
| --- | --- | --- |
| `data_budget_mb` | At least the current use plus 5 | 50 |
| `sender_messages_per_minute` | 1 to 1,000 | 20 |
| `status_max_connections` | 1 to 16 simultaneous read-only status requests | 4 |
| `apps.<name>` | 1 to 32 lowercase letters, digits, hyphens or underscores. At most 16 apps | None |
| `user_id` | An existing person's account, an administrator's included. Apps may share it. Not root or a service account | Required |
| `chats` | Trusted aliases, each at most once per app. Different apps may list the same alias (IN-5) | Empty |
| `receive_own_messages` | `true` or `false`: whether the app is given texts written on the account's other devices ([030](../../030-show-own-messages/contracts/own-messages.md)) | `true` |

`sudo sig-comm reload` applies the complete file or refuses it and names the first problem.

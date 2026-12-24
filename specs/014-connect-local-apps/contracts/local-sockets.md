# Local sockets

All sockets are in `/Library/Application Support/sig-comm/run/`. The service account owns the folder. Only
configured users, administrators and the service account can enter it, and only the service can change it.

| Socket | Who | Purpose |
| --- | --- | --- |
| `sig-comm.sock` | Configured app accounts | [App protocol](../../013-define-message-contract/contracts/app-protocol.md) |
| `status.sock` | Configured accounts and administrators | One [status answer](../../019-report-health/contracts/status-format.md), then close |
| `control.sock` | Root only | [Administrator control path](../../006-setup-privileges/contracts/admin-control.md) |

## Connecting

1. The client connects and asks the operating system who owns the other end. It must be the service account.
   Otherwise the client closes the connection without sending anything.
2. The daemon asks the operating system for the caller's user ID.
3. The app sends `hello` within 5 seconds. The claimed app must belong to that user ID, which may have several.
4. A second connection for the same app is refused. The first continues.

## Limits

| Limit | Value | When reached |
| --- | --- | --- |
| Status connections | [Root setting](../../006-setup-privileges/contracts/settings-file.md) | Close extra callers. A lower limit applies to new connections immediately |
| Status response | 1 second | Close |
| Pending output per connection | 1 frame | Pause the producer until it drains |
| Connections before `hello` | 8 | New ones are closed |
| Time until `hello` | 5 seconds | Closed |
| Time to complete a started line | 30 seconds | Closed |
| Time without reading while output waits | 30 seconds | Closed. Events remain saved |
| Requests waiting for each app | 16 | Reading from that app pauses |

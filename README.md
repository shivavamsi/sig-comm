# sig-comm

Use Signal from your Mac's terminal or connect a local app to an approved conversation.
You can read Sam's messages in Terminal and a local app at the same time.
**Start listening before asking anyone to write.** If nobody is listening for that chat,
sig-comm discards the text and counts it.

- **`sig-commd`** is the background service. It links to one Signal account, checks who sent
  each message and delivers it to every authorized listener.
- **`sig-comm`** is the command you run in Terminal. Use it to set up the service, approve
  contacts, check status and chat. You can use the terminal without writing an app.

This version handles **text messages**, in direct chats and in [groups you approve](docs/groups.md).
Attachments and disappearing messages are unsupported. Group support has only been tried against a
simulated Signal service. Use sig-comm for personal conversations with consenting contacts. Bulk
messaging and broadcasts are outside the project.

> **Before linking a phone**, remember that sig-comm is an unofficial client. Signal does not endorse or
> support it. Read the [account and automation risks](docs/requirements.md#deployment-risks).
> [Release verification](docs/validation.md#results) is still open. Use a dedicated
> test account and keep important conversations elsewhere.

## First time here?

You'll need an Apple Silicon Mac running macOS 27.0 or later, administrator access, a phone
with a dedicated Signal account, and a contact who can send two test messages. The first
release is for macOS. Linux compatibility is planned for later releases.

| Step | What to do | How you know it worked |
| --- | --- | --- |
| 1 | [Install the Mac package](docs/install.md#install), downloaded in Terminal. If there is no release yet, [build from source](docs/install.md#build-from-source). | On a fresh install, status says `This Mac is not linked to a Signal account.` |
| 2 | [Link the phone](docs/account.md#link) | The terminal prints `Linked to` and the expected account |
| 3 | [Approve a contact](docs/contacts.md#approve-a-contact) | Their short name appears in `sudo sig-comm list-contacts` |
| 4 | Set up [Terminal](docs/terminal.md#set-it-up), [your own app](docs/app-guide.md), or both | Reload succeeds. Start `sig-comm chat alex` or connect your app and keep it open. |
| 5 | Ask the contact to send a **new** short text | You can read it and send a reply using your chosen app |

The first message puts the sender's account ID in `pending`. sig-comm discards its text.
[Check who owns that ID](docs/contacts.md#how-do-i-know-which-id-is-sams) before approving
it. Only messages sent **after** approval and assignment can reach an app.

## Who gets each message?

List a chat once in **each** app that should receive it. For example, to share Sam and
Alex, add both names under both apps in `settings.toml`. Replace the example numbers with
[the login UIDs](docs/app-guide.md#how-does-my-app-get-its-uid) and run `sudo sig-comm reload`.

```toml
[apps.terminal]
user_id = 501
chats = ["sam", "alex"]

[apps.agent]
user_id = 502
chats = ["sam", "alex"]
```

Run `sig-comm listen` and connect `agent` to both chats. The command must be running
when Sam writes. Opening a Terminal window alone does not start a listener.

| Who is listening when sig-comm receives Sam's text? | Who receives it? |
| --- | --- |
| Terminal and the agent, both listening for Sam | Both receive the same text. Each acknowledges it independently. |
| Only the agent | Only the agent. Opening Terminal later won't retrieve it. |
| Terminal is running `sig-comm chat alex` and the agent listens for Sam | Only the agent. |
| Nobody is listening for Sam | Nobody. The service counts one `no_listener` discard, even if only one app is assigned to Sam. |

Apps also get the texts you write in their chats on your phone, marked as yours, so an app that replies has
to skip them. `receive_own_messages = false` in an app's section turns this off. See the
[app guide](docs/app-guide.md#texts-you-write-yourself).

Each app can reply. If two apps reply, Sam gets two replies. Only the sending app gets
its send result. If an app disconnects **after** sig-comm saved its event but before
acknowledging, that app can recover it on reconnect. Each app name permits one connection.

## Terminal quick reference

Run messaging commands under the login you configured, without `sudo`. Replace `alex` with
your contact's short name. Run one messaging command at a time.

| I want to… | Command |
| --- | --- |
| Check my connection and queues | `sig-comm status` |
| Read waiting messages and send results once | `sig-comm inbox` |
| Keep reading until I press Ctrl-C | `sig-comm listen` |
| Send one text and get a queue ID | `sig-comm send alex "Hello from my Mac"` |
| Talk to Alex until I type `/quit` | `sig-comm chat alex` |
| See all commands or help for one | `sig-comm --help` or `sig-comm send --help` |

A `queued` receipt means the Mac saved the message. Check `sig-comm inbox` for the final
result. [Sending and troubleshooting](docs/terminal.md#when-it-fails) explains what to do if
the outcome is uncertain.

## Guides

- **Manage contacts** [approve, rename or remove a contact](docs/contacts.md),
  [verify a changed identity](docs/contacts.md#when-an-identity-changes) or
  [link again](docs/account.md#link-again).
- **Use a group** [approve a group, read and reply, and follow its changes](docs/groups.md).
- **Connect software** [run the example client](docs/app-guide.md#3-run-the-example), read the
  [JSON protocol](docs/app-protocol.md) or check the [settings reference](specs/006-setup-privileges/contracts/settings-file.md).
- **Maintain the Mac** [understand status warnings](specs/019-report-health/contracts/status-format.md#warnings),
  [upgrade or recover](docs/upgrade.md) or [uninstall](docs/install.md#remove).

## Develop sig-comm

Start with [developer setup](docs/setup.md), [publishing a release](docs/install.md#publish-a-release), [architecture](docs/architecture.md),
[decisions](docs/architecture.md#decision-records) and the [threat model](docs/threat-model.md).
Run `bash scripts/check-traceability.sh` to check coverage. Run `bash scripts/check.sh` while
working and `bash scripts/check.sh --all` before a commit to include the longest tests.
CI also runs the suites in `scripts/tests` weekly and when the checks change.

[AGPL-3.0-only](LICENSE) · [Dependencies](docs/dependencies.md)

# Component boundaries

These boundaries apply to every later plan. The compiler and `cargo deny` enforce them.

## Parts

| Crate | Single responsibility | May depend on |
| --- | --- | --- |
| `core` | Decide: trust, admission, limits, delays, send outcomes, formatting, health | Standard library, `unicode-segmentation` (017) |
| `contract` | Define and check the app, control and status message formats, and the records of an installation (021) and an upgrade (022) | `core`, `serde`, `serde_json` |
| `store` | Save and load state in transactions, within the budget | `core`, `rusqlite` |
| `signal` | Talk to Signal and run protocol steps | `core`, libsignal, `prost`, `tokio`, `http`, `serde_json`, `base64`, `rand`, `async-trait` |
| `platform` | Everything specific to an operating system | `core`, `nix` |
| `daemon` | Connect the parts, own threads, tasks and shutdown. Builds `sig-commd` | All crates except `cli`, plus `tokio`, `toml` and `log` |
| `cli` | Terminal and administrator commands. Builds `sig-comm` | `core`, `contract`, `platform`, `clap`, `qrcode`, `sha2` |

Not allowed: `core` using any other part, `store` and `signal` using each other, or `cli` using `store` or
`signal`.

## Tests

- A test lives in the crate that owns the code. A test that needs several crates lives in `daemon`.
- `daemon` and `cli` keep their code in a library so that tests can import it.
- `cli` tests talk to a simulated daemon through `contract`. Rules that the daemon enforces are tested in
  `daemon`.
- The allowed dependencies above also apply to tests, except for test tools.

## Replaceable parts

The core defines these traits. Production code and simulations both implement them. The terminal commands
keep two of their own, which only they use: `Terminal`, and `Machine` (021) for what needs administrator
rights.

| Trait | Purpose | Simulation can | In production | In tests |
| --- | --- | --- | --- | --- |
| `SignalService` | Connect, receive, acknowledge, submit, manage keys, link | Delay, drop, reorder, fail and lose answers | `signal::connection` | `signal::simulation`, behind the `simulation` feature |
| `ProtocolRecords` | Load and save opaque protocol records inside the current transaction | Fail at any call | `store` | Test records |
| `Clock` | Current time and time awake. The core judges whether to trust it | Jump, sleep and be set wrong | `platform::awake_time` | A clock the test moves |
| `HostSystem` | Caller identity, disk encryption, file protection, network presence | Return any answer, including unknown | `platform` | A computer the test describes |

## Threads

| Thread | Owns | If it stops making progress |
| --- | --- | --- |
| Main | Tokio runtime, Signal connection, local sockets, timers | The watchdog ends the process |
| State | Database, protocol steps, all decisions that change state | The watchdog ends the process |
| Watchdog | Progress counters only | The operating system is the only backstop |

The main thread sends commands to the state thread through a queue of 64. At capacity,
refuse new requests immediately (`busy` for control, `capacity` for apps). Leave inbound traffic unacknowledged. Reserve room for the
result before starting a network attempt so saturation cannot lose a completion.
Each command is one transaction and returns one result. Dropping the waiting side does not cancel the
transaction.

## Path of an incoming message

1. Bound pending envelopes across the transport and daemon to 64 or 4 MB, whichever comes first.
   At capacity pause intake. If the transport cannot pause, disconnect without acknowledging unsaved
   traffic and reconnect only after the backlog drains.
2. The state thread opens a transaction, decrypts, checks permission and limits, then saves the event or the
   recorded discard.
3. After the commit, the main thread acknowledges the envelope to Signal.
4. The app connection receives the event. The app's acknowledgement is a new transaction.

## Path of an outgoing message

1. The state thread checks permission and capacity, then commits the request.
2. The app receives the send ID.
3. Before each attempt, the state thread checks permission and expiry again, encrypts, and commits the
   session change with the part marked `attempting`.
4. The main thread submits it. The state thread commits the answer.
5. A part still marked `attempting` after a restart becomes `unknown`.

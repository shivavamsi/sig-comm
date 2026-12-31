# Research: Signal Connection

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Server verification

- **Decision**: Use libsignal's production environment without any override
- **Rationale**: It contains Signal's own certificate and verifies every connection
- **Alternatives considered**: Our own certificate handling would repeat security code

## R2. Receive limit

- **Decision**: Enforce 64 envelopes or 4 MB across all receive queues. Pause the producer or disconnect
  before overflow. If the pinned adapter cannot enforce this, block activation and report the gap.
- **Rationale**: libsignal's internal queue is unlimited, so waiting alone does not bound memory
- **Alternatives considered**: Relying on Signal to send slowly
- **As built**: The pinned library has no setting for this and takes a single message of up to 64 MiB.
  libsignal does let us wrap its connections, so `sig-comm-signal` stops reading after 512 KiB until a
  message reaches the daemon or a check is answered. An envelope may be 256 KiB. Signal's server
  [accepts 96 KiB](https://github.com/signalapp/Signal-Server/blob/main/service/src/main/java/org/whispersystems/textsecuregcm/push/MessageSender.java),
  so a larger one comes from a broken server. 011 decided what happens to one: its bytes are dropped, and it
  is counted as unreadable and acknowledged, so that it does not come back. A message over 512 KiB never
  arrives whole. The connection then stalls until it is given up as lost, and Signal sends it again.

## R3. Sleep detection

- **Decision**: Check connection health every 5 awake seconds, even after short sleeps. Compare calendar
  and awake time for expiry. Revalidate time after a gap over 10 seconds
- **Rationale**: Rust's `Instant` stops during sleep on macOS while calendar time continues. No system
  interface with unsafe code is needed
- **Alternatives considered**: Power notifications need a macOS framework and unsafe code
- **As built**: Every 5 awake seconds the daemon looks for sleep and network changes on the computer. It
  asks Signal's server only after a wake or a returned network, and every 5 minutes while quiet. libsignal
  also pings the server itself. A question every 5 seconds would be about 17,000 a day.

## R4. Network return

- **Decision**: Check for a usable network interface on the same 5-second timer
- **Rationale**: It resets the wait quickly and works on both systems
- **Alternatives considered**: macOS's network monitor needs a framework binding
- **Limit**: A return is seen only when the computer's own network returns. If Signal alone is down while
  the network stays up, the next attempt comes with the next wait, which can be 60 seconds. NF-4 asks for
  30 seconds after restoration and for waits up to 60 seconds. Both limits apply only to restorations
  the computer can detect.

## R5. Uncertain clock

- **Decision**: Treat time as uncertain if it is earlier than the last saved time or differs from Signal's
  time by more than 60 seconds
- **Rationale**: Signal sends its time on each connection. 60 seconds is small compared with the five-minute
  delay rule
- **Alternatives considered**: Trusting the computer clock alone

## R6. Expired version

- **Decision**: If Signal reports that the app version has expired, block with the step to upgrade
- **Rationale**: Retrying cannot succeed
- **Alternatives considered**: Normal retry would hide the cause

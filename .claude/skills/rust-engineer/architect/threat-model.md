# Threat modeling a Rust system

Keep it short enough that someone reads it. The output is a list of threats, each with a mitigation and a test that proves the mitigation holds.

## Method

1. **Assets**: what would hurt to lose, leak or corrupt.
2. **Actors**: anonymous internet, authenticated user, another tenant, another internal service, a dependency author, an operator.
3. **Entry points and boundaries**: every listener, file, queue, environment variable, IPC or FFI call, and the build itself.
4. **For each boundary ask** the six STRIDE questions:

| Threat | Question | Typical control |
|---|---|---|
| Spoofing | Can someone pretend to be another caller? | authentication, signature verification |
| Tampering | Can data be changed in transit or at rest? | TLS, MACs, database constraints |
| Repudiation | Can an actor deny an action? | audit log with identity and time |
| Information disclosure | What leaks through errors, logs, timing? | redaction, uniform errors, constant-time compare |
| Denial of service | What is unbounded or panics? | limits, timeouts, backpressure, no input panics |
| Elevation of privilege | Can a caller reach something not theirs? | per-object authorization in one place |

Also ask about **replay** (is an old valid message accepted again?) and **ordering** (does a step still hold if steps arrive out of order or twice?).

## What Rust covers and what it does not

| Safe Rust prevents | Still yours to handle |
|---|---|
| Use-after-free, double free | Authorization and business-logic flaws |
| Buffer overflows (out of bounds panics instead) | That panic, as denial of service |
| Data races | Race conditions, deadlocks, TOCTOU |
| Null dereference | Unbounded memory, CPU or queue growth; leaks |
| Uninitialized reads | Integer overflow in release builds |
| | SQL, command, path and log injection |
| | Weak crypto use, timing side channels |
| | Malicious or vulnerable dependencies and build scripts |
| | Everything inside `unsafe` and across FFI |

## Output

Fill in `templates/threat-model.md`. Give each threat an ID so that plans, tests and review reports can refer to it. Record accepted risks with who accepted them; an unmitigated threat left unmentioned reads as handled.

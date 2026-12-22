# Architecture: <system>

## Purpose and non-goals
<What it does, for whom. What it deliberately does not do.>

## Forces
- Load and latency:
- Availability:
- Data sensitivity:
- Deployment target and toolchain (MSRV):
- Must never happen:

## Components and boundaries
<Diagram or list. Mark each trust boundary and what is enforced there.>

| Crate / process | Responsibility | May depend on | unsafe allowed? |
|---|---|---|---|

## Main flows
<Numbered steps for the important paths, including the failure path.>

## Concurrency and resource limits
| Resource | Limit | When the limit is hit |
|---|---|---|

## Failure behaviour
<Panic strategy, timeouts, retries, idempotency, shutdown, fail-closed points.>

## Dependencies
| Crate | Why this one | Alternative rejected |
|---|---|---|

## Observability
<Events, metrics, traces; what is redacted.>

## Open questions

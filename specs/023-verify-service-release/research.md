# Research: Service Release Verification

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Latency points

- **Decision**: Start when the last byte of the request line is read. End when the encrypted bytes are given
  to the connection
- **Rationale**: This is the spec's definition
- **Alternatives considered**: Measuring in the app would include its own delay

## R2. Rate limit during measurement

- **Decision**: Keep the default limit and send every two seconds
- **Rationale**: The tested service is then the real one. No waiting work influences the result
- **Alternatives considered**: Raising the limit only for the test

## R3. Memory

- **Decision**: Resident memory from `ps` each second
- **Rationale**: It is available without rights and is the measure in NF-1
- **Alternatives considered**: Profilers change the result

## R4. Detecting loss

- **Decision**: Number each test message and compare both sides at the end
- **Rationale**: It finds losses and repeats without storing private text
- **Alternatives considered**: Counting only totals can hide one of each

## R5. If a budget is missed

- **Decision**: Report it with the largest causes and stop
- **Rationale**: FR-010 leaves the decision to the owner
- **Alternatives considered**: Changing the budget or the measurement

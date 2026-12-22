# Sources and maintenance

The text here is written for this skill. Rules and IDs come from the sources below.

| Source | Used for | Licence |
|---|---|---|
| [Microsoft Pragmatic Rust Guidelines](https://github.com/microsoft/rust-guidelines) (commit 28f8306) | `M-` rules | MIT, © Microsoft Corporation |
| [ANSSI secure Rust guide](https://github.com/anssi-fr/rust-guide) (commit 3f9e2e2) | `LANG-`, `FFI-`, `MEM-`, `LIBS-` rules | Licence Ouverte 2.0, © ANSSI |
| [leonardomso/rust-skills](https://github.com/leonardomso/rust-skills) (commit 0e94a9e) | topic coverage, current Cargo features | MIT |
| [Jeffallan/claude-skills `rust-engineer`](https://github.com/Jeffallan/claude-skills), mirrored on TypingMind via theguysudo/ENZO | workflow and constraints | MIT |
| [VoltAgent `rust-engineer` subagent](https://github.com/VoltAgent/awesome-claude-code-subagents), listed on aiskill.market | checklist areas | MIT |
| [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/) | `C-` items | MIT or Apache-2.0 |
| [Rust blog: arrayref supply-chain attack](https://blog.rust-lang.org/2026/08/20/supply-chain-attack-on-arrayref), [RUSTSEC-2026-0260](https://rustsec.org/advisories/RUSTSEC-2026-0260.html) | supply-chain case | |
| [Cargo configuration reference](https://doc.rust-lang.org/cargo/reference/config.html) | cooldown settings | |

For more depth on a single rule, the Microsoft guidelines are published at <https://microsoft.github.io/rust-guidelines/> and rust-skills has one file per rule.

## Dated facts to re-check

Written December 2026. When updating, verify:

- Current stable toolchain (`rust-toolchain.toml`, `SKILL.md`).
- `engineer/config/ci.yml`: action versions and their commit SHAs.
- `engineer/config/deny.toml`: cargo-deny changes its schema between releases.
- The dependency defaults in `architect/guide.md`: maintenance status of each crate.
- Cargo security advisories since 1.96.

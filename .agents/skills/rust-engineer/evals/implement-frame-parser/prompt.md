---
tags: [skill-creator]
max_turns: 40
timeout_seconds: 900
allowed_tools: [Read, Glob, Grep, Skill, Write, Edit, Bash]
---

write me a parser in rust for our device telemetry frames. format: 2 byte magic 0xCA 0xFE, 1 byte version (only 1 for now), 4 byte big-endian payload length, payload, then a 4 byte big-endian CRC-32/ISO-HDLC of everything before it. reject payloads over 65536 bytes. frames come off a TCP stream so data arrives in arbitrary chunks. make a cargo project in ./telemetry with tests.

Minimum code that solves the problem. Nothing speculative.

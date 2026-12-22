---
tags: [skill-creator]
max_turns: 40
timeout_seconds: 900
allowed_tools: [Read, Glob, Grep, Skill, Write, Edit, Bash]
---

we need a small rust service that takes payment webhooks from our provider, checks the HMAC signature, and queues the events for a worker. before anyone writes code i want the architecture, a threat model and an implementation plan. put them in docs/

Minimum code that solves the problem. Nothing speculative.

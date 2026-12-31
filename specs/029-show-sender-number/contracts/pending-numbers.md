# Contract: Numbers in Administrator Pending Views

Extend the existing root-only `pending` and `inspect_pending` results. Commands and trust decisions stay
unchanged. The app, status and health protocols receive no phone-number field.

Each pending contact includes `phone_number`, either a validated string or `null`. Inspection returns it
with the currently rechecked ACI and safety number. Use the same field name in both results. Decoders may
accept its absence as `null` when talking to a preceding build.

Example contact-list entry:

```json
{"account_id":"5b0c9a52-0000-4000-8000-000000000001","seconds_since_seen":12,"count":1,"phone_number":"+12025550123"}
```

The human view keeps the full ACI, count and age. Both views label a number `last checked message`.
Inspection shows it beside the ACI and safety number. Missing metadata prints `number not shared or unavailable`. It never claims that a
missing field proves the sender's privacy setting.

The number must not prefill a trusted alias, select an account, grant approval or affect routing. A number
typed in a message never appears here. Seeing the same number on two ACIs does not merge them.

Non-root access is refused before parsing. An unknown, expired or replaced pending ID is refused as today.
Number metadata cannot weaken an identity-lookup failure or make stale inspection look current. Escape
output and keep numbers out of logs, errors and Debug.

If [032](../../032-note-to-self/contracts/note-to-self.md) is present, self-account labeling is independent
of this optional field; it is never inferred from a number. The entry for the own account shows no number line.

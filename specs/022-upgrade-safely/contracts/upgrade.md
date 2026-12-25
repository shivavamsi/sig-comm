# Upgrade

`sudo sig-comm upgrade <folder> --sha256 <value>`

The folder contains `sig-commd`, `sig-comm` and `release.json` with the version, supported data layouts and
the checksum of each program. `<value>` is the checksum of `release.json`, printed by the release build.

`sudo sig-comm upgrade --recover` finishes or undoes an interrupted upgrade. An upgrade is refused unless it
is run by the installed version, and unless the version offered is newer.

| Stage | Action | If it fails or is interrupted |
| --- | --- | --- |
| 1. Prepared | Copy to a root-owned folder, compare checksums, check system, layout and space | Delete the copy. The service never stopped |
| 2. Stopped | Install the recovery start setting, create the hold marker, stop the service, copy the data | Remove the marker and start the old version |
| 3. Installed | Replace both programs and keep the old ones | Restore programs and data, remove the marker, start the old version |
| 4. Held | Start the new version without traffic. Wait up to 60 seconds for readiness | Restore programs and data, remove the marker, start the old version |
| 5. Traffic allowed | Save this stage, delete the data copy, remove the marker, then send `enable_traffic` | Continue with the new version only |
| 6. Finished | Delete the old programs and the recovery setting | Repeat this step |

- The hold marker is the empty file `/Library/Application Support/sig-comm/hold`, owner root, group wheel, mode
  0644. The daemon can see it but cannot create or remove it.
- The daemon looks for the marker at every start, before anything else, and stays held while it exists or cannot
  be checked. A restart by macOS during an upgrade therefore never starts traffic.
- `enable_traffic` is refused while the marker exists.
- If `enable_traffic` fails, the service is started again, and the upgrade is finished only once the new
  version answers within 60 seconds. It opens its app and status sockets before it answers. Without an
  answer the outcome is `unfinished`, and `upgrade --recover` goes forward again.
- A held daemon shows the blocked reason `upgrade_held` to root, with `sudo sig-comm upgrade --recover` as the
  next step.
- While held, the daemon opens its data and control socket only. It opens no Signal connection and admits no
  app.
- After a restart, the recovery setting continues from the recorded stage.
- A return replaces the data only if the copy of the data and settings matches the checksum recorded before it
  was made. Otherwise the data stays, the service stays stopped and the outcome is `unfinished`.
- The 60 seconds count the time spent asking. An answer that comes later does not count.
- The command prints the old version, new version and one outcome: `upgraded`, `refused` or `returned`. If
  the return or the forward step itself fails, it prints `unfinished` and names `upgrade --recover`.
- Before its stop, the old daemon is asked why it cannot work (`readiness`). Both it and `enable_traffic` stay
  compatible across versions, as does `release.json`: later versions may add fields.
- An unready account, such as an unlinked one, counts as ready if it was in the same state before.

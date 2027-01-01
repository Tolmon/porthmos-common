# porthmos-api

The messages between a Porthmos Node and its clients: `Hello`, version negotiation, who is asking, requests, refusals, events, reads and changes of the control plane and what a Node sees of its server and what it recorded about it. Not published.

- One message is one JSON object, at most 64 KiB. Framing belongs to the transport, which must enforce the same cap while reading.
- Both sides send `Hello` and use the highest version both speak (`negotiate`). `API_VERSION` moves only when an older peer can no longer read a message.
- Unknown message types and subject kinds are refused. Unknown fields are ignored, so a field can be added without a new version.
- The peer is not trusted: a message never carries roles, and the receiver checks the subject against the certificate.
- `fixtures/node-api/vN` holds each message of version N as sent. Once a tag holds a fixture, CI refuses to change or remove it.
- A `request` carries `operation_id`, `epoch` and `revision`. `epoch` and `revision` are 0 until there is a control plane.
- A Node with the `events` capability answers `events` with an `event_batch`. It may hold the request a few seconds; the client asks again with `boot` and the batch's `next`. `lost` means re-read the current state.
- An event carries names and codes only: never a path with credentials, a command or a value.
- A Node with the `control` capability answers the messages of the `control` module: `control` with a `control_page` (inventory and desired state) and `tasks` with a `task_page` (queued work and results). One page per connection; ask again with `after` set to `next`. It changes nothing.
- A Node with the `write` capability answers the messages of the `write` module: `set_item` and `remove_item` with `changed`, `queue_task` with `task_queued`, or `refused`. One change per connection, each with an `operation_id` and `epoch`. The Node decides who may write.
- A Node with the `secret_write` capability answers the messages of the `secret` module: `set_secret` with `secret_set` and `delete_secret` with `secret_deleted`, or `refused`. A Node with `secret_list` answers `list_secrets` with a `secret_list`: references and versions, a page per connection. There is no message that reads a secret's value. The value is redacted in `Debug` and wiped when its `SecretText` is dropped; a sender and a receiver wipe their own buffers.
- A Node with the `discovery` capability answers `discovery` of the `discovery` module with a `discovery_report`: its newest reading of the server, or none yet. It holds what the Node can read without root, and what its privileged helper lists: Docker's containers (with what each running one uses of CPU and memory), systemd's services and the interface addresses.
- A Node with the `processes` capability answers `processes` of the `processes` module with one or more `processes_page` messages on the same connection, `more` set on all but the last: pid, user, name, command line, CPU and memory of the server's processes, and the peer's uid. Command lines have their secrets removed where the patterns see them, and `redacted` marks each changed process. The Node answers only operators and above.
- A Node with the `checks` capability answers `checks` of the `checks` module with a `checks_report`: how each of its HTTP, TCP and certificate checks stands, or none yet. What a check connects to is not sent.
- A Node with the `apps` capability answers `apps` of the `apps` module with an `apps_page`: the projects it follows, their pending plans, and each app's image, ports, state and failure code. Of an app's environment only the names are sent.
- A Node with the `silence` capability answers `silence_check` of the `silence` module with `check_silenced`, or `refused`. It sets when one check's silence ends and nothing else of its entry, so a client that cannot read the entry can still silence it.
- A Node with the `logs` capability answers `logs` of the `logs` module (one source: the journal, a listed file or a container; a time range; a plain text; a cursor) with a `logs_page`: matching lines newest first, their secrets removed where the patterns see them. One page per connection; ask again with `cursor` set to `next`. Lines are hostile data.
- A Node with the `metrics` capability answers `metrics` of the `metrics` module (a time range, and optionally a `step` to average over) with a `metrics_page`: what it recorded about its server, oldest first, with the series its owner had it read from the server's own Prometheus endpoints. One page per connection; ask again with `from` set to `next`.
- A side that refuses sends `refused` with the error code before it closes. It never answers a `refused`, and the other side must cope with a close without one.

## Compatibility

No Node or desktop that speaks this API has been released. `request` and `refused` joined version 1 for that reason: the v0.7.0 crate does not read them. So did `events`, `event_batch`, `control`, `control_page`, `tasks`, `task_page`, `discovery`, `discovery_report`, `metrics`, `metrics_page`, `checks`, `checks_report`, `logs`, `logs_page`, `silence_check`, `check_silenced`, `apps`, `apps_page`, `processes`, `processes_page` and the `write` and `secret` messages, which a peer only gets if it asks. From the first released Node, a message an older peer must read needs a new version.

| API version | porthmos-common | Node releases | Desktop releases |
| --- | --- | --- | --- |
| 1 | from v0.8.0 | none yet | none yet |

Add the Node and desktop releases here as they ship.

- The desktop speaks the current API version and the two before it, because Nodes stay on servers for months.
- Minimum desktop: a Node refuses a desktop with no common version (`api.peer_too_old`). It raises its lowest version only when it deletes the handling of old messages, and its release notes name the minimum desktop version.

## License

MIT OR Apache-2.0, at your option: see the `LICENSE-MIT` and `LICENSE-APACHE` files.

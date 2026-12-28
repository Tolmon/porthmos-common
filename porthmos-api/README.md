# porthmos-api

The messages between a Porthmos Node and its clients: `Hello`, version negotiation and who is asking. Not published.

- One message is one JSON object, at most 64 KiB. Framing belongs to the transport, which must enforce the same cap while reading.
- Both sides send `Hello` and use the highest version both speak (`negotiate`). `API_VERSION` moves only when an older peer can no longer read a message.
- Unknown message types and subject kinds are refused. Unknown fields are ignored, so a field can be added without a new version.
- The peer is not trusted: a message never carries roles, and the receiver checks the subject against the certificate.
- `fixtures/node-api/vN` holds each message of version N as sent. Once a tag holds a fixture, CI refuses to change or remove it.

## License

MIT OR Apache-2.0, at your option: see the `LICENSE-MIT` and `LICENSE-APACHE` files.

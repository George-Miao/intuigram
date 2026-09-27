# compio-mtproto

MTProto transport primitives for the [compio](https://compio.rs) runtime.

## Interface

- `AbridgedConnection` connects to Telegram with abridged transport.
- `Transport` defines the framed transport interface. `BoxedTransport` wraps a transport implementation.
- `generate_auth_key` performs the MTProto authorization-key exchange.
- `EncryptedConnection` sends encrypted MTProto requests.
- `ConnectionDriver`, `InvocationHandle`, and `UpdateStream` support requests and updates through one connection owner.
- `Route` and `connect_route` select direct or proxy transport.

This crate provides protocol primitives, not a complete Telegram client.

## Example

```sh
cargo run -p compio-mtproto --example probe
```

The probe connects to Telegram and performs an authorization-key exchange. It requires network access.

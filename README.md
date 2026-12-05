Library to connect meshtastic devices through:
- MQTT
- TCP StreamAPI
- Serial StreamAPI
- UDP Multicast

Library allows to decode and encode messages using keyring.

To monitor meshtastic traffic use the `meshtastic-monitor` subproject.

Interface of library is not stable yet, in plans to be stable after adding support for embedded's `nostd` target.

## Build and check

Run the workspace checks in the dev shell.

```sh
nix develop
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
cargo build --workspace
cargo test --workspace
```

Build the web client in the same shell.

```sh
cd softnode-client
trunk build --release
```

## Connect to Softnode

Softnode creates its config files on the first run. Add the client providers
to the server config.

```yaml
ipc:
  socket: /run/softnode/softnode.sock
  users:
    1000:
      read: true
      send: [radio]
rtc:
  server_seed: REPLACE_WITH_SERVER_SEED
  clients:
    - REPLACE_WITH_CLIENT_PUBLIC_KEY
```

Use a socket directory owned by the service account and accessible to its
client group. Use the actual client UID and a connection name from the
server config in place of `1000` and `radio`. If Softnode stops and its
socket file remains, remove the file before starting Softnode again.

Generate a different signing seed for the server and each WebRTC client.

```sh
head -c 32 /dev/urandom | base64 | tr '/+' '_-' | tr -d '='
```

Open **Connection** in the client. For local IPC, enter the socket path.
For WebRTC, enter the client seed and the server public key from a trusted
source. Add the public key shown by the client to the server's client list.
Copy the signed offer into the Softnode terminal. Paste its signed answer
into the client.

The WebRTC provider uses host ICE candidates. The peers need a network path
between them. Keep signing seeds private. To revoke access, remove the
client public key from the server config. Softnode checks the list once a
second and closes sessions whose keys have been removed.

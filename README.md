Library to connect meshtastic devices through:
- MQTT
- TCP StreamAPI
- Serial StreamAPI
- UDP Multicast

Library allows to decode and encode messages using keyring.

Interface of library is not stable yet, in plans to be stable after adding support for embedded's `nostd` target.

## Build and check

Run the workspace checks in the dev shell.

```sh
nix develop
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
cargo clean
cargo build --workspace
cargo test --workspace
```

For a local Linux debug build with the system ELF interpreter, run:

```sh
nix develop --command bash build.sh
```

The script leaves the library paths from Nix in place.

On Windows, install Rust and Protobuf, then build the desktop client:

```sh
cargo clean
cargo build --locked -p softnode-client
```

Linux release archives use the Ubuntu 24.04 system toolchain. They need
a compatible glibc system on the matching architecture. The desktop
client also needs graphics and window system libraries.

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
tcp_listen: "127.0.0.1:8080"
```

Use a socket directory owned by the service account and accessible to its
client group. Use the actual client UID and a connection name from the
server config in place of `1000` and `radio`. If Softnode stops and its
socket file remains, remove the file before starting Softnode again.

Open **Settings** and find **Connection**. Enter the server address and port in
**Softnode TCP address**, then click **Connect to TCP socket**. On Linux
you can also connect through the Unix socket. The client remembers the TCP
address and connects to it at startup. Each subscription asks for at most
the last two hours of the journal. On reconnect to the same server in the
same client run, the client also skips records it has already received.

TCP is off when `tcp_listen` is absent. For remote use, bind to a reachable
address and enter that address in the client. Anyone who can reach the TCP
port can read the journal. TCP does not encrypt the connection or grant
permission to send radio messages.

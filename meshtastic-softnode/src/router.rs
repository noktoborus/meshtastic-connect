use std::sync::Arc;

use meshtastic_connect::transport::mqtt;
use tokio::{sync::Mutex, task::JoinSet};

pub type ConnectionName = String;
type ConnectionId = usize;
use crate::{
    config::{TransportQuirk, TransportQuirks},
    connection,
};

impl Router {
    pub fn add_connection(
        &mut self,
        connection_name: String,
        quirks: TransportQuirks,
        default_channel: String,
        connection: (
            connection::Sender,
            connection::Receiver,
            Option<connection::Heartbeat>,
        ),
    ) {
        let (send, recv, interruptor) = connection;
        let id = self.connections.len();

        println!("Wait data for {} [{}]", connection_name, id);
        self.connections.push(ConnectionCapsule {
            id,
            name: connection_name,
            default_channel,
            quirks,
            send: Arc::new(Mutex::new(send)),
        });

        set_wait_data(&mut self.recv_set, recv, id);
        if let Some(interruptor) = interruptor {
            set_wait_interrupt(&mut self.interrupt_set, interruptor, id);
        }
    }

    pub async fn send_on(
        &self,
        connection: &str,
        channel: String,
        mut packet: meshtastic_connect::meshtastic::MeshPacket,
    ) -> std::io::Result<()> {
        let target = self
            .connections
            .iter()
            .find(|target| target.name == connection)
            .ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::NotFound, "unknown connection")
            })?;
        apply_quirk_to_packet(&mut packet, &target.quirks.output);
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            target.send.lock().await.send((channel, packet)).await
        })
        .await
        .map_err(std::io::Error::other)?
    }

    /// Send a packet and skip the given source connection.
    async fn send_mesh_except(
        &mut self,
        channel: Option<mqtt::ConnectionHint>,
        mesh_packet: &meshtastic_connect::meshtastic::MeshPacket,
        source_connection_id: Option<ConnectionId>,
    ) {
        for capsule in self.connections.iter_mut() {
            if let Some(source_connection_id) = source_connection_id
                && capsule.id == source_connection_id
            {
                continue;
            }
            println!("> {:?} send: {:?}", capsule.name, mesh_packet);
            let mut mesh_packet = mesh_packet.clone();
            let channel = if let Some(channel) = channel.clone() {
                channel
            } else {
                println!(
                    "> {:?} use default channel: {}",
                    capsule.name, capsule.default_channel
                );
                capsule.default_channel.clone()
            };

            apply_quirk_to_packet(&mut mesh_packet, &capsule.quirks.output);

            let send = capsule.send.clone();
            tokio::spawn(async move { send.lock().await.send((channel, mesh_packet)).await });
        }
    }
}

struct ConnectionCapsule {
    id: ConnectionId,
    name: ConnectionName,
    default_channel: String,
    quirks: TransportQuirks,
    send: Arc<Mutex<connection::Sender>>,
}

pub struct ReceiveCapsule {
    pub source_connection_name: ConnectionName,
    pub incoming: connection::Incoming,
}

type RecvSetResult = (
    ConnectionId,
    Result<connection::Incoming, std::io::Error>,
    connection::Receiver,
);

type RecvSet = JoinSet<RecvSetResult>;

type InterruptSet = JoinSet<(ConnectionId, connection::Heartbeat)>;

#[derive(Default)]
pub struct Router {
    connections: Vec<ConnectionCapsule>,

    recv_set: RecvSet,

    interrupt_set: InterruptSet,
}

impl Router {
    /// Send a packet to all connections.
    pub async fn send_mesh(
        &mut self,
        channel: Option<mqtt::ConnectionHint>,
        mesh_packet: meshtastic_connect::meshtastic::MeshPacket,
    ) {
        self.send_mesh_except(channel, &mesh_packet, None).await;
    }

    /// Wait for a packet from any connection.
    pub async fn recv_mesh(&mut self) -> Result<ReceiveCapsule, std::io::Error> {
        loop {
            if self.interrupt_set.is_empty() {
                if let Some(res) = self.recv_set.join_next().await {
                    return self.process_join_recv(res).await;
                } else {
                    return Err(std::io::Error::other(
                        "No connections available".to_string(),
                    ));
                }
            } else {
                tokio::select! {
                    Some(res) = self.interrupt_set.join_next() => {
                        self.process_join_interrupt(res).await?
                    }
                    res = self.recv_set.join_next()  => {
                        if let Some(res) = res {
                        return self.process_join_recv(res).await;
                        }
                        else {
                            return Err(std::io::Error::other(
                                "No connections available".to_string(),
                            ));
                        }
                    }
                }
            }
        }
    }

    async fn process_join_interrupt(
        &mut self,
        res: Result<(ConnectionId, connection::Heartbeat), tokio::task::JoinError>,
    ) -> Result<(), std::io::Error> {
        let res = res.map_err(|e| std::io::Error::other(format!("interrupt join error: {}", e)))?;

        let (capsule_id, interruptor) = res;
        let mut sender = self.connections[capsule_id].send.lock().await;

        interruptor.send(&mut sender).await?;

        set_wait_interrupt(&mut self.interrupt_set, interruptor, capsule_id);
        Ok(())
    }

    async fn process_join_recv(
        &mut self,
        res: Result<RecvSetResult, tokio::task::JoinError>,
    ) -> Result<ReceiveCapsule, std::io::Error> {
        let res = res.map_err(|e| std::io::Error::other(format!("receiving join error: {}", e)))?;

        let (capsule_id, incoming, recv) = res;
        let capsule = &self.connections[capsule_id];
        set_wait_data(&mut self.recv_set, recv, capsule_id);
        let mut incoming = incoming?;

        if let connection::DataVariant::MeshPacket(ref mut mesh_packet) = incoming.data {
            println!("> {:?} received: {:?}", capsule.name, mesh_packet);
            apply_quirk_to_packet(mesh_packet, &capsule.quirks.input);
        }

        Ok(ReceiveCapsule {
            source_connection_name: capsule.name.clone(),
            incoming,
        })
    }
}

fn set_wait_data(recv_set: &mut RecvSet, mut recv: connection::Receiver, id: ConnectionId) {
    recv_set.spawn(async move { (id, recv.next().await, recv) });
}

fn set_wait_interrupt(
    interrupt_set: &mut InterruptSet,
    mut interrupt: connection::Heartbeat,
    id: ConnectionId,
) {
    interrupt_set.spawn(async move {
        interrupt.next().await;
        (id, interrupt)
    });
}

fn apply_quirk_to_packet(
    mesh_packet: &mut meshtastic_connect::meshtastic::MeshPacket,
    quirks: &Vec<TransportQuirk>,
) {
    const HOP_LIMIT_MAX: u32 = 7;
    for quirk in quirks {
        match quirk {
            TransportQuirk::IncrementHopLimit => {
                if mesh_packet.hop_limit < HOP_LIMIT_MAX {
                    mesh_packet.hop_limit += 1
                }
            }
            TransportQuirk::SetViaMQTT => mesh_packet.via_mqtt = true,
            TransportQuirk::UnsetViaMQTT => mesh_packet.via_mqtt = false,
            TransportQuirk::FixupHopStartIf0 => {
                if mesh_packet.hop_start == 0 && mesh_packet.hop_limit == HOP_LIMIT_MAX {
                    mesh_packet.hop_start = mesh_packet.hop_limit;
                }
            }
            TransportQuirk::DropNextHop => mesh_packet.next_hop = 0,
            TransportQuirk::DropRelayNode => mesh_packet.relay_node = 0,
        }
    }
}

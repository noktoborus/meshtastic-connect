//! Direct MQTT transport for mesh packets.

use crate::{keyring::node_id::NodeId, meshtastic};
use prost::Message;
use rumqttc::{AsyncClient, EventLoop, MqttOptions, QoS, SubscribeFilter};
use std::{net::SocketAddr, time::Duration};

/// An MQTT topic or topic prefix.
pub type Topic = String;

/// The channel ID used when forwarding a packet.
pub type ConnectionHint = String;

/// The root topic and gateway for outgoing packets.
pub struct MqttMeta {
    gateway: NodeId,
    root_topics: Vec<Topic>,
}

/// A connection to an MQTT broker.
pub struct Mqtt {
    receiver: MqttReceiver,
    sender: MqttSender,
}

/// The receiving half of an MQTT connection.
pub struct MqttReceiver {
    event_loop: EventLoop,
}

/// The sending half of an MQTT connection.
pub struct MqttSender {
    mqtt: MqttMeta,
    client: AsyncClient,
}

#[derive(Debug)]
/// Settings for connecting to an MQTT broker.
pub struct MqttBuilder {
    /// The broker address.
    pub server: SocketAddr,
    /// The broker username.
    pub username: String,
    /// The broker password.
    pub password: String,
    /// The node ID used to publish packets.
    pub gateway: NodeId,
    /// The MQTT topic prefixes for the connection.
    pub root_topic: Vec<Topic>,
}

impl MqttBuilder {
    /// Set the broker and publish settings.
    pub fn new(
        server: SocketAddr,
        username: String,
        password: String,
        gateway: NodeId,
        root_topic: Vec<Topic>,
    ) -> Self {
        Self {
            server,
            username,
            password,
            gateway,
            root_topic,
        }
    }

    /// Open the MQTT connection and subscribe to packets.
    pub async fn connect(&self) -> Result<Mqtt, std::io::Error> {
        let mut mqttoptions = MqttOptions::new(
            self.gateway.to_string(),
            self.server.ip().to_string(),
            self.server.port(),
        );
        mqttoptions.set_keep_alive(Duration::from_secs(10));
        mqttoptions.set_credentials(self.username.clone(), self.password.clone());

        let topics = self
            .root_topic
            .iter()
            .map(|v| SubscribeFilter::new(format!("{}/2/e/+/+", v), QoS::AtMostOnce));

        let (client, event_loop) = AsyncClient::new(mqttoptions, 30);
        client
            .subscribe_many(topics)
            .await
            .map_err(|e| std::io::Error::other(format!("MQTT subscription failed: {}", e)))?;

        let data = MqttMeta {
            gateway: self.gateway,
            root_topics: self.root_topic.clone(),
        };
        let reader = MqttReceiver { event_loop };
        let writer = MqttSender { mqtt: data, client };

        Ok(Mqtt {
            receiver: reader,
            sender: writer,
        })
    }
}

impl MqttReceiver {
    /// Wait for the next mesh packet from the broker.
    pub async fn next(
        &mut self,
    ) -> Result<(meshtastic::MeshPacket, ConnectionHint, NodeId), std::io::Error> {
        loop {
            let event = self.event_loop.poll().await.map_err(|e| {
                std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    format!("Recv error: {:?}", e),
                )
            })?;

            if let rumqttc::Event::Incoming(rumqttc::Packet::Publish(publish)) = event {
                let service_envelope = meshtastic::ServiceEnvelope::decode(publish.payload.clone())
                    .map_err(|e| {
                        std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!("Decode error on {:?}: {:?}", publish, e),
                        )
                    })?;
                let gateway_id =
                    NodeId::try_from(service_envelope.gateway_id.as_str()).map_err(|e| {
                        std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!(
                                "Received invalid gateway ID {:?}: {:?}",
                                service_envelope.gateway_id, e
                            ),
                        )
                    })?;

                if let Some(packet) = service_envelope.packet {
                    return Ok((packet, publish.topic, gateway_id));
                } else {
                    return Err(std::io::Error::other("Envelope has no packet".to_string()));
                }
            }
        }
    }
}
type MqttSendData = (ConnectionHint, meshtastic::MeshPacket);

impl MqttSender {
    /// Publish a mesh packet to the broker.
    pub async fn send(&mut self, send_data: MqttSendData) -> Result<(), std::io::Error> {
        let (ref channel_id, mesh_packet) = send_data;
        for root_topic in &self.mqtt.root_topics {
            let topic = format!("{}/2/e/{}/{}", root_topic, channel_id, self.mqtt.gateway);
            let service_envelope = meshtastic::ServiceEnvelope {
                packet: Some(mesh_packet.clone()),
                channel_id: channel_id.clone(),
                gateway_id: self.mqtt.gateway.into(),
            };

            self.client
                .publish(
                    topic,
                    QoS::AtLeastOnce,
                    false,
                    service_envelope.encode_to_vec(),
                )
                .await
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::UnexpectedEof, e))?;
        }
        Ok(())
    }
}

impl Mqtt {
    /// Publish a mesh packet to the broker.
    pub async fn send(&mut self, send_data: MqttSendData) -> Result<(), std::io::Error> {
        self.sender.send(send_data).await
    }

    /// Wait for the next mesh packet from the broker.
    pub async fn next(
        &mut self,
    ) -> Result<(meshtastic::MeshPacket, ConnectionHint, NodeId), std::io::Error> {
        self.receiver.next().await
    }

    /// Split the connection into its sending and receiving halves.
    pub fn split(self) -> (MqttSender, MqttReceiver) {
        (self.sender, self.receiver)
    }
}

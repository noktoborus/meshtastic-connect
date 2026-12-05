//! The Softnode router and journal server.
mod config;
mod connection;
mod error;
#[cfg(unix)]
mod ipc;
mod publish;
mod router;
mod rtc;
mod schedule;
mod session;
mod sqlite;

use clap::Parser;
use meshtastic_connect::{
    keyring::{
        Keyring,
        cryptor::{Decrypt, Encrypt},
        node_id::NodeId,
    },
    meshtastic::{self, mesh_packet},
};
use prost::Message;
use publish::Publishable;
use rand::RngExt;
use std::io::{Error, ErrorKind};
use std::{
    process::{self, exit},
    time::Duration,
};
use tokio::{
    io::AsyncWriteExt,
    time::{Instant, sleep_until},
};

use crate::config::{Args, SoftNodeConfig, load_config};

async fn handle_timer_event(
    sqlite: &sqlite::SQLite,
    schedule: &mut schedule::Schedule,
    soft_node: &SoftNodeConfig,
    keyring: &Keyring,
    router: &mut router::Router,
) {
    while let Some((_, (channel_idx, publish_idx))) = schedule.pop_if_completed() {
        let channel = &soft_node.channels[channel_idx];
        let publish_descriptor = &channel.publish[publish_idx];

        println!(
            "Publishing {:?} to channel {}",
            publish_descriptor, channel.name
        );
        let (port_num, data_payload) = publish_descriptor.pack_to_data(soft_node);
        let packet_id: u32 = rand::rng().random();
        let dest_node: NodeId = NodeId::broadcast();
        let data = meshtastic::Data {
            portnum: port_num.into(),
            payload: data_payload,
            ..Default::default()
        };

        let (channel_hash, payload_variant) = if channel.disable_encryption {
            (
                channel_idx as u32,
                mesh_packet::PayloadVariant::Decoded(data.clone()),
            )
        } else {
            let (cryptor, channel_hash) = keyring
                .cryptor_for_channel_name(soft_node.node_id, &channel.name)
                .unwrap();

            let encrypted_data = cryptor.encrypt(packet_id, data.encode_to_vec()).unwrap();
            (
                channel_hash.into(),
                mesh_packet::PayloadVariant::Encrypted(encrypted_data),
            )
        };

        let mesh_packet = meshtastic::MeshPacket {
            from: soft_node.node_id.into(),
            to: dest_node.into(),
            channel: channel_hash,
            id: packet_id,
            hop_limit: channel.hop_start.into(),
            priority: meshtastic::mesh_packet::Priority::Default.into(),
            hop_start: channel.hop_start.into(),
            payload_variant: Some(payload_variant),
            ..Default::default()
        };

        println!("send mesh: {:?}", mesh_packet);
        sqlite
            .insert_packet(
                soft_node.node_id.into(),
                &soft_node.node_id.into(),
                Some("self-generated".to_string()),
                &mesh_packet,
                Some(channel.name.clone()),
                Some(port_num),
                Some(&data.encode_to_vec()),
            )
            .await
            .unwrap();
        router
            .send_mesh(Some(channel.name.clone()), mesh_packet)
            .await;

        let interval = publish_descriptor.interval();
        if !interval.is_zero() {
            schedule.add(Instant::now() + interval, (channel_idx, publish_idx));
        }
    }
}

async fn handle_network_event(
    sqlite: &sqlite::SQLite,
    keyring: &Keyring,
    recv_capsule: router::ReceiveCapsule,
) {
    let gateway = recv_capsule.incoming.gateway_id;

    match &recv_capsule.incoming.data {
        connection::DataVariant::MeshPacket(mesh_packet) => {
            if let Some(ref payload_variant) = mesh_packet.payload_variant {
                match payload_variant {
                    mesh_packet::PayloadVariant::Decoded(data) => {
                        sqlite
                            .insert_packet(
                                gateway,
                                &recv_capsule.source_connection_name,
                                recv_capsule.incoming.connection_hint,
                                mesh_packet,
                                None,
                                Some(data.portnum()),
                                Some(&data.encode_to_vec()),
                            )
                            .await
                            .unwrap();
                    }
                    mesh_packet::PayloadVariant::Encrypted(encrypted_data) => {
                        if let Some((cryptor, data)) = match keyring.cryptor_for(
                            NodeId::from(mesh_packet.from),
                            NodeId::from(mesh_packet.to),
                            mesh_packet.channel.into(),
                        ) {
                            Some(cryptor) => {
                                match cryptor.decrypt(mesh_packet.id, encrypted_data.clone()) {
                                    Ok(decrypted_data) => {
                                        match meshtastic::Data::decode(decrypted_data.as_slice()) {
                                            Ok(data) => Some((cryptor, data)),
                                            Err(err) => {
                                                println!("Failed to construct data: {}", err);
                                                None
                                            }
                                        }
                                    }
                                    Err(err) => {
                                        println!("Failed to decrypt encrypted data: {}", err);
                                        None
                                    }
                                }
                            }
                            None => {
                                println!("No cryptor found for packet: {:?}", mesh_packet);
                                None
                            }
                        } {
                            sqlite
                                .insert_packet(
                                    gateway,
                                    &recv_capsule.source_connection_name,
                                    recv_capsule.incoming.connection_hint,
                                    mesh_packet,
                                    Some(cryptor.to_string()),
                                    Some(data.portnum()),
                                    Some(&data.encode_to_vec()),
                                )
                                .await
                                .unwrap();
                        } else {
                            sqlite
                                .insert_packet(
                                    gateway,
                                    &recv_capsule.source_connection_name,
                                    recv_capsule.incoming.connection_hint,
                                    mesh_packet,
                                    None,
                                    None,
                                    Some(encrypted_data),
                                )
                                .await
                                .unwrap();
                        };
                    }
                }
            } else {
                println!("No data received: {:?}", mesh_packet);
                sqlite
                    .insert_packet(
                        gateway,
                        &recv_capsule.source_connection_name,
                        recv_capsule.incoming.connection_hint,
                        mesh_packet,
                        None,
                        None,
                        None,
                    )
                    .await
                    .unwrap();
            }
        }
        connection::DataVariant::Unstructured(items) => {
            tokio::io::stderr().write_all(items).await.unwrap()
        }
    }
}

#[tokio::main]
async fn main() {
    let args = Args::parse();
    let config = load_config(&args).unwrap_or_else(|| {
        println!("Config file not loaded: try type `--help` to get help");
        process::exit(1)
    });

    let soft_node = config.soft_node;
    let mut schedule = schedule::Schedule::new(&soft_node.channels);
    let mut router = router::Router::default();
    let sqlite_name = format!("journal-{:x}.sqlite", soft_node.node_id);
    let sqlite = sqlite::SQLite::new(sqlite_name.as_str()).await.unwrap();

    let (client_sender, mut client_commands) =
        tokio::sync::mpsc::channel::<session::SendCommand>(16);
    #[cfg(unix)]
    if let Some(ipc_config) = soft_node.ipc.clone() {
        let journal = sqlite.clone();
        let sender = client_sender.clone();
        tokio::spawn(async move {
            if let Err(error) = ipc::run(ipc_config, journal, sender).await {
                eprintln!("IPC server: {error}");
            }
        });
    }

    if let Some(rtc_config) = soft_node.rtc.clone() {
        let journal = sqlite.clone();
        let path = args.main_file;
        let sender = client_sender;
        tokio::spawn(async move {
            if let Err(error) = rtc::run(rtc_config, path, journal, sender).await {
                eprintln!("WebRTC server: {error}");
            }
        });
    }

    let mut keyring = Keyring::new();

    for channel in config.keys.channels {
        keyring.add_channel_with_name(channel.name.as_str(), channel.key);
    }

    for peer in config.keys.peers {
        if let Some(skey) = peer.private_key {
            keyring.add_peer(peer.node_id, skey);
        } else if let Some(pkey) = peer.public_key {
            keyring.add_remote_peer(peer.node_id, pkey);
        }
    }

    println!();

    for transport in &soft_node.transport {
        router.add_connection(
            transport.name.clone(),
            transport.quirks.clone(),
            soft_node.default_channel.clone(),
            connection::build(transport.clone(), &soft_node).await,
        );
    }

    let handle_error = |err: Error| {
        if err.kind() == ErrorKind::InvalidData {
            println!("Invalid data received: {}", err);
        } else {
            println!("exit on error {:?}: {}", err.kind(), err);
            exit(1);
        }
    };

    loop {
        let next_wakeup = schedule
            .next_wakeup()
            .unwrap_or_else(|| Instant::now() + Duration::from_hours(24));

        tokio::select! {
            _ = sleep_until(next_wakeup) => {
                handle_timer_event(&sqlite, &mut schedule, &soft_node, &keyring, &mut router).await;
            },
            Some(command) = client_commands.recv() => {
                let result = publish_text(&router, &soft_node, &keyring, &sqlite, command.message).await;
                let _ = command.result.send(result);
            },
            result = router.recv_mesh(), if !soft_node.transport.is_empty() => {
                match result {
                    Ok(recv_capsule) => { handle_network_event(&sqlite, &keyring, recv_capsule).await; }
                    Err(err) => handle_error(err),
                }
            }
        }
    }
}

async fn publish_text(
    router: &router::Router,
    config: &SoftNodeConfig,
    keys: &Keyring,
    journal: &sqlite::SQLite,
    request: meshtastic_connect::softnode::SendText,
) -> std::io::Result<u32> {
    let (index, channel) = config
        .channels
        .iter()
        .enumerate()
        .find(|(_, channel)| channel.name == request.channel)
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "unknown channel"))?;
    if request.text.is_empty() || request.text.len() > 200 {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "message must contain 1 to 200 bytes",
        ));
    }
    let id = rand::rng().random();
    let port = meshtastic::PortNum::TextMessageApp;
    let data = meshtastic::Data {
        portnum: port.into(),
        payload: request.text.into_bytes(),
        ..Default::default()
    };
    let encoded = data.encode_to_vec();
    let (channel_id, payload) = if channel.disable_encryption {
        (
            u32::try_from(index).map_err(Error::other)?,
            mesh_packet::PayloadVariant::Decoded(data),
        )
    } else {
        let (cryptor, hash) = keys
            .cryptor_for_channel_name(config.node_id, &channel.name)
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "channel key is missing"))?;
        let encrypted = cryptor.encrypt(id, encoded.clone()).map_err(Error::other)?;
        (
            hash.into(),
            mesh_packet::PayloadVariant::Encrypted(encrypted),
        )
    };
    let packet = meshtastic::MeshPacket {
        id,
        from: config.node_id.into(),
        to: request.destination.unwrap_or(u32::MAX),
        channel: channel_id,
        hop_start: channel.hop_start.into(),
        hop_limit: channel.hop_start.into(),
        payload_variant: Some(payload),
        ..Default::default()
    };
    router
        .send_on(&request.connection, request.channel.clone(), packet.clone())
        .await?;
    if let Err(error) = journal
        .insert_packet(
            Some(config.node_id),
            &request.connection,
            None,
            &packet,
            Some(request.channel),
            Some(port),
            Some(&encoded),
        )
        .await
    {
        eprintln!("Journal write for sent packet {id}: {error}");
    }
    Ok(id)
}

use crate::router::ConnectionName;
use chrono::{DateTime, Utc};
use meshtastic_connect::softnode::Packet;
use meshtastic_connect::{keyring::node_id::NodeId, meshtastic, transport::mqtt::ConnectionHint};
use prost::Message;
use tokio_rusqlite::{Connection, params, rusqlite};

#[derive(Clone)]
pub(crate) struct SQLite {
    conn: Connection,
    pub(crate) changes: tokio::sync::watch::Sender<()>,
}

impl SQLite {
    pub(crate) async fn new(db_path: &str) -> tokio_rusqlite::Result<Self> {
        let conn = Connection::open(db_path).await?;
        conn.call(|conn| {
            conn.execute(
                "CREATE TABLE IF NOT EXISTS mesh_packets (
                log_time TEXT NOT NULL DEFAULT (STRFTIME('%Y-%m-%d %H:%M:%f', 'NOW')),
                id INTEGER NOT NULL,
                'from' TEXT NOT NULL,
                'to' TEXT NOT NULL,
                channel INTEGER NOT NULL,
                rx_time TEXT NOT NULL,
                rx_snr REAL NOT NULL,
                hop_limit INTEGER NOT NULL,
                want_ack INTEGER NOT NULL,
                priority INTEGER NOT NULL,
                rx_rssi INTEGER NOT NULL,
                via_mqtt INTEGER NOT NULL,
                hop_start INTEGER NOT NULL,
                public_key BLOB,
                pki_encrypted INTEGER NOT NULL,
                next_hop INTEGER NOT NULL,
                relay_node INTEGER NOT NULL,
                channel_name TEXT,
                port_num TEXT,
                data BLOB,
                connection_name TEXT,
                connection_hint TEXT,
                gateway TEXT,
                sequence_number INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT
            )",
                [],
            )
        })
        .await?;

        Ok(Self {
            conn,
            changes: tokio::sync::watch::channel(()).0,
        })
    }

    pub(crate) async fn recent_cursor(&self, history_seconds: u32) -> tokio_rusqlite::Result<u64> {
        self.conn
            .call(move |conn| {
                conn.query_row(
                    "SELECT COALESCE(
                        MIN(CASE WHEN log_time >= STRFTIME('%Y-%m-%d %H:%M:%f', 'now', PRINTF('-%d seconds', ?1))
                            THEN sequence_number END) - 1,
                        MAX(sequence_number), 0
                    ) FROM mesh_packets",
                    [history_seconds],
                    |row| {
                        let cursor: i64 = row.get(0)?;
                        u64::try_from(cursor)
                            .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(0, cursor))
                    },
                )
            })
            .await
    }

    pub(crate) async fn select_packet(&self, after: u64) -> tokio_rusqlite::Result<Option<Packet>> {
        use rusqlite::OptionalExtension;

        let Ok(cursor) = i64::try_from(after) else {
            return Ok(None);
        };
        self.conn
            .call(move |conn| {
                conn.query_row(
                    r#"SELECT id, "from", "to", channel, rx_time, rx_snr, hop_limit,
                 want_ack, priority, rx_rssi, via_mqtt, hop_start, public_key, pki_encrypted,
                 next_hop, relay_node, port_num, data, connection_name, connection_hint,
                 gateway, sequence_number, log_time FROM mesh_packets
                 WHERE sequence_number > ?1 ORDER BY sequence_number LIMIT 1"#,
                    [cursor],
                    |row| {
                        let node = |column| -> rusqlite::Result<Option<u32>> {
                            row.get::<_, Option<String>>(column)?
                                .map(|value| {
                                    NodeId::try_from(value).map(u32::from).map_err(|error| {
                                        rusqlite::Error::FromSqlConversionFailure(
                                            column,
                                            rusqlite::types::Type::Text,
                                            Box::new(error),
                                        )
                                    })
                                })
                                .transpose()
                        };
                        let encoded: Option<Vec<u8>> = row.get(17)?;
                        let is_decoded = row.get::<_, Option<String>>(16)?.is_some();
                        let payload_variant = encoded
                            .map(|bytes| {
                                if is_decoded {
                                    meshtastic::Data::decode(bytes.as_slice())
                                        .map(meshtastic::mesh_packet::PayloadVariant::Decoded)
                                        .map_err(|error| {
                                            rusqlite::Error::FromSqlConversionFailure(
                                                17,
                                                rusqlite::types::Type::Blob,
                                                Box::new(error),
                                            )
                                        })
                                } else {
                                    Ok(meshtastic::mesh_packet::PayloadVariant::Encrypted(bytes))
                                }
                            })
                            .transpose()?;
                        let rx_time: DateTime<Utc> = row.get(4)?;
                        let mesh = meshtastic::MeshPacket {
                            id: row.get(0)?,
                            from: node(1)?.unwrap_or_default(),
                            to: node(2)?.unwrap_or_default(),
                            channel: row.get(3)?,
                            rx_time: u32::try_from(rx_time.timestamp()).unwrap_or_default(),
                            rx_snr: row.get(5)?,
                            hop_limit: row.get(6)?,
                            want_ack: row.get(7)?,
                            priority: row.get(8)?,
                            rx_rssi: row.get(9)?,
                            via_mqtt: row.get(10)?,
                            hop_start: row.get(11)?,
                            public_key: row.get::<_, Option<Vec<u8>>>(12)?.unwrap_or_default(),
                            pki_encrypted: row.get(13)?,
                            next_hop: row.get(14)?,
                            relay_node: row.get(15)?,
                            payload_variant,
                            ..Default::default()
                        };
                        let sequence: i64 = row.get(21)?;
                        let timestamp: DateTime<Utc> = row.get(22)?;
                        Ok(Packet {
                            sequence: u64::try_from(sequence).map_err(|_| {
                                rusqlite::Error::IntegralValueOutOfRange(21, sequence)
                            })?,
                            stored_at_ms: timestamp.timestamp_millis(),
                            mesh_packet: mesh.encode_to_vec(),
                            gateway: node(20)?,
                            connection: row.get::<_, Option<String>>(18)?.unwrap_or_default(),
                            connection_hint: row.get(19)?,
                        })
                    },
                )
                .optional()
            })
            .await
    }

    /// Store the received packet. A port number marks a decoded payload.
    #[expect(
        clippy::too_many_arguments,
        reason = "The packet and its receive metadata make up one journal row."
    )]
    pub(crate) async fn insert_packet(
        &self,
        gateway: Option<NodeId>,
        connection_name: &ConnectionName,
        connection_hint: Option<ConnectionHint>,
        packet: &meshtastic::MeshPacket,
        channel_name: Option<String>,
        port_num: Option<meshtastic::PortNum>,
        data: Option<&Vec<u8>>,
    ) -> tokio_rusqlite::Result<()> {
        let connection_name = connection_name.clone();
        let connection_hint = connection_hint.clone();
        let packet = packet.clone();
        let data = data.cloned();

        self.conn.call(move |conn|  {
            conn.execute(
            "INSERT INTO mesh_packets (
                'from', 'to', channel, id, rx_time, rx_snr, hop_limit, want_ack,
                priority, rx_rssi, via_mqtt, hop_start, public_key, pki_encrypted,
                next_hop, relay_node, channel_name, port_num, data, connection_name, connection_hint, gateway
            ) VALUES (?1, ?2, ?3, ?4, DATETIME(?5, 'unixepoch'), ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)",
            params![
                NodeId::from(packet.from).to_string(),
                NodeId::from(packet.to).to_string(),
                packet.channel,
                packet.id,
                packet.rx_time,
                packet.rx_snr,
                packet.hop_limit,
                packet.want_ack as i32,
                packet.priority,
                packet.rx_rssi,
                packet.via_mqtt as i32,
                packet.hop_start,
                packet.public_key,
                packet.pki_encrypted as i32,
                packet.next_hop,
                packet.relay_node,
                channel_name,
                port_num.map(|v| v.as_str_name()),
                data,
                connection_name,
                connection_hint,
                gateway.map(|v| v.to_string()),
            ],
        )
        }).await?;
        self.changes.send_replace(());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn journal_resumes_after_the_last_sequence() {
        let journal = SQLite::new(":memory:").await.unwrap();
        let mut changes = journal.changes.subscribe();
        for id in [21, 22] {
            journal
                .insert_packet(
                    Some(13.into()),
                    &"radio".into(),
                    None,
                    &meshtastic::MeshPacket {
                        id,
                        from: 42,
                        to: u32::MAX,
                        ..Default::default()
                    },
                    None,
                    None,
                    None,
                )
                .await
                .unwrap();
        }
        changes.changed().await.unwrap();

        let first = journal.select_packet(0).await.unwrap().unwrap();
        let next = journal
            .select_packet(first.sequence)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(next.sequence, first.sequence + 1);
        assert_eq!(
            meshtastic::MeshPacket::decode(next.mesh_packet.as_slice())
                .unwrap()
                .id,
            22
        );
        assert_eq!(next.gateway, Some(13));
        assert!(
            journal
                .select_packet(next.sequence)
                .await
                .unwrap()
                .is_none()
        );
    }
}

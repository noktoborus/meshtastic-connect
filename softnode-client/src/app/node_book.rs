//! User annotations for nodes and map zones.

use std::collections::{HashMap, hash_map::Entry};

use geo::{Distance, Haversine, Point};
use meshtastic_connect::keyring::node_id::NodeId;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Copy, PartialEq, Default)]
/// Position overrides for a node.
pub struct NodeAnnotation {
    /// The user-supplied position, if any.
    pub position: Option<Point<f64>>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
/// An area where reported positions are ignored.
pub struct IgnoreZone {
    /// The display name of the zone.
    #[serde(rename = "Title")]
    pub name: String,
    /// The geographic center of the zone.
    #[serde(rename = "Center")]
    pub center: Point<f64>,
    /// The radius in meters.
    #[serde(rename = "Radius")]
    pub radius_meters: f32,
}

impl IgnoreZone {
    /// Check whether a point is within the zone.
    pub fn contains(&self, point: Point<f64>) -> bool {
        let distance = Haversine.distance(self.center, point);
        distance <= self.radius_meters as f64
    }
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, Hash, PartialEq, Eq)]
/// A local key for an ignore zone.
pub struct ZoneId(u32);

impl ZoneId {
    /// Return this ID and advance it to the next value.
    pub fn take_next(&mut self) -> Self {
        let id = self.0;
        self.0 += 1;
        ZoneId(id)
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
/// Node annotations and ignore zones.
/// The application saves the book separately from the map view settings.
pub struct NodeBook {
    zone_id_generator: ZoneId,
    ignore_zones: HashMap<ZoneId, IgnoreZone>,
    annotation: HashMap<NodeId, NodeAnnotation>,
}

impl Default for NodeBook {
    fn default() -> Self {
        let mut new = Self {
            zone_id_generator: ZoneId(0),
            ignore_zones: HashMap::new(),
            annotation: HashMap::new(),
        };
        new.zone_add(IgnoreZone {
            name: "Null Island".into(),
            center: Point::new(0.0, 0.0),
            radius_meters: 500.0,
        });

        new
    }
}

impl NodeBook {
    /// Find a zone that contains the point.
    pub fn point_in_zone(&self, point: Point<f64>) -> Option<ZoneId> {
        self.ignore_zones
            .iter()
            .find(|(_, zone)| zone.contains(point))
            .map(|(id, _)| *id)
    }

    /// List zones by name with mutable references.
    pub fn zones_list_mut(&mut self) -> Vec<(ZoneId, &mut IgnoreZone)> {
        self.ignore_zones
            .iter_mut()
            .map(|(id, zone)| (*id, zone))
            .collect()
    }

    /// List zones by name.
    pub fn zones_list(&self) -> Vec<(ZoneId, &IgnoreZone)> {
        self.ignore_zones
            .iter()
            .map(|(id, zone)| (*id, zone))
            .collect()
    }

    /// Store a new zone and return its ID.
    pub fn zone_add(&mut self, zone: IgnoreZone) -> ZoneId {
        let next_id = self.zone_id_generator.take_next();
        self.ignore_zones.insert(next_id, zone);
        next_id
    }

    /// Look up a zone for editing.
    pub fn zone_get_mut(&mut self, key: &ZoneId) -> Option<&mut IgnoreZone> {
        self.ignore_zones.get_mut(key)
    }

    /// Get the zone entry for the given ID.
    pub fn zone(&mut self, key: ZoneId) -> Entry<'_, ZoneId, IgnoreZone> {
        self.ignore_zones.entry(key)
    }

    /// Delete a zone by ID.
    pub fn remove_zone(&mut self, id: ZoneId) {
        self.ignore_zones.remove(&id);
    }

    /// Get the annotation entry for the given node.
    pub fn node(&mut self, key: NodeId) -> Entry<'_, NodeId, NodeAnnotation> {
        self.annotation.entry(key)
    }

    /// Find a node annotation.
    pub fn node_get(&self, key: &NodeId) -> Option<&NodeAnnotation> {
        self.annotation.get(key)
    }

    /// Remove an annotation.
    pub fn node_remove(&mut self, key: &NodeId) {
        self.annotation.remove(key);
    }
}

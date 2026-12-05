//! Telemetry series and measurements.

use chrono::{DateTime, Utc};
use std::fmt::Display;

#[derive(Clone, serde::Deserialize, serde::Serialize)]
/// A voltage and current measurement.
pub struct PowerMetrics {
    voltage: f32,
    current: f32,
}

#[derive(
    Debug, serde::Deserialize, serde::Serialize, PartialEq, Eq, Hash, Clone, Copy, PartialOrd, Ord,
)]
/// The kind of measurement reported by a node.
pub enum TelemetryVariant {
    /// Seconds since the node started.
    UptimeSeconds,

    /// Ambient pressure.
    BarometricPressure,
    /// Ambient temperature.
    EnvironmentTemperature,
    /// Ultraviolet light level.
    UVLux,
    /// Visible light level.
    Lux,
    /// Indoor air quality index.
    Iaq,
    /// Ambient relative humidity.
    Humidity,
    /// Gas sensor resistance.
    GasResistance,
    /// Radiation level.
    Radiation,
    /// Voltage on a power monitor channel.
    PowerMetricVoltage(usize),
    /// Current on a power monitor channel.
    PowerMetricCurrent(usize),
    //
    /// Share of time spent transmitting.
    AirUtilTx,
    /// Share of time the channel is in use.
    ChannelUtilization,
    /// Node supply voltage.
    Voltage,
    /// Remaining battery charge.
    BatteryLevel,

    /// Heart rate.
    HeartRate,
    /// Blood oxygen saturation.
    SpO2,
    /// Body temperature.
    HealthTemperature,
    /// PM1.0 mass concentration under standard conditions.
    AirPM10Standard,
    /// PM2.5 mass concentration under standard conditions.
    AirPM25Standard,
    /// PM10 mass concentration under standard conditions.
    AirPM100Standard,
    /// PM1.0 mass concentration under environmental conditions.
    AirPM10Environmental,
    /// PM2.5 mass concentration under environmental conditions.
    AirPM25Environmental,
    /// PM10 mass concentration under environmental conditions.
    AirPM100Environmental,
    /// Count of particles over 0.3 µm.
    AirParticles03um,
    /// Count of particles over 0.5 µm.
    AirParticles05um,
    /// Count of particles over 1.0 µm.
    AirParticles10um,
    /// Count of particles over 2.5 µm.
    AirParticles25um,
    /// Count of particles over 5.0 µm.
    AirParticles50um,
    /// Count of particles over 10 µm.
    AirParticles100um,
    /// Carbon dioxide concentration.
    AirCo2,
    /// Temperature from the carbon dioxide sensor.
    AirCo2Temperature,
    /// Humidity from the carbon dioxide sensor.
    AirCo2Humidity,

    /// Number of Wi-Fi devices counted.
    PaxWifi,
    /// Number of Bluetooth LE devices counted.
    PaxBLE,
}

impl Display for TelemetryVariant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TelemetryVariant::BarometricPressure => write!(f, "Pressure"),
            TelemetryVariant::EnvironmentTemperature => write!(f, "Environment Temperature"),
            TelemetryVariant::Lux => write!(f, "Lux"),
            TelemetryVariant::UVLux => write!(f, "ULux"),
            TelemetryVariant::Iaq => write!(f, "Iaq"),
            TelemetryVariant::Humidity => write!(f, "Humidity"),
            TelemetryVariant::GasResistance => write!(f, "Gas Resistance"),
            TelemetryVariant::Radiation => write!(f, "Radiation"),
            TelemetryVariant::PowerMetricVoltage(channel) => {
                write!(f, "Voltage ch. {}", channel)
            }
            TelemetryVariant::PowerMetricCurrent(channel) => {
                write!(f, "Current ch. {}", channel)
            }
            TelemetryVariant::AirUtilTx => write!(f, "Device Air Util Tx"),
            TelemetryVariant::ChannelUtilization => write!(f, "Device Channel Utilization"),
            TelemetryVariant::Voltage => write!(f, "Device Voltage"),
            TelemetryVariant::BatteryLevel => write!(f, "Device Battery Level"),
            TelemetryVariant::HeartRate => write!(f, "Heart Rate"),
            TelemetryVariant::SpO2 => write!(f, "SpO2"),
            TelemetryVariant::HealthTemperature => write!(f, "Health Temperature"),
            TelemetryVariant::UptimeSeconds => write!(f, "Uptime Seconds"),
            TelemetryVariant::AirPM10Standard => write!(f, "Air PM10 Standard"),
            TelemetryVariant::AirPM25Standard => write!(f, "Air PM25 Standard"),
            TelemetryVariant::AirPM100Standard => write!(f, "Air PM100 Standard"),
            TelemetryVariant::AirPM10Environmental => write!(f, "Air PM10 Environmental"),
            TelemetryVariant::AirPM25Environmental => write!(f, "Air PM25 Environmental"),
            TelemetryVariant::AirPM100Environmental => write!(f, "Air PM100 Environmental"),
            TelemetryVariant::AirParticles03um => write!(f, "Air Particles 0.3 um"),
            TelemetryVariant::AirParticles05um => write!(f, "Air Particles 0.5 um"),
            TelemetryVariant::AirParticles10um => write!(f, "Air Particles 10 um"),
            TelemetryVariant::AirParticles25um => write!(f, "Air Particles 25 um"),
            TelemetryVariant::AirParticles50um => write!(f, "Air Particles 50 um"),
            TelemetryVariant::AirParticles100um => write!(f, "Air Particles 100 um"),
            TelemetryVariant::AirCo2 => write!(f, "Air CO2"),
            TelemetryVariant::AirCo2Temperature => write!(f, "Air CO2 Temperature"),
            TelemetryVariant::AirCo2Humidity => write!(f, "Air CO2 Humidity"),
            TelemetryVariant::PaxWifi => write!(f, "Paxcounter Wifi"),
            TelemetryVariant::PaxBLE => write!(f, "Paxcounter BLE"),
        }
    }
}

macro_rules! push_statistic {
    ($list:expr, $packet:expr) => {
        if !$list.is_empty() {
            for (i, v) in $list.iter().rev().enumerate() {
                if v == &$packet {
                    break;
                }

                if $packet.timestamp > v.timestamp {
                    $list.insert($list.len() - i, $packet);
                    break;
                }
            }
        } else {
            $list.push($packet);
        }
    };
}

pub(super) use push_statistic;

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, PartialEq, PartialOrd)]
/// A measurement and its observation time.
pub struct TelemetryValue {
    /// The time of the measurement.
    pub timestamp: DateTime<Utc>,
    /// The measurement value in its protocol units.
    pub value: f64,
}

#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize, PartialEq, PartialOrd)]
/// A time series and its detected peaks.
pub struct NodeTelemetry {
    /// The measurements ordered by time.
    pub values: Vec<TelemetryValue>,
    /// The local minima of the series.
    pub min_peaks: Vec<TelemetryValue>,
    /// The local maxima of the series.
    pub max_peaks: Vec<TelemetryValue>,
}

impl NodeTelemetry {
    /// Ignore consecutive duplicate values when detecting peaks.
    pub fn push(&mut self, value: TelemetryValue) {
        push_statistic!(self.values, value);
        self.min_peaks.clear();
        self.max_peaks.clear();

        let mut compressed = Vec::new();
        for value in &self.values {
            if compressed
                .last()
                .is_none_or(|last: &TelemetryValue| last.value != value.value)
            {
                compressed.push(value.clone());
            }
        }

        let delta_avg = compressed
            .windows(2)
            .map(|w| (w[1].value - w[0].value).abs())
            .sum::<f64>()
            / (self.values.len().saturating_sub(1) as f64);

        for w in compressed.windows(3) {
            let [prev, current, next] = w else {
                continue;
            };
            let da = (current.value - prev.value).abs();
            let db = (current.value - next.value).abs();
            if da < delta_avg || db < delta_avg {
                continue;
            }
            if current.value < prev.value && current.value < next.value {
                self.min_peaks.push(current.clone());
            } else if current.value > prev.value && current.value > next.value {
                self.max_peaks.push(current.clone());
            }
        }
    }
}

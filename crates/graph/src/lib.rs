// SPDX-License-Identifier: MIT OR Apache-2.0
//! Serializable mixer graph and project model for Faderry.

use serde::{Deserialize, Serialize};

pub const PROJECT_SCHEMA: u32 = 1;
pub const EQ_BANDS: usize = 31;
/// Upper bound for input gain; high enough to lift quiet microphones.
pub const MAX_INPUT_GAIN_DB: f32 = 30.0;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Eq31 {
    pub bands: [f32; EQ_BANDS],
}

impl Default for Eq31 {
    fn default() -> Self {
        Self {
            bands: [0.0; EQ_BANDS],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LowCut {
    pub hz: f32,
    pub slope: u8,
}

impl Default for LowCut {
    fn default() -> Self {
        Self {
            hz: 90.0,
            slope: 24,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Limiter {
    pub on: bool,
    pub ceiling_dbtp: f32,
}

impl Default for Limiter {
    fn default() -> Self {
        Self {
            on: true,
            ceiling_dbtp: -1.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Route {
    pub input: u8,
    pub bus: u8,
    pub on: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    pub id: String,
    pub name: String,
    pub device_id: String,
    pub channels: Vec<u16>,
    pub gain_db: f32,
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
    pub pfl: bool,
    pub phase: bool,
    pub low_cut: LowCut,
    pub eq: Eq31,
    pub routes: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Bus {
    pub id: String,
    pub name: String,
    pub device_id: String,
    pub channels: Vec<u16>,
    pub delay_ms: f32,
    pub fader_db: f32,
    #[serde(default)]
    pub mute: bool,
    pub eq: Eq31,
    pub limiter: Limiter,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ControlSettings {
    pub http_port: u16,
}

impl Default for ControlSettings {
    fn default() -> Self {
        Self { http_port: 8737 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub schema: u32,
    pub sample_rate: u32,
    pub block_frames: usize,
    pub inputs: Vec<Input>,
    pub buses: Vec<Bus>,
    pub routes: Vec<Route>,
    pub control: ControlSettings,
}

impl Default for Project {
    fn default() -> Self {
        let inputs = (0..8)
            .map(|index| Input {
                id: format!("input{}", index + 1),
                name: format!("Input {}", index + 1),
                device_id: "null-input".to_owned(),
                channels: vec![index as u16],
                gain_db: 0.0,
                pan: 0.0,
                mute: false,
                solo: false,
                pfl: false,
                phase: false,
                low_cut: LowCut::default(),
                eq: Eq31::default(),
                routes: vec![0],
            })
            .collect();
        let buses = (0..8)
            .map(|index| Bus {
                id: format!("bus{}", index + 1),
                name: if index == 0 {
                    "Program".to_owned()
                } else {
                    format!("Bus {}", index + 1)
                },
                device_id: "null-output".to_owned(),
                channels: vec![0, 1],
                delay_ms: 0.0,
                fader_db: 0.0,
                mute: false,
                eq: Eq31::default(),
                limiter: Limiter::default(),
            })
            .collect();
        let routes = (0..8)
            .map(|input| Route {
                input,
                bus: 0,
                on: true,
            })
            .collect();
        Self {
            schema: PROJECT_SCHEMA,
            sample_rate: 48_000,
            block_frames: 128,
            inputs,
            buses,
            routes,
            control: ControlSettings::default(),
        }
    }
}

impl Project {
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.schema == PROJECT_SCHEMA,
            "unsupported project schema {}",
            self.schema
        );
        anyhow::ensure!(
            matches!(self.sample_rate, 44_100 | 48_000 | 96_000),
            "unsupported sample rate"
        );
        anyhow::ensure!(
            matches!(self.block_frames, 64 | 128 | 256 | 512 | 1024 | 2048),
            "unsupported block size"
        );
        anyhow::ensure!(self.inputs.len() <= 8, "at most 8 inputs are supported");
        anyhow::ensure!(self.buses.len() <= 8, "at most 8 buses are supported");
        for input in &self.inputs {
            anyhow::ensure!(
                input.eq.bands.len() == EQ_BANDS,
                "input EQ must contain 31 bands"
            );
            anyhow::ensure!(
                (-1.0..=1.0).contains(&input.pan),
                "input pan must be between -1 and 1"
            );
        }
        for bus in &self.buses {
            anyhow::ensure!(
                bus.eq.bands.len() == EQ_BANDS,
                "bus EQ must contain 31 bands"
            );
        }
        for route in &self.routes {
            anyhow::ensure!(
                usize::from(route.input) < self.inputs.len(),
                "route input is out of range"
            );
            anyhow::ensure!(
                usize::from(route.bus) < self.buses.len(),
                "route bus is out of range"
            );
        }
        Ok(())
    }

    pub fn to_json(&self) -> anyhow::Result<String> {
        self.validate()?;
        Ok(serde_json::to_string_pretty(self)?)
    }

    pub fn from_json(json: &str) -> anyhow::Result<Self> {
        let project: Self = serde_json::from_str(json)?;
        project.validate()?;
        Ok(project)
    }
}

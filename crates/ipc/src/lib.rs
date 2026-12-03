// SPDX-License-Identifier: MIT OR Apache-2.0
//! Bounded command queues and meter frames shared by Faderry processes.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use faderry_graph::Project;
use serde::{Deserialize, Serialize};

pub const METER_SCHEMA: u32 = 1;
pub const METER_MAPPING: &str = "faderry.meters.v1";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Target {
    Input(u8),
    Bus(u8),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Cmd {
    SetGain { input: u8, db: f32 },
    SetPan { input: u8, pan: f32 },
    SetMute { input: u8, on: bool },
    SetSolo { input: u8, on: bool },
    SetPfl { input: u8, on: bool },
    SetPhase { input: u8, on: bool },
    SetLowCut { input: u8, hz: f32, slope: u8 },
    SetEqBand { target: Target, band: u8, db: f32 },
    SetRoute { input: u8, bus: u8, on: bool },
    SetBusDelay { bus: u8, ms: f32 },
    SetBusFader { bus: u8, db: f32 },
    SetBusMute { bus: u8, on: bool },
    SetBusLimiter { bus: u8, on: bool, ceiling: f32 },
    ApplyProject(Box<Project>),
}

pub struct CommandQueue;

impl CommandQueue {
    pub fn new(capacity: usize) -> (rtrb::Producer<Cmd>, rtrb::Consumer<Cmd>) {
        rtrb::RingBuffer::new(capacity.max(2))
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Peak {
    pub peak_db: f32,
    pub hold_db: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct BusMeter {
    pub peak_db: f32,
    pub hold_db: f32,
    pub lufs_s: f32,
    pub gr_db: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct MeterFrame {
    pub seq: u64,
    pub inputs: [Peak; 8],
    pub buses: [BusMeter; 8],
    pub xruns: u64,
    pub cpu_pct: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeterHeader {
    pub magic: [u8; 8],
    pub schema: u32,
    pub frame_size: u32,
    pub seq: u64,
}

impl Default for MeterHeader {
    fn default() -> Self {
        Self {
            magic: *b"FADMETR\0",
            schema: METER_SCHEMA,
            frame_size: std::mem::size_of::<MeterFrame>() as u32,
            seq: 0,
        }
    }
}

#[derive(Clone)]
pub struct MeterTable {
    header: MeterHeader,
    frame: Arc<RwLock<MeterFrame>>,
    sequence: Arc<AtomicU64>,
}

impl Default for MeterTable {
    fn default() -> Self {
        Self::new()
    }
}

impl MeterTable {
    pub fn new() -> Self {
        Self {
            header: MeterHeader::default(),
            frame: Arc::new(RwLock::new(MeterFrame::default())),
            sequence: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn header(&self) -> MeterHeader {
        let mut header = self.header;
        header.seq = self.sequence.load(Ordering::Acquire);
        header
    }

    pub fn publish(&self, mut frame: MeterFrame) {
        let next_seq = self
            .sequence
            .fetch_add(1, Ordering::AcqRel)
            .saturating_add(1);
        frame.seq = next_seq;
        if let Ok(mut current) = self.frame.write() {
            *current = frame;
        }
    }

    pub fn snapshot(&self) -> MeterFrame {
        self.frame.read().map(|frame| *frame).unwrap_or_default()
    }
}

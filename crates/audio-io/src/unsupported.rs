// SPDX-License-Identifier: GPL-3.0-or-later
use anyhow::bail;

use crate::{AudioBackend, AudioStream, DeviceInfo};

#[derive(Clone, Copy, Debug, Default)]
pub struct UnsupportedBackend;

impl AudioBackend for UnsupportedBackend {
    fn name(&self) -> &'static str {
        "unsupported"
    }

    fn list_inputs(&self) -> anyhow::Result<Vec<DeviceInfo>> {
        bail!("live device enumeration is implemented for Windows WASAPI only")
    }

    fn list_outputs(&self) -> anyhow::Result<Vec<DeviceInfo>> {
        bail!("live device enumeration is implemented for Windows WASAPI only")
    }

    fn open_capture(
        &self,
        _dev: &str,
        _sr: u32,
        _block: usize,
        _chans: &[u16],
        _notifier: std::sync::Arc<crate::CaptureNotifier>,
        _sink: rtrb::Producer<f32>,
    ) -> anyhow::Result<Box<dyn AudioStream>> {
        bail!("live capture is implemented for Windows WASAPI only")
    }

    fn open_playback(
        &self,
        _dev: &str,
        _sr: u32,
        _block: usize,
        _chans: &[u16],
        _notifier: std::sync::Arc<crate::CaptureNotifier>,
        _src: rtrb::Consumer<f32>,
    ) -> anyhow::Result<Box<dyn AudioStream>> {
        bail!("live playback is implemented for Windows WASAPI only")
    }
}

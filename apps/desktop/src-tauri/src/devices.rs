// SPDX-License-Identifier: GPL-3.0-or-later
use std::sync::Mutex;
use std::time::{Duration, Instant};

use faderry_engine::{AudioEngine, DeviceLists};

const MAX_AGE: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(crate) struct DeviceCache {
    current: Mutex<Option<(Instant, DeviceLists)>>,
    scan: Mutex<()>,
}

impl DeviceCache {
    /// Reading status must never enumerate devices on the window thread.
    pub(crate) fn snapshot(&self) -> DeviceLists {
        self.current
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .as_ref()
            .map(|(_, devices)| devices.clone())
            .unwrap_or_else(|| DeviceLists {
                inputs: Vec::new(),
                outputs: Vec::new(),
                backend: "Starting".to_owned(),
            })
    }

    pub(crate) fn get(&self, force: bool) -> DeviceLists {
        self.get_with(force, AudioEngine::list_devices)
    }

    pub(crate) fn note_default(&self, id: &str) {
        let mut current = self
            .current
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some((_, devices)) = current.as_mut() {
            for endpoints in [&mut devices.inputs, &mut devices.outputs] {
                if endpoints.iter().any(|device| device.id == id) {
                    for device in endpoints {
                        device.is_default = device.id == id;
                    }
                }
            }
        }
    }

    fn get_with(&self, force: bool, scan: impl FnOnce() -> DeviceLists) -> DeviceLists {
        let requested = Instant::now();
        let cached = || {
            self.current
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .as_ref()
                .filter(|(updated, _)| {
                    *updated >= requested || (!force && updated.elapsed() < MAX_AGE)
                })
                .map(|(_, devices)| devices.clone())
        };
        if let Some(devices) = cached() {
            return devices;
        }
        // Concurrent refreshes share one scan, without locking status readers.
        let _scan = self.scan.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(devices) = cached() {
            return devices;
        }
        let devices = scan();
        *self
            .current
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some((Instant::now(), devices.clone()));
        devices
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn devices() -> DeviceLists {
        DeviceLists {
            inputs: Vec::new(),
            outputs: Vec::new(),
            backend: "Test".to_owned(),
        }
    }

    #[test]
    fn status_reads_do_not_wait_for_an_in_progress_scan() {
        let cache = DeviceCache::default();
        cache.get_with(false, devices);
        let _scanning = cache.scan.lock().unwrap();
        assert_eq!(cache.snapshot().backend, "Test");
    }

    #[test]
    fn reads_share_a_scan_and_explicit_refresh_sees_new_devices() {
        let cache = DeviceCache::default();
        let scans = AtomicUsize::new(0);
        for _ in 0..7 {
            cache.get_with(false, || {
                scans.fetch_add(1, Ordering::Relaxed);
                devices()
            });
        }
        assert_eq!(scans.load(Ordering::Relaxed), 1);
        cache.get_with(true, || {
            scans.fetch_add(1, Ordering::Relaxed);
            devices()
        });
        assert_eq!(scans.load(Ordering::Relaxed), 2);
        cache.current.lock().unwrap().as_mut().unwrap().0 = Instant::now() - MAX_AGE;
        cache.get_with(false, || {
            scans.fetch_add(1, Ordering::Relaxed);
            devices()
        });
        assert_eq!(scans.load(Ordering::Relaxed), 3);
    }
}

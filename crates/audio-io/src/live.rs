// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded queues and wakeups for live audio; no device access is needed here.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::Thread;

/// Lets a live capture callback wake the processor instead of polling a timer.
#[derive(Default)]
pub struct CaptureNotifier {
    worker: OnceLock<Thread>,
    packet_frames: AtomicUsize,
}

impl CaptureNotifier {
    pub fn register(&self, worker: Thread) {
        let _ = self.worker.set(worker);
    }

    pub fn packet_frames(&self) -> usize {
        self.packet_frames.load(Ordering::Relaxed)
    }

    pub(crate) fn notify(&self, frames: usize) {
        if frames > 0 {
            // The latest native packet size sets the queue trim threshold.
            self.packet_frames.store(frames, Ordering::Relaxed);
        }
        self.wake();
    }

    /// Wake the processing thread during shutdown or after a stream error.
    pub fn wake(&self) {
        if let Some(worker) = self.worker.get() {
            worker.unpark();
        }
    }
}

/// Drops an old backlog only after it exceeds two native packets plus one
/// processing block. Keeps one packet (at least 10 ms), on complete frames.
/// The ring capacity remains available for unusually large driver packets.
pub fn discard_stale_frames(
    queue: &mut rtrb::Consumer<f32>,
    channels: usize,
    packet_frames: usize,
    block_frames: usize,
    sample_rate: u32,
) -> usize {
    if channels == 0 {
        return 0;
    }
    let keep_frames = packet_frames
        .max(block_frames)
        .max(sample_rate as usize / 100);
    let queued_frames = queue.slots() / channels;
    // Allow one processing block of phase difference between capture and render.
    if queued_frames <= keep_frames.saturating_mul(2).saturating_add(block_frames) {
        return 0;
    }
    let discard_frames = queued_frames - keep_frames;
    if let Ok(chunk) = queue.read_chunk(discard_frames * channels) {
        chunk.commit_all();
        discard_frames
    } else {
        0
    }
}

/// Publishes all selected samples in one operation, keeping channels together
/// even if the producer runs out of space during a driver callback.
#[cfg(any(windows, test))]
pub(crate) fn capture_packet(
    sink: &mut rtrb::Producer<f32>,
    data: &[f32],
    device_channels: usize,
    selected: &[usize],
) {
    if device_channels == 0 || selected.is_empty() {
        return;
    }
    let frames = (data.len() / device_channels).min(sink.slots() / selected.len());
    if frames == 0 {
        return;
    }
    if let Ok(chunk) = sink.write_chunk_uninit(frames * selected.len()) {
        chunk.fill_from_iter(
            data.chunks_exact(device_channels)
                .take(frames)
                .flat_map(|frame| selected.iter().map(move |channel| frame[*channel])),
        );
    }
}

#[cfg(any(windows, test))]
pub(crate) struct LivePlayback {
    source: rtrb::Consumer<f32>,
    selected: Vec<usize>,
    device_channels: usize,
    sample_rate: u32,
    block_frames: usize,
    last_frame: [f32; 64],
}

#[cfg(any(windows, test))]
impl LivePlayback {
    pub(crate) fn new(
        source: rtrb::Consumer<f32>,
        selected: Vec<usize>,
        device_channels: usize,
        sample_rate: u32,
        block_frames: usize,
    ) -> Self {
        Self {
            source,
            selected,
            device_channels,
            sample_rate,
            block_frames,
            last_frame: [0.0; 64],
        }
    }

    pub(crate) fn render(&mut self, data: &mut [f32]) {
        if self.device_channels == 0 || self.selected.is_empty() {
            data.fill(0.0);
            return;
        }
        let callback_frames = data.len() / self.device_channels;
        let channels = self.selected.len();
        let discarded = discard_stale_frames(
            &mut self.source,
            channels,
            callback_frames,
            self.block_frames,
            self.sample_rate,
        );
        let fade_frames = if discarded > 0 {
            callback_frames.min(32)
        } else {
            0
        };
        let previous = self.last_frame;
        let available = callback_frames.min(self.source.slots() / channels);
        data.fill(0.0);
        if available == 0 {
            self.last_frame.fill(0.0);
            return;
        }
        if let Ok(chunk) = self.source.read_chunk(available * channels) {
            let (first, second) = chunk.as_slices();
            let mut samples = first.iter().chain(second);
            for (index, frame) in data.chunks_exact_mut(self.device_channels).enumerate() {
                for (selected_index, channel) in self.selected.iter().enumerate() {
                    let mut sample = samples.next().copied().unwrap_or(0.0);
                    if index < fade_frames {
                        let mix = (index + 1) as f32 / fade_frames as f32;
                        sample = previous[selected_index] * (1.0 - mix) + sample * mix;
                    }
                    frame[*channel] = sample;
                    self.last_frame[selected_index] = sample;
                }
            }
            chunk.commit_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    fn drain(queue: &mut rtrb::Consumer<f32>) -> Vec<f32> {
        let len = queue.slots();
        if len == 0 {
            return Vec::new();
        }
        let chunk = queue.read_chunk(len).unwrap();
        let (first, second) = chunk.as_slices();
        let samples = first.iter().chain(second).copied().collect();
        chunk.commit_all();
        samples
    }

    #[test]
    fn normal_packets_are_preserved_at_all_supported_rates() {
        for rate in [44_100, 48_000, 96_000] {
            let packet = rate as usize / 100;
            let (mut producer, mut consumer) = rtrb::RingBuffer::new(packet * 4);
            let samples: Vec<f32> = (0..packet * 4).map(|value| value as f32).collect();
            producer.push_entire_slice(&samples).unwrap();
            assert_eq!(discard_stale_frames(&mut consumer, 2, packet, 128, rate), 0);
            assert_eq!(drain(&mut consumer), samples);
        }
    }

    #[test]
    fn stalled_queue_recovers_to_recent_audio_without_shifting_channels() {
        for channels in [1, 2, 8] {
            let (mut producer, mut consumer) = rtrb::RingBuffer::new(8192 * channels);
            let samples: Vec<f32> = (0..8192 * channels).map(|value| value as f32).collect();
            producer.push_entire_slice(&samples).unwrap();
            let discarded = discard_stale_frames(&mut consumer, channels, 480, 128, 48_000);
            assert_eq!(discarded, 8192 - 480);
            assert_eq!(consumer.slots(), 480 * channels);
            assert_eq!(consumer.pop().unwrap(), ((8192 - 480) * channels) as f32);
        }
    }

    #[test]
    fn large_native_packets_are_preserved() {
        let (mut producer, mut consumer) = rtrb::RingBuffer::new(4096);
        producer.push_entire_slice(&vec![0.5; 3840]).unwrap();
        assert_eq!(discard_stale_frames(&mut consumer, 1, 1920, 128, 48_000), 0);
        assert_eq!(consumer.slots(), 3840);
    }

    #[test]
    fn capture_overflow_never_publishes_a_partial_frame() {
        let (mut producer, mut consumer) = rtrb::RingBuffer::new(5);
        capture_packet(&mut producer, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 2, &[1, 0]);
        assert_eq!(consumer.slots(), 4);
        assert_eq!(drain(&mut consumer), [2.0, 1.0, 4.0, 3.0]);
        capture_packet(&mut producer, &[7.0, 8.0], 2, &[1, 0]);
        assert_eq!(drain(&mut consumer), [8.0, 7.0]);
    }

    #[test]
    fn playback_recovers_from_backlog_and_fades_the_transition() {
        let (mut producer, consumer) = rtrb::RingBuffer::new(8192 * 2);
        producer.push_entire_slice(&vec![1.0; 8192 * 2]).unwrap();
        let mut playback = LivePlayback::new(consumer, vec![1, 3], 4, 48_000, 128);
        let mut output = vec![9.0; 480 * 4];
        playback.render(&mut output);
        assert_eq!(output[1], 1.0 / 32.0);
        assert!(
            output
                .chunks_exact(4)
                .all(|frame| frame[0] == 0.0 && frame[2] == 0.0 && frame[1] == frame[3])
        );
        assert!(
            output[31 * 4..]
                .chunks_exact(4)
                .all(|frame| frame[1] == 1.0)
        );
        assert_eq!(playback.source.slots(), 0);
    }

    #[test]
    fn playback_underrun_keeps_the_next_frame_in_its_channels() {
        let (mut producer, consumer) = rtrb::RingBuffer::new(8);
        producer.push_entire_slice(&[1.0, 2.0, 3.0]).unwrap();
        let mut playback = LivePlayback::new(consumer, vec![0, 1], 2, 48_000, 128);
        let mut output = [0.0; 4];
        playback.render(&mut output);
        assert_eq!(output, [1.0, 2.0, 0.0, 0.0]);
        producer.push(4.0).unwrap();
        playback.render(&mut output);
        assert_eq!(output, [3.0, 4.0, 0.0, 0.0]);
    }

    #[test]
    fn capture_notification_keeps_a_wakeup_sent_before_parking() {
        let notifier = std::sync::Arc::new(CaptureNotifier::default());
        let worker_notifier = std::sync::Arc::clone(&notifier);
        let (ready_tx, ready_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            worker_notifier.register(std::thread::current());
            ready_tx.send(()).unwrap();
            std::thread::park_timeout(Duration::from_secs(5));
            done_tx.send(()).unwrap();
        });
        ready_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        notifier.notify(480);
        let started = Instant::now();
        done_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(notifier.packet_frames(), 480);
        worker.join().unwrap();
    }
}

use crate::platform::traits::{AudioCapture, AudioChunk, AudioSourceKind};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;
use tracing::warn;

const TARGET_SAMPLE_RATE: f64 = 16_000.0;

/// Downmixes interleaved samples to mono and resamples to 16 kHz with linear interpolation.
pub fn to_mono_16k(samples: &[f32], channels: usize, src_rate: u32) -> Vec<f32> {
    if channels == 0 || src_rate == 0 || samples.is_empty() {
        return Vec::new();
    }
    let mono: Vec<f32> = samples
        .chunks_exact(channels)
        .map(|f| f.iter().sum::<f32>() / channels as f32)
        .collect();
    if mono.is_empty() {
        return mono;
    }
    let ratio = f64::from(src_rate) / TARGET_SAMPLE_RATE;
    let out_len = (mono.len() as f64 / ratio).floor() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = pos as usize;
        let frac = (pos - idx as f64) as f32;
        let a = mono[idx];
        let b = *mono.get(idx + 1).unwrap_or(&a);
        out.push(a + (b - a) * frac);
    }
    out
}

struct RunningWorkers {
    stop: Arc<AtomicBool>,
    handles: Vec<JoinHandle<()>>,
}

/// Microphone capture through CoreAudio (cpal). System audio ("Loopback") needs a virtual input
/// device such as BlackHole, which is picked up by name when installed.
pub struct MacosAudioCapture {
    tx: UnboundedSender<AudioChunk>,
    err_tx: Option<UnboundedSender<(AudioSourceKind, String)>>,
    workers: Mutex<Option<RunningWorkers>>,
}

fn is_loopback_device(device: &Device) -> bool {
    device
        .name()
        .map(|n| {
            let n = n.to_lowercase();
            n.contains("blackhole") || n.contains("soundflower") || n.contains("loopback")
        })
        .unwrap_or(false)
}

fn run_stream(
    source: AudioSourceKind,
    stop: &AtomicBool,
    tx: &UnboundedSender<AudioChunk>,
) -> Result<(), String> {
    let host = cpal::default_host();
    let device = match source {
        AudioSourceKind::Microphone => host
            .default_input_device()
            .ok_or_else(|| "no microphone found (check System Settings -> Privacy -> Microphone)".to_string())?,
        AudioSourceKind::Loopback => host
            .input_devices()
            .map_err(|e| format!("cannot list audio devices: {e}"))?
            .find(is_loopback_device)
            .ok_or_else(|| "no system-audio device found. Install BlackHole 2ch and route your meeting output to it (multi-output device), then retry".to_string())?,
    };
    let supported = device
        .default_input_config()
        .map_err(|e| format!("no input config: {e}"))?;
    let channels = usize::from(supported.channels());
    let rate = supported.sample_rate().0;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let err_fn = |e| warn!(error = %e, "macOS audio stream error");

    let make_chunk = move |samples: Vec<f32>| AudioChunk {
        source,
        sample_rate: 16_000,
        samples,
    };

    let stream = match format {
        SampleFormat::F32 => {
            let tx = tx.clone();
            device.build_input_stream(
                &config,
                move |data: &[f32], _| {
                    let _ = tx.send(make_chunk(to_mono_16k(data, channels, rate)));
                },
                err_fn,
                None,
            )
        }
        SampleFormat::I16 => {
            let tx = tx.clone();
            device.build_input_stream(
                &config,
                move |data: &[i16], _| {
                    let f: Vec<f32> = data.iter().map(|s| f32::from(*s) / 32768.0).collect();
                    let _ = tx.send(make_chunk(to_mono_16k(&f, channels, rate)));
                },
                err_fn,
                None,
            )
        }
        SampleFormat::U16 => {
            let tx = tx.clone();
            device.build_input_stream(
                &config,
                move |data: &[u16], _| {
                    let f: Vec<f32> = data
                        .iter()
                        .map(|s| (f32::from(*s) - 32768.0) / 32768.0)
                        .collect();
                    let _ = tx.send(make_chunk(to_mono_16k(&f, channels, rate)));
                },
                err_fn,
                None,
            )
        }
        other => return Err(format!("unsupported sample format {other:?}")),
    }
    .map_err(|e| format!("cannot open audio stream: {e}"))?;

    stream
        .play()
        .map_err(|e| format!("cannot start audio stream: {e}"))?;
    while !stop.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(50));
    }
    drop(stream);
    Ok(())
}

impl MacosAudioCapture {
    pub fn with_error_channel(
        tx: UnboundedSender<AudioChunk>,
        err_tx: UnboundedSender<(AudioSourceKind, String)>,
    ) -> Self {
        Self {
            tx,
            err_tx: Some(err_tx),
            workers: Mutex::new(None),
        }
    }

    fn spawn_stream(&self, source: AudioSourceKind, stop: Arc<AtomicBool>) -> JoinHandle<()> {
        let tx = self.tx.clone();
        let err_tx = self.err_tx.clone();
        // The cpal stream is not Send on macOS, so it lives and dies on this thread.
        thread::spawn(move || {
            if let Err(err) = run_stream(source, &stop, &tx) {
                warn!(?source, error = %err, "macOS audio stream stopped");
                if let Some(etx) = err_tx {
                    let _ = etx.send((source, err));
                }
            }
        })
    }
}

impl AudioCapture for MacosAudioCapture {
    fn start(&self, enable_mic: bool, enable_loopback: bool) -> Result<(), String> {
        self.stop()?;
        if !enable_mic && !enable_loopback {
            return Ok(());
        }
        let stop = Arc::new(AtomicBool::new(false));
        let mut handles = Vec::new();
        if enable_mic {
            handles.push(self.spawn_stream(AudioSourceKind::Microphone, Arc::clone(&stop)));
        }
        if enable_loopback {
            handles.push(self.spawn_stream(AudioSourceKind::Loopback, Arc::clone(&stop)));
        }
        let mut guard = self
            .workers
            .lock()
            .map_err(|_| "audio workers lock poisoned".to_string())?;
        *guard = Some(RunningWorkers { stop, handles });
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        let taken = self
            .workers
            .lock()
            .map_err(|_| "audio workers lock poisoned".to_string())?
            .take();
        if let Some(w) = taken {
            w.stop.store(true, Ordering::SeqCst);
            for h in w.handles {
                let _ = h.join();
            }
        }
        Ok(())
    }
}

impl Drop for MacosAudioCapture {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_48k_becomes_mono_16k() {
        let input: Vec<f32> = (0..9600).map(|_| 0.5).collect(); // 4800 stereo frames = 100ms
        let out = to_mono_16k(&input, 2, 48_000);
        assert!((out.len() as i64 - 1600).abs() <= 2);
        assert!(out.iter().all(|s| (*s - 0.5).abs() < 1e-5));
    }
}

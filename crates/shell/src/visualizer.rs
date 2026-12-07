//! Audio spectrum for the dashboard's Media tab.
//!
//! Captures the default *output* monitor (what the speakers play, never the
//! microphone) through `parec`, runs a 1024-point FFT and folds it into
//! log-spaced bars. It only runs while the Media tab is open: the capture
//! process is killed when the `Visualizer` is dropped.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub const BARS: usize = 32;
const RATE: usize = 48_000;
const WINDOW: usize = 1024;
/// Hop between analyses: 512 samples is ~94 updates per second.
const HOP: usize = 512;

pub struct Visualizer {
    levels: Arc<Mutex<[f32; BARS]>>,
    child: Child,
    stop: Arc<AtomicBool>,
}

impl Visualizer {
    /// Start capturing, or `None` when no capture tool is available.
    pub fn start() -> Option<Self> {
        let mut child = Command::new("parec")
            .args([
                "--device=@DEFAULT_MONITOR@",
                "--format=s16le",
                "--rate=48000",
                "--channels=1",
                "--latency-msec=15",
                "--client-name=hyprlume-visualizer",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut stdout = child.stdout.take()?;
        let levels = Arc::new(Mutex::new([0.0; BARS]));
        let stop = Arc::new(AtomicBool::new(false));
        let (out, flag) = (levels.clone(), stop.clone());
        std::thread::Builder::new()
            .name("hyprlume-visualizer".into())
            .spawn(move || {
                let mut analyzer = Analyzer::new();
                let mut bytes = [0u8; HOP * 2];
                while !flag.load(Ordering::Relaxed) {
                    if stdout.read_exact(&mut bytes).is_err() {
                        break;
                    }
                    let samples = bytes
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| i16::from_le_bytes(*b) as f32 / 32768.0);
                    let bars = analyzer.push(samples);
                    if let Ok(mut slot) = out.lock() {
                        *slot = bars;
                    }
                }
            })
            .ok()?;
        Some(Self {
            levels,
            child,
            stop,
        })
    }

    /// Current bar heights, 0..=1.
    pub fn levels(&self) -> [f32; BARS] {
        self.levels.lock().map(|l| *l).unwrap_or([0.0; BARS])
    }
}

impl Drop for Visualizer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Sliding-window FFT with per-bar smoothing and automatic gain.
struct Analyzer {
    ring: Vec<f32>,
    window: Vec<f32>,
    smoothed: [f32; BARS],
    peak: f32,
    edges: [usize; BARS + 1],
}

impl Analyzer {
    fn new() -> Self {
        let window = (0..WINDOW)
            .map(|i| {
                0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (WINDOW - 1) as f32).cos()
            })
            .collect();
        // Log-spaced bands from 40 Hz to 16 kHz, each at least one FFT bin wide.
        let bin_hz = RATE as f32 / WINDOW as f32;
        let mut edges = [0usize; BARS + 1];
        for (i, edge) in edges.iter_mut().enumerate() {
            let hz = 40.0 * (16_000.0f32 / 40.0).powf(i as f32 / BARS as f32);
            *edge = ((hz / bin_hz) as usize).clamp(1, WINDOW / 2 - 1);
        }
        for i in 1..=BARS {
            if edges[i] <= edges[i - 1] {
                edges[i] = (edges[i - 1] + 1).min(WINDOW / 2);
            }
        }
        Self {
            ring: vec![0.0; WINDOW],
            window,
            smoothed: [0.0; BARS],
            peak: 0.05,
            edges,
        }
    }

    fn push(&mut self, samples: impl Iterator<Item = f32>) -> [f32; BARS] {
        let fresh: Vec<f32> = samples.collect();
        self.ring.drain(..fresh.len().min(WINDOW));
        self.ring.extend(fresh);
        let mut re: Vec<f32> = self
            .ring
            .iter()
            .zip(&self.window)
            .map(|(s, w)| s * w)
            .collect();
        let mut im = vec![0.0; WINDOW];
        fft(&mut re, &mut im);

        let mut raw = [0f32; BARS];
        for (bar, value) in raw.iter_mut().enumerate() {
            let (lo, hi) = (
                self.edges[bar],
                self.edges[bar + 1].max(self.edges[bar] + 1),
            );
            let energy = (lo..hi)
                .map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt())
                .fold(0.0f32, f32::max);
            // Tilt up the highs, which carry far less energy than the bass.
            *value = energy * (1.0 + bar as f32 / BARS as f32 * 2.0);
        }
        let frame_peak = raw.iter().copied().fold(0.0f32, f32::max);
        // Automatic gain: jump up to loud peaks, relax slowly toward quiet ones.
        self.peak = if frame_peak > self.peak {
            frame_peak
        } else {
            (self.peak * 0.995).max(0.05)
        };
        for (bar, value) in raw.iter().enumerate() {
            let target = (value / self.peak).clamp(0.0, 1.0).powf(0.8);
            let current = self.smoothed[bar];
            // Fast attack, slow release, like a VU meter.
            self.smoothed[bar] = if target > current {
                current + (target - current) * 0.6
            } else {
                current + (target - current) * 0.12
            };
        }
        self.smoothed
    }
}

/// In-place iterative radix-2 FFT. `re.len()` must be a power of two.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -2.0 * std::f32::consts::PI / len as f32;
        let (w_re, w_im) = (angle.cos(), angle.sin());
        for start in (0..n).step_by(len) {
            let (mut cur_re, mut cur_im) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let t_re = re[b] * cur_re - im[b] * cur_im;
                let t_im = re[b] * cur_im + im[b] * cur_re;
                re[b] = re[a] - t_re;
                im[b] = im[a] - t_im;
                re[a] += t_re;
                im[a] += t_im;
                let next_re = cur_re * w_re - cur_im * w_im;
                cur_im = cur_re * w_im + cur_im * w_re;
                cur_re = next_re;
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_finds_a_pure_tone() {
        let n = 64;
        let mut re: Vec<f32> = (0..n)
            .map(|i| (2.0 * std::f32::consts::PI * 5.0 * i as f32 / n as f32).sin())
            .collect();
        let mut im = vec![0.0; n];
        fft(&mut re, &mut im);
        let mag: Vec<f32> = (0..n / 2)
            .map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt())
            .collect();
        let peak = (0..n / 2)
            .max_by(|&a, &b| mag[a].total_cmp(&mag[b]))
            .unwrap();
        assert_eq!(peak, 5);
    }

    #[test]
    fn analyzer_lights_the_band_of_a_tone_and_stays_dark_in_silence() {
        let mut analyzer = Analyzer::new();
        let silent = analyzer.push(std::iter::repeat_n(0.0, WINDOW));
        assert!(silent.iter().all(|&v| v < 0.01));

        let tone = |i: usize| (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / RATE as f32).sin();
        let mut bars = [0.0; BARS];
        for chunk in 0..20 {
            bars = analyzer.push((chunk * HOP..(chunk + 1) * HOP).map(tone));
        }
        let loudest = (0..BARS)
            .max_by(|&a, &b| bars[a].total_cmp(&bars[b]))
            .unwrap();
        // 1 kHz sits around the middle of a 40 Hz..16 kHz log scale.
        assert!((12..22).contains(&loudest), "loudest band {loudest}");
        assert!(bars[loudest] > 0.5);
    }
}

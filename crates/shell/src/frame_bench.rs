//! `hyprlume-shell --frame-bench <secs>`: frame-pacing probe for the live session.
//!
//! Opens one blurred overlay layer surface the size of the dashboard drawer,
//! animates it every frame, and prints frame-interval percentiles against the
//! output's refresh budget. It measures the full loop that animations depend
//! on (GPUI render -> compositor composite -> frame callback), so it catches
//! compositor/GPU stalls as well as shell-side cost.

use gpui::{
    div, px, App, AppContext, Context, IntoElement, ParentElement, Render, Styled, Window,
    WindowBounds, WindowKind, WindowOptions,
};
use hyprlume_ui::gpui_components::{color, glass_surface};
use hyprlume_ui::CalderaTheme;
#[cfg(target_os = "linux")]
use hyprlume_ui::LayerNamespaces;
use std::time::{Duration, Instant};

struct Bench {
    theme: CalderaTheme,
    started: Instant,
    last: Option<Instant>,
    intervals: Vec<Duration>,
    run_for: Duration,
    done: bool,
}

impl Render for Bench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        if let Some(last) = self.last {
            self.intervals.push(now - last);
        }
        self.last = Some(now);

        if now - self.started < self.run_for {
            window.request_animation_frame();
        } else if !self.done {
            self.done = true;
            print_report(&self.intervals);
            cx.quit();
        }

        let t = (now - self.started).as_secs_f32();
        let x = (t * 2.0).sin() * 0.5 + 0.5;
        let theme = &self.theme;
        glass_surface(theme).child(
            div()
                .absolute()
                .top(px(40.0))
                .left(px(40.0 + x * 560.0))
                .w(px(120.0))
                .h(px(120.0))
                .rounded(px(28.0))
                .bg(color(theme.accent))
                .child(format!("{}", self.intervals.len())),
        )
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx]
}

fn print_report(intervals: &[Duration]) {
    // Skip the first frames: surface configure and pipeline warm-up.
    let mut ms: Vec<f64> = intervals
        .iter()
        .skip(10)
        .map(|d| d.as_secs_f64() * 1000.0)
        .collect();
    let total: f64 = ms.iter().sum();
    ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p50 = percentile(&ms, 0.50);
    // Budget is inferred from the median: a healthy loop runs at the refresh rate.
    let budget = p50.max(1.0);
    let janky = ms.iter().filter(|&&v| v > budget * 1.5).count();
    println!(
        "frames={} avg_fps={:.1} p50={:.2}ms p95={:.2}ms p99={:.2}ms max={:.2}ms janky(>1.5x p50)={} ({:.1}%)",
        ms.len(),
        if total > 0.0 { ms.len() as f64 * 1000.0 / total } else { 0.0 },
        p50,
        percentile(&ms, 0.95),
        percentile(&ms, 0.99),
        ms.last().copied().unwrap_or(0.0),
        janky,
        if ms.is_empty() { 0.0 } else { janky as f64 * 100.0 / ms.len() as f64 },
    );
}

pub fn run(theme: CalderaTheme, seconds: f32) -> anyhow::Result<()> {
    gpui_platform::application().run(move |cx: &mut App| {
        let size = gpui::size(px(760.0), px(520.0));
        let options = WindowOptions {
            titlebar: None,
            window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::centered(
                None, size, cx,
            ))),
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            linux_window_background: gpui::LinuxWindowBackground::Transparent,
            #[cfg(target_os = "macos")]
            macos_window_background: gpui::MacosWindowBackground::Transparent,
            app_id: Some("hyprlume-shell-bench".to_owned()),
            inactive_frame_interval: if std::env::var_os("HL_BENCH_THROTTLE").is_some() {
                Some(Duration::from_micros(33_333))
            } else {
                None
            },
            kind: {
                #[cfg(target_os = "linux")]
                {
                    WindowKind::LayerShell(gpui::layer_shell::LayerShellOptions {
                        namespace: std::env::var("HL_BENCH_NS")
                            .unwrap_or_else(|_| LayerNamespaces::DRAWER_TOP.to_owned()),
                        layer: gpui::layer_shell::Layer::Overlay,
                        anchor: gpui::layer_shell::Anchor::TOP,
                        keyboard_interactivity: gpui::layer_shell::KeyboardInteractivity::None,
                        ..Default::default()
                    })
                }
                #[cfg(not(target_os = "linux"))]
                {
                    WindowKind::Normal
                }
            },
            ..Default::default()
        };
        let run_for = Duration::from_secs_f32(seconds.max(1.0));
        let _ = cx.open_window(options, |_, cx| {
            cx.new(|_| Bench {
                theme,
                started: Instant::now(),
                last: None,
                intervals: Vec::with_capacity(2048),
                run_for,
                done: false,
            })
        });
    });
    Ok(())
}

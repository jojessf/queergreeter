//! Usage meter: scrolling history graphs stacked top to bottom, each with its
//! name and current value. A pane's `meter` list picks which of CPU, GPU,
//! memory, swap and network to show (CPU and GPU by default).
//!
//! The one animation that reads the system: `/proc/stat`, `/proc/meminfo`,
//! `/proc/net/dev` and the kernel's `gpu_busy_percent` (amdgpu has it; other
//! drivers may not, and then the GPU shows `--`). All are small in-memory
//! files, read twice a second.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Instant;

use jgreet_render::pixels::SUB_Y;
use jgreet_render::{GlyphSet, Pixels, Rgb};

use crate::Animation;

mod tune {
    /// Seconds between samples; the graph moves one column per sample.
    pub const INTERVAL: f64 = 0.5;
    /// Samples kept (enough for a very wide pane).
    pub const HISTORY: usize = 1024;
    /// Brightness of the area under a graph's top edge.
    pub const FILL: f64 = 0.55;
    /// The network graph's full height is at least this many bytes a second,
    /// so an idle link doesn't look busy.
    pub const NET_FLOOR: f64 = 100_000.0;
}

/// One graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meter {
    Cpu,
    Gpu,
    Mem,
    Swap,
    /// Received plus sent, on physical interfaces.
    Net,
}

impl Meter {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name.trim().to_ascii_lowercase().as_str() {
            "cpu" => Meter::Cpu,
            "gpu" => Meter::Gpu,
            "mem" => Meter::Mem,
            "swap" => Meter::Swap,
            "net" => Meter::Net,
            _ => return None,
        })
    }

    /// Reads a comma separated list: the meters in order, without repeats,
    /// and the names that weren't recognised.
    pub fn parse_list(list: &str) -> (Vec<Meter>, Vec<String>) {
        let (mut meters, mut unknown) = (Vec::new(), Vec::new());
        for name in list.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            match Meter::from_name(name) {
                Some(m) if !meters.contains(&m) => meters.push(m),
                Some(_) => {}
                None => unknown.push(name.to_string()),
            }
        }
        (meters, unknown)
    }

    fn label(self) -> &'static str {
        match self {
            Meter::Cpu => "CPU",
            Meter::Gpu => "GPU",
            Meter::Mem => "MEM",
            Meter::Swap => "SWAP",
            Meter::Net => "NET",
        }
    }
}

/// Graph colours from idle to busy: blue, pink, white (trans flag).
const LOW: Rgb = Rgb::new(91, 206, 250);
const MID: Rgb = Rgb::new(245, 169, 184);
const HIGH: Rgb = Rgb::new(255, 255, 255);

/// 3 x 5 font, one row per entry, high bit = left column.
pub(crate) fn font(c: char) -> [u8; 5] {
    match c {
        '0' => [7, 5, 5, 5, 7],
        '1' => [2, 6, 2, 2, 7],
        '2' => [7, 1, 7, 4, 7],
        '3' => [7, 1, 7, 1, 7],
        '4' => [5, 5, 7, 1, 1],
        '5' => [7, 4, 7, 1, 7],
        '6' => [7, 4, 7, 5, 7],
        '7' => [7, 1, 1, 1, 1],
        '8' => [7, 5, 7, 5, 7],
        '9' => [7, 5, 7, 1, 7],
        'C' => [7, 4, 4, 4, 7],
        'G' => [7, 4, 5, 5, 7],
        'P' => [7, 5, 7, 4, 4],
        'U' => [5, 5, 5, 5, 7],
        'A' => [7, 5, 7, 5, 5],
        'E' => [7, 4, 7, 4, 7],
        'K' => [5, 5, 6, 5, 5],
        'M' => [5, 7, 7, 5, 5],
        'N' => [6, 5, 5, 5, 5],
        'S' => [7, 4, 7, 1, 7],
        'T' => [7, 2, 2, 2, 2],
        'W' => [5, 5, 7, 7, 5],
        '.' => [0, 0, 0, 0, 2],
        '%' => [5, 1, 2, 4, 5],
        '-' => [0, 0, 7, 0, 0],
        ':' => [0, 2, 0, 2, 0],
        _ => [0; 5],
    }
}

/// Writes `s` with its top-left at (`x0`, `y0`). Each font pixel is 1
/// sub-pixel wide and 2 tall, which is one quadrant of a cell.
fn text(px: &mut Pixels, x0: usize, y0: usize, s: &str, colour: Rgb) {
    for (i, ch) in s.chars().enumerate() {
        for (row, bits) in font(ch).into_iter().enumerate() {
            for col in 0..3 {
                if bits & (4 >> col) != 0 {
                    let (x, y) = (x0 + i * 4 + col, y0 + row * 2);
                    px.set(x, y, colour);
                    px.set(x, y + 1, colour);
                }
            }
        }
    }
}

fn scale(c: Rgb, k: f64) -> Rgb {
    let f = |v: u8| (v as f64 * k).clamp(0.0, 255.0) as u8;
    Rgb::new(f(c.r), f(c.g), f(c.b))
}

/// Colour for a load of `t` (0..1).
fn heat(t: f64) -> Rgb {
    let (a, b, t) = if t < 0.5 {
        (LOW, MID, t * 2.0)
    } else {
        (MID, HIGH, t * 2.0 - 1.0)
    };
    let f = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * t.clamp(0.0, 1.0)) as u8;
    Rgb::new(f(a.r, b.r), f(a.g, b.g), f(a.b, b.b))
}

/// (busy, total) jiffies from the first line of `/proc/stat`.
fn parse_stat(s: &str) -> Option<(u64, u64)> {
    let mut fields = s.lines().next()?.split_whitespace();
    if fields.next()? != "cpu" {
        return None;
    }
    // user nice system idle iowait irq softirq steal; guest time is already
    // counted in user.
    let v: Vec<u64> = fields.take(8).map_while(|f| f.parse().ok()).collect();
    if v.len() < 4 {
        return None;
    }
    let total: u64 = v.iter().sum();
    let idle = v[3] + v.get(4).copied().unwrap_or(0);
    Some((total.saturating_sub(idle), total))
}

/// (used memory, used swap) as fractions, from `/proc/meminfo`. `None` for
/// swap when there is none.
fn parse_meminfo(s: &str) -> (Option<f64>, Option<f64>) {
    let field = |key: &str| {
        s.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))
            .and_then(|v| v.split_whitespace().next()?.parse::<f64>().ok())
    };
    let used = |total: &str, free: &str| {
        let (t, f) = (field(total)?, field(free)?);
        (t > 0.0).then(|| (1.0 - f / t).clamp(0.0, 1.0))
    };
    (
        used("MemTotal", "MemAvailable"),
        used("SwapTotal", "SwapFree"),
    )
}

/// Bytes received plus sent by the interfaces `wanted` accepts, from
/// `/proc/net/dev`.
fn parse_net(s: &str, wanted: impl Fn(&str) -> bool) -> u64 {
    s.lines()
        .filter_map(|l| l.split_once(':'))
        .filter(|(name, _)| wanted(name.trim()))
        .map(|(_, rest)| {
            let v: Vec<u64> = rest
                .split_whitespace()
                .map_while(|f| f.parse().ok())
                .collect();
            // Column 0 is bytes received, column 8 bytes sent.
            v.first().copied().unwrap_or(0) + v.get(8).copied().unwrap_or(0)
        })
        .sum()
}

/// Real hardware, so bridges, VPNs and loopback don't count traffic twice.
fn physical(interface: &str) -> bool {
    std::path::Path::new("/sys/class/net")
        .join(interface)
        .join("device")
        .exists()
}

/// Bytes a second, short enough for a small pane: `12K`, `3.4M`.
fn rate(v: f64) -> String {
    if v < 999_500.0 {
        format!("{:.0}K", v / 1e3)
    } else if v < 9_950_000.0 {
        format!("{:.1}M", v / 1e6)
    } else {
        format!("{:.0}M", v / 1e6)
    }
}

/// Every card's `gpu_busy_percent` file.
fn gpu_files() -> Vec<PathBuf> {
    let Ok(cards) = std::fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };
    cards
        .filter_map(|e| e.ok())
        .map(|e| e.path().join("device/gpu_busy_percent"))
        .filter(|p| p.is_file())
        .collect()
}

/// Samples, oldest first; `None` = couldn't be read. Loads are 0..1, the
/// network is bytes a second.
struct History {
    meter: Meter,
    samples: VecDeque<Option<f64>>,
}

impl History {
    fn new(meter: Meter) -> Self {
        History {
            meter,
            samples: VecDeque::new(),
        }
    }

    fn push(&mut self, v: Option<f64>) {
        if self.samples.len() == tune::HISTORY {
            self.samples.pop_front();
        }
        self.samples.push_back(v);
    }

    /// The label and graph in rows `top .. top + height` of the canvas.
    fn draw(&self, px: &mut Pixels, top: usize, height: usize, label_colour: Option<Rgb>) {
        if height == 0 {
            return;
        }
        let w = px.width();
        // What a full-height bar means.
        let full = if self.meter == Meter::Net {
            self.samples
                .iter()
                .rev()
                .take(w)
                .flatten()
                .fold(tune::NET_FLOOR, |a, &b| a.max(b))
        } else {
            1.0
        };
        // Newest sample at the right edge.
        for (age, v) in self.samples.iter().rev().take(w).enumerate() {
            let Some(v) = *v else { continue };
            let bar = ((v / full * height as f64).round() as usize).clamp(1, height);
            for i in 0..bar {
                let c = heat((i + 1) as f64 / height as f64);
                // A bright two sub-pixel edge over a dimmer body.
                let c = if i + 2 >= bar {
                    c
                } else {
                    scale(c, tune::FILL)
                };
                px.set(w - 1 - age, top + height - 1 - i, c);
            }
        }
        // Label over the graph, on a black patch so it stays readable.
        let now = self.samples.back().copied().flatten();
        let value = now.map_or("--".into(), |v| {
            if self.meter == Meter::Net {
                rate(v)
            } else {
                format!("{:.0}%", v * 100.0)
            }
        });
        let label = format!("{} {value}", self.meter.label());
        // Three whole cells: a 2 sub-pixel margin over 10 rows of text. `top`
        // is on a cell boundary, so every font pixel fills exactly one
        // quadrant; off by one and it smears across two. Skipped when it
        // wouldn't fit.
        let (tw, th) = (label.len() * 4 + 1, 12);
        if tw <= w && th <= height {
            for y in top..top + th {
                for x in 0..tw {
                    px.set(x, y, Rgb::BLACK);
                }
            }
            let colour = label_colour.unwrap_or_else(|| heat(now.unwrap_or(0.0) / full));
            text(px, 1, top + 2, &label, colour);
        }
    }
}

pub struct Usage {
    graphs: Vec<History>,
    /// Previous (busy, total) CPU jiffies.
    last_cpu: Option<(u64, u64)>,
    /// Previous network byte count, and when it was read.
    last_net: Option<(u64, Instant)>,
    gpu_files: Vec<PathBuf>,
    /// Seconds until the next sample.
    wait: f64,
    /// Label text; `None` follows the load.
    label_colour: Option<Rgb>,
}

impl Default for Usage {
    /// CPU over GPU.
    fn default() -> Self {
        Usage::new(&[Meter::Cpu, Meter::Gpu])
    }
}

impl Usage {
    /// Graphs for `meters`, top to bottom; CPU and GPU if that's empty.
    pub fn new(meters: &[Meter]) -> Self {
        if meters.is_empty() {
            return Usage::default();
        }
        Usage {
            graphs: meters.iter().map(|&m| History::new(m)).collect(),
            last_cpu: None,
            last_net: None,
            gpu_files: gpu_files(),
            wait: 0.0,
            label_colour: None,
        }
    }

    /// CPU load since the last call; the first call only sets the baseline.
    fn cpu(&mut self) -> Option<f64> {
        let now = std::fs::read_to_string("/proc/stat")
            .ok()
            .and_then(|s| parse_stat(&s));
        let last = std::mem::replace(&mut self.last_cpu, now);
        let ((b0, t0), (b1, t1)) = (last?, now?);
        (t1 > t0).then(|| (b1.saturating_sub(b0) as f64 / (t1 - t0) as f64).clamp(0.0, 1.0))
    }

    /// Network bytes a second since the last call.
    fn net(&mut self) -> Option<f64> {
        let now = std::fs::read_to_string("/proc/net/dev")
            .ok()
            .map(|s| (parse_net(&s, physical), Instant::now()));
        let last = std::mem::replace(&mut self.last_net, now);
        let ((b0, t0), (b1, t1)) = (last?, now?);
        let secs = t1.duration_since(t0).as_secs_f64();
        (secs > 0.0).then(|| b1.saturating_sub(b0) as f64 / secs)
    }

    /// The busiest card.
    fn gpu(&self) -> Option<f64> {
        self.gpu_files
            .iter()
            .filter_map(|p| std::fs::read_to_string(p).ok())
            .filter_map(|s| s.trim().parse::<f64>().ok())
            .map(|v| (v / 100.0).clamp(0.0, 1.0))
            .reduce(f64::max)
    }

    fn sample(&mut self) {
        let (mem, swap) =
            std::fs::read_to_string("/proc/meminfo").map_or((None, None), |s| parse_meminfo(&s));
        for i in 0..self.graphs.len() {
            let v = match self.graphs[i].meter {
                Meter::Cpu => self.cpu(),
                Meter::Gpu => self.gpu(),
                Meter::Mem => mem,
                Meter::Swap => swap,
                Meter::Net => self.net(),
            };
            self.graphs[i].push(v);
        }
    }
}

impl Animation for Usage {
    fn name(&self) -> &'static str {
        "usage"
    }

    fn resize(&mut self, _cols: u16, _rows: u16) {}

    fn set_label_color(&mut self, colour: Rgb) {
        self.label_colour = Some(colour);
    }

    fn step(&mut self, dt: f64) {
        self.wait -= dt.clamp(0.0, 0.1);
        if self.wait <= 0.0 {
            self.wait = tune::INTERVAL;
            self.sample();
        }
    }

    fn draw(&self, px: &mut Pixels) {
        // Near-equal shares in whole cells, with a one-cell gap between
        // graphs.
        let n = self.graphs.len();
        let rows = px.rows() as usize + 1;
        for (i, g) in self.graphs.iter().enumerate() {
            let (from, to) = (i * rows / n, (i + 1) * rows / n);
            let height = (to - from).saturating_sub(1);
            g.draw(px, from * SUB_Y, height * SUB_Y, self.label_colour);
        }
    }

    fn glyphs(&self) -> GlyphSet {
        GlyphSet::Blocks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_stat() {
        let s = "cpu  10 0 20 60 10 0 0 0 5 0\ncpu0 1 2 3 4\n";
        assert_eq!(parse_stat(s), Some((30, 100)));
        assert_eq!(parse_stat(""), None);
        assert_eq!(parse_stat("intr 1 2 3 4"), None);
        assert_eq!(parse_stat("cpu 1 2"), None);
    }

    #[test]
    fn parses_meter_lists() {
        let (m, bad) = Meter::parse_list(" net, CPU,mem , cpu,disk,");
        assert_eq!(m, [Meter::Net, Meter::Cpu, Meter::Mem]);
        assert_eq!(bad, ["disk"]);
        assert_eq!(Usage::new(&[]).graphs.len(), 2);
    }

    #[test]
    fn parses_memory_and_network() {
        let s = "MemTotal: 1000 kB\nMemFree: 1 kB\nMemAvailable: 250 kB\n\
                 SwapTotal: 0 kB\nSwapFree: 0 kB\n";
        assert_eq!(parse_meminfo(s), (Some(0.75), None));
        assert_eq!(parse_meminfo(""), (None, None));
        let s = "head\n lo: 9 0 0 0 0 0 0 0 9 0\n eth0: 100 1 0 0 0 0 0 0 20 1\n";
        assert_eq!(parse_net(s, |n| n == "eth0"), 120);
        assert_eq!(rate(12_000.0), "12K");
        assert_eq!(rate(3_400_000.0), "3.4M");
    }

    #[test]
    fn labels_line_up_with_cell_quadrants_at_any_height() {
        use Meter::*;
        let white = Rgb::new(1, 2, 3);
        for n in 1..=5 {
            for rows in 3..60 {
                let mut u = Usage::new(&[Cpu, Gpu, Mem, Swap, Net][..n]);
                u.set_label_color(white);
                let mut px = Pixels::new(30, rows);
                u.draw(&mut px);
                // Both halves of every quadrant agree about being text.
                for y in (0..px.height()).step_by(2) {
                    for x in 0..px.width() {
                        let (a, b) = (px.get(x, y), px.get(x, y + 1));
                        assert_eq!(a == white, b == white, "{n} meters, {rows} rows");
                    }
                }
            }
        }
    }

    #[test]
    fn draws_graphs_at_any_size() {
        use Meter::*;
        let mut u = Usage::new(&[Cpu, Gpu, Mem, Swap, Net]);
        for i in 0..tune::HISTORY + 5 {
            for g in &mut u.graphs {
                g.push(Some((i % 10) as f64 / 10.0));
            }
        }
        assert_eq!(u.graphs[0].samples.len(), tune::HISTORY);
        for (c, r) in [(0, 0), (1, 1), (0, 5), (5, 0), (7, 3), (40, 20)] {
            u.resize(c, r);
            u.step(0.1);
            u.draw(&mut Pixels::new(c, r));
        }
        let mut px = Pixels::new(40, 20);
        u.draw(&mut px);
        // The newest sample reaches the right edge.
        assert!((0..px.height()).any(|y| !px.get(px.width() - 1, y).is_black()));
    }
}

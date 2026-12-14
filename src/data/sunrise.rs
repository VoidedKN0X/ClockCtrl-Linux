// SPDX-License-Identifier: GPL-3.0-only
//! The timing and colours of a sunrise alarm (SunriseMath.kt). Worked out on the instant time
//! line, so a daylight-saving change doesn't make it longer or shorter.

/// The lengths offered in the alarm editor.
pub const CHOICES: [i32; 4] = [5, 10, 15, 30];

/// A pre-alarm that arrives up to this late still starts the sunrise.
pub const LATE_GRACE_MS: i64 = 2 * 60_000;

pub fn start_at(ring_at: i64, minutes: i32) -> Option<i64> {
    (minutes > 0).then(|| ring_at - minutes as i64 * 60_000)
}

/// The pre-alarm for a ring at [ring_at]: None without a sunrise, or when its start has passed.
pub fn pre_alarm_at(ring_at: i64, minutes: i32, now: i64) -> Option<i64> {
    start_at(ring_at, minutes).filter(|s| *s > now)
}

pub fn should_begin(ring_at: i64, minutes: i32, now: i64) -> bool {
    minutes > 0 && ring_at > now && ring_at - now <= minutes as i64 * 60_000 + LATE_GRACE_MS
}

/// 0 at the start to 1 at the ring.
pub fn progress(now: i64, start: i64, ring: i64) -> f64 {
    if ring <= start {
        return 1.0;
    }
    ((now - start) as f64 / (ring - start) as f64).clamp(0.0, 1.0)
}

const MIN_BRIGHTNESS: f64 = 0.01;

/// Screen brightness (0..1): very dim at first, full at the ring.
pub fn brightness(p: f64) -> f64 {
    let p = p.clamp(0.0, 1.0);
    (MIN_BRIGHTNESS + (1.0 - MIN_BRIGHTNESS) * p * p).clamp(MIN_BRIGHTNESS, 1.0)
}

const STOPS: [(f64, u32); 6] = [(0.0, 0x120300), (0.25, 0x4A0E02), (0.5, 0xB33A0A), (0.7, 0xF08A3C), (0.85, 0xFFD3A1), (1.0, 0xFFFFFF)];

/// The page colour (0xRRGGBB): deep warm red through orange and peach to white.
pub fn color_at(p: f64) -> u32 {
    let p = p.clamp(0.0, 1.0);
    for i in 1..STOPS.len() {
        let (p1, c1) = STOPS[i];
        if p <= p1 {
            let (p0, c0) = STOPS[i - 1];
            let t = (p - p0) / (p1 - p0);
            let ch = |s: u32| {
                let (x, y) = (((c0 >> s) & 0xFF) as f64, ((c1 >> s) & 0xFF) as f64);
                ((x + (y - x) * t) as i64).clamp(0, 255) as u32
            };
            return (ch(16) << 16) | (ch(8) << 8) | ch(0);
        }
    }
    STOPS[STOPS.len() - 1].1
}

/// Text turns dark once the background is light enough.
pub fn dark_text(p: f64) -> bool {
    p >= 0.72
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timing() {
        let ring = 10_000_000;
        assert_eq!(pre_alarm_at(ring, 10, ring - 700_000), Some(ring - 600_000));
        assert_eq!(pre_alarm_at(ring, 10, ring - 500_000), None);
        assert!(should_begin(ring, 10, ring - 600_000));
        assert!(!should_begin(ring, 10, ring - 800_000));
        assert!(!should_begin(ring, 0, ring - 60_000));
        assert_eq!(color_at(0.0), 0x120300);
        assert_eq!(color_at(1.0), 0xFFFFFF);
        assert!((brightness(0.0) - 0.01).abs() < 1e-9);
        assert_eq!(progress(5, 0, 10), 0.5);
    }
}

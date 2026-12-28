//! Humanize: random click timing, aim offset and hold time for Mouse.

use relay_plugin_sdk::{relay_plugin, HumanizeService, RelayPoint};

fn next_random(state: &mut u64) -> u64 {
    let mut x = if *state == 0 { 0x5EED_CAFE_BABE_1234 } else { *state };
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

/// Varies the interval by up to 12% either way.
unsafe extern "C" fn interval_ns(base_ns: f64, rng: *mut u64) -> u64 {
    let jitter = ((next_random(&mut *rng) % 25) as f64 - 12.0) / 100.0;
    let wait = (base_ns * (1.0 + jitter)).max(1.0);
    if wait.is_finite() && wait < u64::MAX as f64 {
        wait.round() as u64
    } else {
        base_ns.max(1.0) as u64
    }
}

unsafe extern "C" fn offset(radius: i32, rng: *mut u64) -> RelayPoint {
    let radius = radius.clamp(0, 100);
    let span = (radius * 2 + 1) as u64;
    let x = (next_random(&mut *rng) % span) as i32 - radius;
    let y = (next_random(&mut *rng) % span) as i32 - radius;
    RelayPoint { x, y }
}

/// 8 to 26 ms, never more than 40% of the click interval.
unsafe extern "C" fn hold_ns(interval_ns: u64, rng: *mut u64) -> u64 {
    let max_hold = (interval_ns as f64 * 0.40) as u64;
    ((8 + next_random(&mut *rng) % 19) * 1_000_000).min(max_hold.max(1_000_000))
}

relay_plugin! {
    id: "humanize",
    name: "Humanize",
    description: "Natural random timing variation for Mouse.",
    service: HumanizeService = HumanizeService { interval_ns, offset, hold_ns },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_vary_within_bounds() {
        let mut rng = 1u64;
        let mut seen = std::collections::HashSet::new();
        for _ in 0..2_000 {
            unsafe {
                let ns = interval_ns(100_000_000.0, &mut rng);
                assert!((88_000_000..=112_000_000).contains(&ns));
                seen.insert(ns);
                let p = offset(2, &mut rng);
                assert!(p.x.abs() <= 2 && p.y.abs() <= 2);
                assert!((8_000_000..=26_000_000).contains(&hold_ns(100_000_000, &mut rng)));
                assert!(hold_ns(25_000_000, &mut rng) <= 10_000_000);
            }
        }
        assert_eq!(seen.len(), 25);
    }
}

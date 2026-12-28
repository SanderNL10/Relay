//! Speed test that recommends a click speed this PC can hold.

use super::*;

/// Real-time hardware & OS measurements collected during the benchmark (zero hardcoded CPU models).
#[derive(Clone, Copy, Debug)]
pub struct CpuProbeMetrics {
    pub free_threads: f64,  // logical_threads * (1.0 - live_cpu_load)
    pub p95_wake_ms: f64,   // 95th-percentile OS 1ms sleep wake latency (captures timer/DPC/load)
    pub click_path_us: f64, // measured Win32 kernel query + L3 cache round-trip cost (us)
    pub cpu_load_frac: f64, // live system-wide CPU utilization (0.0..=1.0)
}

/// Computes safe non-freezing CPS purely from measured OS wake latency, Win32/cache path cost,
/// and live free thread headroom — no hardcoded CPU reference models.
pub fn compute_safe_cps_from_metrics(m: CpuProbeMetrics) -> f64 {
    // 1. Scheduler non-bunching floor: interval must stay comfortably above p95 OS wake latency
    //    so clicks never pile up into game-freezing bursts.
    let wake_floor_ms = (m.p95_wake_ms.clamp(0.5, 25.0)) * 2.65;

    // 2. Win32 kernel + cache + foreground message-pump cost per click:
    //    SendInput + csrss + hook chain + game WM_LBUTTONDOWN/UP takes ~54x a single safe Win32+cache probe.
    let dispatch_cost_ms = (m.click_path_us.clamp(1.0, 2000.0) * 54.0) / 1000.0;

    // 3. Base safe interval is bounded by whichever bottleneck is slower (scheduler or kernel/cache).
    let base_interval_ms = wake_floor_ms.max(dispatch_cost_ms);

    // 4. Parallel headroom: games + DWM + OS need spare free threads; saturates sublinearly
    //    because Windows input dispatch has serial kernel stages.
    let free = m.free_threads.clamp(0.5, 64.0);
    let headroom = (free / (free + 4.0)).clamp(0.15, 0.94);

    // 5. Live CPU utilization reserve: scale down linearly when the system is already busy (e.g. game open).
    let load = m.cpu_load_frac.clamp(0.0, 0.95);
    let load_reserve = (1.0 - load).clamp(0.10, 1.0);

    let raw_cps = (1000.0 / base_interval_ms) * headroom * load_reserve;
    raw_cps.clamp(15.0, 300.0)
}

fn measure_live_cpu_load(stop: &AtomicBool, duration_ms: u64) -> f64 {
    let Some((i0, t0)) = system_cpu_times() else {
        return 0.0;
    };
    if !sleep_interruptible(duration_ms, stop) {
        return 0.0;
    }
    let Some((i1, t1)) = system_cpu_times() else {
        return 0.0;
    };
    let dt = t1.saturating_sub(t0);
    let di = i1.saturating_sub(i0);
    if dt == 0 {
        return 0.0;
    }
    (1.0 - (di as f64 / dt as f64)).clamp(0.0, 1.0)
}

/// Measures 95th-percentile OS 1ms sleep wake latency under `timeBeginPeriod(1)`.
/// Directly reflects current scheduler contention, DPC latency, power plan, and background load.
fn measure_os_p95_wake_ms(stop: &AtomicBool, samples: usize) -> f64 {
    let mut wakes = Vec::with_capacity(samples);
    for _ in 0..samples {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let t0 = Instant::now();
        std::thread::sleep(Duration::from_millis(1));
        wakes.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    if wakes.is_empty() {
        return 2.0;
    }
    wakes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let idx = ((wakes.len() as f64 * 0.95) as usize).min(wakes.len() - 1);
    wakes[idx]
}

/// Measures real per-operation Win32 kernel transition + L3/RAM cache-line + ALU cost (in us).
/// Captures single-core IPC/clock, cache/RAM latency, and Windows kernel/VBS overhead with zero side effects.
fn measure_click_path_us(stop: &AtomicBool, duration_ms: u64) -> f64 {
    const LEN: usize = 512 * 1024; // 4 MB working set (exceeds L2, hits L3/RAM)
    const MASK: usize = LEN - 1;
    let mut buf: Vec<u64> = (0..LEN as u64)
        .map(|i| i.wrapping_mul(0x517C_C1B7_2722_0A95))
        .collect();
    let t0 = Instant::now();
    let mut idx: usize = 0;
    let mut acc: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut ops: u64 = 0;
    while t0.elapsed().as_millis() < duration_ms as u128 {
        if stop.load(Ordering::Relaxed) {
            return 50.0;
        }
        for _ in 0..32 {
            let (x, y) = get_cursor_pos();
            let _k = is_vk_down(0x1B);
            // 16 prime-strided cache touches per Win32 round-trip (models input hook + queue touch)
            for _ in 0..16 {
                let v = buf[idx];
                acc = xorshift64(acc ^ v ^ ((x as u64) << 16) ^ (y as u64));
                buf[idx] = acc;
                idx = (idx.wrapping_add(4099) ^ (v as usize & 31)) & MASK;
            }
            ops += 1;
        }
    }
    std::hint::black_box((acc, buf[idx]));
    let elapsed_us = t0.elapsed().as_secs_f64() * 1_000_000.0;
    if ops == 0 {
        50.0
    } else {
        elapsed_us / ops as f64
    }
}

/// First-principles CPU, OS latency, and live-load benchmark for safe non-freezing CPS.
/// Returns `(recommended_smooth_cps, mean_jitter_ms, cpu_load_pct, cpu_threads)`.
pub fn run_cpu_bench_probe(
    stop: &AtomicBool,
    mut on_progress: impl FnMut(f32),
) -> (f64, f64, f64, usize) {
    let _timer = HighResTimerGuard::new();
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    const LOAD_STEP_MS: u64 = 400;
    const PATH_STEP_MS: u64 = 350;
    const PACER_STEP_MS: u64 = 400;
    const TOTAL_SEC: f32 = 2.4;

    // Phase 1 (0.4s): sample quiet system-wide CPU utilization via GetSystemTimes
    on_progress(TOTAL_SEC);
    let cpu_load_frac = measure_live_cpu_load(stop, LOAD_STEP_MS);
    let cpu_load_pct = (cpu_load_frac * 100.0).round();
    if stop.load(Ordering::Relaxed) {
        return (60.0, 1.0, cpu_load_pct, threads);
    }

    // Phase 2 (~0.25s): measure real OS 1ms sleep p95 wake latency (scheduler + DPC + power plan)
    on_progress(TOTAL_SEC - 0.40);
    let p95_wake_ms = measure_os_p95_wake_ms(stop, 100);
    if stop.load(Ordering::Relaxed) {
        return (60.0, 1.0, cpu_load_pct, threads);
    }

    // Phase 3 (0.35s): measure real Win32 kernel + L3 cache + ALU click-path cost
    on_progress(TOTAL_SEC - 0.70);
    let click_path_us = measure_click_path_us(stop, PATH_STEP_MS);
    if stop.load(Ordering::Relaxed) {
        return (60.0, 1.0, cpu_load_pct, threads);
    }

    let metrics = CpuProbeMetrics {
        free_threads: (threads as f64) * (1.0 - cpu_load_frac),
        p95_wake_ms,
        click_path_us,
        cpu_load_frac,
    };
    let est_cps = compute_safe_cps_from_metrics(metrics);

    // Phase 4 (1.2s): live 3-tier pacer verification at 60%, 85%, 100% of est_cps
    let tiers = [
        (est_cps * 0.60).clamp(15.0, 300.0),
        (est_cps * 0.85).clamp(15.0, 300.0),
        est_cps,
    ];
    let mut best_smooth_cps: f64 = (est_cps * 0.50).clamp(15.0, 300.0);
    let mut best_jitter_ms: f64 = 1.0;

    for (idx, &target_cps) in tiers.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return (best_smooth_cps, best_jitter_ms, cpu_load_pct, threads);
        }
        let rem = (TOTAL_SEC - 1.15 - (idx as f32) * (PACER_STEP_MS as f32) / 1000.0).max(0.0);
        on_progress(rem);

        let target_us = (1_000_000.0 / target_cps).round() as u64;
        let target_ms = 1000.0 / target_cps;
        let step_start = Instant::now();
        let mut next_tick = step_start;
        let mut last_tick = step_start;
        let mut ticks: u32 = 0;
        let mut jitter_sum_ms: f64 = 0.0;
        let mut stalls: u32 = 0;

        while step_start.elapsed().as_millis() < PACER_STEP_MS as u128 {
            if stop.load(Ordering::Relaxed) {
                return (best_smooth_cps, best_jitter_ms, cpu_load_pct, threads);
            }
            next_tick += Duration::from_micros(target_us);
            let now = Instant::now();
            if next_tick > now {
                let rem_us = (next_tick - now).as_micros() as u64;
                if rem_us > 400 {
                    std::thread::sleep(Duration::from_micros(rem_us - 250));
                }
                while Instant::now() < next_tick {
                    std::hint::spin_loop();
                }
            }
            let fired = Instant::now();
            let dt_ms = (fired - last_tick).as_secs_f64() * 1000.0;
            last_tick = fired;
            let err_ms = (dt_ms - target_ms).abs();
            jitter_sum_ms += err_ms;
            if dt_ms > target_ms * 2.5 + 1.5 {
                stalls += 1;
            }
            ticks += 1;
        }

        let elapsed_s = step_start.elapsed().as_secs_f64().max(0.05);
        let achieved_cps = ticks as f64 / elapsed_s;
        let mean_jitter = if ticks > 0 {
            jitter_sum_ms / ticks as f64
        } else {
            target_ms
        };

        let jitter_ok = mean_jitter <= (target_ms * 0.30).max(0.45);
        let stalls_ok = stalls <= (ticks / 25).max(1);
        let rate_ok = achieved_cps >= target_cps * 0.92;

        if rate_ok && jitter_ok && stalls_ok {
            best_smooth_cps = target_cps;
            best_jitter_ms = mean_jitter;
        } else {
            break;
        }
    }

    let rec = ((best_smooth_cps / 5.0).round() * 5.0).clamp(15.0, 300.0);
    (rec, best_jitter_ms, cpu_load_pct, threads)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_bench_measures_live_os_and_hardware_metrics() {
        let stop = AtomicBool::new(false);
        let (rec, jitter, load_pct, threads) = run_cpu_bench_probe(&stop, |_| {});
        assert!(threads >= 1);
        assert!(
            (0.0..=100.0).contains(&load_pct),
            "unexpected load {load_pct}%"
        );
        assert!(
            (0.0..20.0).contains(&jitter),
            "unexpected jitter {jitter}ms"
        );
        assert!((15.0..=300.0).contains(&rec), "unexpected rec CPS {rec}");
    }

    #[test]
    fn cpu_bench_responds_to_load_latency_and_headroom() {
        let idle = compute_safe_cps_from_metrics(CpuProbeMetrics {
            free_threads: 11.5,
            p95_wake_ms: 1.5,
            click_path_us: 15.0,
            cpu_load_frac: 0.03,
        });
        let busy_game = compute_safe_cps_from_metrics(CpuProbeMetrics {
            free_threads: 7.2,
            p95_wake_ms: 2.2,
            click_path_us: 18.0,
            cpu_load_frac: 0.40,
        });
        let weak_laptop = compute_safe_cps_from_metrics(CpuProbeMetrics {
            free_threads: 3.0,
            p95_wake_ms: 3.5,
            click_path_us: 45.0,
            cpu_load_frac: 0.25,
        });
        assert!(
            idle > busy_game,
            "busy game ({busy_game}) should recommend less than idle ({idle})"
        );
        assert!(
            busy_game > weak_laptop,
            "weak laptop ({weak_laptop}) should recommend less than busy desktop ({busy_game})"
        );
        assert!(
            (150.0..=200.0).contains(&idle),
            "idle mid-range desktop should land near ~180 CPS, got {idle}"
        );
        assert!(
            (15.0..=80.0).contains(&weak_laptop),
            "unexpected weak laptop CPS {weak_laptop}"
        );
    }
}

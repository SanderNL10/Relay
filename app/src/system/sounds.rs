//! Short UI sounds, synthesized once in memory (no asset files) and played async with
//! `PlaySoundW`. Shared by Relay and PassGen. Never used per click of the clicker itself.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const SOUNDS: usize = 6;
const SAME_SOUND_COOLDOWN: Duration = Duration::from_millis(40);
static LAST_PLAYED: Mutex<[Option<Instant>; SOUNDS]> = Mutex::new([None; SOUNDS]);

fn should_play_with_cooldown(last: Option<Instant>, now: Instant, cooldown: Duration) -> bool {
    last.map_or(true, |prev| now.duration_since(prev) >= cooldown)
}

#[derive(Clone, Copy)]
pub enum Sound {
    /// Light tick: toggles, tabs, small actions.
    Tap,
    /// Two rising notes: copied, saved, spot placed.
    Success,
    /// Rising sweep: clicker or macro starts.
    Start,
    /// Falling sweep: stops.
    Stop,
    /// Two soft notes: a pop-up message with news or a question.
    Notice,
    /// Two low falling notes: a pop-up message about something that did not work.
    Alert,
}

static ENABLED: AtomicBool = AtomicBool::new(true);

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

static BANK: OnceLock<[Vec<u8>; SOUNDS]> = OnceLock::new();

/// Synthesizes the sounds off the UI thread so the first play has no hitch.
pub fn warm() {
    std::thread::spawn(bank);
}

fn bank() -> &'static [Vec<u8>; SOUNDS] {
    BANK.get_or_init(|| {
        [
            wav(&[(1500.0, 1500.0, 0.030)], 0.16),
            wav(&[(880.0, 880.0, 0.060), (1320.0, 1320.0, 0.090)], 0.18),
            wav(&[(520.0, 880.0, 0.110)], 0.20),
            wav(&[(880.0, 520.0, 0.110)], 0.20),
            wav(&[(660.0, 660.0, 0.070), (880.0, 880.0, 0.120)], 0.16),
            wav(&[(494.0, 494.0, 0.090), (370.0, 370.0, 0.160)], 0.22),
        ]
    })
}

pub fn play(sound: Sound) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let idx = sound as usize;
    let now = Instant::now();
    if let Ok(mut last) = LAST_PLAYED.lock() {
        if !should_play_with_cooldown(last[idx], now, SAME_SOUND_COOLDOWN) {
            return;
        }
        last[idx] = Some(now);
    }
    let data = &bank()[idx];
    #[cfg(windows)]
    // SAFETY: `data` lives in a static for the whole program, as SND_MEMORY|SND_ASYNC requires.
    unsafe {
        use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
        PlaySoundW(
            data.as_ptr().cast(),
            std::ptr::null_mut(),
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

/// 16-bit mono PCM WAV from notes `(start Hz, end Hz, seconds)` played in sequence, each with a
/// 4 ms attack and an exponential decay so nothing clicks or rings.
fn wav(notes: &[(f32, f32, f32)], volume: f32) -> Vec<u8> {
    const RATE: u32 = 44_100;
    let mut samples: Vec<i16> = Vec::new();
    for &(f0, f1, secs) in notes {
        let n = (secs * RATE as f32) as usize;
        let mut phase = 0.0f32;
        for i in 0..n {
            let t = i as f32 / n as f32;
            let freq = f0 + (f1 - f0) * t;
            phase += std::f32::consts::TAU * freq / RATE as f32;
            let attack = (i as f32 / (0.004 * RATE as f32)).min(1.0);
            let env = attack * (-4.5 * t).exp() * (1.0 - t).min(1.0);
            // Soft second harmonic for a rounder tone.
            let v = (phase.sin() + 0.25 * (2.0 * phase).sin()) / 1.25 * env * volume;
            samples.push((v * f32::from(i16::MAX)) as i16);
        }
    }
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cooldown_blocks_duplicate_within_window() {
        let t0 = Instant::now();
        assert!(should_play_with_cooldown(None, t0, SAME_SOUND_COOLDOWN));
        assert!(!should_play_with_cooldown(
            Some(t0),
            t0 + Duration::from_millis(20),
            SAME_SOUND_COOLDOWN
        ));
        assert!(should_play_with_cooldown(
            Some(t0),
            t0 + Duration::from_millis(40),
            SAME_SOUND_COOLDOWN
        ));
    }

    #[test]
    fn wav_header_matches_data() {
        let w = super::wav(&[(1000.0, 1000.0, 0.01)], 0.2);
        assert_eq!(&w[0..4], b"RIFF");
        let data_len = u32::from_le_bytes([w[40], w[41], w[42], w[43]]) as usize;
        assert_eq!(w.len(), 44 + data_len);
        assert!(data_len > 0);
    }
}

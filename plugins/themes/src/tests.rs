use crate::render::{Frost, LiveBgRenderer};
use crate::scenes::{scene_of, Painted, Rect, FIRST_EFFECT, SCENES};
use relay_plugin_sdk::Backdrop;
use std::time::Instant;

const W: u32 = 880;
const H: u32 = 740;

fn backdrop(sharp: &mut [u8], glass: &mut [u8], w: u32, h: u32) -> Backdrop {
    Backdrop { width: w, height: h, sharp: sharp.as_mut_ptr(), glass: glass.as_mut_ptr(), tint: 0x8410_1014 }
}

#[test]
fn every_old_and_new_effect_has_a_scene() {
    assert!((1..=21).all(|e| scene_of(e).is_some()));
    assert_eq!((0..SCENES).map(|i| scene_of(FIRST_EFFECT + i as u8)).collect::<Vec<_>>(), (0..SCENES).map(Some).collect::<Vec<_>>());
    assert!([0, 22, FIRST_EFFECT + SCENES as u8, 255].iter().all(|e| scene_of(*e).is_none()));
}

/// After many frames a buffer must hold exactly what a fresh one would, and everything outside
/// what the last frame changed must be the still picture.
#[test]
fn no_trails_after_many_frames_in_swapped_buffers() {
    let (w, h) = (440, 370);
    let len = (w * h * 3) as usize;
    for scene in 0..SCENES {
        let effect = FIRST_EFFECT + scene as u8;
        let mut live = LiveBgRenderer::with_size(w, h);
        let mut bufs = [(vec![0; len], vec![0; len]), (vec![0; len], vec![0; len])];
        for i in 0..121 {
            let (sharp, glass) = &mut bufs[i % 2];
            // Relay blends the previous theme into the buffer while fading.
            if i == 60 {
                sharp.iter_mut().for_each(|v| *v /= 2);
            }
            assert!(unsafe { live.draw(effect, 0.042, 10, &backdrop(sharp, glass, w, h)) });
        }
        let (got, got_glass) = &bufs[0];

        let painted = Painted::new(scene, w, h, 10, 0x8410_1014, &mut Frost::default()).unwrap();
        let mut time = 0.0f32;
        (0..121).for_each(|_| time = (time + 0.042) % 3600.0);
        let mut want = painted.still.clone();
        let mut dirty: Vec<Rect> = Vec::new();
        painted.draw(&mut want, time, &mut dirty);
        assert!(*got == want, "scene {scene} left trails");
        assert!(*got_glass == painted.glass, "scene {scene} changed the glass");

        // The glow is written from the still picture every frame, so it is not in `dirty`.
        let mut plain = painted.still.clone();
        painted.draw(&mut plain, time, &mut Vec::new());
        let moving = |x: u32, y: u32| dirty.iter().any(|r| (r.x0..r.x1).contains(&x) && (r.y0..r.y1).contains(&y));
        let untouched = (0..w * h)
            .filter(|i| !moving(i % w, i / w))
            .filter(|i| plain[*i as usize * 3..][..3] == painted.still[*i as usize * 3..][..3])
            .count();
        assert!(untouched > (w * h / 2) as usize, "scene {scene} moves too much: {untouched}");
    }
}

/// Water next to the boathouse must not pull its walls along.
#[test]
fn ripples_leave_what_is_not_water_alone() {
    let painted = Painted::new(7, W, H, 0, 0, &mut Frost::default()).unwrap();
    for i in 0..40 {
        let mut out = painted.still.clone();
        painted.draw(&mut out, i as f32 * 0.31, &mut Vec::new());
        // The edge of the right wall, above the jetty.
        for y in 565..600 {
            for x in 798..803 {
                let at = (y * W as usize + x) * 3;
                assert_eq!(out[at..at + 3], painted.still[at..at + 3], "frame {i} at {x},{y}");
            }
        }
    }
}

#[test]
fn a_reallocated_buffer_gets_the_whole_picture() {
    let (w, h) = (200, 168);
    let len = (w * h * 3) as usize;
    let mut live = LiveBgRenderer::with_size(w, h);
    let (mut sharp, mut glass) = (vec![0; len], vec![0; len]);
    for _ in 0..3 {
        unsafe { live.draw(FIRST_EFFECT, 0.042, 0, &backdrop(&mut sharp, &mut glass, w, h)) };
    }
    sharp.fill(0);
    glass.fill(0);
    unsafe { live.draw(FIRST_EFFECT, 0.0, 0, &backdrop(&mut sharp, &mut glass, w, h)) };
    assert!(sharp.iter().filter(|v| **v == 0).count() < len / 20);
    assert!(glass.iter().any(|v| *v != 0));
}

#[test]
fn odd_sizes_and_calls_do_not_crash() {
    let mut live = LiveBgRenderer::with_size(16, 16);
    for (w, h) in [(1, 1), (7, 900), (900, 7), (330, 210)] {
        let len = (w * h * 3) as usize;
        let (mut sharp, mut glass) = (vec![0; len], vec![0; len]);
        for effect in (1..=21).chain(FIRST_EFFECT..FIRST_EFFECT + SCENES as u8) {
            assert!(unsafe { live.draw(effect, 9.0, 200, &backdrop(&mut sharp, &mut glass, w, h)) });
        }
    }
    assert_eq!(live.step(200, 0.05, 0).len(), 16 * 16 * 4);
    assert_eq!(live.step(FIRST_EFFECT, f32::NAN, 0).len(), 16 * 16 * 4);
}

/// Run with `--nocapture` for the numbers.
#[test]
fn a_frame_is_cheap() {
    let len = (W * H * 3) as usize;
    for scene in 0..SCENES {
        let effect = FIRST_EFFECT + scene as u8;
        let mut live = LiveBgRenderer::with_size(440, 370);
        let mut bufs = [(vec![0; len], vec![0; len]), (vec![0; len], vec![0; len])];
        let start = Instant::now();
        let (sharp, glass) = &mut bufs[0];
        unsafe { live.draw(effect, 0.042, 10, &backdrop(sharp, glass, W, H)) };
        let first = start.elapsed();
        let start = Instant::now();
        for i in 0..240 {
            let (sharp, glass) = &mut bufs[i % 2];
            unsafe { live.draw(effect, 0.042, 10, &backdrop(sharp, glass, W, H)) };
        }
        let step = start.elapsed() / 240;
        let held = Painted::new(scene, W, H, 10, 0, &mut Frost::default()).unwrap().bytes();
        println!("scene {scene}: step {step:?}, first {first:?}, holds {} KB", held / 1024);
        if !cfg!(debug_assertions) {
            assert!(step.as_micros() < 2000, "scene {scene}: {step:?}");
        }
    }
}

//! Built-in drum sounds, synthesised into sample buffers at startup.
//!
//! The sequencer only ever plays buffers, so loading real WAV samples later
//! is a matter of filling a [`SoundBank`] from files instead of from here.

use crate::project::Sound;
use std::f32::consts::TAU;
use std::sync::Arc;

pub struct SoundBank {
    buffers: Vec<Arc<[f32]>>,
}

impl SoundBank {
    pub fn new(sample_rate: f32) -> Self {
        let buffers = Sound::ALL.iter().map(|s| render(*s, sample_rate).into()).collect();
        SoundBank { buffers }
    }

    pub fn get(&self, index: usize) -> &[f32] {
        &self.buffers[index]
    }
}

struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// Exponential decay that falls to about 0.1% of full volume after `seconds`.
fn decay(t: f32, seconds: f32) -> f32 {
    (-6.9 * t / seconds).exp()
}

fn render(sound: Sound, sr: f32) -> Vec<f32> {
    let seconds = match sound {
        Sound::Kick => 0.45,
        Sound::Snare => 0.25,
        Sound::Clap => 0.3,
        Sound::HatClosed => 0.06,
        Sound::HatOpen => 0.35,
        Sound::Tom => 0.4,
        Sound::Bass => 0.3,
        Sound::Bleep => 0.15,
        Sound::DeepKick => 1.0,
        Sound::HardKick => 0.35,
        Sound::Rim => 0.08,
        Sound::Cowbell => 0.3,
        Sound::Crash => 1.4,
        Sound::Shaker => 0.12,
        Sound::Conga => 0.25,
        Sound::Zap => 0.2,
        Sound::TrapSnare => 0.18,
        Sound::Snap => 0.08,
        Sound::Ride => 1.0,
        Sound::Tambourine => 0.22,
        Sound::Clave => 0.08,
        Sound::Bongo => 0.15,
        Sound::Impact => 1.6,
        Sound::TomLow => 0.5,
        Sound::TomHigh => 0.3,
        Sound::Timbale => 0.3,
        Sound::Triangle => 0.9,
        Sound::SubDrop => 1.8,
        Sound::Riser => 2.0,
    };
    let len = (seconds * sr) as usize;
    let mut noise = Noise(0x9E37_79B9);
    let mut phase = 0.0f32;
    let mut phase2 = 0.0f32;
    let mut hp_prev_in = 0.0f32;
    let mut hp_prev_out = 0.0f32;
    let mut lp = 0.0f32;
    let mut out = Vec::with_capacity(len);

    for i in 0..len {
        let t = i as f32 / sr;
        // One-pole high-pass over white noise, used by the bright sounds.
        let mut highpassed = |amount: f32| {
            let x = noise.next();
            let y = amount * (hp_prev_out + x - hp_prev_in);
            hp_prev_in = x;
            hp_prev_out = y;
            y
        };
        let sample = match sound {
            Sound::Kick => {
                let freq = 45.0 + 110.0 * decay(t, 0.12);
                phase += freq / sr;
                let click = if t < 0.004 { 0.5 * (1.0 - t / 0.004) } else { 0.0 };
                (phase * TAU).sin() * decay(t, seconds) + click
            }
            Sound::Snare => {
                phase += 185.0 / sr;
                let body = (phase * TAU).sin() * decay(t, 0.1) * 0.5;
                body + highpassed(0.7) * decay(t, seconds) * 0.8
            }
            Sound::Clap => {
                // Three quick bursts, then a longer tail: several hands, not one.
                let burst = [0.0, 0.011, 0.022]
                    .iter()
                    .map(|start| if t >= *start { decay(t - start, 0.012) } else { 0.0 })
                    .fold(0.0f32, f32::max);
                let tail = if t >= 0.03 { decay(t - 0.03, seconds - 0.03) * 0.7 } else { 0.0 };
                highpassed(0.85) * burst.max(tail)
            }
            Sound::HatClosed => highpassed(0.95) * decay(t, seconds) * 0.6,
            Sound::HatOpen => highpassed(0.95) * decay(t, seconds) * 0.5,
            Sound::Tom => {
                let freq = 110.0 + 90.0 * decay(t, 0.15);
                phase += freq / sr;
                (phase * TAU).sin() * decay(t, seconds)
            }
            Sound::Bass => {
                phase = (phase + 55.0 / sr).fract();
                let saw = phase * 2.0 - 1.0;
                // Low-pass that closes as the note fades, for a plucky feel.
                let cutoff = 0.02 + 0.25 * decay(t, 0.2);
                lp += cutoff * (saw - lp);
                lp * decay(t, seconds) * 1.4
            }
            Sound::Bleep => {
                phase = (phase + 880.0 / sr).fract();
                let square = if phase < 0.5 { 1.0 } else { -1.0 };
                square * decay(t, seconds) * 0.35
            }
            Sound::DeepKick => {
                // A long, low boom: the pitch settles slowly and the tail rings on.
                let freq = 42.0 + 80.0 * decay(t, 0.25);
                phase += freq / sr;
                (phase * TAU).sin() * decay(t, seconds)
            }
            Sound::HardKick => {
                // A kick pushed into distortion, with a noisy smack on top.
                let freq = 50.0 + 170.0 * decay(t, 0.1);
                phase += freq / sr;
                let smack = highpassed(0.6) * decay(t, 0.02) * 0.4;
                ((phase * TAU).sin() * decay(t, seconds) * 4.0).tanh() * 0.9 + smack
            }
            Sound::Rim => {
                phase += 1700.0 / sr;
                phase2 += 430.0 / sr;
                ((phase * TAU).sin() * 0.6 + (phase2 * TAU).sin() * 0.4) * decay(t, 0.05)
            }
            Sound::Cowbell => {
                // Two square waves a fifth-ish apart give the hollow metal clonk.
                phase = (phase + 540.0 / sr).fract();
                phase2 = (phase2 + 800.0 / sr).fract();
                let a = if phase < 0.5 { 1.0 } else { -1.0 };
                let b = if phase2 < 0.5 { 1.0 } else { -1.0 };
                (a + b) * 0.2 * (decay(t, 0.02) * 0.6 + decay(t, seconds) * 0.4)
            }
            Sound::Crash => highpassed(0.9) * decay(t, seconds) * 0.5,
            Sound::Shaker => {
                // Swells in briefly, like beads sliding before they hit.
                let swell = (t / 0.02).min(1.0);
                highpassed(0.97) * swell * decay(t, seconds) * 0.55
            }
            Sound::Conga => {
                let freq = 185.0 + 60.0 * decay(t, 0.03);
                phase += freq / sr;
                (phase * TAU).sin() * decay(t, seconds) * 0.9
            }
            Sound::Zap => {
                let freq = 90.0 + 2400.0 * decay(t, 0.08);
                phase += freq / sr;
                (phase * TAU).sin() * decay(t, seconds) * 0.5
            }
            Sound::TrapSnare => {
                // Short and bright: mostly crack, very little body.
                phase += 220.0 / sr;
                (phase * TAU).sin() * decay(t, 0.05) * 0.4 + highpassed(0.85) * decay(t, seconds) * 0.8
            }
            Sound::Snap => {
                phase += 1250.0 / sr;
                (phase * TAU).sin() * decay(t, 0.015) * 0.5 + highpassed(0.9) * decay(t, 0.04) * 0.7
            }
            Sound::Ride => {
                // High clashing tones under a wash of hiss: a cymbal that rings instead of splashing.
                phase = (phase + 4100.0 / sr).fract();
                phase2 = (phase2 + 6230.0 / sr).fract();
                let a = if phase < 0.5 { 1.0 } else { -1.0 };
                let b = if phase2 < 0.5 { 1.0 } else { -1.0 };
                let ping = (a + b) * 0.12 * decay(t, 0.25);
                ping + highpassed(0.95) * decay(t, seconds) * 0.25
            }
            Sound::Tambourine => {
                // The jingles rattle against each other, so the level flutters.
                let flutter = 0.6 + 0.4 * (t * 38.0 * TAU).sin();
                highpassed(0.97) * decay(t, seconds) * flutter * 0.6
            }
            Sound::Clave => {
                phase += 2500.0 / sr;
                (phase * TAU).sin() * decay(t, 0.06) * 0.7
            }
            Sound::Bongo => {
                let freq = 300.0 + 40.0 * decay(t, 0.02);
                phase += freq / sr;
                (phase * TAU).sin() * decay(t, seconds) * 0.9
            }
            Sound::Impact => {
                // A deep thud with a burst of rumble on top, for the start of a big section.
                let freq = 34.0 + 30.0 * decay(t, 0.4);
                phase += freq / sr;
                lp += 0.04 * (noise.next() - lp);
                (phase * TAU).sin() * decay(t, seconds) * 0.9 + lp * decay(t, 0.7) * 2.0
            }
            Sound::TomLow => {
                let freq = 72.0 + 60.0 * decay(t, 0.18);
                phase += freq / sr;
                (phase * TAU).sin() * decay(t, seconds)
            }
            Sound::TomHigh => {
                let freq = 165.0 + 120.0 * decay(t, 0.12);
                phase += freq / sr;
                (phase * TAU).sin() * decay(t, seconds)
            }
            Sound::Timbale => {
                // A tight metal-shelled drum: a ringing tone, a clang above it and a sharp stick click.
                let freq = 330.0 + 50.0 * decay(t, 0.03);
                phase += freq / sr;
                phase2 = (phase2 + 795.0 / sr).fract();
                let clang = if phase2 < 0.5 { 1.0 } else { -1.0 };
                (phase * TAU).sin() * decay(t, seconds) * 0.7 + clang * decay(t, 0.08) * 0.15 + highpassed(0.8) * decay(t, 0.012) * 0.5
            }
            Sound::Triangle => {
                // Two high, slightly clashing tones that ring for a long time.
                phase += 4350.0 / sr;
                phase2 += 5980.0 / sr;
                ((phase * TAU).sin() * 0.25 + (phase2 * TAU).sin() * 0.18) * decay(t, seconds) + highpassed(0.9) * decay(t, 0.006) * 0.3
            }
            Sound::SubDrop => {
                // A deep tone that falls away under your feet, for the start of a drop.
                let freq = 28.0 + 95.0 * decay(t, 0.9);
                phase += freq / sr;
                (phase * TAU).sin() * decay(t, seconds) * (t / 0.01).min(1.0)
            }
            Sound::Riser => {
                // Hiss that swells and brightens for two seconds, then stops dead: tension before a change.
                let along = t / seconds;
                lp += (0.02 + 0.6 * along * along) * (noise.next() - lp);
                lp * along * along * 1.6
            }
        };
        out.push(sample);
    }

    // Short fade so no buffer ends with a click.
    let fade = (0.003 * sr) as usize;
    for i in 0..fade.min(len) {
        out[len - 1 - i] *= i as f32 / fade as f32;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_is_audible_and_finite() {
        let bank = SoundBank::new(44_100.0);
        for sound in Sound::ALL {
            let buf = bank.get(sound.index());
            let peak = buf.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            assert!(buf.iter().all(|s| s.is_finite()), "{sound:?} has non-finite samples");
            assert!(peak > 0.1 && peak < 2.0, "{sound:?} peak is {peak}");
            assert!(buf.last().unwrap().abs() < 0.01, "{sound:?} ends with a click");
        }
    }
}

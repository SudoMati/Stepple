//! The shared effects every track can send sound to: echo and reverb.
//!
//! All memory is allocated when an effect is created, so `process` is safe
//! to call from the audio thread.

/// Snaps a fading value to exactly zero once it is far below hearing.
/// Without this, feedback loops drift into "denormal" numbers: tiny values
/// that make some processors crawl. It also means silence in gives silence out.
fn settle(value: f32) -> f32 {
    if value.abs() < 1.0e-12 { 0.0 } else { value }
}

/// A ping-pong echo: repeats bounce between the left and right speaker,
/// each one quieter and a little duller than the last.
pub struct Echo {
    left: Vec<f32>,
    right: Vec<f32>,
    pos: usize,
    damp_left: f32,
    damp_right: f32,
    /// How much of the high end each repeat keeps (0 to 1).
    keep: f32,
}

impl Echo {
    /// How much of each repeat is fed into the next one, unless told otherwise.
    #[cfg(test)]
    pub const FEEDBACK: f32 = 0.55;

    /// `max_seconds` is the longest gap between repeats that will be asked for.
    pub fn new(sample_rate: f32, max_seconds: f32) -> Self {
        let len = (sample_rate * max_seconds) as usize + 2;
        Echo { left: vec![0.0; len], right: vec![0.0; len], pos: 0, damp_left: 0.0, damp_right: 0.0, keep: 0.5 }
    }

    /// How bright the repeats stay, from 0 (each one much duller) to 1 (crisp).
    pub fn set_tone(&mut self, tone: f32) {
        self.keep = 0.08 + 0.84 * tone.clamp(0.0, 1.0);
    }

    /// Feeds one sample in and returns the (left, right) echo signal.
    /// `delay` is the gap between repeats, in frames.
    ///
    /// `feedback` (0 to 0.9) is how much of each repeat feeds the next.
    pub fn process(&mut self, input: f32, delay: usize, feedback: f32) -> (f32, f32) {
        let len = self.left.len();
        let delay = delay.clamp(1, len - 1);
        let read = (self.pos + len - delay) % len;
        let (out_left, out_right) = (self.left[read], self.right[read]);

        // Each bounce passes through a gentle low-pass, like tape wearing out.
        self.damp_left = settle(self.damp_left + self.keep * (out_left - self.damp_left));
        self.damp_right = settle(self.damp_right + self.keep * (out_right - self.damp_right));
        self.left[self.pos] = input + self.damp_right * feedback;
        self.right[self.pos] = self.damp_left * feedback;

        self.pos = (self.pos + 1) % len;
        (out_left, out_right)
    }
}

struct Comb {
    buffer: Vec<f32>,
    pos: usize,
    damped: f32,
}

impl Comb {
    fn new(len: usize) -> Self {
        Comb { buffer: vec![0.0; len.max(1)], pos: 0, damped: 0.0 }
    }

    fn process(&mut self, input: f32, room: f32, damping: f32) -> f32 {
        let out = self.buffer[self.pos];
        self.damped = settle(out * (1.0 - damping) + self.damped * damping);
        self.buffer[self.pos] = input + self.damped * room;
        self.pos = (self.pos + 1) % self.buffer.len();
        out
    }
}

struct Allpass {
    buffer: Vec<f32>,
    pos: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Allpass { buffer: vec![0.0; len.max(1)], pos: 0 }
    }

    fn process(&mut self, input: f32) -> f32 {
        let delayed = self.buffer[self.pos];
        self.buffer[self.pos] = input + delayed * 0.5;
        self.pos = (self.pos + 1) % self.buffer.len();
        delayed - input
    }
}

/// A room reverb in the classic "Freeverb" layout: eight echoing combs per
/// side blur the sound into a tail, then four all-pass stages smooth it.
/// The right side uses slightly longer delays, which makes the tail wide.
pub struct Reverb {
    combs: [Vec<Comb>; 2],
    allpasses: [Vec<Allpass>; 2],
    room: f32,
    damping: f32,
    /// What came in lately, for starting the reverb a little after the sound.
    wait: Vec<f32>,
    wait_pos: usize,
    gap: usize,
}

impl Reverb {
    /// Size of the room unless told otherwise: closer to 1 rings longer.
    const ROOM: f32 = 0.86;
    /// How quickly the high end of the tail dies away.
    const DAMPING: f32 = 0.3;
    /// The longest gap before the reverb starts, in seconds.
    const LONGEST_GAP: f32 = 0.12;
    // Delay lengths in frames at 44.1 kHz, chosen so their echoes never line up.
    const COMBS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
    const ALLPASSES: [usize; 4] = [556, 441, 341, 225];
    const SPREAD: usize = 23;

    pub fn new(sample_rate: f32) -> Self {
        let scale = |frames: usize| (frames as f32 * sample_rate / 44_100.0) as usize;
        let side = |extra: usize| {
            (
                Self::COMBS.iter().map(|n| Comb::new(scale(n + extra))).collect::<Vec<_>>(),
                Self::ALLPASSES.iter().map(|n| Allpass::new(scale(n + extra))).collect::<Vec<_>>(),
            )
        };
        let (combs_left, allpasses_left) = side(0);
        let (combs_right, allpasses_right) = side(Self::SPREAD);
        Reverb {
            combs: [combs_left, combs_right],
            allpasses: [allpasses_left, allpasses_right],
            room: Self::ROOM,
            damping: Self::DAMPING,
            wait: vec![0.0; (sample_rate * Self::LONGEST_GAP) as usize + 2],
            wait_pos: 0,
            gap: 0,
        }
    }

    /// Sets the size of the room, from 0 (small: a short tail) to 1 (huge: a very long one).
    pub fn set_size(&mut self, size: f32) {
        self.room = 0.72 + 0.26 * size.clamp(0.0, 1.0);
    }

    /// How bright the tail is, from 0 (dark) to 1 (bright and metallic).
    pub fn set_tone(&mut self, tone: f32) {
        self.damping = 0.55 - 0.5 * tone.clamp(0.0, 1.0);
    }

    /// The gap before the reverb starts, from 0 (none) to 1 (the longest).
    pub fn set_gap(&mut self, gap: f32) {
        self.gap = ((gap.clamp(0.0, 1.0) * (self.wait.len() - 2) as f32) as usize).min(self.wait.len() - 1);
    }

    /// Feeds one sample in and returns the (left, right) reverb signal.
    pub fn process(&mut self, input: f32) -> (f32, f32) {
        let len = self.wait.len();
        self.wait[self.wait_pos] = input;
        let input = self.wait[(self.wait_pos + len - self.gap) % len];
        self.wait_pos = (self.wait_pos + 1) % len;
        let input = input * 0.03;
        let mut out = [0.0f32; 2];
        for side in 0..2 {
            let mut sum = 0.0;
            for comb in &mut self.combs[side] {
                sum += comb.process(input, self.room, self.damping);
            }
            for allpass in &mut self.allpasses[side] {
                sum = allpass.process(sum);
            }
            out[side] = sum;
        }
        (out[0], out[1])
    }
}

/// A track's own tone and character settings, as numbers ready to use.
/// Everything at zero means "leave the sound alone".
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape {
    /// Bitcrusher, 0 to 1: fewer steps of loudness and of time, for a gritty, old-computer sound.
    pub crush: f32,
    /// Removes lows, 0 to 1 (nothing, up to everything below about 2 kHz).
    pub low_cut: f32,
    /// Removes highs, 0 to 1 (nothing, down to everything above about 200 Hz).
    pub high_cut: f32,
    /// Bass and treble, -1 (12 dB less) to 1 (12 dB more).
    pub bass: f32,
    pub treble: f32,
    /// Compressor, 0 to 1: loud moments are turned down and the whole is turned up, so it sounds fuller and more even.
    pub squash: f32,
    /// Chorus, 0 to 1: a wavering copy that makes one sound seem like several, and spreads it left and right.
    pub chorus: f32,
    /// The middle band (around 1 kHz), -1 (12 dB less) to 1 (12 dB more).
    pub mid: f32,
    /// Flanger, 0 to 1: a very short delayed copy whose delay sweeps, feeding back into itself.
    pub flanger: f32,
    /// Phaser, 0 to 1: the sound mixed with a copy whose timing is smeared by a slowly moving amount.
    pub phaser: f32,
    /// Width, 0 to 1: one side arrives a touch later than the other, so the sound seems wider than the speakers.
    pub width: f32,
}

impl Shape {
    pub fn is_off(&self) -> bool {
        *self == Shape::default()
    }
}

/// Applies a [`Shape`] to one track, a block at a time. It remembers what it
/// needs between blocks (filter memory, the chorus's delayed copy).
pub struct Shaper {
    sample_rate: f32,
    low: [[f32; 2]; 2],
    high: [[f32; 2]; 2],
    bass: [f32; 2],
    treble: [f32; 2],
    /// The compressor's running idea of how loud the track is.
    loudness: f32,
    held: [f32; 2],
    hold_left: f32,
    chorus: [Vec<f32>; 2],
    chorus_pos: usize,
    chorus_phase: f32,
    /// Middle band: a slow and a fast follower per side; the band is what lies between them.
    mid: [[f32; 2]; 2],
    /// Flanger: a short memory of each side, and where its sweep is.
    flanger: [Vec<f32>; 2],
    flanger_pos: usize,
    flanger_phase: f32,
    /// Phaser: four smearing stages per side, what was fed back, and where its sweep is.
    phaser: [[f32; 4]; 2],
    phaser_back: [f32; 2],
    phaser_phase: f32,
    /// Width: a short memory of the right side.
    wide: Vec<f32>,
    wide_pos: usize,
}

impl Shaper {
    pub fn new(sample_rate: f32) -> Self {
        let chorus_len = (sample_rate * 0.04) as usize + 4;
        Shaper {
            sample_rate,
            low: [[0.0; 2]; 2],
            high: [[0.0; 2]; 2],
            bass: [0.0; 2],
            treble: [0.0; 2],
            loudness: 0.0,
            held: [0.0; 2],
            hold_left: 0.0,
            chorus: [vec![0.0; chorus_len], vec![0.0; chorus_len]],
            chorus_pos: 0,
            chorus_phase: 0.0,
            mid: [[0.0; 2]; 2],
            flanger: [vec![0.0; (sample_rate * 0.012) as usize + 4], vec![0.0; (sample_rate * 0.012) as usize + 4]],
            flanger_pos: 0,
            flanger_phase: 0.0,
            phaser: [[0.0; 4]; 2],
            phaser_back: [0.0; 2],
            phaser_phase: 0.0,
            wide: vec![0.0; (sample_rate * 0.02) as usize + 4],
            wide_pos: 0,
        }
    }

    /// How fast a simple filter follows its input, for a turning point at `hz`.
    fn follow(&self, hz: f32) -> f32 {
        1.0 - (-std::f32::consts::TAU * hz / self.sample_rate).exp()
    }

    /// Changes the sound in `left` and `right` in place.
    pub fn process(&mut self, shape: &Shape, left: &mut [f32], right: &mut [f32]) {
        let sr = self.sample_rate;
        // Crush: hold each value for several frames, and round it to a few levels.
        let hold = 1.0 + shape.crush * shape.crush * 40.0;
        let levels = 2f32.powf(16.0 - shape.crush * 13.0);
        let low_k = self.follow(20.0 * 100f32.powf(shape.low_cut));
        let high_k = self.follow(20_000.0 * 0.01f32.powf(shape.high_cut));
        let (bass_k, treble_k) = (self.follow(150.0), self.follow(5000.0));
        let gain = |amount: f32| 10f32.powf(amount.clamp(-1.0, 1.0) * 12.0 / 20.0) - 1.0;
        let (bass_gain, treble_gain) = (gain(shape.bass), gain(shape.treble));
        let (mid_low_k, mid_high_k, mid_gain) = (self.follow(350.0), self.follow(2800.0), gain(shape.mid));
        let flanger_len = self.flanger[0].len();
        let wide_len = self.wide.len();
        let wide_delay = ((0.002 + 0.013 * shape.width) * sr) as usize;
        // Squash: above the threshold, 4 dB in gives 1 dB out; then everything comes up to make it fuller.
        let threshold = -30.0 * shape.squash;
        let makeup = 10f32.powf(-threshold * 0.75 * 0.6 / 20.0);
        let (attack, release) = (self.follow(1.0 / (0.005 * std::f32::consts::TAU)), self.follow(1.0 / (0.12 * std::f32::consts::TAU)));
        let chorus_len = self.chorus[0].len();

        for k in 0..left.len() {
            let mut pair = [left[k], right[k]];

            if shape.crush > 0.0 {
                self.hold_left -= 1.0;
                if self.hold_left <= 0.0 {
                    self.hold_left += hold;
                    self.held = [(pair[0] * levels).round() / levels, (pair[1] * levels).round() / levels];
                }
                pair = self.held;
            }
            for side in 0..2 {
                let mut x = pair[side];
                if shape.low_cut > 0.0 {
                    // Two gentle stages in a row make a firmer cut.
                    for stage in 0..2 {
                        self.low[side][stage] = settle(self.low[side][stage] + low_k * (x - self.low[side][stage]));
                        x -= self.low[side][stage];
                    }
                }
                if shape.bass != 0.0 {
                    self.bass[side] = settle(self.bass[side] + bass_k * (x - self.bass[side]));
                    x += bass_gain * self.bass[side];
                }
                if shape.treble != 0.0 {
                    self.treble[side] = settle(self.treble[side] + treble_k * (x - self.treble[side]));
                    x += treble_gain * (x - self.treble[side]);
                }
                if shape.mid != 0.0 {
                    self.mid[side][0] = settle(self.mid[side][0] + mid_low_k * (x - self.mid[side][0]));
                    self.mid[side][1] = settle(self.mid[side][1] + mid_high_k * (x - self.mid[side][1]));
                    x += mid_gain * (self.mid[side][1] - self.mid[side][0]);
                }
                if shape.high_cut > 0.0 {
                    for stage in 0..2 {
                        self.high[side][stage] = settle(self.high[side][stage] + high_k * (x - self.high[side][stage]));
                        x = self.high[side][stage];
                    }
                }
                pair[side] = x;
            }
            if shape.squash > 0.0 {
                let level = pair[0].abs().max(pair[1].abs());
                let speed = if level > self.loudness { attack } else { release };
                self.loudness = settle(self.loudness + speed * (level - self.loudness));
                let over = 20.0 * self.loudness.max(1.0e-6).log10() - threshold;
                let turn_down = if over > 0.0 { 10f32.powf(-over * 0.75 / 20.0) } else { 1.0 };
                pair = [pair[0] * turn_down * makeup, pair[1] * turn_down * makeup];
            }
            if shape.chorus > 0.0 {
                // A copy delayed by 10 to 22 ms, the delay drifting slowly, differently on each side.
                self.chorus_phase = (self.chorus_phase + 0.6 / sr).fract();
                let mut out = pair;
                for side in 0..2 {
                    let wave = ((self.chorus_phase + side as f32 * 0.25) * std::f32::consts::TAU).sin();
                    let delay = (0.016 + 0.006 * wave) * sr;
                    let at = (self.chorus_pos as f32 + chorus_len as f32 - delay) % chorus_len as f32;
                    let (i, part) = (at as usize, at.fract());
                    let line = &self.chorus[side];
                    let delayed = line[i % chorus_len] * (1.0 - part) + line[(i + 1) % chorus_len] * part;
                    out[side] = pair[side] + delayed * shape.chorus * 0.8;
                }
                self.chorus[0][self.chorus_pos] = pair[0];
                self.chorus[1][self.chorus_pos] = pair[1];
                self.chorus_pos = (self.chorus_pos + 1) % chorus_len;
                pair = out;
            }
            if shape.flanger > 0.0 {
                // A copy 1 to 7 ms late, the delay sweeping slowly, with some of the result fed back in.
                self.flanger_phase = (self.flanger_phase + 0.22 / sr).fract();
                let mut out = pair;
                for side in 0..2 {
                    let wave = ((self.flanger_phase + side as f32 * 0.1) * std::f32::consts::TAU).sin();
                    let delay = (0.004 + 0.003 * wave) * sr;
                    let at = (self.flanger_pos as f32 + flanger_len as f32 - delay) % flanger_len as f32;
                    let (i, part) = (at as usize, at.fract());
                    let line = &self.flanger[side];
                    let delayed = line[i % flanger_len] * (1.0 - part) + line[(i + 1) % flanger_len] * part;
                    out[side] = pair[side] + delayed * shape.flanger * 0.75;
                    self.flanger[side][self.flanger_pos] = settle(pair[side] + delayed * shape.flanger * 0.55);
                }
                self.flanger_pos = (self.flanger_pos + 1) % flanger_len;
                pair = out;
            }
            if shape.phaser > 0.0 {
                self.phaser_phase = (self.phaser_phase + 0.35 / sr).fract();
                for side in 0..2 {
                    // The turning point of the smearing stages sweeps between about 300 Hz and 3 kHz.
                    let wave = 0.5 + 0.5 * ((self.phaser_phase + side as f32 * 0.15) * std::f32::consts::TAU).sin();
                    let hz = 300.0 * 10f32.powf(wave);
                    let t = (std::f32::consts::PI * hz / sr).tan();
                    let a = (t - 1.0) / (t + 1.0);
                    let mut x = pair[side] + self.phaser_back[side] * 0.5 * shape.phaser;
                    for stage in &mut self.phaser[side] {
                        let y = a * x + *stage;
                        *stage = settle(x - a * y);
                        x = y;
                    }
                    self.phaser_back[side] = x;
                    pair[side] = pair[side] * (1.0 - 0.3 * shape.phaser) + x * 0.7 * shape.phaser;
                }
            }
            if shape.width > 0.0 {
                // The right side a few thousandths of a second late: the ear hears that as space.
                let late = self.wide[(self.wide_pos + wide_len - wide_delay) % wide_len];
                self.wide[self.wide_pos] = pair[1];
                self.wide_pos = (self.wide_pos + 1) % wide_len;
                pair[1] = pair[1] * (1.0 - shape.width) + late * shape.width;
            }
            left[k] = pair[0];
            right[k] = pair[1];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 44_100.0;

    #[test]
    fn echo_repeats_bounce_between_sides_and_fade() {
        let mut echo = Echo::new(SR, 1.0);
        let delay = 1000;
        let mut left = Vec::new();
        let mut right = Vec::new();
        for i in 0..delay * 5 {
            let (l, r) = echo.process(if i == 0 { 1.0 } else { 0.0 }, delay, Echo::FEEDBACK);
            left.push(l.abs());
            right.push(r.abs());
        }
        let peak = |side: &[f32], repeat: usize| {
            side[repeat * delay - 5..repeat * delay + 50].iter().cloned().fold(0.0, f32::max)
        };
        assert_eq!(left[..delay - 1].iter().cloned().fold(0.0, f32::max), 0.0, "nothing before the first repeat");
        assert!(peak(&left, 1) > 0.9, "first repeat on the left at full level");
        assert!(peak(&right, 1) < 0.01);
        assert!(peak(&right, 2) > 0.1 && peak(&right, 2) < 0.6, "second repeat on the right, quieter");
        assert!(peak(&left, 2) < 0.01);
        assert!(peak(&left, 3) > 0.02 && peak(&left, 3) < peak(&right, 2));
    }

    #[test]
    fn echo_copes_with_any_delay() {
        let mut echo = Echo::new(SR, 0.01);
        for delay in [0, 1, 100, 1_000_000] {
            for _ in 0..2000 {
                let (l, r) = echo.process(0.5, delay, Echo::FEEDBACK);
                assert!(l.is_finite() && r.is_finite() && l.abs() < 4.0 && r.abs() < 4.0);
            }
        }
    }

    #[test]
    fn reverb_makes_a_wide_tail_that_dies_away() {
        let mut reverb = Reverb::new(SR);
        let mut tail = Vec::new();
        for i in 0..(SR as usize * 4) {
            // A short burst of sound, then silence.
            let input = if i < 2000 { if i % 50 < 25 { 1.0 } else { -1.0 } } else { 0.0 };
            tail.push(reverb.process(input));
        }
        let energy = |range: std::ops::Range<usize>| -> f32 { tail[range].iter().map(|(l, r)| l * l + r * r).sum() };
        let half_second = SR as usize / 2;
        assert!(energy(2000..half_second) > 0.01, "there is a tail after the sound stops");
        assert!(energy(half_second..2 * half_second) < energy(2000..half_second), "it gets quieter");
        assert!(energy(7 * half_second..8 * half_second) < 1.0e-6, "and is gone after a few seconds");
        assert!(tail.iter().any(|(l, r)| (l - r).abs() > 0.001), "left and right differ");
        assert!(tail.iter().all(|(l, r)| l.abs() < 2.0 && r.abs() < 2.0));
    }

    #[test]
    fn silence_in_gives_exact_silence_out() {
        let mut echo = Echo::new(SR, 1.0);
        let mut reverb = Reverb::new(SR);
        echo.process(1.0, 500, Echo::FEEDBACK);
        reverb.process(1.0);
        let mut last = (1.0, 1.0, 1.0, 1.0);
        for _ in 0..(SR as usize * 20) {
            let (el, er) = echo.process(0.0, 500, Echo::FEEDBACK);
            let (rl, rr) = reverb.process(0.0);
            last = (el, er, rl, rr);
        }
        assert_eq!(last, (0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn echo_feedback_and_room_size_set_how_long_things_ring() {
        // More feedback: the third repeat is louder. No feedback: there is only one repeat.
        let third = |feedback: f32| {
            let mut echo = Echo::new(SR, 1.0);
            (0..4000).map(|i| echo.process(if i == 0 { 1.0 } else { 0.0 }, 1000, feedback).0.abs()).skip(2990).fold(0.0, f32::max)
        };
        assert!(third(0.9) > third(0.3) * 4.0);
        assert_eq!(third(0.0), 0.0);

        let tail = |size: f32| {
            let mut reverb = Reverb::new(SR);
            reverb.set_size(size);
            let mut energy = 0.0;
            for i in 0..(SR as usize * 3) {
                let (l, r) = reverb.process(if i < 500 { 1.0 } else { 0.0 });
                if i > SR as usize { energy += l * l + r * r; }
            }
            energy
        };
        assert!(tail(1.0) > tail(0.5) * 5.0 && tail(0.5) > tail(0.0) * 5.0, "{} {} {}", tail(0.0), tail(0.5), tail(1.0));
    }

    /// A second of a tone at `hz` in both channels, run through a fresh shaper.
    fn shaped(shape: Shape, hz: f32, amplitude: f32) -> (Vec<f32>, Vec<f32>) {
        let mut shaper = Shaper::new(SR);
        let mut left: Vec<f32> = (0..SR as usize).map(|i| amplitude * (i as f32 * hz * std::f32::consts::TAU / SR).sin()).collect();
        let mut right = left.clone();
        for (l, r) in left.chunks_mut(256).zip(right.chunks_mut(256)) {
            shaper.process(&shape, l, r);
        }
        (left, right)
    }

    fn level(samples: &[f32]) -> f32 {
        (samples[4410..].iter().map(|s| s * s).sum::<f32>() / (samples.len() - 4410) as f32).sqrt()
    }

    #[test]
    fn tone_controls_cut_and_boost_where_they_should() {
        let plain = |hz| level(&shaped(Shape::default(), hz, 0.5).0);
        let with = |shape: Shape, hz| level(&shaped(shape, hz, 0.5).0);
        assert_eq!(plain(60.0), with(Shape::default(), 60.0), "all at zero changes nothing");

        // Low cut takes out a 60 Hz tone and leaves 5 kHz; high cut does the opposite.
        let low_cut = Shape { low_cut: 0.7, ..Shape::default() };
        assert!(with(low_cut, 60.0) < plain(60.0) * 0.05 && with(low_cut, 5000.0) > plain(5000.0) * 0.8);
        let high_cut = Shape { high_cut: 0.8, ..Shape::default() };
        assert!(with(high_cut, 5000.0) < plain(5000.0) * 0.05 && with(high_cut, 60.0) > plain(60.0) * 0.8);

        // Bass and treble: roughly four times louder or quieter (12 dB) in their own range, little elsewhere.
        let bass_up = with(Shape { bass: 1.0, ..Shape::default() }, 50.0) / plain(50.0);
        let bass_down = with(Shape { bass: -1.0, ..Shape::default() }, 50.0) / plain(50.0);
        assert!((3.0..4.2).contains(&bass_up) && (0.2..0.4).contains(&bass_down), "{bass_up} {bass_down}");
        let bass_on_highs = with(Shape { bass: 1.0, ..Shape::default() }, 8000.0) / plain(8000.0);
        assert!((0.9..1.15).contains(&bass_on_highs), "{bass_on_highs}");
        let treble_up = with(Shape { treble: 1.0, ..Shape::default() }, 12_000.0) / plain(12_000.0);
        let treble_on_lows = with(Shape { treble: 1.0, ..Shape::default() }, 60.0) / plain(60.0);
        assert!((2.5..4.2).contains(&treble_up) && (0.9..1.15).contains(&treble_on_lows), "{treble_up} {treble_on_lows}");
    }

    #[test]
    fn squash_evens_out_loud_and_quiet() {
        // A quiet tone and a loud one differ by 20 times going in; much less coming out.
        let squash = Shape { squash: 1.0, ..Shape::default() };
        let (quiet, loud) = (level(&shaped(squash, 440.0, 0.03).0), level(&shaped(squash, 440.0, 0.6).0));
        assert!(loud / quiet < 8.0, "ratio {}", loud / quiet);
        assert!(quiet > 0.03 * 0.7 * 2.0, "the quiet tone came up: {quiet}");
        assert!(shaped(squash, 440.0, 1.0).0.iter().all(|s| s.is_finite() && s.abs() < 4.0));
    }

    #[test]
    fn chorus_widens_and_crush_roughens() {
        let (left, right) = shaped(Shape { chorus: 1.0, ..Shape::default() }, 440.0, 0.5);
        assert!(left.iter().zip(&right).any(|(l, r)| (l - r).abs() > 0.05), "the two sides differ");
        let (plain, _) = shaped(Shape::default(), 440.0, 0.5);
        assert!(left != plain);

        // Crushing a smooth tone leaves it stepped: fewer different values, bigger jumps.
        let (crushed, _) = shaped(Shape { crush: 1.0, ..Shape::default() }, 220.0, 0.5);
        let distinct = |s: &[f32]| { let mut v: Vec<i32> = s.iter().map(|x| (x * 10_000.0) as i32).collect(); v.sort(); v.dedup(); v.len() };
        assert!(distinct(&crushed) < distinct(&plain) / 20, "{} vs {}", distinct(&crushed), distinct(&plain));
        assert!(level(&crushed) > level(&plain) * 0.5, "still about as loud");

        // Silence in gives silence out for every setting, so tails end cleanly.
        let all = Shape { crush: 0.5, low_cut: 0.5, high_cut: 0.5, bass: 1.0, treble: -1.0, squash: 1.0, chorus: 1.0, ..Shape::default() };
        let mut shaper = Shaper::new(SR);
        let (mut l, mut r) = (vec![0.5f32; 2000], vec![0.5f32; 2000]);
        shaper.process(&all, &mut l, &mut r);
        let (mut l, mut r) = (vec![0.0f32; 88_200], vec![0.0f32; 88_200]);
        shaper.process(&all, &mut l, &mut r);
        assert_eq!((l[88_199], r[88_199]), (0.0, 0.0));
    }

    #[test]
    fn reverb_works_at_other_sample_rates() {
        for rate in [8_000.0, 48_000.0, 192_000.0] {
            let mut reverb = Reverb::new(rate);
            for _ in 0..5000 {
                let (l, r) = reverb.process(1.0);
                assert!(l.is_finite() && r.is_finite());
            }
        }
    }

    #[test]
    fn the_middle_band_phaser_flanger_and_width_each_change_the_sound() {
        let sr = 44_100.0;
        // A mix of a low, a middle and a high tone.
        let tone = |hz: f32, k: usize| (k as f32 * hz * std::f32::consts::TAU / sr).sin() * 0.2;
        let input: Vec<f32> = (0..22_050).map(|k| tone(100.0, k) + tone(1000.0, k) + tone(8000.0, k)).collect();
        let run = |shape: Shape| {
            let (mut l, mut r) = (input.clone(), input.clone());
            let mut shaper = Shaper::new(sr);
            for (l, r) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
                shaper.process(&shape, l, r);
            }
            (l, r)
        };
        let energy = |x: &[f32]| x[4410..].iter().map(|s| s * s).sum::<f32>();
        let plain = energy(&input);

        let more = run(Shape { mid: 1.0, ..Shape::default() });
        let less = run(Shape { mid: -1.0, ..Shape::default() });
        assert!(energy(&more.0) > plain * 2.0 && energy(&less.0) < plain * 0.8, "{} {} {plain}", energy(&more.0), energy(&less.0));

        for (name, shape) in [
            ("phaser", Shape { phaser: 1.0, ..Shape::default() }),
            ("flanger", Shape { flanger: 1.0, ..Shape::default() }),
        ] {
            let (l, r) = run(shape);
            assert!(l.iter().chain(&r).all(|s| s.is_finite() && s.abs() < 4.0), "{name} stays in range");
            let moved: f32 = l.iter().zip(&input).map(|(a, b)| (a - b).abs()).sum::<f32>() / l.len() as f32;
            assert!(moved > 0.02, "{name} changes the sound ({moved})");
        }

        // Width leaves the left alone and makes the right differ from it.
        let (l, r) = run(Shape { width: 1.0, ..Shape::default() });
        assert_eq!(l, input);
        let apart: f32 = l.iter().zip(&r).map(|(a, b)| (a - b).abs()).sum::<f32>() / l.len() as f32;
        assert!(apart > 0.05, "{apart}");

        // After the sound stops, everything settles back to exact silence.
        let mut shaper = Shaper::new(sr);
        let all = Shape { mid: 0.5, phaser: 1.0, flanger: 1.0, width: 1.0, ..Shape::default() };
        let (mut l, mut r) = (input.clone(), input.clone());
        shaper.process(&all, &mut l, &mut r);
        let (mut l, mut r) = (vec![0.0; 88_200], vec![0.0; 88_200]);
        shaper.process(&all, &mut l, &mut r);
        assert!(l[80_000..].iter().chain(&r[80_000..]).all(|s| *s == 0.0));
    }
}

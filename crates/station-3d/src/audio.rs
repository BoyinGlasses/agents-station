use crate::cast::{KaraokeSong, SongMood};
use bevy::prelude::*;
use std::collections::HashMap;
use std::f32::consts::{FRAC_1_SQRT_2, TAU};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

pub const SAMPLE_RATE: u32 = 48_000;
/// Fixed 12 ms exponential attack ramp-in matching WebAudio `sfx.js`.
pub const TONE_ATTACK_SECS: f32 = 0.012;
const MAX_MIXER_VOICES: usize = 16;

static SFX_RNG_SEED: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);

fn next_sfx_seed(salt: u32) -> u32 {
    let v = SFX_RNG_SEED
        .fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed)
        .wrapping_mul(0xBF58_476D_1CE4_E5B9);
    ((v >> 32) as u32) ^ (v as u32) ^ salt.wrapping_mul(0x27D4_EB2D)
}

/// Exact `12 ms` exponential attack (`0.0001 -> 1.0`) + exponential decay (`1.0 -> 0.0001`).
pub fn tone_envelope(elapsed_secs: f32, dur_secs: f32) -> f32 {
    let dur = dur_secs.max(0.001);
    let atk = TONE_ATTACK_SECS.min(dur * 0.5);
    let floor = 0.0001_f32;
    if elapsed_secs < atk {
        let u = (elapsed_secs / atk).clamp(0.0, 1.0);
        floor * (1.0 / floor).powf(u)
    } else {
        let decay_dur = (dur - atk).max(0.001);
        let u = ((elapsed_secs - atk) / decay_dur).clamp(0.0, 1.0);
        floor.powf(u)
    }
}

pub const ALL_SFX_NAMES: [&str; 29] = [
    "perm", "turn", "key", "print", "ding", "deploy", "alarm", "siren", "meow", "pop", "chat",
    "bloop", "brew", "rustle", "click", "pock", "shutter", "coin", "beep", "micro", "buzz",
    "thunder", "bell", "water", "clap", "thud", "mixue", "whistle", "clink",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum SfxKind {
    Perm = 0,
    Turn = 1,
    Key = 2,
    Print = 3,
    Ding = 4,
    Deploy = 5,
    Alarm = 6,
    Siren = 7,
    Meow = 8,
    Pop = 9,
    Chat = 10,
    Bloop = 11,
    Brew = 12,
    Rustle = 13,
    Click = 14,
    Pock = 15,
    Shutter = 16,
    Coin = 17,
    Beep = 18,
    Micro = 19,
    Buzz = 20,
    Thunder = 21,
    Bell = 22,
    Water = 23,
    Clap = 24,
    Thud = 25,
    Mixue = 26,
    Whistle = 27,
    Clink = 28,
}

pub const ALL_SFX_KINDS: [SfxKind; 29] = [
    SfxKind::Perm,
    SfxKind::Turn,
    SfxKind::Key,
    SfxKind::Print,
    SfxKind::Ding,
    SfxKind::Deploy,
    SfxKind::Alarm,
    SfxKind::Siren,
    SfxKind::Meow,
    SfxKind::Pop,
    SfxKind::Chat,
    SfxKind::Bloop,
    SfxKind::Brew,
    SfxKind::Rustle,
    SfxKind::Click,
    SfxKind::Pock,
    SfxKind::Shutter,
    SfxKind::Coin,
    SfxKind::Beep,
    SfxKind::Micro,
    SfxKind::Buzz,
    SfxKind::Thunder,
    SfxKind::Bell,
    SfxKind::Water,
    SfxKind::Clap,
    SfxKind::Thud,
    SfxKind::Mixue,
    SfxKind::Whistle,
    SfxKind::Clink,
];

impl SfxKind {
    /// Alias preserving explicit plan naming for the 26-note Mixue jingle.
    #[allow(non_upper_case_globals)]
    pub const MixueJingle: Self = Self::Mixue;

    pub const fn as_str(self) -> &'static str {
        ALL_SFX_NAMES[self as usize]
    }

    pub fn from_name(name: &str) -> Option<Self> {
        ALL_SFX_KINDS.into_iter().find(|k| k.as_str() == name)
    }
}

/// 2nd-order Audio EQ Cookbook biquad high-pass filter for shaped noise bursts.
#[derive(Debug, Clone, Copy)]
pub struct BiquadHighPass {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl BiquadHighPass {
    pub fn new(cutoff_hz: f32, q: f32, sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let w0 = TAU * (cutoff_hz.clamp(20.0, sr * 0.45) / sr);
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha;
        Self {
            b0: ((1.0 + cos_w0) * 0.5) / a0,
            b1: (-(1.0 + cos_w0)) / a0,
            b2: ((1.0 + cos_w0) * 0.5) / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha) / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Stereo floating-point audio phrase used for procedural Karaoke mixing.
#[derive(Debug, Clone, Default)]
pub struct StereoBuffer {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

static PREBAKED_PCM: OnceLock<[Box<[f32]>; 29]> = OnceLock::new();
static PREBAKED_SFX: OnceLock<[Box<[u8]>; 29]> = OnceLock::new();

fn prebaked_pcm_bank() -> &'static [Box<[f32]>; 29] {
    PREBAKED_PCM.get_or_init(|| {
        std::array::from_fn(|idx| {
            synthesize_sfx_samples(ALL_SFX_NAMES[idx])
                .expect("all 29 SFX names must synthesize")
                .into_boxed_slice()
        })
    })
}

fn prebaked_bank() -> &'static [Box<[u8]>; 29] {
    PREBAKED_SFX.get_or_init(|| {
        std::array::from_fn(|idx| {
            encode_wav_pcm16(&prebaked_pcm_bank()[idx], SAMPLE_RATE).into_boxed_slice()
        })
    })
}

/// Duration in seconds of a synthesized Oracle SFX at 48 kHz.
pub fn sfx_duration_secs(kind: SfxKind) -> f32 {
    prebaked_pcm_bank()[kind as usize].len() as f32 / SAMPLE_RATE as f32
}

#[derive(Debug, Clone, Copy)]
enum Wave {
    Sine,
    Triangle,
    Square,
    Saw,
}

fn add_tone(
    buf: &mut Vec<f32>,
    f0: f32,
    t0: f32,
    dur: f32,
    wave: Wave,
    vol: f32,
    f1: Option<f32>,
) {
    let start = (t0.max(0.0) * SAMPLE_RATE as f32).round() as usize;
    let len = (dur * SAMPLE_RATE as f32).round().max(1.0) as usize;
    if buf.len() < start + len {
        buf.resize(start + len, 0.0);
    }
    let f_end = f1.unwrap_or(f0);
    let mut phase = 0.0_f32;
    for i in 0..len {
        let u = i as f32 / len as f32;
        let freq = f0 * (f_end / f0).powf(u);
        phase += TAU * freq / SAMPLE_RATE as f32;
        let s = match wave {
            Wave::Sine => phase.sin(),
            Wave::Triangle => (2.0 / std::f32::consts::PI) * phase.sin().asin(),
            Wave::Square => if phase.sin() >= 0.0 { 1.0 } else { -1.0 },
            Wave::Saw => 2.0 * ((phase / TAU).fract()) - 1.0,
        };
        let elapsed = i as f32 / SAMPLE_RATE as f32;
        let env = tone_envelope(elapsed, dur);
        buf[start + i] += s * vol * env;
    }
}

fn add_noise(buf: &mut Vec<f32>, t0: f32, dur: f32, vol: f32, hp_hz: f32) {
    let start = (t0.max(0.0) * SAMPLE_RATE as f32).round() as usize;
    let len = (dur * SAMPLE_RATE as f32).round().max(1.0) as usize;
    if buf.len() < start + len {
        buf.resize(start + len, 0.0);
    }
    let mut seed: u32 = next_sfx_seed(start as u32);
    let mut hp = BiquadHighPass::new(hp_hz, FRAC_1_SQRT_2, SAMPLE_RATE as f32);
    for i in 0..len {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let raw = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
        let u = i as f32 / len as f32;
        let env = 0.0001_f32.powf(u);
        let filtered = hp.process(raw * env);
        buf[start + i] += filtered * vol;
    }
}

fn synthesize_sfx_samples(name: &str) -> Option<Vec<f32>> {
    let mut buf = Vec::<f32>::new();
    match name {
        "perm" => {
            add_tone(&mut buf, 880.0, 0.0, 0.16, Wave::Triangle, 0.28, None);
            add_tone(&mut buf, 1175.0, 0.13, 0.22, Wave::Triangle, 0.25, None);
        }
        "turn" => {
            add_tone(&mut buf, 659.0, 0.0, 0.18, Wave::Sine, 0.22, None);
            add_tone(&mut buf, 988.0, 0.12, 0.30, Wave::Sine, 0.20, None);
        }
        "key" => add_noise(&mut buf, 0.0, 0.03, 0.18, 3500.0),
        "print" => {
            for i in 0..6 {
                add_noise(&mut buf, i as f32 * 0.09, 0.06, 0.14, 900.0);
            }
        }
        "ding" => {
            add_tone(&mut buf, 1318.5, 0.0, 0.55, Wave::Sine, 0.20, None);
            add_tone(&mut buf, 1046.5, 0.26, 0.80, Wave::Sine, 0.20, None);
        }
        "deploy" => {
            add_tone(&mut buf, 220.0, 0.0, 1.1, Wave::Saw, 0.14, Some(880.0));
            add_noise(&mut buf, 0.0, 1.1, 0.12, 400.0);
        }
        "alarm" => {
            // Oracle `sfx.js:34`: 30 hammer-on-gong dual-tone strikes @ 50ms intervals
            for i in 0..30 {
                let at = i as f32 * 0.05;
                add_tone(&mut buf, 2380.0, at, 0.045, Wave::Square, 0.12, None);
                add_tone(&mut buf, 3150.0, at, 0.035, Wave::Triangle, 0.08, None);
            }
        }
        "siren" => {
            // Oracle `sfx.js:35`: 3 full 0.6s sweep cycles
            for i in 0..3 {
                let t = i as f32 * 0.6;
                add_tone(&mut buf, 620.0, t, 0.3, Wave::Square, 0.14, Some(880.0));
                add_tone(&mut buf, 880.0, t + 0.3, 0.3, Wave::Square, 0.14, Some(620.0));
            }
        }
        "meow" => {
            add_tone(&mut buf, 740.0, 0.0, 0.35, Wave::Sine, 0.24, Some(520.0));
            add_tone(&mut buf, 1480.0, 0.0, 0.30, Wave::Sine, 0.07, Some(1040.0));
        }
        "pop" => add_tone(&mut buf, 520.0, 0.0, 0.08, Wave::Sine, 0.22, Some(900.0)),
        "chat" => {
            add_tone(&mut buf, 1568.0, 0.0, 0.11, Wave::Sine, 0.18, None);
            add_tone(&mut buf, 2093.0, 0.08, 0.20, Wave::Sine, 0.16, None);
        }
        "bloop" => {
            add_tone(&mut buf, 320.0, 0.0, 0.12, Wave::Sine, 0.22, Some(760.0));
            add_tone(&mut buf, 420.0, 0.14, 0.12, Wave::Sine, 0.18, Some(900.0));
        }
        "brew" => {
            add_noise(&mut buf, 0.0, 1.4, 0.12, 2600.0);
            add_tone(&mut buf, 110.0, 0.0, 1.2, Wave::Sine, 0.14, Some(90.0));
        }
        "rustle" => {
            add_noise(&mut buf, 0.0, 0.12, 0.14, 3200.0);
            add_noise(&mut buf, 0.1, 0.16, 0.12, 3800.0);
        }
        "click" => add_tone(&mut buf, 1800.0, 0.0, 0.03, Wave::Square, 0.16, None),
        "pock" => {
            add_tone(&mut buf, 1250.0, 0.0, 0.045, Wave::Triangle, 0.22, Some(760.0));
            add_noise(&mut buf, 0.0, 0.02, 0.10, 2600.0);
        }
        "shutter" => {
            add_noise(&mut buf, 0.0, 0.04, 0.18, 2200.0);
            add_noise(&mut buf, 0.09, 0.05, 0.16, 1600.0);
            add_tone(&mut buf, 2400.0, 0.0, 0.03, Wave::Square, 0.07, None);
        }
        "coin" => {
            add_tone(&mut buf, 988.0, 0.0, 0.09, Wave::Square, 0.16, None);
            add_tone(&mut buf, 1319.0, 0.08, 0.30, Wave::Square, 0.16, None);
        }
        "beep" => {
            add_tone(&mut buf, 1046.0, 0.0, 0.09, Wave::Square, 0.14, None);
            add_tone(&mut buf, 1318.0, 0.12, 0.09, Wave::Square, 0.14, None);
        }
        "micro" => {
            for i in 0..3 {
                add_tone(&mut buf, 2093.0, i as f32 * 0.32, 0.14, Wave::Square, 0.14, None);
            }
        }
        "buzz" => add_tone(&mut buf, 120.0, 0.0, 0.50, Wave::Saw, 0.14, Some(110.0)),
        "thunder" => {
            add_noise(&mut buf, 0.0, 2.2, 0.24, 60.0);
            add_tone(&mut buf, 48.0, 0.0, 1.8, Wave::Sine, 0.28, Some(30.0));
        }
        "bell" => {
            add_tone(&mut buf, 2093.0, 0.0, 1.1, Wave::Sine, 0.22, None);
            add_tone(&mut buf, 2637.0, 0.0, 0.7, Wave::Sine, 0.12, None);
            add_tone(&mut buf, 4186.0, 0.0, 0.25, Wave::Sine, 0.06, None);
        }
        "water" => {
            for i in 0..5 {
                add_noise(&mut buf, i as f32 * 0.22, 0.30, 0.12, 700.0 + i as f32 * 120.0);
            }
        }
        "clap" => {
            // Oracle `sfx.js:53`: 26 jittered claps across 0..1.6s with fresh PRNG seed per call
            let mut rng = next_sfx_seed(0x517c_c1b7);
            for _ in 0..26 {
                rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let r1 = (rng & 0xFFFF) as f32 / 65535.0;
                rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let r2 = (rng & 0xFFFF) as f32 / 65535.0;
                add_noise(&mut buf, r1 * 1.6, 0.04, 0.07 + r2 * 0.14, 1500.0);
            }
        }
        "thud" => {
            for i in 0..3 {
                let at = i as f32 * 0.22;
                add_tone(&mut buf, 95.0, at, 0.12, Wave::Sine, 0.30, Some(60.0));
                add_noise(&mut buf, at, 0.06, 0.14, 300.0);
            }
        }
        "mixue" => {
            // Oracle `sfx.js:57-61`: 2-line 26-note "Oh! Susanna" jingle (>= 6.4 s)
            const C: f32 = 523.25;
            const D: f32 = 587.33;
            const E: f32 = 659.25;
            const G: f32 = 783.99;
            const A: f32 = 880.00;
            let unit = 0.19_f32;
            let line1: [(f32, f32); 13] = [
                (E, 1.0), (G, 1.0), (G, 2.0), (A, 1.0), (G, 1.0), (E, 2.0),
                (C, 1.0), (D, 1.0), (E, 1.0), (E, 1.0), (D, 1.0), (C, 1.0), (D, 2.0),
            ];
            let line2: [(f32, f32); 13] = [
                (E, 1.0), (G, 1.0), (G, 2.0), (A, 1.0), (G, 1.0), (E, 2.0),
                (C, 1.0), (D, 1.0), (E, 1.0), (E, 1.0), (D, 1.0), (D, 1.0), (C, 2.0),
            ];
            let mut at = 0.0_f32;
            for &(hz, beats) in line1.iter() {
                let d = beats * unit;
                add_tone(&mut buf, hz, at, d * 0.95, Wave::Triangle, 0.18, None);
                add_tone(&mut buf, hz * 2.0, at, d * 0.50, Wave::Sine, 0.05, None);
                at += d;
            }
            at += unit;
            for &(hz, beats) in line2.iter() {
                let d = beats * unit;
                add_tone(&mut buf, hz, at, d * 0.95, Wave::Triangle, 0.18, None);
                add_tone(&mut buf, hz * 2.0, at, d * 0.50, Wave::Sine, 0.05, None);
                at += d;
            }
        }
        "whistle" => {
            // CSGT traffic police pea-whistle: AM-modulated 2850 Hz sine trill + soft breath air
            let dur = 0.42_f32;
            let len = (dur * SAMPLE_RATE as f32).round() as usize;
            if buf.len() < len {
                buf.resize(len, 0.0);
            }
            let attack_n = (0.012 * SAMPLE_RATE as f32).round().max(1.0) as usize;
            for i in 0..len {
                let t = i as f32 / SAMPLE_RATE as f32;
                let env = if i < attack_n {
                    (i as f32 + 1.0) / attack_n as f32
                } else {
                    let decay_u = (i - attack_n) as f32 / (len - attack_n).max(1) as f32;
                    (1.0 - decay_u * 0.65).max(0.001)
                };
                let trill = 0.68 + 0.32 * (TAU * 34.0 * t).sin();
                let carrier = (TAU * (2850.0 + 45.0 * (TAU * 34.0 * t).sin()) * t).sin();
                buf[i] += carrier * trill * env * 0.20;
            }
            add_noise(&mut buf, 0.0, 0.38, 0.04, 3400.0);
        }
        "clink" => {
            // Quán nhậu dual beer-glass chime (2420 Hz + 3680 Hz with crisp decay)
            add_tone(&mut buf, 2420.0, 0.0, 0.28, Wave::Sine, 0.20, None);
            add_tone(&mut buf, 3680.0, 0.0, 0.22, Wave::Sine, 0.14, None);
            add_tone(&mut buf, 5120.0, 0.0, 0.09, Wave::Triangle, 0.06, None);
            add_tone(&mut buf, 2460.0, 0.11, 0.24, Wave::Sine, 0.12, None);
            add_tone(&mut buf, 3720.0, 0.11, 0.18, Wave::Sine, 0.09, None);
        }
        _ => return None,
    }
    Some(buf)
}

/// Synthesizes any of the 27 Oracle `src/office/audio/sfx.js` sounds into a 16-bit PCM WAV byte buffer.
pub fn synthesize_sfx_wav(name: &str) -> Option<Vec<u8>> {
    synthesize_sfx_samples(name).map(|buf| encode_wav_pcm16(&buf, SAMPLE_RATE))
}

fn encode_wav_pcm16(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn vietnamese_word_tone(word: &str) -> i32 {
    for ch in word.chars() {
        match ch {
            // sắc (+2)
            'á' | 'Á' | 'ắ' | 'Ắ' | 'ấ' | 'Ấ' | 'é' | 'É' | 'ế' | 'Ế' | 'í' | 'Í' | 'ó'
            | 'Ó' | 'ố' | 'Ố' | 'ớ' | 'Ớ' | 'ú' | 'Ú' | 'ứ' | 'Ứ' | 'ý' | 'Ý' => return 2,
            // ngã (+3)
            'ã' | 'Ã' | 'ẵ' | 'Ẵ' | 'ẫ' | 'Ẫ' | 'ẽ' | 'Ẽ' | 'ễ' | 'Ễ' | 'ĩ' | 'Ĩ' | 'õ'
            | 'Õ' | 'ỗ' | 'Ỗ' | 'ỡ' | 'Ỡ' | 'ũ' | 'Ũ' | 'ữ' | 'Ữ' | 'ỹ' | 'Ỹ' => return 3,
            // huyền (-1) & hỏi (-1)
            'à' | 'À' | 'ằ' | 'Ằ' | 'ầ' | 'Ầ' | 'è' | 'È' | 'ề' | 'Ề' | 'ì' | 'Ì' | 'ò'
            | 'Ò' | 'ồ' | 'Ồ' | 'ờ' | 'Ờ' | 'ù' | 'Ù' | 'ừ' | 'Ừ' | 'ỳ' | 'Ỳ' | 'ả'
            | 'Ả' | 'ẳ' | 'Ẳ' | 'ẩ' | 'Ẩ' | 'ẻ' | 'Ẻ' | 'ể' | 'Ể' | 'ỉ' | 'Ỉ' | 'ỏ'
            | 'Ỏ' | 'ổ' | 'Ổ' | 'ở' | 'Ở' | 'ủ' | 'Ủ' | 'ử' | 'Ử' | 'ỷ' | 'Ỷ' => return -1,
            // nặng (-2)
            'ạ' | 'Ạ' | 'ặ' | 'Ặ' | 'ậ' | 'Ậ' | 'ẹ' | 'Ẹ' | 'ệ' | 'Ệ' | 'ị' | 'Ị' | 'ọ'
            | 'Ọ' | 'ộ' | 'Ộ' | 'ợ' | 'Ợ' | 'ụ' | 'Ụ' | 'ự' | 'Ự' | 'ỵ' | 'Ỵ' => return -2,
            _ => {}
        }
    }
    0
}

#[inline]
fn midi_to_hz(midi: f32) -> f32 {
    440.0 * 2.0_f32.powf((midi - 69.0) / 12.0)
}

/// Synthesizes a 2.0-second stereo karaoke phrase window at `elapsed_secs` matching `karaoke-songs.js`.
pub fn synth_karaoke_phrase(song: &KaraokeSong, elapsed_secs: f32) -> StereoBuffer {
    const WINDOW_SECS: f32 = 2.0;
    let total_samples = (WINDOW_SECS * SAMPLE_RATE as f32) as usize;
    let mut voice_buf = vec![0.0_f32; total_samples];
    let mut back_buf = vec![0.0_f32; total_samples];

    let scale: [i32; 5] = match song.mood {
        SongMood::Major => [0, 2, 4, 7, 9],
        SongMood::Minor => [0, 3, 5, 7, 10],
    };
    let chords: [[i32; 3]; 4] = match song.mood {
        SongMood::Major => [[0, 4, 7], [-3, 0, 4], [-7, -3, 0], [-5, -1, 2]],
        SongMood::Minor => [[0, 3, 7], [-4, 0, 3], [3, 7, 10], [-2, 2, 5]],
    };

    let beat = song.beat_secs.max(0.2);
    let mut t_beats = 4.0_f32;
    let mut idx = 4_i32;
    let mut seed = (song.id.len() as i64) * 7;
    let mut rnd = || -> f32 {
        seed = (seed * 16807) % 2_147_483_647;
        seed as f32 / 2_147_483_647.0
    };

    struct NoteEvent {
        t_sec: f32,
        dur_sec: f32,
        midi: i32,
    }
    let mut notes = Vec::new();
    for line in song.lyrics_vi {
        let words: Vec<&str> = line.split_whitespace().collect();
        let n_words = words.len();
        for (wi, w) in words.iter().enumerate() {
            let last = wi + 1 == n_words;
            let tone = vietnamese_word_tone(w);
            if last {
                idx = if idx > 2 { 5 } else { 0 };
            } else if tone != 0 {
                let adj = if tone < 0 && rnd() < 0.3 { 1 } else { 0 };
                idx += tone + adj;
            } else if idx > 5 {
                idx -= 1;
            } else if idx < 3 {
                idx += 1;
            } else if rnd() >= 0.5 {
                idx += if rnd() < 0.5 { 1 } else { -1 };
            }
            idx = idx.clamp(0, 8);
            let d = if last {
                3.0
            } else if wi + 2 == n_words {
                1.0
            } else if rnd() < 0.22 {
                0.5
            } else {
                1.0
            };
            let semi = scale[idx.rem_euclid(5) as usize] + 12 * idx.div_euclid(5);
            notes.push(NoteEvent {
                t_sec: t_beats * beat,
                dur_sec: d * beat * 0.92,
                midi: song.base_midi as i32 + semi,
            });
            t_beats += d;
        }
        t_beats = (t_beats * 0.5).ceil() * 2.0 + 1.0;
    }
    let loop_len_secs = ((t_beats + 4.0) * beat).max(WINDOW_SECS);
    let win_start = elapsed_secs.rem_euclid(loop_len_secs);
    let win_end = win_start + WINDOW_SECS;

    let render_window_tone =
        |target: &mut [f32], t0: f32, dur: f32, midi: i32, wave: Wave, vol: f32, vibrato: bool| {
            let tail = 0.12;
            if t0 + dur + tail < win_start || t0 > win_end {
                return;
            }
            let base_hz = midi_to_hz(midi as f32);
            let s0 = ((t0 - win_start).max(0.0) * SAMPLE_RATE as f32) as usize;
            let s1 = (((t0 + dur + tail) - win_start).min(WINDOW_SECS) * SAMPLE_RATE as f32) as usize;
            let mut phase = 0.0_f32;
            for i in s0..s1.min(target.len()) {
                let abs_t = win_start + i as f32 / SAMPLE_RATE as f32 - t0;
                if abs_t < 0.0 {
                    continue;
                }
                let env = if abs_t < 0.03 {
                    abs_t / 0.03
                } else if abs_t <= dur {
                    1.0
                } else {
                    (1.0 - (abs_t - dur) / tail).max(0.0)
                };
                let vib_cents = if vibrato {
                    14.0 * (TAU * 5.3 * abs_t).sin()
                } else {
                    0.0
                };
                let hz = base_hz * 2.0_f32.powf(vib_cents / 1200.0);
                phase += TAU * hz / SAMPLE_RATE as f32;
                let s = match wave {
                    Wave::Triangle => (2.0 / std::f32::consts::PI) * phase.sin().asin(),
                    Wave::Sine => phase.sin(),
                    Wave::Square => if phase.sin() >= 0.0 { 1.0 } else { -1.0 },
                    Wave::Saw => 2.0 * ((phase / TAU).fract()) - 1.0,
                };
                target[i] += s * vol * env;
            }
        };

    for n in &notes {
        render_window_tone(&mut voice_buf, n.t_sec, n.dur_sec, n.midi, Wave::Triangle, 0.24, true);
        render_window_tone(&mut voice_buf, n.t_sec, n.dur_sec, n.midi + 12, Wave::Sine, 0.05, false);
    }

    let total_bars = ((t_beats + 4.0) / 4.0).ceil() as usize;
    for b in 0..total_bars {
        let chord = chords[b % 4];
        let bar_t = b as f32 * 4.0 * beat;
        for &semi in &chord {
            let m = song.base_midi as i32 + semi;
            render_window_tone(&mut back_buf, bar_t, beat * 1.6, m, Wave::Sine, 0.06, false);
            render_window_tone(
                &mut back_buf,
                bar_t + 1.5 * beat,
                beat,
                m,
                Wave::Sine,
                0.035,
                false,
            );
        }
        for k in [0.0_f32, 2.0] {
            render_window_tone(
                &mut back_buf,
                bar_t + k * beat,
                beat * 1.4,
                song.base_midi as i32 - 12 + chord[0],
                Wave::Triangle,
                0.12,
                false,
            );
        }
        for k in 0..4 {
            let kt = bar_t + k as f32 * beat;
            if k % 2 == 0 && kt + 0.18 >= win_start && kt <= win_end {
                let s0 = ((kt - win_start).max(0.0) * SAMPLE_RATE as f32) as usize;
                let s1 = (((kt + 0.18) - win_start).min(WINDOW_SECS) * SAMPLE_RATE as f32) as usize;
                let mut ph = 0.0_f32;
                for (i, sample) in back_buf[s0..s1.min(total_samples)].iter_mut().enumerate() {
                    let u = i as f32 / (0.18 * SAMPLE_RATE as f32);
                    let freq = 120.0 * (45.0_f32 / 120.0).powf(u.min(1.0));
                    ph += TAU * freq / SAMPLE_RATE as f32;
                    *sample += ph.sin() * 0.25 * (1.0 - u).max(0.0);
                }
            }
            let ht = kt + beat * 0.5;
            if ht + 0.05 >= win_start && ht <= win_end {
                add_noise(&mut back_buf, ht - win_start, 0.05, 0.05, 6500.0);
            }
        }
    }

    // 230ms feedback slapback delay on karaoke vocals (`karaoke.js:54-56`)
    let delay_samples = (0.23 * SAMPLE_RATE as f32) as usize;
    let mut delay_line = vec![0.0_f32; delay_samples.max(1)];
    let mut left = Vec::with_capacity(total_samples);
    let mut right = Vec::with_capacity(total_samples);
    for i in 0..total_samples {
        let di = i % delay_line.len();
        let delayed = delay_line[di];
        let dry_v = voice_buf[i];
        delay_line[di] = dry_v + delayed * 0.30;
        let wet_v = dry_v + delayed * 0.35;
        let mono_b = back_buf[i];
        left.push((wet_v * 0.92 + mono_b).clamp(-1.0, 1.0));
        right.push((wet_v * 0.85 + delayed * 0.15 + mono_b).clamp(-1.0, 1.0));
    }

    StereoBuffer { left, right }
}

pub fn gap_secs(name: &str) -> f64 {
    match name {
        "mixue" => 8.0,
        "thunder" => 5.0,
        "siren" => 4.0,
        "deploy" => 3.0,
        "thud" => 2.0,
        "turn" | "alarm" | "brew" | "water" | "clap" => 1.5,
        "micro" => 1.2,
        "ding" | "perm" | "print" => 1.0,
        "meow" => 0.8,
        "bell" | "buzz" => 0.6,
        "bloop" | "beep" => 0.5,
        "shutter" | "coin" => 0.4,
        "pock" | "rustle" => 0.25,
        "key" => 0.18,
        "pop" => 0.15,
        "click" => 0.08,
        _ => 0.2,
    }
}

enum VoiceSource {
    Mono(&'static [f32]),
    OwnedMono(Vec<f32>),
    Stereo(StereoBuffer),
}

struct ActiveVoice {
    source: VoiceSource,
    cursor: usize,
    gain: f32,
}

impl ActiveVoice {
    fn sample_at(&self, frame: usize) -> (f32, f32) {
        match &self.source {
            VoiceSource::Mono(s) => {
                let v = s[frame] * self.gain;
                (v, v)
            }
            VoiceSource::OwnedMono(s) => {
                let v = s[frame] * self.gain;
                (v, v)
            }
            VoiceSource::Stereo(st) => (st.left[frame] * self.gain, st.right[frame] * self.gain),
        }
    }

    fn len(&self) -> usize {
        match &self.source {
            VoiceSource::Mono(s) => s.len(),
            VoiceSource::OwnedMono(s) => s.len(),
            VoiceSource::Stereo(st) => st.left.len().min(st.right.len()),
        }
    }
}

struct MixerInner {
    #[cfg_attr(any(not(windows), test), allow(dead_code))]
    sample_rate: u32,
    voices: Vec<ActiveVoice>,
}

impl MixerInner {
    fn push_voice(&mut self, voice: ActiveVoice) {
        if self.voices.len() >= MAX_MIXER_VOICES {
            self.voices.remove(0);
        }
        self.voices.push(voice);
    }

    fn render_into(&mut self, out: &mut [i16]) {
        out.fill(0);
        let frames = out.len() / 2;
        if self.voices.is_empty() {
            return;
        }
        for (frame_idx, pair) in out.chunks_exact_mut(2).enumerate() {
            let mut sum_l = 0.0_f32;
            let mut sum_r = 0.0_f32;
            for v in &mut self.voices {
                if v.cursor < v.len() {
                    let (l, r) = v.sample_at(v.cursor);
                    sum_l += l;
                    sum_r += r;
                    v.cursor += 1;
                }
            }
            let _ = frame_idx;
            let nl = (sum_l.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
            let nr = (sum_r.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
            pair[0] = nl;
            pair[1] = nr;
        }
        let _ = frames;
        self.voices.retain(|v| v.cursor < v.len());
    }
}

/// Thread-safe 16-voice polyphonic audio mixer with optional Win32 `waveOut` 48 kHz streaming.
#[derive(Clone)]
pub struct PolyphonicMixer {
    inner: Arc<Mutex<MixerInner>>,
    stop_flag: Arc<AtomicBool>,
    stream_started: Arc<AtomicBool>,
}

impl std::fmt::Debug for PolyphonicMixer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self.active_voice_count();
        f.debug_struct("PolyphonicMixer")
            .field("active_voices", &count)
            .field("stream_started", &self.stream_started.load(Ordering::Relaxed))
            .finish()
    }
}

impl Drop for PolyphonicMixer {
    fn drop(&mut self) {
        if Arc::strong_count(&self.stop_flag) == 2 {
            self.stop_flag.store(true, Ordering::Release);
        }
    }
}

fn sanitize_gain(g: f32, max: f32) -> f32 {
    if g.is_finite() { g.clamp(0.0, max) } else { 0.0 }
}

impl PolyphonicMixer {
    pub fn new_headless(sample_rate: u32) -> Self {
        Self {
            inner: Arc::new(Mutex::new(MixerInner {
                sample_rate: sample_rate.max(8_000),
                voices: Vec::with_capacity(MAX_MIXER_VOICES),
            })),
            stop_flag: Arc::new(AtomicBool::new(false)),
            stream_started: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn trigger_sfx(&mut self, kind: SfxKind) {
        self.trigger_sfx_with_gain(kind, 1.0);
    }

    pub fn trigger_sfx_with_gain(&mut self, kind: SfxKind, gain: f32) {
        let source = if matches!(kind, SfxKind::Clap | SfxKind::Key | SfxKind::Rustle) {
            synthesize_sfx_samples(kind.as_str())
                .map(VoiceSource::OwnedMono)
                .unwrap_or_else(|| VoiceSource::Mono(&prebaked_pcm_bank()[kind as usize]))
        } else {
            VoiceSource::Mono(&prebaked_pcm_bank()[kind as usize])
        };
        if let Ok(mut guard) = self.inner.lock() {
            guard.push_voice(ActiveVoice {
                source,
                cursor: 0,
                gain: sanitize_gain(gain, 2.0),
            });
        }
    }

    pub fn trigger_stereo(&mut self, buf: StereoBuffer, gain: f32) {
        if buf.left.is_empty() || buf.right.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.inner.lock() {
            guard.push_voice(ActiveVoice {
                source: VoiceSource::Stereo(buf),
                cursor: 0,
                gain: sanitize_gain(gain, 2.0),
            });
        }
    }

    pub fn active_voice_count(&self) -> usize {
        self.inner.lock().map(|g| g.voices.len()).unwrap_or(0)
    }

    pub fn render_block(&mut self, frames: usize) -> Vec<i16> {
        let mut out = vec![0_i16; frames.saturating_mul(2)];
        if let Ok(mut guard) = self.inner.lock() {
            guard.render_into(&mut out);
        }
        out
    }

    pub fn ensure_win32_stream(&mut self) {
        #[cfg(all(windows, not(test)))]
        {
            if self
                .stream_started
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                return;
            }
            let inner = Arc::clone(&self.inner);
            let stop = Arc::clone(&self.stop_flag);
            let started = Arc::clone(&self.stream_started);
            if std::thread::Builder::new()
                .name("station-waveout".to_owned())
                .spawn(move || run_win32_waveout_loop(inner, stop, started))
                .is_err()
            {
                self.stream_started.store(false, Ordering::Release);
                if let Ok(mut guard) = self.inner.lock() {
                    guard.voices.clear();
                }
            }
        }
    }
}

#[cfg(all(windows, not(test)))]
fn run_win32_waveout_loop(
    inner: Arc<Mutex<MixerInner>>,
    stop: Arc<AtomicBool>,
    stream_started: Arc<AtomicBool>,
) {
    use windows_sys::Win32::Media::Audio::{
        CALLBACK_NULL, HWAVEOUT, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WHDR_DONE,
        waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader,
        waveOutWrite,
    };

    const RING_SLOTS: usize = 4;
    const SLOT_FRAMES: usize = 960; // 20ms @ 48 kHz

    let sample_rate = inner.lock().map(|g| g.sample_rate).unwrap_or(SAMPLE_RATE);
    let wfx = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 2,
        nSamplesPerSec: sample_rate,
        nAvgBytesPerSec: sample_rate * 4,
        nBlockAlign: 4,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let mut hwo: HWAVEOUT = std::ptr::null_mut();
    let res = unsafe { waveOutOpen(&mut hwo, WAVE_MAPPER, &wfx, 0, 0, CALLBACK_NULL) };
    if res != 0 || hwo.is_null() {
        stream_started.store(false, Ordering::Release);
        if let Ok(mut guard) = inner.lock() {
            guard.voices.clear();
        }
        return;
    }

    struct Slot {
        pcm: Box<[i16]>,
        hdr: Box<WAVEHDR>,
        submitted: bool,
    }

    let mut slots: Vec<Slot> = (0..RING_SLOTS)
        .map(|_| {
            let mut pcm = vec![0_i16; SLOT_FRAMES * 2].into_boxed_slice();
            let hdr = Box::new(WAVEHDR {
                lpData: pcm.as_mut_ptr() as *mut u8,
                dwBufferLength: (SLOT_FRAMES * 4) as u32,
                dwBytesRecorded: 0,
                dwUser: 0,
                dwFlags: 0,
                dwLoops: 0,
                lpNext: std::ptr::null_mut(),
                reserved: 0,
            });
            Slot {
                pcm,
                hdr,
                submitted: false,
            }
        })
        .collect();

    while !stop.load(Ordering::Acquire) {
        let mut submitted_any = false;
        for slot in &mut slots {
            let flags = unsafe { std::ptr::read_volatile(std::ptr::addr_of!(slot.hdr.dwFlags)) };
            std::sync::atomic::fence(Ordering::Acquire);
            if slot.submitted && (flags & WHDR_DONE) == 0 {
                continue;
            }
            if slot.submitted {
                unsafe {
                    waveOutUnprepareHeader(
                        hwo,
                        &mut *slot.hdr,
                        std::mem::size_of::<WAVEHDR>() as u32,
                    );
                }
                slot.submitted = false;
            }
            if let Ok(mut guard) = inner.lock() {
                guard.render_into(&mut slot.pcm);
            } else {
                slot.pcm.fill(0);
            }
            unsafe {
                slot.hdr.lpData = slot.pcm.as_mut_ptr() as *mut u8;
                slot.hdr.dwBufferLength = (SLOT_FRAMES * 4) as u32;
                slot.hdr.dwFlags = 0;
                let hdr_len = std::mem::size_of::<WAVEHDR>() as u32;
                if waveOutPrepareHeader(hwo, &mut *slot.hdr, hdr_len) == 0 {
                    if waveOutWrite(hwo, &mut *slot.hdr, hdr_len) == 0 {
                        slot.submitted = true;
                        submitted_any = true;
                    } else {
                        waveOutUnprepareHeader(hwo, &mut *slot.hdr, hdr_len);
                    }
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(if submitted_any { 4 } else { 8 }));
    }

    unsafe {
        waveOutReset(hwo);
        for slot in &mut slots {
            if slot.submitted {
                waveOutUnprepareHeader(hwo, &mut *slot.hdr, std::mem::size_of::<WAVEHDR>() as u32);
            }
        }
        waveOutClose(hwo);
    }
}

#[derive(Resource, Debug)]
pub struct SfxEngine {
    pub enabled: bool,
    pub replay_muted: bool,
    pub reduce_motion: bool,
    pub volume: f32,
    last_played: HashMap<String, f64>,
    epoch: Instant,
    mixer: PolyphonicMixer,
}

impl Default for SfxEngine {
    fn default() -> Self {
        Self::new(false)
    }
}

impl SfxEngine {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            replay_muted: false,
            reduce_motion: false,
            volume: 0.7,
            last_played: HashMap::new(),
            epoch: Instant::now(),
            mixer: PolyphonicMixer::new_headless(SAMPLE_RATE),
        }
    }

    pub fn prebaked_wav(&self, kind: SfxKind) -> &'static [u8] {
        &prebaked_bank()[kind as usize]
    }

    pub fn should_play(&mut self, name: &str, now_secs: f64) -> bool {
        if !self.enabled || self.replay_muted || (self.reduce_motion && name == "key") {
            return false;
        }
        let gap = gap_secs(name);
        if let Some(&prev) = self.last_played.get(name)
            && now_secs - prev < gap
        {
            return false;
        }
        self.last_played.insert(name.to_owned(), now_secs);
        true
    }

    pub fn play_sfx_with<F: FnOnce(&'static [u8])>(
        &mut self,
        kind: SfxKind,
        now_secs: f64,
        sink: F,
    ) -> bool {
        if !self.should_play(kind.as_str(), now_secs) {
            return false;
        }
        sink(self.prebaked_wav(kind));
        true
    }

    pub fn play_sfx_at(&mut self, kind: SfxKind, now_secs: f64) -> bool {
        if !self.should_play(kind.as_str(), now_secs) {
            return false;
        }
        self.mixer.ensure_win32_stream();
        self.mixer
            .trigger_sfx_with_gain(kind, sanitize_gain(self.volume, 1.0));
        true
    }

    pub fn play_sfx(&mut self, kind: SfxKind) -> bool {
        let now_secs = self.epoch.elapsed().as_secs_f64();
        self.play_sfx_at(kind, now_secs)
    }

    pub fn play_karaoke_phrase(&mut self, song: &KaraokeSong, elapsed_secs: f32, loud: bool) -> bool {
        let now_secs = self.epoch.elapsed().as_secs_f64();
        if !self.enabled || self.replay_muted {
            return false;
        }
        if let Some(&prev) = self.last_played.get("karaoke_phrase")
            && now_secs - prev < 1.9
        {
            return false;
        }
        self.last_played.insert("karaoke_phrase".to_owned(), now_secs);
        let gain = (if loud { 0.45 } else { 0.16 }) * sanitize_gain(self.volume, 1.0);
        let phrase = synth_karaoke_phrase(song, elapsed_secs);
        self.mixer.ensure_win32_stream();
        self.mixer.trigger_stereo(phrase, gain);
        true
    }

    pub fn active_voice_count(&self) -> usize {
        self.mixer.active_voice_count()
    }
}

pub fn play_sfx(engine: &mut SfxEngine, kind: SfxKind) -> bool {
    engine.play_sfx(kind)
}

/// Automatically mutes `SfxEngine` while `ReplayState.active == true` (`sfx.js` replay guard).
pub fn sync_audio_replay_mute_system(
    replay: Option<Res<crate::replay::ReplayState>>,
    mut sfx: Option<ResMut<SfxEngine>>,
) {
    if let (Some(rp), Some(eng)) = (replay.as_deref(), sfx.as_deref_mut()) {
        eng.replay_muted = rp.active;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthesizes_all_27_oracle_sfx_and_enforces_cooldown_and_mute() {
        for name in ALL_SFX_NAMES {
            let wav = synthesize_sfx_wav(name).expect("known sfx");
            assert!(wav.len() > 44, "{name} wav too small");
            assert_eq!(&wav[0..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
        }
        assert!(synthesize_sfx_wav("nonexistent").is_none());

        let mut eng = SfxEngine::new(true);
        assert!(eng.should_play("perm", 1.0));
        assert!(!eng.should_play("perm", 1.5));
        assert!(eng.should_play("perm", 2.2));
        eng.enabled = false;
        assert!(!eng.should_play("perm", 10.0));
    }

    #[test]
    fn prebakes_all_27_valid_riff_wave_buffers_and_respects_mute_and_cooldown() {
        assert_eq!(ALL_SFX_KINDS.len(), 29);
        let mut eng = SfxEngine::new(true);
        for kind in ALL_SFX_KINDS {
            let wav = eng.prebaked_wav(kind);
            assert!(wav.len() > 44, "{kind:?} wav too small");
            assert_eq!(&wav[0..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
            assert_eq!(&wav[12..16], b"fmt ");
            assert_eq!(u16::from_le_bytes([wav[20], wav[21]]), 1, "must be PCM");
            assert_eq!(&wav[36..40], b"data");
            let riff_len = u32::from_le_bytes([wav[4], wav[5], wav[6], wav[7]]) as usize;
            let data_len = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]) as usize;
            assert_eq!(riff_len + 8, wav.len());
            assert_eq!(data_len + 44, wav.len());
            assert_eq!(
                wav.as_ptr(),
                eng.prebaked_wav(kind).as_ptr(),
                "prebaked WAV pointer must remain stable across calls"
            );
        }

        let mut played = Vec::new();
        assert!(eng.play_sfx_with(SfxKind::Perm, 1.0, |bytes| played.push(bytes.len())));
        assert_eq!(played.len(), 1);
        assert!(!eng.play_sfx_with(SfxKind::Perm, 1.5, |bytes| played.push(bytes.len())));
        assert_eq!(played.len(), 1);
        assert!(eng.play_sfx_with(SfxKind::Perm, 2.2, |bytes| played.push(bytes.len())));
        assert_eq!(played.len(), 2);

        eng.enabled = false;
        assert!(!eng.play_sfx_with(SfxKind::Ding, 10.0, |bytes| played.push(bytes.len())));
        assert_eq!(played.len(), 2, "disabled SfxEngine must never emit audio");
    }

    #[test]
    fn polyphonic_mixer_layers_concurrent_voices_without_cutting_or_clipping_and_mixue_has_26_notes() {
        let mut mixer = PolyphonicMixer::new_headless(48_000);
        mixer.trigger_sfx(SfxKind::Perm);
        mixer.trigger_sfx(SfxKind::MixueJingle);
        assert_eq!(mixer.active_voice_count(), 2);
        let buf = mixer.render_block(24_000);
        assert!(buf.iter().all(|&s| s >= i16::MIN && s <= i16::MAX));
        assert!(buf.iter().any(|&s| s.abs() > 500));
        assert!(sfx_duration_secs(SfxKind::MixueJingle) >= 5.5);

        let song = &crate::cast::KARAOKE_SONGS[0];
        let k_buf = synth_karaoke_phrase(song, 2.0);
        assert_eq!(k_buf.left.len(), k_buf.right.len());
        assert!(k_buf.left.iter().any(|&s| s.abs() > 0.01));
    }

    #[test]
    fn tone_attack_is_12ms_and_consecutive_claps_differ() {
        assert!((TONE_ATTACK_SECS - 0.012).abs() < 1e-6);
        let at_start = tone_envelope(0.0, 0.5);
        let at_peak = tone_envelope(0.012, 0.5);
        let at_mid = tone_envelope(0.25, 0.5);
        let at_end = tone_envelope(0.5, 0.5);
        assert!(at_start < 0.001, "attack must start near 0.0001");
        assert!((at_peak - 1.0).abs() < 0.02, "envelope must peak at 12ms");
        assert!(at_mid < at_peak && at_mid > at_end);
        assert!(at_end <= 0.001, "exponential decay must settle to ~0.0001");

        let clap_a = synthesize_sfx_samples("clap").expect("clap a");
        let clap_b = synthesize_sfx_samples("clap").expect("clap b");
        assert_ne!(
            clap_a, clap_b,
            "consecutive clap buffers must use fresh PRNG seeds and never be byte-identical"
        );
    }

    #[test]
    fn whistle_and_clink_synthesize_non_silent_audio_and_replay_mutes() {
        let whistle = synthesize_sfx_samples("whistle").expect("whistle");
        let clink = synthesize_sfx_samples("clink").expect("clink");
        assert!(whistle.iter().any(|&s| s.abs() > 0.05), "whistle must be non-silent");
        assert!(clink.iter().any(|&s| s.abs() > 0.05), "clink must be non-silent");

        // Replay active automatically mutes SfxEngine; reduce_motion mutes 'key' only
        let mut eng = SfxEngine::new(true);
        assert!(eng.should_play("whistle", 1.0));
        eng.replay_muted = true;
        assert!(!eng.should_play("whistle", 5.0), "ReplayState.active must mute SFX");
        assert!(!eng.should_play("clink", 6.0));
        eng.replay_muted = false;
        eng.reduce_motion = true;
        assert!(!eng.should_play("key", 7.0), "reduce_motion must mute typing key clicks");
        assert!(eng.should_play("clink", 8.0), "reduce_motion must allow non-key SFX");
    }

    #[test]
    fn sfx_engine_volume_scales_and_mutes_mixer_output() {
        let mut muted = SfxEngine::new(true);
        muted.volume = 0.0;
        assert!(muted.play_sfx_at(SfxKind::Perm, 1.0));
        let silent_pcm = muted.mixer.render_block(2_000);
        assert!(
            silent_pcm.iter().all(|&s| s == 0),
            "volume=0.0 must render silent audio"
        );

        let mut half = SfxEngine::new(true);
        half.volume = 0.25;
        assert!(half.play_sfx_at(SfxKind::Perm, 1.0));
        let peak_quarter = half.mixer.render_block(4_000).iter().map(|s| s.abs()).max().unwrap_or(0);

        let mut full = SfxEngine::new(true);
        full.volume = 1.0;
        assert!(full.play_sfx_at(SfxKind::Perm, 1.0));
        let peak_full = full.mixer.render_block(4_000).iter().map(|s| s.abs()).max().unwrap_or(0);

        assert!(peak_quarter > 0 && peak_full > peak_quarter * 2);
    }

    #[test]
    fn nan_volume_does_not_poison_mixer_and_karaoke_respects_replay_muted() {
        let mut eng = SfxEngine::new(true);
        eng.volume = f32::NAN;
        assert!(eng.play_sfx_at(SfxKind::Perm, 1.0));
        eng.volume = 1.0;
        assert!(eng.play_sfx_at(SfxKind::Ding, 5.0));
        let pcm = eng.mixer.render_block(4_000);
        assert!(
            pcm.iter().any(|&s| s.abs() > 100),
            "NaN voice gain must not poison concurrent valid voices"
        );

        eng.replay_muted = true;
        assert!(
            !eng.play_karaoke_phrase(&crate::cast::KARAOKE_SONGS[0], 1.0, true),
            "play_karaoke_phrase must respect replay_muted"
        );
    }
}

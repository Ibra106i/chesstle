//! Game sounds.
//!
//! Desktop audio is deliberately played through the system's own player
//! (`pw-play`, `paplay`, `aplay` or `ffplay`) rather than through an in-process
//! audio crate. Every sound is synthesised here as a small mono WAV, cached in
//! the temporary directory, and handed to the player as a file, so the toggle
//! in Settings produces real audio, and a machine without an audio server
//! reports that plainly instead of pretending to play.
//!
//! The tones are generated, not sampled: no third-party audio assets are
//! shipped with the app. All eight sounds are short, soft, low-pitched wood or
//! click sounds, peak-normalised and kept under 250 ms.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};

use crate::data::Db;
use crate::theme::{SOUND_DEFAULT_VOLUME, SOUND_MAX_MS};

const SAMPLE_RATE: u32 = 22_050;

/// The eight game sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SoundKind {
    Move,
    Capture,
    Castle,
    Check,
    Promotion,
    GameStart,
    GameEnd,
    LowTime,
}

/// The toggle group each sound belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundCategory {
    /// Quiet piece sounds: move, capture, castle and promotion.
    Moves,
    /// Attention sounds: check and the low-time tick.
    Check,
    /// Session boundaries: game start and game end.
    Game,
}

impl SoundKind {
    pub const ALL: [SoundKind; 8] = [
        SoundKind::Move,
        SoundKind::Capture,
        SoundKind::Castle,
        SoundKind::Check,
        SoundKind::Promotion,
        SoundKind::GameStart,
        SoundKind::GameEnd,
        SoundKind::LowTime,
    ];

    pub fn key(self) -> &'static str {
        match self {
            SoundKind::Move => "move",
            SoundKind::Capture => "capture",
            SoundKind::Castle => "castle",
            SoundKind::Check => "check",
            SoundKind::Promotion => "promotion",
            SoundKind::GameStart => "start",
            SoundKind::GameEnd => "end",
            SoundKind::LowTime => "lowtime",
        }
    }

    pub fn category(self) -> SoundCategory {
        match self {
            SoundKind::Move
            | SoundKind::Capture
            | SoundKind::Castle
            | SoundKind::Promotion => SoundCategory::Moves,
            SoundKind::Check | SoundKind::LowTime => SoundCategory::Check,
            SoundKind::GameStart | SoundKind::GameEnd => SoundCategory::Game,
        }
    }

    /// One soft partial: start, length, frequency, amplitude, noise share and
    /// decay rate. Frequencies stay below ~500 Hz so nothing sounds harsh.
    fn notes(self) -> &'static [(f32, f32, f32, f32, f32, f32)] {
        // (start s, length s, freq Hz, amp, noise, decay)
        match self {
            SoundKind::Move => &[(0.0, 0.09, 300.0, 0.85, 0.30, 38.0)],
            SoundKind::Capture => &[(0.0, 0.12, 175.0, 1.0, 0.55, 34.0)],
            SoundKind::Castle => &[
                (0.0, 0.075, 280.0, 0.8, 0.35, 42.0),
                (0.072, 0.085, 250.0, 0.85, 0.35, 38.0),
            ],
            SoundKind::Check => &[
                (0.0, 0.09, 420.0, 0.8, 0.08, 26.0),
                (0.095, 0.105, 335.0, 0.85, 0.08, 24.0),
            ],
            SoundKind::Promotion => &[
                (0.0, 0.07, 220.0, 0.7, 0.10, 26.0),
                (0.055, 0.075, 294.0, 0.8, 0.08, 24.0),
                (0.115, 0.085, 392.0, 0.85, 0.06, 22.0),
            ],
            SoundKind::GameStart => &[
                (0.0, 0.09, 240.0, 0.8, 0.06, 22.0),
                (0.085, 0.115, 320.0, 0.85, 0.06, 20.0),
            ],
            SoundKind::GameEnd => &[
                (0.0, 0.085, 300.0, 0.8, 0.06, 22.0),
                (0.075, 0.09, 240.0, 0.8, 0.06, 22.0),
                (0.15, 0.095, 180.0, 0.85, 0.08, 20.0),
            ],
            SoundKind::LowTime => &[(0.0, 0.07, 380.0, 0.8, 0.05, 32.0)],
        }
    }

    pub fn duration_ms(self) -> u32 {
        self.notes()
            .iter()
            .map(|(start, len, ..)| ((start + len) * 1_000.0).ceil() as u32)
            .max()
            .unwrap_or(0)
    }
}

/// Persisted sound preferences.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundConfig {
    /// Master mute. When false every category is silent.
    pub enabled: bool,
    /// 0.0–1.0. Baked into the WAV so every backend honours it.
    pub volume: f32,
    /// Piece sounds: move, capture, castle, promotion.
    pub moves: bool,
    /// Attention sounds: check and the low-time tick.
    pub check: bool,
    /// Game start and game end.
    pub game: bool,
}

impl Default for SoundConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            volume: SOUND_DEFAULT_VOLUME,
            moves: true,
            check: true,
            game: true,
        }
    }
}

impl SoundConfig {
    pub fn load(db: &Db, profile: i64) -> Self {
        let get = |key: &str| db.get_setting(profile, key).ok().flatten();
        let mut config = Self::default();
        if let Some(v) = get("sound.enabled") {
            config.enabled = v == "1";
        }
        if let Some(v) = get("sound.volume").and_then(|v| v.parse::<f32>().ok()) {
            config.volume = v.clamp(0.0, 1.0);
        }
        if let Some(v) = get("sound.moves") {
            config.moves = v == "1";
        }
        if let Some(v) = get("sound.check") {
            config.check = v == "1";
        }
        if let Some(v) = get("sound.game") {
            config.game = v == "1";
        }
        config
    }

    pub fn save(&self, db: &Db, profile: i64) {
        let flag = |b: bool| if b { "1" } else { "0" };
        let _ = db.set_setting(profile, "sound.enabled", flag(self.enabled));
        let _ = db.set_setting(profile, "sound.volume", &format!("{:.2}", self.volume));
        let _ = db.set_setting(profile, "sound.moves", flag(self.moves));
        let _ = db.set_setting(profile, "sound.check", flag(self.check));
        let _ = db.set_setting(profile, "sound.game", flag(self.game));
    }

    /// Whether a sound from `kind`'s category should play right now.
    pub fn plays(&self, kind: SoundKind) -> bool {
        if !self.enabled {
            return false;
        }
        match kind.category() {
            SoundCategory::Moves => self.moves,
            SoundCategory::Check => self.check,
            SoundCategory::Game => self.game,
        }
    }
}

/// The system player used for playback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Backend {
    PipeWire(PathBuf),
    PulseAudio(PathBuf),
    Alsa(PathBuf),
    Ffmpeg(PathBuf),
}

impl Backend {
    /// The command line that plays one file.
    fn command(&self, file: &Path) -> (PathBuf, Vec<String>) {
        match self {
            Backend::PipeWire(p) | Backend::PulseAudio(p) => {
                (p.clone(), vec![file.display().to_string()])
            }
            Backend::Alsa(p) => (
                p.clone(),
                vec!["-q".to_string(), file.display().to_string()],
            ),
            Backend::Ffmpeg(p) => (
                p.clone(),
                vec![
                    "-nodisp".to_string(),
                    "-autoexit".to_string(),
                    "-loglevel".to_string(),
                    "quiet".to_string(),
                    file.display().to_string(),
                ],
            ),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Backend::PipeWire(_) => "PipeWire (pw-play)".into(),
            Backend::PulseAudio(_) => "PulseAudio (paplay)".into(),
            Backend::Alsa(_) => "ALSA (aplay)".into(),
            Backend::Ffmpeg(_) => "FFmpeg (ffplay)".into(),
        }
    }
}

/// Looks for the first usable player on `PATH`.
pub fn discover() -> Option<Backend> {
    crate::ui_thread_guard!("sound backend discovery (fs)");
    if let Some(p) = find_in_path("pw-play") {
        return Some(Backend::PipeWire(p));
    }
    if let Some(p) = find_in_path("paplay") {
        return Some(Backend::PulseAudio(p));
    }
    if let Some(p) = find_in_path("aplay") {
        return Some(Backend::Alsa(p));
    }
    find_in_path("ffplay").map(Backend::Ffmpeg)
}

/// Find an executable in `PATH` without spawning it.
pub fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(path) {
        Ok(meta) => meta.is_file() && meta.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

enum AudioCmd {
    Preload(u8),
    Play(SoundKind, u8),
}

/// The live sound player.
///
/// One long-lived worker thread owns cache writes and player processes, so a
/// move only sends a tiny message on a channel. The WAVs for the active volume
/// are rendered ahead of time (preload), so playback does not synthesise
/// anything on the critical path.
pub struct SoundPlayer {
    backend: Option<Backend>,
    config: SoundConfig,
    dir: PathBuf,
    written: Arc<Mutex<BTreeMap<(String, u8), PathBuf>>>,
    tx: Option<Sender<AudioCmd>>,
    preloaded: Option<u8>,
}

impl SoundPlayer {
    pub fn new(config: SoundConfig) -> Self {
        let backend = discover();
        let dir = std::env::temp_dir().join("chess-trainer-sounds");
        let written = Arc::new(Mutex::new(BTreeMap::new()));
        let mut player = Self {
            backend,
            config,
            dir,
            written,
            tx: None,
            preloaded: None,
        };
        player.preload_active();
        player
    }

    pub fn config(&self) -> SoundConfig {
        self.config
    }

    pub fn set_config(&mut self, config: SoundConfig) {
        self.config = config;
        self.preload_active();
    }

    pub fn backend_label(&self) -> String {
        match &self.backend {
            Some(b) => b.label(),
            None => "no system audio player found".into(),
        }
    }

    pub fn available(&self) -> bool {
        self.backend.is_some()
    }

    fn bucket(&self) -> u8 {
        (self.config.volume.clamp(0.0, 1.0) * 20.0).round() as u8
    }

    fn ensure_worker(&mut self) -> Option<&Sender<AudioCmd>> {
        if self.tx.is_none() {
            let backend = self.backend.clone()?;
            let dir = self.dir.clone();
            let written = Arc::clone(&self.written);
            let (tx, rx) = channel::<AudioCmd>();
            let spawned = std::thread::Builder::new()
                .name("ct-sound".into())
                .spawn(move || sound_worker(rx, backend, dir, written));
            if spawned.is_ok() {
                self.tx = Some(tx);
            }
        }
        self.tx.as_ref()
    }

    /// Render the WAVs for the active volume bucket ahead of time.
    fn preload_active(&mut self) {
        if !self.config.enabled || self.config.volume < 0.02 {
            return;
        }
        let bucket = self.bucket();
        if self.preloaded == Some(bucket) {
            return;
        }
        if self.ensure_worker().is_none() {
            return;
        }
        self.preloaded = Some(bucket);
        if let Some(tx) = self.tx.as_ref() {
            let _ = tx.send(AudioCmd::Preload(bucket));
        }
    }

    /// Play one sound. Never blocks: the command goes to the audio worker,
    /// which plays a preloaded file (falling back to rendering it on the
    /// worker if the cache is cold) and reaps the player process.
    pub fn play(&self, kind: SoundKind) {
        if !self.config.plays(kind) || self.config.volume < 0.02 {
            return;
        }
        let Some(tx) = self.tx.as_ref() else {
            return;
        };
        let _ = tx.send(AudioCmd::Play(kind, self.bucket()));
    }
}

fn sound_worker(
    rx: std::sync::mpsc::Receiver<AudioCmd>,
    backend: Backend,
    dir: PathBuf,
    written: Arc<Mutex<BTreeMap<(String, u8), PathBuf>>>,
) {
    while let Ok(cmd) = rx.recv() {
        match cmd {
            AudioCmd::Preload(bucket) => {
                for kind in SoundKind::ALL {
                    let _ = sound_file(&dir, &written, kind, bucket);
                }
            }
            AudioCmd::Play(kind, bucket) => {
                let Some(file) = sound_file(&dir, &written, kind, bucket) else {
                    continue;
                };
                let (program, args) = backend.command(&file);
                let Ok(mut child) = Command::new(program)
                    .args(args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                else {
                    continue;
                };
                let _ = child.wait();
            }
        }
    }
}

fn sound_file(
    dir: &Path,
    written: &Mutex<BTreeMap<(String, u8), PathBuf>>,
    kind: SoundKind,
    bucket: u8,
) -> Option<PathBuf> {
    let key = (kind.key().to_string(), bucket);
    if let Ok(map) = written.lock()
        && let Some(path) = map.get(&key)
    {
        return Some(path.clone());
    }
    std::fs::create_dir_all(dir).ok()?;
    let path = dir.join(format!("{}-{bucket}.wav", kind.key()));
    let volume = bucket as f32 / 20.0;
    let bytes = wav_bytes(kind, volume);
    let present = std::fs::metadata(&path)
        .map(|m| m.len() as usize == bytes.len())
        .unwrap_or(false);
    if !present {
        let mut file = std::fs::File::create(&path).ok()?;
        file.write_all(&bytes).ok()?;
    }
    if let Ok(mut map) = written.lock() {
        map.insert(key, path.clone());
    }
    Some(path)
}

/// Render one sound to a mono 16-bit PCM WAV.
pub fn wav_bytes(kind: SoundKind, volume: f32) -> Vec<u8> {
    let samples = render_samples(kind, volume);
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// Small deterministic noise source for the wood/click transient.
struct Noise(u32);

impl Noise {
    fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }

    fn next(&mut self) -> f32 {
        // xorshift32; cheap and repeatable so cache files match across runs.
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

fn render_samples(kind: SoundKind, volume: f32) -> Vec<i16> {
    let total_ms = kind.duration_ms().min(SOUND_MAX_MS);
    let total = total_ms as usize * SAMPLE_RATE as usize / 1_000;
    let mut buffer = vec![0.0f32; total];
    let mut noise = Noise::new(kind.key().bytes().fold(2_166_136_261u32, |h, b| {
        (h ^ b as u32).wrapping_mul(16_777_619)
    }));
    // One-pole low-pass state, shared per note so the click noise never has a
    // harsh high-frequency edge.
    for &(start, len, freq, amp, noise_mix, decay) in kind.notes() {
        let begin = (start * SAMPLE_RATE as f32) as usize;
        let count = (len * SAMPLE_RATE as f32) as usize;
        let mut lp = 0.0f32;
        for i in 0..count {
            let index = begin + i;
            if index >= buffer.len() {
                break;
            }
            let t = i as f32 / SAMPLE_RATE as f32;
            let env = (-decay * t).exp();
            // 5 ms attack and 8 ms release keep both ends click-free.
            let attack = (i as f32 / (SAMPLE_RATE as f32 * 0.005)).min(1.0);
            let release = ((count.saturating_sub(i)) as f32 / (SAMPLE_RATE as f32 * 0.008))
                .min(1.0);
            let tone = (std::f32::consts::TAU * freq * t).sin();
            let raw = noise.next();
            // ~1.2 kHz corner: soft, wooden rather than bright.
            lp += 0.30 * (raw - lp);
            let sample = tone * (1.0 - noise_mix) + lp * noise_mix * 1.6;
            buffer[index] += sample * env * amp * attack * release;
        }
    }
    // Peak-normalise at full volume so every sound has the same loudness
    // regardless of its partials, then apply the requested volume.
    let peak = buffer.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    let norm = if peak > 1e-6 { 0.82 / peak } else { 0.0 };
    let gain = volume.clamp(0.0, 1.0) * norm;
    buffer
        .into_iter()
        .map(|s| (s * gain * 32_767.0).clamp(-32_767.0, 32_767.0) as i16)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peak(bytes: &[u8]) -> u32 {
        bytes[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs() as u32)
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn every_sound_is_a_valid_mono_wav_with_audio_in_it() {
        for kind in SoundKind::ALL {
            let bytes = wav_bytes(kind, 0.8);
            assert_eq!(&bytes[0..4], b"RIFF", "{:?}", kind);
            assert_eq!(&bytes[8..12], b"WAVE");
            let channels = u16::from_le_bytes([bytes[22], bytes[23]]);
            let rate = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
            assert_eq!(channels, 1);
            assert_eq!(rate, SAMPLE_RATE);
            let data_len =
                u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]) as usize;
            assert_eq!(data_len + 44, bytes.len());
            assert!(peak(&bytes) > 500, "{:?} is silent", kind);
        }
    }

    #[test]
    fn every_sound_stays_short_and_normalised() {
        let full: Vec<u32> = SoundKind::ALL
            .iter()
            .map(|k| peak(&wav_bytes(*k, 1.0)))
            .collect();
        let min = *full.iter().min().unwrap();
        let max = *full.iter().max().unwrap();
        assert!(
            max - min <= 2,
            "sounds should share one normalised peak: {full:?}"
        );
        for kind in SoundKind::ALL {
            assert!(
                kind.duration_ms() <= SOUND_MAX_MS,
                "{:?} is {} ms, limit {} ms",
                kind,
                kind.duration_ms(),
                SOUND_MAX_MS
            );
            assert!(kind.duration_ms() >= 40, "{:?} is too short", kind);
        }
    }

    #[test]
    fn volume_scales_the_waveform() {
        let loud = wav_bytes(SoundKind::Move, 1.0);
        let quiet = wav_bytes(SoundKind::Move, 0.2);
        assert!(peak(&loud) > peak(&quiet) * 3);
        assert_eq!(peak(&wav_bytes(SoundKind::Move, 0.0)), 0);
    }

    #[test]
    fn default_volume_is_forty_percent_and_categories_start_enabled() {
        let config = SoundConfig::default();
        assert!((config.volume - 0.4).abs() < f32::EPSILON);
        assert!(config.enabled && config.moves && config.check && config.game);
    }

    #[test]
    fn category_toggles_gate_the_matching_sounds() {
        let mut config = SoundConfig::default();
        config.moves = false;
        assert!(!config.plays(SoundKind::Move));
        assert!(!config.plays(SoundKind::Capture));
        assert!(!config.plays(SoundKind::Castle));
        assert!(!config.plays(SoundKind::Promotion));
        assert!(config.plays(SoundKind::Check));
        config.moves = true;
        config.check = false;
        assert!(!config.plays(SoundKind::Check));
        assert!(!config.plays(SoundKind::LowTime));
        assert!(config.plays(SoundKind::Move));
        config.check = true;
        config.game = false;
        assert!(!config.plays(SoundKind::GameStart));
        assert!(!config.plays(SoundKind::GameEnd));
        config.game = true;
        config.enabled = false;
        assert!(!config.plays(SoundKind::Move));
    }

    #[test]
    fn path_search_finds_a_shell() {
        // `sh` is on PATH in every environment the app builds in.
        assert!(find_in_path("sh").is_some());
        assert!(find_in_path("definitely-not-a-real-program-xyz").is_none());
    }

    #[test]
    fn the_player_never_panics_without_audio() {
        let player = SoundPlayer::new(SoundConfig::default());
        let _ = player.backend_label();
        player.play(SoundKind::Move);
    }
}

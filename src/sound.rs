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
//! shipped with the app.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use crate::data::Db;

const SAMPLE_RATE: u32 = 22_050;

/// The four move classes plus the end of a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundKind {
    Move,
    Capture,
    Castle,
    Check,
    GameEnd,
}

impl SoundKind {
    #[cfg(test)]
    pub const ALL: [SoundKind; 5] = [
        SoundKind::Move,
        SoundKind::Capture,
        SoundKind::Castle,
        SoundKind::Check,
        SoundKind::GameEnd,
    ];

    pub fn key(self) -> &'static str {
        match self {
            SoundKind::Move => "move",
            SoundKind::Capture => "capture",
            SoundKind::Castle => "castle",
            SoundKind::Check => "check",
            SoundKind::GameEnd => "end",
        }
    }

    /// `(start seconds, length seconds, frequency Hz, amplitude)` partials.
    fn partials(self) -> &'static [(f32, f32, f32, f32)] {
        match self {
            SoundKind::Move => &[(0.0, 0.055, 660.0, 0.55)],
            SoundKind::Capture => &[(0.0, 0.075, 330.0, 0.7), (0.0, 0.045, 990.0, 0.25)],
            SoundKind::Castle => &[(0.0, 0.05, 520.0, 0.5), (0.055, 0.07, 780.0, 0.5)],
            SoundKind::Check => &[(0.0, 0.07, 880.0, 0.6), (0.08, 0.1, 1_175.0, 0.45)],
            SoundKind::GameEnd => &[(0.0, 0.11, 392.0, 0.55), (0.11, 0.16, 262.0, 0.5)],
        }
    }

    fn duration_ms(self) -> u32 {
        self.partials()
            .iter()
            .map(|(start, len, _, _)| ((start + len) * 1_000.0) as u32)
            .max()
            .unwrap_or(0)
    }
}

/// Persisted sound preferences.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundConfig {
    pub enabled: bool,
    /// 0.0–1.0. Baked into the WAV so every backend honours it.
    pub volume: f32,
}

impl Default for SoundConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            volume: 0.7,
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
        config
    }

    pub fn save(&self, db: &Db, profile: i64) {
        let _ = db.set_setting(
            profile,
            "sound.enabled",
            if self.enabled { "1" } else { "0" },
        );
        let _ = db.set_setting(profile, "sound.volume", &format!("{:.2}", self.volume));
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

/// The live sound player.
pub struct SoundPlayer {
    backend: Option<Backend>,
    config: SoundConfig,
    dir: PathBuf,
    /// Files already written this session, so a blip costs no disk check.
    /// Shared with the playback worker, which owns all file I/O.
    written: Arc<Mutex<BTreeMap<(String, u8), PathBuf>>>,
}

impl SoundPlayer {
    pub fn new(config: SoundConfig) -> Self {
        Self {
            backend: discover(),
            config,
            dir: std::env::temp_dir().join("chess-trainer-sounds"),
            written: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }

    pub fn config(&self) -> SoundConfig {
        self.config
    }

    pub fn set_config(&mut self, config: SoundConfig) {
        self.config = config;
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

    /// Play one sound. Never blocks: synthesising/writing the cached WAV,
    /// spawning the player and reaping it all happen on a throwaway thread, so
    /// a move never touches the filesystem on the interface thread.
    pub fn play(&self, kind: SoundKind) {
        if !self.config.enabled || self.config.volume < 0.02 {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let bucket = (self.config.volume.clamp(0.0, 1.0) * 20.0).round() as u8;
        let dir = self.dir.clone();
        let written = Arc::clone(&self.written);
        let _ = std::thread::Builder::new()
            .name("ct-sound".into())
            .spawn(move || {
                let Some(file) = sound_file(&dir, &written, kind, bucket) else {
                    return;
                };
                let (program, args) = backend.command(&file);
                let Ok(mut child) = Command::new(program)
                    .args(args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                else {
                    return;
                };
                let _ = child.wait();
            });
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

fn render_samples(kind: SoundKind, volume: f32) -> Vec<i16> {
    let total = (kind.duration_ms() as usize) * SAMPLE_RATE as usize / 1_000;
    let mut buffer = vec![0.0f32; total];
    for (start, len, freq, amp) in kind.partials() {
        let begin = (*start * SAMPLE_RATE as f32) as usize;
        let count = (*len * SAMPLE_RATE as f32) as usize;
        for i in 0..count {
            let index = begin + i;
            if index >= buffer.len() {
                break;
            }
            let t = i as f32 / SAMPLE_RATE as f32;
            // Exponential decay plus a 4 ms fade at both ends, so the blip
            // never clicks.
            let envelope = (-18.0 * t).exp();
            let fade_in = (i as f32 / (SAMPLE_RATE as f32 * 0.004)).min(1.0);
            let remaining = (count - i) as f32 / (SAMPLE_RATE as f32 * 0.004);
            let fade_out = remaining.min(1.0);
            let tone = (std::f32::consts::TAU * freq * t).sin();
            buffer[index] += tone * envelope * amp * fade_in * fade_out;
        }
    }
    let gain = volume.clamp(0.0, 1.0);
    buffer
        .into_iter()
        .map(|s| (s * gain * 26_000.0).clamp(-32_767.0, 32_767.0) as i16)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
            let peak = bytes[44..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs())
                .max()
                .unwrap_or(0);
            assert!(peak > 500, "{:?} is silent (peak {peak})", kind);
        }
    }

    #[test]
    fn volume_scales_the_waveform() {
        let loud = wav_bytes(SoundKind::Move, 1.0);
        let quiet = wav_bytes(SoundKind::Move, 0.2);
        let peak = |b: &[u8]| {
            b[44..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs())
                .max()
                .unwrap_or(0)
        };
        assert!(peak(&loud) > peak(&quiet) * 3);
        // Silent means silent, not a rounding error.
        assert_eq!(peak(&wav_bytes(SoundKind::Move, 0.0)), 0);
    }

    #[test]
    fn sound_lengths_differ_by_kind() {
        let len = |k| wav_bytes(k, 0.5).len();
        assert!(len(SoundKind::GameEnd) > len(SoundKind::Move));
        assert!(len(SoundKind::Check) > len(SoundKind::Move));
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

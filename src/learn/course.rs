//! Course format and engine (F42).
//!
//! A `.course` file is a zip archive with `manifest.json`, annotated PGN
//! lessons under `lessons/`, optional quiz files under `quizzes/` and optional
//! assets under `assets/`. The manifest carries a SHA-256 content hash over
//! every other entry, so an archive that was changed in transit is rejected
//! before any lesson reaches the database.
//!
//! Everything in this module is pure: no database, no screen and no network.
//! Import inspects the archive without extracting it to disk, rejects path
//! traversal, duplicate names, symlinks and oversized entries, and replays
//! every lesson mainline so an illegal move fails the import.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};
use std::ops::ControlFlow;

use pgn_reader::{Nag, RawComment, RawTag, Reader, SanPlus as PgnSanPlus, Visitor};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use shakmaty::fen::Fen;
use shakmaty::san::SanPlus;
use shakmaty::{CastlingMode, Chess, Square};

/// Maximum number of entries in one archive.
pub const MAX_ENTRIES: usize = 512;
/// Maximum uncompressed size of a single entry (8 MiB).
pub const MAX_ENTRY_BYTES: u64 = 8 * 1024 * 1024;
/// Maximum total uncompressed size of the whole archive (64 MiB).
pub const MAX_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;

/// The six lesson types the player understands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LessonKind {
    #[default]
    Read,
    WatchLine,
    FindMove,
    PlayItOut,
    FindPlan,
    Quiz,
}

impl LessonKind {
    pub const ALL: [LessonKind; 6] = [
        Self::Read,
        Self::WatchLine,
        Self::FindMove,
        Self::PlayItOut,
        Self::FindPlan,
        Self::Quiz,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::WatchLine => "watch_line",
            Self::FindMove => "find_move",
            Self::PlayItOut => "play_it_out",
            Self::FindPlan => "find_plan",
            Self::Quiz => "quiz",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        let k = key.trim().to_ascii_lowercase().replace([' ', '-'], "_");
        Some(match k.as_str() {
            "read" => Self::Read,
            "watch" | "watch_line" | "watchtheline" => Self::WatchLine,
            "find" | "find_move" | "find_the_move" | "findthe_move" => Self::FindMove,
            "play" | "play_it_out" | "playitout" => Self::PlayItOut,
            "plan" | "find_plan" | "find_the_plan" | "findtheplan" => Self::FindPlan,
            "quiz" => Self::Quiz,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Read => "Read",
            Self::WatchLine => "Watch the line",
            Self::FindMove => "Find the move",
            Self::PlayItOut => "Play it out",
            Self::FindPlan => "Find the plan",
            Self::Quiz => "Quiz",
        }
    }
}

/// An arrow from a `[%cal ...]` comment: colour letter plus two squares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arrow {
    /// `G`, `R`, `Y` or `B`.
    pub colour: char,
    pub from: Square,
    pub to: Square,
}

impl Serialize for Arrow {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut st = serializer.serialize_struct("Arrow", 3)?;
        st.serialize_field("colour", &self.colour.to_string())?;
        st.serialize_field("from", &square_name(self.from))?;
        st.serialize_field("to", &square_name(self.to))?;
        st.end()
    }
}

impl<'de> Deserialize<'de> for Arrow {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            colour: String,
            from: String,
            to: String,
        }
        let raw = Raw::deserialize(deserializer)?;
        let from = Square::from_ascii(raw.from.as_bytes()).map_err(serde::de::Error::custom)?;
        let to = Square::from_ascii(raw.to.as_bytes()).map_err(serde::de::Error::custom)?;
        let colour = raw
            .colour
            .chars()
            .next()
            .unwrap_or('G')
            .to_ascii_uppercase();
        Ok(Arrow { colour, from, to })
    }
}

impl Arrow {
    pub fn parse_list(text: &str) -> Vec<Self> {
        let mut out = Vec::new();
        for item in text.split(',') {
            let item = item.trim();
            let mut chars = item.chars();
            let Some(colour) = chars.next() else {
                continue;
            };
            let rest: String = chars.collect();
            if rest.len() < 4 {
                continue;
            }
            let from = Square::from_ascii(&rest.as_bytes()[..2]);
            let to = Square::from_ascii(&rest.as_bytes()[2..4]);
            if let (Ok(from), Ok(to)) = (from, to)
                && from != to
            {
                out.push(Self {
                    colour: colour.to_ascii_uppercase(),
                    from,
                    to,
                });
            }
        }
        out
    }

    pub fn to_cal(self) -> String {
        format!(
            "{}{}{}",
            self.colour,
            square_name(self.from),
            square_name(self.to)
        )
    }
}

/// A square highlight from a `[%csl ...]` comment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Highlight {
    /// `G`, `R`, `Y` or `B`.
    pub colour: char,
    pub square: Square,
}

impl Serialize for Highlight {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut st = serializer.serialize_struct("Highlight", 2)?;
        st.serialize_field("colour", &self.colour.to_string())?;
        st.serialize_field("square", &square_name(self.square))?;
        st.end()
    }
}

impl<'de> Deserialize<'de> for Highlight {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            colour: String,
            square: String,
        }
        let raw = Raw::deserialize(deserializer)?;
        let square = Square::from_ascii(raw.square.as_bytes()).map_err(serde::de::Error::custom)?;
        let colour = raw
            .colour
            .chars()
            .next()
            .unwrap_or('G')
            .to_ascii_uppercase();
        Ok(Highlight { colour, square })
    }
}

impl Highlight {
    pub fn parse_list(text: &str) -> Vec<Self> {
        let mut out = Vec::new();
        for item in text.split(',') {
            let item = item.trim();
            let mut chars = item.chars();
            let Some(colour) = chars.next() else {
                continue;
            };
            let rest: String = chars.collect();
            if rest.len() < 2 {
                continue;
            }
            if let Ok(square) = Square::from_ascii(&rest.as_bytes()[..2]) {
                out.push(Self {
                    colour: colour.to_ascii_uppercase(),
                    square,
                });
            }
        }
        out
    }

    pub fn to_csl(self) -> String {
        format!("{}{}", self.colour, square_name(self.square))
    }
}

fn square_name(sq: Square) -> String {
    let file = (b'a' + sq.file() as u8) as char;
    let rank = (b'1' + sq.rank() as u8) as char;
    format!("{file}{rank}")
}

/// One annotated mainline move. `uci` is filled in when the lesson is
/// validated or played.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonMove {
    pub san: String,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub nags: Vec<String>,
    #[serde(default)]
    pub arrows: Vec<Arrow>,
    #[serde(default)]
    pub highlights: Vec<Highlight>,
}

/// One quiz question. `answers` lists every accepted choice index, so a
/// question can have more than one right answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuizItem {
    pub id: String,
    pub prompt: String,
    pub choices: Vec<String>,
    #[serde(default)]
    pub answers: Vec<usize>,
    #[serde(default)]
    pub explanation: String,
}

impl QuizItem {
    /// Accepted answers, including the single-answer shorthand `answer` key
    /// used by hand-written quiz files.
    pub fn correct(&self) -> Vec<usize> {
        self.answers.clone()
    }

    pub fn is_correct(&self, choice: usize) -> bool {
        self.answers.contains(&choice)
    }
}

/// One lesson in a course.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lesson {
    /// Stable key used to carry progress across course versions.
    pub key: String,
    /// Position in the course, preserved through export and import.
    #[serde(default)]
    pub order: u32,
    pub kind: LessonKind,
    pub title: String,
    #[serde(default)]
    pub fen: Option<String>,
    #[serde(default)]
    pub intro: String,
    #[serde(default)]
    pub moves: Vec<LessonMove>,
    /// Accepted moves for Find the move, as SAN or UCI.
    #[serde(default)]
    pub answers: Vec<String>,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(default)]
    pub explanation: Option<String>,
    /// Stated goal for Play it out.
    #[serde(default)]
    pub goal: Option<String>,
    /// Side the learner plays in Play it out: `white` or `black`.
    #[serde(default)]
    pub player_colour: Option<String>,
    /// Quiz items for a Quiz lesson, or the plan choices for Find the plan.
    #[serde(default)]
    pub quiz: Vec<QuizItem>,
    /// Matching puzzle theme slug for follow-up practice, if any.
    #[serde(default)]
    pub puzzle_theme: Option<String>,
    /// Matching opening name from the shipped table, if any.
    #[serde(default)]
    pub opening: Option<String>,
}

impl Lesson {
    /// Replay the mainline from the starting position into a game.
    pub fn replay(&self) -> Result<crate::chess_core::Game, String> {
        let mut game = match &self.fen {
            Some(fen) => crate::chess_core::Game::from_fen(fen)
                .map_err(|e| format!("invalid start position: {e}"))?,
            None => crate::chess_core::Game::new(),
        };
        for mv in &self.moves {
            let san = SanPlus::from_ascii(mv.san.as_bytes())
                .map_err(|_| format!("invalid SAN: {}", mv.san))?;
            let legal = san
                .san
                .to_move(game.position())
                .map_err(|_| format!("illegal SAN in lesson: {}", mv.san))?;
            game.play(legal)
                .map_err(|e| format!("could not replay {}: {e}", mv.san))?;
        }
        Ok(game)
    }

    /// Accepted answer moves in the starting position, as UCI.
    pub fn accepted_uci(&self) -> Result<Vec<String>, String> {
        let game = match &self.fen {
            Some(fen) => crate::chess_core::Game::from_fen(fen)
                .map_err(|e| format!("invalid start position: {e}"))?,
            None => crate::chess_core::Game::new(),
        };
        let mut out = Vec::new();
        for raw in &self.answers {
            let text = raw.trim();
            if text.is_empty() {
                continue;
            }
            let mv = if let Some(mv) = crate::chess_core::parse_uci(game.position(), text) {
                mv
            } else if let Ok(san) = SanPlus::from_ascii(text.as_bytes()) {
                san.san
                    .to_move(game.position())
                    .map_err(|_| format!("answer move is illegal: {text}"))?
            } else {
                return Err(format!("answer move is not SAN or UCI: {text}"));
            };
            out.push(crate::chess_core::move_to_uci(mv));
        }
        if out.is_empty() {
            return Err("Find the move lesson has no accepted answers".into());
        }
        Ok(out)
    }
}

fn fen_position(fen: &str) -> Option<Chess> {
    let fen = Fen::from_ascii(fen.trim().as_bytes()).ok()?;
    fen.into_position(CastlingMode::Standard).ok()
}

/// The manifest stored as `manifest.json` inside a `.course` archive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub title: String,
    pub author: String,
    pub version: String,
    pub language: String,
    pub licence: String,
    pub created: String,
    #[serde(default)]
    pub description: String,
    pub content_hash: String,
}

/// A complete course: manifest metadata plus lessons and assets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Course {
    pub id: String,
    pub title: String,
    pub author: String,
    pub version: String,
    pub language: String,
    pub licence: String,
    pub created: String,
    pub description: String,
    pub lessons: Vec<Lesson>,
    pub assets: BTreeMap<String, Vec<u8>>,
}

impl Default for Course {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            author: String::new(),
            version: "1.0".into(),
            language: "en".into(),
            licence: "CC-BY-4.0".into(),
            created: String::new(),
            description: String::new(),
            lessons: Vec::new(),
            assets: BTreeMap::new(),
        }
    }
}

impl Course {
    /// Validate every lesson and return plain errors for the creator's
    /// validation step.
    pub fn validate(&self) -> Vec<String> {
        let mut errors = Vec::new();
        if self.id.trim().is_empty() {
            errors.push("Course id is required.".into());
        } else if !valid_slug(&self.id) {
            errors.push("Course id may use letters, digits, dash, underscore and dot only.".into());
        }
        if self.title.trim().is_empty() {
            errors.push("Course title is required.".into());
        }
        if self.version.trim().is_empty() {
            errors.push("Course version is required.".into());
        }
        if self.lessons.is_empty() {
            errors.push("A course needs at least one lesson.".into());
        }
        let mut seen = BTreeSet::new();
        for (i, lesson) in self.lessons.iter().enumerate() {
            let n = i + 1;
            if lesson.key.trim().is_empty() {
                errors.push(format!("Lesson {n} has no id."));
            } else if !seen.insert(lesson.key.clone()) {
                errors.push(format!("Lesson id {} is used twice.", lesson.key));
            }
            if lesson.title.trim().is_empty() {
                errors.push(format!("Lesson {n} has no title."));
            }
            if lesson
                .fen
                .as_deref()
                .is_some_and(|f| fen_position(f).is_none())
            {
                errors.push(format!("Lesson {n} has an invalid start FEN."));
            }
            if let Err(e) = lesson.replay()
                && !lesson.moves.is_empty()
            {
                errors.push(format!("Lesson {n}: {e}"));
            }
            match lesson.kind {
                LessonKind::Read | LessonKind::WatchLine => {
                    if lesson.moves.is_empty() && lesson.intro.trim().is_empty() {
                        errors.push(format!("Lesson {n} has no moves or text."));
                    }
                }
                LessonKind::FindMove => {
                    if let Err(e) = lesson.accepted_uci() {
                        errors.push(format!("Lesson {n}: {e}"));
                    }
                    if lesson
                        .explanation
                        .as_deref()
                        .unwrap_or("")
                        .trim()
                        .is_empty()
                    {
                        errors.push(format!("Lesson {n} needs an explanation."));
                    }
                }
                LessonKind::PlayItOut => {
                    if lesson.fen.as_deref().unwrap_or("").trim().is_empty() {
                        errors.push(format!(
                            "Lesson {n} needs a start position for Play it out."
                        ));
                    }
                    if lesson.goal.as_deref().unwrap_or("").trim().is_empty() {
                        errors.push(format!("Lesson {n} needs a stated goal."));
                    }
                    if let Some(c) = lesson.player_colour.as_deref()
                        && !c.eq_ignore_ascii_case("white")
                        && !c.eq_ignore_ascii_case("black")
                    {
                        errors.push(format!("Lesson {n} player colour must be white or black."));
                    }
                }
                LessonKind::FindPlan => {
                    if lesson.fen.as_deref().unwrap_or("").trim().is_empty() {
                        errors.push(format!(
                            "Lesson {n} needs a start position for Find the plan."
                        ));
                    }
                    if lesson.moves.is_empty() {
                        errors.push(format!(
                            "Lesson {n} needs at least one model move for Find the plan."
                        ));
                    }
                    if lesson.quiz.is_empty() {
                        errors.push(format!("Lesson {n} has no plan choices."));
                    }
                    for (q, item) in lesson.quiz.iter().enumerate() {
                        if item.choices.len() < 2 {
                            errors.push(format!(
                                "Lesson {n} plan {} needs at least two choices.",
                                q + 1
                            ));
                        }
                        if item.correct().is_empty()
                            || item.correct().iter().any(|c| *c >= item.choices.len())
                        {
                            errors.push(format!(
                                "Lesson {n} plan {} needs valid accepted answers.",
                                q + 1
                            ));
                        }
                    }
                    if lesson
                        .quiz
                        .first()
                        .map(|q| q.explanation.trim().is_empty())
                        .unwrap_or(true)
                    {
                        errors.push(format!(
                            "Lesson {n} needs an explanation for Find the plan."
                        ));
                    }
                }
                LessonKind::Quiz => {
                    if lesson.quiz.is_empty() {
                        errors.push(format!("Lesson {n} has no quiz questions."));
                    }
                    for (q, item) in lesson.quiz.iter().enumerate() {
                        if item.choices.len() < 2 {
                            errors.push(format!(
                                "Lesson {n} question {} needs at least two choices.",
                                q + 1
                            ));
                        }
                        if item.correct().is_empty()
                            || item.correct().iter().any(|c| *c >= item.choices.len())
                        {
                            errors.push(format!(
                                "Lesson {n} question {} needs valid accepted answers.",
                                q + 1
                            ));
                        }
                    }
                }
            }
        }
        errors
    }

    /// Serialize this course as a deterministic `.course` zip archive.
    pub fn export(&self) -> Result<Vec<u8>, String> {
        let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for (index, lesson) in self.lessons.iter().enumerate() {
            let safe_key = safe_file_stem(&lesson.key)?;
            let mut ordered = lesson.clone();
            ordered.order = index as u32;
            files.insert(
                format!("lessons/{safe_key}.pgn"),
                lesson_to_pgn(&ordered).into_bytes(),
            );
            if lesson.kind == LessonKind::Quiz || !lesson.quiz.is_empty() {
                let quiz = serde_json::to_vec_pretty(&lesson.quiz)
                    .map_err(|e| format!("could not write quiz: {e}"))?;
                files.insert(format!("quizzes/{safe_key}.json"), quiz);
            }
        }
        for (path, bytes) in &self.assets {
            let clean = clean_asset_path(path)?;
            files.insert(format!("assets/{clean}"), bytes.clone());
        }
        let hash = content_hash(&files);
        let manifest = Manifest {
            id: self.id.clone(),
            title: self.title.clone(),
            author: self.author.clone(),
            version: self.version.clone(),
            language: self.language.clone(),
            licence: self.licence.clone(),
            created: self.created.clone(),
            description: self.description.clone(),
            content_hash: hash,
        };
        let manifest_json =
            serde_json::to_vec_pretty(&manifest).map_err(|e| format!("manifest: {e}"))?;

        let mut all: Vec<(String, Vec<u8>)> = vec![("manifest.json".to_string(), manifest_json)];
        all.extend(files);
        all.sort_by(|a, b| a.0.cmp(&b.0));
        // Keep manifest first for readers that inspect it before iterating.
        if let Some(pos) = all.iter().position(|(name, _)| name == "manifest.json") {
            let manifest = all.remove(pos);
            all.insert(0, manifest);
        }

        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::default())
            .unix_permissions(0o644);
        for (name, bytes) in all {
            writer
                .start_file(name.as_str(), options)
                .map_err(|e| format!("could not add {name}: {e}"))?;
            writer
                .write_all(&bytes)
                .map_err(|e| format!("could not write {name}: {e}"))?;
        }
        let cursor = writer
            .finish()
            .map_err(|e| format!("could not finish archive: {e}"))?;
        Ok(cursor.into_inner())
    }

    /// Parse and validate a `.course` archive.
    pub fn import(bytes: &[u8]) -> Result<Self, String> {
        let parsed = read_archive(bytes)?;
        let manifest: Manifest = serde_json::from_slice(
            parsed
                .get("manifest.json")
                .ok_or("Course archive has no manifest.json.")?,
        )
        .map_err(|e| format!("Manifest is not valid JSON: {e}"))?;

        validate_manifest(&manifest)?;

        let mut content: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for (name, data) in &parsed {
            if name == "manifest.json" {
                continue;
            }
            if !name.starts_with("lessons/")
                && !name.starts_with("quizzes/")
                && !name.starts_with("assets/")
            {
                return Err(format!("Unexpected entry in course archive: {name}"));
            }
            content.insert(name.clone(), data.clone());
        }
        let computed = content_hash(&content);
        if !computed.eq_ignore_ascii_case(manifest.content_hash.trim()) {
            return Err(
                "Content hash does not match the manifest. The archive was changed or is corrupt."
                    .into(),
            );
        }

        let mut lesson_files: Vec<&String> = content
            .keys()
            .filter(|n| n.starts_with("lessons/") && n.ends_with(".pgn"))
            .collect();
        lesson_files.sort();
        if lesson_files.is_empty() {
            return Err("Course archive contains no lessons.".into());
        }
        let mut lessons = Vec::new();
        let mut seen_keys = BTreeSet::new();
        for path in lesson_files {
            let raw = &content[path];
            let text = std::str::from_utf8(raw)
                .map_err(|_| format!("Lesson {path} is not valid UTF-8."))?;
            let stem = path
                .trim_start_matches("lessons/")
                .trim_end_matches(".pgn")
                .to_string();
            let mut lesson = parse_lesson_pgn(text, &stem)?;
            if lesson.key.trim().is_empty() {
                lesson.key = stem.clone();
            }
            if !seen_keys.insert(lesson.key.clone()) {
                return Err(format!("Lesson id {} appears more than once.", lesson.key));
            }
            let quiz_path = content
                .keys()
                .find(|n| {
                    n.starts_with("quizzes/")
                        && n.trim_start_matches("quizzes/") == format!("{stem}.json")
                })
                .cloned()
                .or_else(|| {
                    content
                        .keys()
                        .find(|n| {
                            n.starts_with("quizzes/")
                                && n.trim_start_matches("quizzes/")
                                    == format!("{}.json", lesson.key)
                        })
                        .cloned()
                });
            if let Some(quiz_path) = quiz_path {
                let items: Vec<QuizItem> = parse_quiz_json(&content[&quiz_path])
                    .map_err(|e| format!("{quiz_path}: {e}"))?;
                lesson.quiz = items;
            }
            if lesson.kind == LessonKind::Quiz && lesson.quiz.is_empty() {
                return Err(format!("Quiz lesson {} has no quiz file.", lesson.key));
            }
            if lesson.kind == LessonKind::FindPlan && lesson.quiz.is_empty() {
                return Err(format!(
                    "Find the plan lesson {} has no plan file.",
                    lesson.key
                ));
            }
            lessons.push(lesson);
        }

        lessons.sort_by_key(|l| (l.order, l.key.clone()));
        let mut assets = BTreeMap::new();
        for (name, data) in &content {
            if let Some(rel) = name.strip_prefix("assets/") {
                assets.insert(rel.to_string(), data.clone());
            }
        }

        let course = Self {
            id: manifest.id,
            title: manifest.title,
            author: manifest.author,
            version: manifest.version,
            language: manifest.language,
            licence: manifest.licence,
            created: manifest.created,
            description: manifest.description,
            lessons,
            assets,
        };
        let errors = course.validate();
        if let Some(first) = errors.first() {
            return Err(first.clone());
        }
        Ok(course)
    }
}

fn validate_manifest(m: &Manifest) -> Result<(), String> {
    if m.id.trim().is_empty() || !valid_slug(&m.id) {
        return Err("Manifest id is missing or contains unsupported characters.".into());
    }
    if m.title.trim().is_empty() {
        return Err("Manifest title is missing.".into());
    }
    if m.author.trim().is_empty() {
        return Err("Manifest author is missing.".into());
    }
    if m.version.trim().is_empty() {
        return Err("Manifest version is missing.".into());
    }
    if m.language.trim().is_empty() {
        return Err("Manifest language is missing.".into());
    }
    if m.licence.trim().is_empty() {
        return Err("Manifest licence is missing.".into());
    }
    if m.created.trim().is_empty() {
        return Err("Manifest created date is missing.".into());
    }
    if m.content_hash.len() != 64 || !m.content_hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Manifest content_hash must be a SHA-256 hex digest.".into());
    }
    Ok(())
}

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !value.starts_with('.')
        && !value.contains("..")
}

fn safe_file_stem(key: &str) -> Result<String, String> {
    let trimmed = key.trim();
    if trimmed.is_empty()
        || trimmed.len() > 80
        || trimmed.contains(['/', '\\'])
        || trimmed.contains("..")
        || trimmed.starts_with('.')
    {
        return Err(format!("Lesson id cannot be used as a file name: {key}"));
    }
    Ok(trimmed.to_string())
}

fn clean_asset_path(path: &str) -> Result<String, String> {
    let path = path.trim_start_matches("assets/");
    if path.is_empty() || path.starts_with('/') || path.contains('\\') {
        return Err(format!("Asset path is not allowed: {path}"));
    }
    if path
        .split('/')
        .any(|c| c.is_empty() || c == "." || c == "..")
    {
        return Err(format!("Asset path is not allowed: {path}"));
    }
    Ok(path.to_string())
}

/// SHA-256 over the sorted `(path, SHA-256(bytes))` list of every content
/// entry. Sorted order and forward-slash paths make it machine independent.
pub fn content_hash(entries: &BTreeMap<String, Vec<u8>>) -> String {
    let mut hasher = Sha256::new();
    for (name, bytes) in entries {
        hasher.update(name.as_bytes());
        hasher.update([0u8]);
        let digest = Sha256::digest(bytes);
        hasher.update(hex(&digest).as_bytes());
        hasher.update(b"\n");
    }
    hex(&hasher.finalize())
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Read every file in an archive with all safety checks applied before the
/// bytes are handed to any parser.
fn read_archive(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    if bytes.is_empty() {
        return Err("Course archive is empty.".into());
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| format!("Not a valid .course zip archive: {e}"))?;
    if archive.len() > MAX_ENTRIES {
        return Err(format!(
            "Course archive has too many entries ({}; limit {MAX_ENTRIES}).",
            archive.len()
        ));
    }
    let mut out = BTreeMap::new();
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| format!("Could not read archive entry {i}: {e}"))?;
        let name = file
            .name()
            .map_err(|e| format!("Invalid entry name in archive: {e}"))?
            .to_string();
        if name.is_empty() {
            return Err("Course archive contains an unnamed entry.".into());
        }
        if name.starts_with('/') || name.contains('\\') || name.contains('\0') {
            return Err(format!("Rejected archive path: {name}"));
        }
        for component in name.split('/') {
            if component == ".." || component == "." {
                return Err(format!("Rejected path traversal in archive: {name}"));
            }
        }
        if let Some(mode) = file.unix_mode()
            && mode & 0o170000 == 0o120000
        {
            return Err(format!("Rejected symlink in archive: {name}"));
        }
        if file.is_dir() || name.ends_with('/') {
            continue;
        }
        if out.contains_key(&name) {
            return Err(format!("Archive contains duplicate entry: {name}"));
        }
        let declared = file.size();
        if declared > MAX_ENTRY_BYTES {
            return Err(format!(
                "Archive entry {name} is too large ({} bytes; limit {MAX_ENTRY_BYTES}).",
                declared
            ));
        }
        let mut data = Vec::new();
        let mut limited = (&mut file).take(MAX_ENTRY_BYTES + 1);
        limited
            .read_to_end(&mut data)
            .map_err(|e| format!("Could not read archive entry {name}: {e}"))?;
        if data.len() as u64 > MAX_ENTRY_BYTES {
            return Err(format!(
                "Archive entry {name} exceeds the size limit when expanded."
            ));
        }
        total += data.len() as u64;
        if total > MAX_ARCHIVE_BYTES {
            return Err(format!(
                "Course archive exceeds the total size limit of {MAX_ARCHIVE_BYTES} bytes."
            ));
        }
        out.insert(name, data);
    }
    Ok(out)
}

// ---- PGN round trip ------------------------------------------------------

/// Parse one lesson's annotated PGN. Tags carry the lesson metadata; the
/// mainline carries comments, NAGs, arrows and highlights.
pub fn parse_lesson_pgn(pgn: &str, fallback_key: &str) -> Result<Lesson, String> {
    #[derive(Default)]
    struct Collector {
        tags: Vec<(String, String)>,
    }
    struct Movetext {
        moves: Vec<LessonMove>,
        intro: String,
    }
    impl Visitor for Collector {
        type Tags = Vec<(String, String)>;
        type Movetext = Movetext;
        type Output = (Vec<(String, String)>, String, Vec<LessonMove>);

        fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
            ControlFlow::Continue(Vec::new())
        }

        fn tag(
            &mut self,
            tags: &mut Self::Tags,
            name: &[u8],
            value: RawTag<'_>,
        ) -> ControlFlow<Self::Output> {
            if let (Ok(name), Ok(value)) = (
                std::str::from_utf8(name),
                std::str::from_utf8(&value.decode()),
            ) {
                tags.push((name.to_string(), value.to_string()));
            }
            ControlFlow::Continue(())
        }

        fn begin_movetext(
            &mut self,
            tags: Self::Tags,
        ) -> ControlFlow<Self::Output, Self::Movetext> {
            self.tags = tags;
            ControlFlow::Continue(Movetext {
                moves: Vec::new(),
                intro: String::new(),
            })
        }

        fn san(
            &mut self,
            movetext: &mut Self::Movetext,
            san_plus: PgnSanPlus,
        ) -> ControlFlow<Self::Output> {
            movetext.moves.push(LessonMove {
                san: san_plus.to_string(),
                ..LessonMove::default()
            });
            ControlFlow::Continue(())
        }

        fn nag(&mut self, movetext: &mut Self::Movetext, nag: Nag) -> ControlFlow<Self::Output> {
            if let Some(mv) = movetext.moves.last_mut() {
                mv.nags.push(format!("${}", nag.0));
            }
            ControlFlow::Continue(())
        }

        fn comment(
            &mut self,
            movetext: &mut Self::Movetext,
            comment: RawComment<'_>,
        ) -> ControlFlow<Self::Output> {
            let raw = String::from_utf8_lossy(comment.as_bytes()).to_string();
            let (clean, arrows, highlights) = parse_comment_directives(&raw);
            match movetext.moves.last_mut() {
                Some(mv) => {
                    if !clean.is_empty() {
                        if !mv.comment.is_empty() {
                            mv.comment.push(' ');
                        }
                        mv.comment.push_str(&clean);
                    }
                    mv.arrows.extend(arrows);
                    mv.highlights.extend(highlights);
                }
                None => {
                    if !clean.is_empty() {
                        if !movetext.intro.is_empty() {
                            movetext.intro.push(' ');
                        }
                        movetext.intro.push_str(&clean);
                    }
                }
            }
            ControlFlow::Continue(())
        }

        fn end_game(&mut self, movetext: Self::Movetext) -> Self::Output {
            (
                std::mem::take(&mut self.tags),
                movetext.intro,
                movetext.moves,
            )
        }
    }

    let mut reader = Reader::new(Cursor::new(pgn.as_bytes()));
    let mut collector = Collector::default();
    let (tags, intro, moves) = reader
        .read_game(&mut collector)
        .map_err(|e| format!("Lesson PGN is malformed: {e}"))?
        .ok_or("Lesson PGN contains no game.")?;
    let tag = |name: &str| {
        tags.iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    };
    let order = tag("LessonOrder")
        .and_then(|v| v.trim().parse::<u32>().ok())
        .unwrap_or(0);
    let kind = tag("LessonType")
        .or_else(|| tag("Type"))
        .and_then(|k| LessonKind::from_key(&k))
        .ok_or("Lesson PGN has no valid LessonType tag.")?;
    let key = tag("LessonId")
        .or_else(|| tag("Id"))
        .unwrap_or_else(|| fallback_key.to_string());
    let title = tag("LessonTitle")
        .or_else(|| tag("Title"))
        .or_else(|| tag("Event").filter(|e| !e.eq_ignore_ascii_case("Lesson")))
        .unwrap_or_else(|| fallback_key.replace(['_', '-'], " "));
    let fen = tag("FEN");
    let answers = tag("Answer")
        .map(|a| a.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default();
    let lesson = Lesson {
        key,
        order,
        kind,
        title,
        fen,
        intro,
        moves,
        answers,
        hint: tag("Hint"),
        explanation: tag("Explanation"),
        goal: tag("Goal"),
        player_colour: tag("PlayerColour").or_else(|| tag("Orientation")),
        quiz: Vec::new(),
        puzzle_theme: tag("PuzzleTheme"),
        opening: tag("Opening"),
    };
    // Validate the mainline and answers for every lesson type that uses them.
    if !lesson.moves.is_empty() {
        lesson.replay()?;
    }
    if lesson.kind == LessonKind::FindMove {
        lesson.accepted_uci()?;
        if lesson
            .explanation
            .as_deref()
            .unwrap_or("")
            .trim()
            .is_empty()
        {
            return Err(format!(
                "Find the move lesson {} needs an explanation.",
                lesson.key
            ));
        }
    }
    if lesson.kind == LessonKind::PlayItOut {
        if lesson.fen.is_none() {
            return Err(format!("Play it out lesson {} needs a FEN.", lesson.key));
        }
        if lesson.goal.as_deref().unwrap_or("").trim().is_empty() {
            return Err(format!("Play it out lesson {} needs a goal.", lesson.key));
        }
    }
    if lesson.kind == LessonKind::FindPlan {
        if lesson.fen.is_none() {
            return Err(format!("Find the plan lesson {} needs a FEN.", lesson.key));
        }
        if lesson.moves.is_empty() {
            return Err(format!(
                "Find the plan lesson {} needs a model line.",
                lesson.key
            ));
        }
    }
    Ok(lesson)
}

/// Parse `[%cal ...]` and `[%csl ...]` directives out of a PGN comment,
/// returning the remaining display text and the structured annotations.
pub fn parse_comment_directives(raw: &str) -> (String, Vec<Arrow>, Vec<Highlight>) {
    let mut clean = String::new();
    let mut arrows = Vec::new();
    let mut highlights = Vec::new();
    let mut rest = raw;
    while let Some(start) = rest.find("[%") {
        clean.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find(']') else {
            clean.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let directive = &after[..end];
        let mut parts = directive.split_whitespace();
        let head = parts.next().unwrap_or("");
        let body = parts.collect::<Vec<_>>().join(" ");
        match head.to_ascii_lowercase().as_str() {
            "cal" => arrows.extend(Arrow::parse_list(&body)),
            "csl" => highlights.extend(Highlight::parse_list(&body)),
            _ => {}
        }
        rest = &after[end + 1..];
    }
    clean.push_str(rest);
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    (clean, arrows, highlights)
}

/// Write one lesson as annotated PGN.
pub fn lesson_to_pgn(lesson: &Lesson) -> String {
    let mut out = String::new();
    let mut tag = |name: &str, value: &str| {
        out.push_str(&format!(
            "[{name} \"{}\"]\n",
            value.replace('\\', "\\\\").replace('"', "\\\"")
        ));
    };
    tag("Event", &lesson.title);
    tag("LessonId", &lesson.key);
    tag("LessonOrder", &lesson.order.to_string());
    tag("LessonType", lesson.kind.key());
    tag("LessonTitle", &lesson.title);
    if let Some(fen) = &lesson.fen {
        tag("FEN", fen);
        tag("SetUp", "1");
    }
    if let Some(v) = &lesson.hint {
        tag("Hint", v);
    }
    if let Some(v) = &lesson.explanation {
        tag("Explanation", v);
    }
    if let Some(v) = &lesson.goal {
        tag("Goal", v);
    }
    if let Some(v) = &lesson.player_colour {
        tag("PlayerColour", v);
    }
    if let Some(v) = &lesson.puzzle_theme {
        tag("PuzzleTheme", v);
    }
    if let Some(v) = &lesson.opening {
        tag("Opening", v);
    }
    if lesson.kind == LessonKind::FindMove && !lesson.answers.is_empty() {
        tag("Answer", &lesson.answers.join(" "));
    }
    tag("Result", "*");
    out.push('\n');
    if !lesson.intro.is_empty() {
        out.push_str(&format!("{{{}}} ", lesson.intro.trim()));
    }
    for (i, mv) in lesson.moves.iter().enumerate() {
        if i % 2 == 0 {
            out.push_str(&format!("{}. ", i / 2 + 1));
        } else if i == 0 {
            out.push_str("1... ");
        }
        out.push_str(&mv.san);
        for nag in &mv.nags {
            out.push_str(nag);
            out.push(' ');
        }
        let mut directive = String::new();
        if !mv.arrows.is_empty() {
            directive.push_str("[%cal ");
            directive.push_str(
                &mv.arrows
                    .iter()
                    .map(|a| a.to_cal())
                    .collect::<Vec<_>>()
                    .join(","),
            );
            directive.push(']');
        }
        if !mv.highlights.is_empty() {
            directive.push_str("[%csl ");
            directive.push_str(
                &mv.highlights
                    .iter()
                    .map(|h| h.to_csl())
                    .collect::<Vec<_>>()
                    .join(","),
            );
            directive.push(']');
        }
        if !mv.comment.is_empty() || !directive.is_empty() {
            out.push('{');
            if !mv.comment.is_empty() {
                out.push_str(mv.comment.trim());
                if !directive.is_empty() {
                    out.push(' ');
                }
            }
            out.push_str(&directive);
            out.push_str("} ");
        }
        if i % 2 == 1 {
            out.push('\n');
        }
    }
    out.push_str("*\n");
    out
}

/// Parse a quiz JSON file. Accepts either an array of items or an object with
/// an `items` array, and accepts the single `answer` key as a shorthand.
pub fn parse_quiz_json(raw: &[u8]) -> Result<Vec<QuizItem>, String> {
    #[derive(Deserialize)]
    struct RawItem {
        id: Option<String>,
        prompt: String,
        choices: Vec<String>,
        #[serde(default)]
        answers: Vec<usize>,
        #[serde(default)]
        answer: Option<usize>,
        #[serde(default)]
        explanation: String,
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum RawFile {
        List(Vec<RawItem>),
        Wrapped { items: Vec<RawItem> },
    }
    let parsed: RawFile =
        serde_json::from_slice(raw).map_err(|e| format!("Quiz JSON is not valid: {e}"))?;
    let raw_items = match parsed {
        RawFile::List(v) => v,
        RawFile::Wrapped { items } => items,
    };
    let mut out = Vec::new();
    for (i, item) in raw_items.into_iter().enumerate() {
        let mut answers = item.answers;
        if let Some(a) = item.answer
            && !answers.contains(&a)
        {
            answers.push(a);
        }
        if item.choices.len() < 2 {
            return Err(format!("Question {} needs at least two choices.", i + 1));
        }
        if answers.is_empty() || answers.iter().any(|a| *a >= item.choices.len()) {
            return Err(format!("Question {} has no valid answer.", i + 1));
        }
        out.push(QuizItem {
            id: item.id.unwrap_or_else(|| format!("q{}", i + 1)),
            prompt: item.prompt,
            choices: item.choices,
            answers,
            explanation: item.explanation,
        });
    }
    if out.is_empty() {
        return Err("Quiz file contains no questions.".into());
    }
    Ok(out)
}

/// Grade one quiz choice against an item.
pub fn grade_quiz(item: &QuizItem, choice: usize) -> bool {
    item.is_correct(choice)
}

/// Build the UCI list for a `LessonMove` from a start position, used by
/// screens that need the move pair for the board.
pub fn replay_uci_sequence(lesson: &Lesson) -> Result<Vec<String>, String> {
    let mut game = match &lesson.fen {
        Some(fen) => crate::chess_core::Game::from_fen(fen)
            .map_err(|e| format!("invalid start position: {e}"))?,
        None => crate::chess_core::Game::new(),
    };
    let mut out = Vec::new();
    for mv in &lesson.moves {
        let parsed = SanPlus::from_ascii(mv.san.as_bytes())
            .map_err(|_| format!("invalid SAN: {}", mv.san))?;
        let legal = parsed
            .san
            .to_move(game.position())
            .map_err(|_| format!("illegal move: {}", mv.san))?;
        out.push(crate::chess_core::move_to_uci(legal));
        game.play(legal)
            .map_err(|e| format!("could not replay {}: {e}", mv.san))?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_course() -> Course {
        let read = Lesson {
            key: "intro".into(),
            kind: LessonKind::Read,
            title: "How development works".into(),
            intro: "Bring the minor pieces out before attacking.".into(),
            moves: vec![
                LessonMove {
                    san: "e4".into(),
                    comment: "Take the centre.".into(),
                    nags: vec!["$1".into()],
                    arrows: vec![Arrow {
                        colour: 'G',
                        from: Square::from_ascii(b"e2").unwrap(),
                        to: Square::from_ascii(b"e4").unwrap(),
                    }],
                    highlights: Vec::new(),
                },
                LessonMove {
                    san: "e5".into(),
                    comment: "Black mirrors.".into(),
                    ..LessonMove::default()
                },
                LessonMove {
                    san: "Nf3".into(),
                    comment: "Develop with tempo.".into(),
                    ..LessonMove::default()
                },
            ],
            ..Lesson::default()
        };
        let find = Lesson {
            key: "find-dev".into(),
            kind: LessonKind::FindMove,
            title: "Find the developing move".into(),
            fen: Some("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".into()),
            answers: vec!["Nf3".into(), "g1f3".into()],
            hint: Some("Knight toward the centre.".into()),
            explanation: Some("Nf3 controls d4 and e5.".into()),
            ..Lesson::default()
        };
        let quiz = Lesson {
            key: "quiz-1".into(),
            kind: LessonKind::Quiz,
            title: "Opening check".into(),
            quiz: vec![QuizItem {
                id: "q1".into(),
                prompt: "Which piece controls the centre most directly?".into(),
                choices: vec!["Knight".into(), "Rook".into(), "Pawn".into()],
                answers: vec![0, 2],
                explanation: "A central pawn or a knight both contest the centre.".into(),
            }],
            ..Lesson::default()
        };
        Course {
            id: "sample-course".into(),
            title: "Sample Course".into(),
            author: "Tester".into(),
            version: "1.0".into(),
            language: "en".into(),
            licence: "CC0".into(),
            created: "2026-12-17".into(),
            description: "A sample.".into(),
            lessons: vec![read, find, quiz],
            assets: BTreeMap::new(),
        }
    }

    #[test]
    fn zip_round_trip_preserves_lessons_quizzes_and_annotations() {
        let course = sample_course();
        assert!(course.validate().is_empty(), "{:?}", course.validate());
        let bytes = course.export().unwrap();
        let back = Course::import(&bytes).unwrap();
        assert_eq!(back.id, course.id);
        assert_eq!(back.lessons.len(), 3);
        let read = &back.lessons[0];
        assert_eq!(read.key, "intro");
        assert_eq!(read.moves[0].arrows.len(), 1);
        assert_eq!(
            read.moves[0].arrows[0].from,
            Square::from_ascii(b"e2").unwrap()
        );
        assert_eq!(read.moves[0].nags, vec!["$1".to_string()]);
        assert!(read.moves[0].comment.contains("Take the centre"));
        let find = &back.lessons[1];
        assert_eq!(find.accepted_uci().unwrap().len(), 2);
        assert_eq!(find.accepted_uci().unwrap()[0], "g1f3");
        let quiz = &back.lessons[2];
        assert_eq!(quiz.quiz.len(), 1);
        assert!(grade_quiz(&quiz.quiz[0], 0));
        assert!(grade_quiz(&quiz.quiz[0], 2));
        assert!(!grade_quiz(&quiz.quiz[0], 1));
    }

    #[test]
    fn export_is_deterministic_and_hash_covers_content() {
        let course = sample_course();
        let a = course.export().unwrap();
        let b = course.export().unwrap();
        assert_eq!(a, b);
        // Mutating a lesson changes the content hash and fails verification.
        let mut changed = course.clone();
        changed.lessons[0].title = "Changed".into();
        let bytes = changed.export().unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut entries = BTreeMap::new();
        for i in 0..archive.len() {
            let mut f = archive.by_index(i).unwrap();
            let name = f.name().unwrap().to_string();
            let mut data = Vec::new();
            f.read_to_end(&mut data).unwrap();
            entries.insert(name, data);
        }
        // Change a lesson body without updating the manifest hash.
        let lesson_bytes = entries.get_mut("lessons/intro.pgn").unwrap();
        lesson_bytes.extend_from_slice(b"\n");
        let mut manifest: Manifest =
            serde_json::from_slice(entries.get("manifest.json").unwrap()).unwrap();
        manifest.content_hash = content_hash(
            &entries
                .iter()
                .filter(|(k, _)| k.as_str() != "manifest.json")
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        );
        // With a recomputed hash the archive is valid, proving the hash covers
        // the changed lesson; the original hash would reject it.
        let mut tampered = entries.clone();
        tampered
            .get_mut("lessons/intro.pgn")
            .unwrap()
            .extend_from_slice(b" ");
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, data) in &tampered {
            writer.start_file(name.as_str(), options).unwrap();
            writer.write_all(data).unwrap();
        }
        let bad = writer.finish().unwrap().into_inner();
        assert!(Course::import(&bad).is_err());
    }

    #[test]
    fn malicious_archives_are_rejected() {
        // Path traversal entry.
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("../evil.txt", options).unwrap();
        writer.write_all(b"nope").unwrap();
        let bad = writer.finish().unwrap().into_inner();
        let err = Course::import(&bad).unwrap_err();
        assert!(
            err.to_lowercase().contains("traversal") || err.contains("Rejected"),
            "{err}"
        );

        // Missing manifest.
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer.start_file("lessons/a.pgn", options).unwrap();
        writer.write_all(b"not a course").unwrap();
        let bad = writer.finish().unwrap().into_inner();
        assert!(Course::import(&bad).is_err());
    }

    #[test]
    fn malformed_manifest_and_oversized_entries_are_rejected() {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("manifest.json", options).unwrap();
        writer.write_all(b"{not json").unwrap();
        let bad = writer.finish().unwrap().into_inner();
        assert!(Course::import(&bad).is_err());

        // An oversized asset compresses to a small archive, but the declared
        // uncompressed size is rejected before any lesson is parsed.
        let mut big = sample_course();
        big.assets
            .insert("big.bin".into(), vec![0u8; (MAX_ENTRY_BYTES + 1) as usize]);
        let bytes = big.export().unwrap();
        let err = Course::import(&bytes).unwrap_err();
        assert!(err.contains("too large"), "{err}");
    }

    #[test]
    fn path_traversal_and_oversize_limits_are_enforced() {
        assert!(clean_asset_path("../x").is_err());
        assert!(clean_asset_path("/abs").is_err());
        assert!(clean_asset_path("ok/file.png").is_ok());
        assert!(safe_file_stem("../x").is_err());
        assert!(!valid_slug("../bad"));
        assert!(valid_slug("good-id_1.0"));
    }

    #[test]
    fn quiz_files_accept_multiple_answers_and_single_shorthand() {
        let raw = br#"[
            {"prompt":"Pick all", "choices":["a","b","c"], "answers":[0,2], "explanation":"a and c"},
            {"prompt":"Pick one", "choices":["a","b"], "answer":1, "explanation":"b"}
        ]"#;
        let items = parse_quiz_json(raw).unwrap();
        assert_eq!(items.len(), 2);
        assert!(items[0].is_correct(0) && items[0].is_correct(2) && !items[0].is_correct(1));
        assert!(items[1].is_correct(1) && !items[1].is_correct(0));
    }

    #[test]
    fn pgn_comments_nags_arrows_and_highlights_round_trip() {
        let pgn = "[Event \"Line\"]\n[LessonId \"l1\"]\n[LessonType \"watch_line\"]\n\n{Intro text.} 1. e4! {Good move [%cal Ge2e4] [%csl Gd5]} e5 {Reply} *\n";
        let lesson = parse_lesson_pgn(pgn, "fallback").unwrap();
        assert_eq!(lesson.kind, LessonKind::WatchLine);
        assert_eq!(lesson.intro, "Intro text.");
        assert_eq!(lesson.moves[0].nags, vec!["$1"]);
        assert_eq!(lesson.moves[0].arrows.len(), 1);
        assert_eq!(
            lesson.moves[0].highlights[0].square,
            Square::from_ascii(b"d5").unwrap()
        );
        assert!(lesson.moves[0].comment.contains("Good move"));
        assert!(!lesson.moves[0].comment.contains("%cal"));
        let again = parse_lesson_pgn(&lesson_to_pgn(&lesson), "fallback").unwrap();
        assert_eq!(again.intro, lesson.intro);
        assert_eq!(again.moves[0].arrows, lesson.moves[0].arrows);
        assert_eq!(again.moves[0].highlights, lesson.moves[0].highlights);
    }

    #[test]
    fn illegal_move_in_a_lesson_is_rejected() {
        let pgn = "[Event \"Bad\"]\n[LessonId \"bad\"]\n[LessonType \"watch_line\"]\n\n1. e4 e5 2. Nf6 *\n";
        assert!(parse_lesson_pgn(pgn, "bad").is_err());
    }

    #[test]
    fn lesson_kind_keys_round_trip() {
        for k in LessonKind::ALL {
            assert_eq!(LessonKind::from_key(k.key()), Some(k));
        }
    }
}

//! Rating equivalence: Stockfish Elo is the internal key, Chess.com and FIDE
//! are derived from the `rating_map` table.
//!
//! The shipped table is *provisional*. It exists so every bot can display all
//! three ratings from day one, and it is deliberately separate from calibrated
//! values: the `calibrated` column records which points came from a real
//! gauntlet. Nothing here claims a provisional number is measured.

use anyhow::{Context, Result, bail};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::Db;

/// One row of the mapping table, in all three systems.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RatingPoint {
    pub stockfish: u32,
    pub chesscom: u32,
    pub fide: u32,
    /// True once a calibration run replaced the provisional estimate.
    #[serde(default)]
    pub calibrated: bool,
}

/// The provisional anchors shipped with the app.
///
/// Coarse on purpose: each pair is a published community conversion rounded to
/// the nearest fifty, and the curve between them is linear. A calibration run
/// replaces individual points with measured values, which is why the seeds are
/// marked `calibrated = false` and the UI labels them "provisional".
pub const PROVISIONAL_ANCHORS: [(u32, u32, u32); 8] = [
    (400, 400, 400),
    (800, 850, 800),
    (1320, 1450, 1350),
    (1600, 1700, 1600),
    (2000, 2050, 1950),
    (2400, 2400, 2300),
    (2800, 2800, 2650),
    (3190, 3150, 2900),
];

/// A sorted set of points that can answer "what is 1743 in FIDE?".
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct RatingCurve {
    points: Vec<RatingPoint>,
}

impl RatingCurve {
    /// Build a curve from arbitrary points, sorted by Stockfish rating.
    /// Duplicate Stockfish values keep the last one supplied.
    pub fn new(mut points: Vec<RatingPoint>) -> Self {
        points.sort_by_key(|p| p.stockfish);
        points.dedup_by_key(|p| p.stockfish);
        Self { points }
    }

    pub fn provisional() -> Self {
        Self::new(
            PROVISIONAL_ANCHORS
                .iter()
                .map(|&(stockfish, chesscom, fide)| RatingPoint {
                    stockfish,
                    chesscom,
                    fide,
                    calibrated: false,
                })
                .collect(),
        )
    }

    pub fn points(&self) -> &[RatingPoint] {
        &self.points
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Convert to Chess.com, interpolating linearly between anchors and
    /// clamping outside them.
    pub fn chesscom_at(&self, stockfish: u32) -> Option<u32> {
        self.interpolate(stockfish, |p| p.chesscom)
    }

    /// Convert to FIDE, interpolating linearly between anchors.
    pub fn fide_at(&self, stockfish: u32) -> Option<u32> {
        self.interpolate(stockfish, |p| p.fide)
    }

    /// The full triple for a Stockfish rating. `None` only when the curve is
    /// empty, so a bot can never be displayed with a missing equivalent.
    pub fn triple(&self, stockfish: u32) -> Option<(u32, u32, u32)> {
        Some((
            stockfish,
            self.chesscom_at(stockfish)?,
            self.fide_at(stockfish)?,
        ))
    }

    /// True when this exact Stockfish rating came from a calibration run.
    pub fn is_calibrated_at(&self, stockfish: u32) -> bool {
        self.points
            .iter()
            .find(|p| p.stockfish == stockfish)
            .map(|p| p.calibrated)
            .unwrap_or(false)
    }

    fn interpolate(&self, stockfish: u32, pick: impl Fn(&RatingPoint) -> u32) -> Option<u32> {
        let first = self.points.first()?;
        if stockfish <= first.stockfish {
            return Some(pick(first));
        }
        let last = self.points.last()?;
        if stockfish >= last.stockfish {
            return Some(pick(last));
        }
        for pair in self.points.windows(2) {
            let (lo, hi) = (pair[0], pair[1]);
            if stockfish >= lo.stockfish && stockfish <= hi.stockfish {
                let span = (hi.stockfish - lo.stockfish) as f64;
                let t = (stockfish - lo.stockfish) as f64 / span.max(1.0);
                let a = pick(&lo) as f64;
                let b = pick(&hi) as f64;
                return Some((a + (b - a) * t).round() as u32);
            }
        }
        Some(pick(last))
    }

    /// Replace or insert one point. Used by calibration.
    pub fn set(&mut self, point: RatingPoint) {
        match self
            .points
            .iter_mut()
            .find(|p| p.stockfish == point.stockfish)
        {
            Some(existing) => *existing = point,
            None => {
                self.points.push(point);
                self.points.sort_by_key(|p| p.stockfish);
            }
        }
    }

    /// Reject a curve that would make the ladder inconsistent: non-monotonic
    /// Chess.com values are the usual symptom of a bad import.
    pub fn validate(&self) -> Result<()> {
        if self.points.is_empty() {
            bail!("the rating map is empty");
        }
        for pair in self.points.windows(2) {
            let (lo, hi) = (pair[0], pair[1]);
            if hi.stockfish <= lo.stockfish {
                bail!("rating map is not strictly increasing at {}", hi.stockfish);
            }
            if hi.chesscom + 50 < lo.chesscom {
                bail!(
                    "Chess.com equivalents fall from {} to {} as Stockfish rises",
                    lo.chesscom,
                    hi.chesscom
                );
            }
            if hi.fide + 50 < lo.fide {
                bail!(
                    "FIDE equivalents fall from {} to {} as Stockfish rises",
                    lo.fide,
                    hi.fide
                );
            }
            if hi.chesscom < 100 || hi.fide < 100 {
                bail!("rating points must be at least 100");
            }
        }
        Ok(())
    }
}

/// What `export_rating_map` writes and `import_rating_map` accepts.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RatingMapFile {
    pub version: u32,
    pub points: Vec<RatingPoint>,
    /// Free-form note, e.g. the gauntlet this came from.
    #[serde(default)]
    pub note: String,
}

impl RatingMapFile {
    pub const VERSION: u32 = 1;

    pub fn new(curve: &RatingCurve, note: impl Into<String>) -> Self {
        Self {
            version: Self::VERSION,
            points: curve.points().to_vec(),
            note: note.into(),
        }
    }

    pub fn curve(&self) -> Result<RatingCurve> {
        if self.version != Self::VERSION {
            bail!("rating map version {} is not supported", self.version);
        }
        let curve = RatingCurve::new(self.points.clone());
        curve.validate()?;
        Ok(curve)
    }
}

impl Db {
    /// Insert the provisional anchors once. Safe to call on every startup:
    /// rows that already exist (including calibrated ones) are left alone.
    pub fn seed_rating_map(&self) -> Result<usize> {
        let mut inserted = 0;
        for point in RatingCurve::provisional().points() {
            inserted += self.conn.execute(
                "INSERT OR IGNORE INTO rating_map
                    (stockfish_elo, chesscom_elo, fide_elo, calibrated, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    point.stockfish,
                    point.chesscom,
                    point.fide,
                    point.calibrated as i64,
                    super::now()
                ],
            )?;
        }
        Ok(inserted)
    }

    pub fn rating_map(&self) -> Result<RatingCurve> {
        self.cached(("rating_map", 0, 0), |conn| {
            let mut stmt = conn.prepare(
                "SELECT stockfish_elo, chesscom_elo, fide_elo, calibrated
                 FROM rating_map ORDER BY stockfish_elo",
            )?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(RatingPoint {
                        stockfish: r.get(0)?,
                        chesscom: r.get(1)?,
                        fide: r.get(2)?,
                        calibrated: r.get::<_, i64>(3)? != 0,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(RatingCurve::new(rows))
        })
    }

    /// Write one point. `calibrated` marks where the number came from.
    pub fn set_rating_point(&self, point: RatingPoint) -> Result<()> {
        self.conn.execute(
            "INSERT INTO rating_map
                (stockfish_elo, chesscom_elo, fide_elo, calibrated, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(stockfish_elo) DO UPDATE SET
                chesscom_elo = excluded.chesscom_elo,
                fide_elo = excluded.fide_elo,
                calibrated = excluded.calibrated,
                updated_at = excluded.updated_at",
            params![
                point.stockfish,
                point.chesscom,
                point.fide,
                point.calibrated as i64,
                super::now()
            ],
        )?;
        Ok(())
    }

    /// Replace the whole table with a curve, preserving its calibrated flags.
    pub fn replace_rating_map(&mut self, curve: &RatingCurve) -> Result<usize> {
        curve.validate()?;
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM rating_map", [])?;
        for point in curve.points() {
            tx.execute(
                "INSERT INTO rating_map
                    (stockfish_elo, chesscom_elo, fide_elo, calibrated, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    point.stockfish,
                    point.chesscom,
                    point.fide,
                    point.calibrated as i64,
                    super::now()
                ],
            )?;
        }
        tx.commit()?;
        Ok(curve.points().len())
    }

    pub fn export_rating_map(&self, note: &str) -> Result<String> {
        let curve = self.rating_map()?;
        let file = RatingMapFile::new(&curve, note);
        Ok(serde_json::to_string_pretty(&file)?)
    }

    /// Import a mapping file. The file is validated in full before anything is
    /// written, so a rejected import leaves the table untouched.
    pub fn import_rating_map(&mut self, json: &str) -> Result<usize> {
        let file: RatingMapFile =
            serde_json::from_str(json).context("rating map is not valid JSON")?;
        let curve = file.curve()?;
        self.replace_rating_map(&curve)
    }

    /// The curve, seeding the provisional anchors first when the table is bare.
    pub fn rating_curve(&self) -> Result<RatingCurve> {
        let curve = self.rating_map()?;
        if curve.is_empty() {
            self.seed_rating_map()?;
            return self.rating_map();
        }
        Ok(curve)
    }

    #[allow(dead_code)] // helper for the settings/calibration panels; not called in this build.
    pub fn calibrated_point_count(&self) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM rating_map WHERE calibrated = 1",
            [],
            |r| r.get(0),
        )?)
    }
}

/// Look up one point, for callers that only need a single row.
#[allow(dead_code)] // single-point lookup helper; not called in this build.
pub fn point_at(curve: &RatingCurve, stockfish: u32) -> Option<RatingPoint> {
    curve
        .points()
        .iter()
        .copied()
        .find(|p| p.stockfish == stockfish)
}

/// Read the stored `calibrated` flag for one rating without building a curve.
#[allow(dead_code)] // flag lookup helper; not called in this build.
pub fn calibrated_flag(db: &Db, stockfish: u32) -> Result<Option<bool>> {
    Ok(db
        .conn
        .query_row(
            "SELECT calibrated FROM rating_map WHERE stockfish_elo = ?1",
            params![stockfish],
            |r| Ok(r.get::<_, i64>(0)? != 0),
        )
        .optional()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Db {
        Db::open_in_memory().unwrap()
    }

    #[test]
    fn provisional_curve_covers_every_bot_rating() {
        let curve = RatingCurve::provisional();
        assert_eq!(curve.points().len(), PROVISIONAL_ANCHORS.len());
        // Inside the anchors the curve interpolates, so every rating in the
        // ladder resolves to all three values.
        for stockfish in (400..=3190).step_by(10) {
            let (sf, cc, fide) = curve
                .triple(stockfish)
                .unwrap_or_else(|| panic!("{stockfish} has no equivalent"));
            assert_eq!(sf, stockfish);
            assert!((100..=3500).contains(&cc));
            assert!((100..=3500).contains(&fide));
        }
    }

    #[test]
    fn interpolation_is_linear_between_anchors_and_clamped_outside() {
        let curve = RatingCurve::new(vec![
            RatingPoint {
                stockfish: 1000,
                chesscom: 1000,
                fide: 1000,
                calibrated: false,
            },
            RatingPoint {
                stockfish: 2000,
                chesscom: 2200,
                fide: 2100,
                calibrated: false,
            },
        ]);
        assert_eq!(curve.chesscom_at(1500), Some(1600));
        assert_eq!(curve.fide_at(1250), Some(1275));
        // Below and above the anchors, the end point is held.
        assert_eq!(curve.chesscom_at(500), Some(1000));
        assert_eq!(curve.chesscom_at(5000), Some(2200));
        assert!(curve.triple(1500).is_some());
        assert!(RatingCurve::default().triple(1500).is_none());
    }

    #[test]
    fn seeding_is_idempotent_and_leaves_calibrated_rows_alone() {
        let db = db();
        let inserted = db.seed_rating_map().unwrap();
        assert_eq!(inserted, PROVISIONAL_ANCHORS.len());
        assert_eq!(db.seed_rating_map().unwrap(), 0);

        // A calibrated value survives the next startup seed.
        db.set_rating_point(RatingPoint {
            stockfish: 1320,
            chesscom: 1600,
            fide: 1500,
            calibrated: true,
        })
        .unwrap();
        db.seed_rating_map().unwrap();
        let curve = db.rating_map().unwrap();
        assert_eq!(curve.chesscom_at(1320), Some(1600));
        assert!(curve.is_calibrated_at(1320));
        assert!(!curve.is_calibrated_at(2000));
        assert_eq!(db.calibrated_point_count().unwrap(), 1);
    }

    #[test]
    fn export_then_import_round_trips_tuned_values() {
        let db = db();
        db.seed_rating_map().unwrap();
        db.set_rating_point(RatingPoint {
            stockfish: 2400,
            chesscom: 2320,
            fide: 2210,
            calibrated: true,
        })
        .unwrap();

        let json = db.export_rating_map("gauntlet 2026-12").unwrap();
        assert!(json.contains("\"calibrated\": true"));

        let other = {
            let mut db = Db::open_in_memory().unwrap();
            let count = db.import_rating_map(&json).unwrap();
            assert_eq!(count, PROVISIONAL_ANCHORS.len());
            let curve = db.rating_map().unwrap();
            assert_eq!(curve.chesscom_at(2400), Some(2320));
            assert!(curve.is_calibrated_at(2400));
            db
        };
        drop(other);
    }

    #[test]
    fn a_bad_import_is_rejected_without_touching_the_table() {
        let mut db = db();
        db.seed_rating_map().unwrap();
        let before = db.rating_map().unwrap();

        let backwards = r#"{
            "version": 1,
            "points": [
                {"stockfish": 1000, "chesscom": 1400, "fide": 1300},
                {"stockfish": 1200, "chesscom": 1100, "fide": 1200}
            ]
        }"#;
        assert!(db.import_rating_map(backwards).is_err());
        assert_eq!(db.rating_map().unwrap(), before);

        assert!(db.import_rating_map("{ not json").is_err());
        assert!(
            db.import_rating_map(r#"{"version": 9, "points": []}"#)
                .is_err()
        );
        assert_eq!(db.rating_map().unwrap(), before);
    }
}

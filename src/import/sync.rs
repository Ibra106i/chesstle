//! One sync of one linked account.
//!
//! The driver owns the order of operations: ask the platform what it has, read
//! it oldest-to-newest, store each game as it arrives, and record what
//! happened. It never holds a month or an account in memory (Chess.com's
//! monthly array is walked element by element and Lichess's export is read line
//! by line), so a large account costs one game's worth of memory.
//!
//! Three promises shape the code:
//!
//! * A game is stored once. The insert is guarded by the database's unique
//!   index, and a duplicate is counted and reported, never hidden.
//! * An interruption loses nothing already stored. Games are inserted as they
//!   are read, and the run row is marked interrupted on the next launch.
//! * A filter is the same filter the review queue uses: [`ImportFilters`] is
//!   applied here to the parsed game, not re-expressed as a request parameter.

use std::io::BufRead;

use crate::data::Db;
use crate::data::library::InsertOutcome;

use super::chesscom;
use super::http::{RetryPolicy, Transport, get_with_retry};
use super::lichess::{self, PgnSplitter, StreamFormat};
use super::{
    Cancel, GameFacts, ImportError, ImportFilters, ImportedGame, Platform, SyncOutcome,
    SyncProgress, TimeClass,
};

/// Which account to sync, and where its previous sync stopped.
#[derive(Clone, Debug)]
pub struct AccountTarget {
    pub account_id: i64,
    pub platform: Platform,
    pub username: String,
    /// The account's `last_sync_at`, used as the incremental cursor.
    pub since: Option<i64>,
}

/// How one sync should behave.
#[derive(Clone, Debug)]
pub struct SyncConfig<'a> {
    pub target: AccountTarget,
    pub filters: ImportFilters,
    /// A Lichess token, when the profile has one. Never logged.
    pub token: Option<&'a str>,
    /// Which Lichess export to read. NDJSON carries the platform's own ratings
    /// and speed; PGN is the fallback the API also offers.
    pub format: StreamFormat,
    pub policy: RetryPolicy,
}

impl<'a> SyncConfig<'a> {
    pub fn new(target: AccountTarget) -> Self {
        Self {
            target,
            filters: ImportFilters::default(),
            token: None,
            format: StreamFormat::NdJson,
            policy: RetryPolicy::default(),
        }
    }
}

/// Sync one account into one profile.
///
/// `on_progress` is called as games are read, so the interface can show a live
/// count instead of a spinner. Cancellation is checked between games and inside
/// the HTTP retry loop.
pub fn sync_account(
    db: &Db,
    profile_id: i64,
    config: &SyncConfig<'_>,
    transport: &dyn Transport,
    cancel: &Cancel,
    on_progress: &mut dyn FnMut(SyncProgress),
) -> Result<SyncOutcome, ImportError> {
    let target = &config.target;
    let run_id = db
        .start_sync_run(profile_id, target.account_id, target.platform)
        .map_err(storage)?;

    let mut outcome = SyncOutcome::default();
    let mut progress = SyncProgress {
        account_id: target.account_id,
        ..SyncProgress::default()
    };

    let result = match target.platform {
        Platform::ChessCom => chesscom_sync(
            db,
            profile_id,
            config,
            transport,
            cancel,
            run_id,
            &mut outcome,
            &mut progress,
            on_progress,
        ),
        Platform::Lichess => lichess_sync(
            db,
            profile_id,
            config,
            transport,
            cancel,
            run_id,
            &mut outcome,
            &mut progress,
            on_progress,
        ),
    };

    match &result {
        Ok(()) => {
            // Only a run that reached the end advances the cursor. A failed or
            // cancelled run leaves it where it was, so the next attempt
            // re-reads the same window and dedupes what it already stored.
            let when = crate::data::now();
            let _ = db.mark_account_synced(profile_id, target.account_id, when);
            finish(db, run_id, "done", &outcome, None);
        }
        Err(ImportError::Cancelled) => {
            finish(db, run_id, "cancelled", &outcome, Some("Cancelled."));
        }
        Err(e) => {
            finish(db, run_id, "failed", &outcome, Some(&e.message()));
        }
    }

    result.map(|()| outcome)
}

fn finish(db: &Db, run_id: i64, status: &str, outcome: &SyncOutcome, error: Option<&str>) {
    let _ = db.finish_sync_run(
        run_id,
        status,
        outcome.seen as i64,
        outcome.added as i64,
        (outcome.duplicates + outcome.filtered + outcome.malformed) as i64,
        error,
    );
}

fn storage(e: anyhow::Error) -> ImportError {
    ImportError::Storage(e.to_string())
}

/// Chess.com: archives, then months oldest-to-newest, then the current ratings.
#[allow(clippy::too_many_arguments)] // one platform sync loop; progress and outcome are separate outputs.
fn chesscom_sync(
    db: &Db,
    profile_id: i64,
    config: &SyncConfig<'_>,
    transport: &dyn Transport,
    cancel: &Cancel,
    _run_id: i64,
    outcome: &mut SyncOutcome,
    progress: &mut SyncProgress,
    on_progress: &mut dyn FnMut(SyncProgress),
) -> Result<(), ImportError> {
    let target = &config.target;
    let months = chesscom::archives(transport, &target.username, cancel, config.policy)?;
    // The cursor and any explicit "since" filter both narrow the window; the
    // later of the two is the one that can contain something new.
    let since = match (target.since, config.filters.since) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    let months = chesscom::months_since(&months, since);

    for month in &months {
        if cancel.is_cancelled() {
            return Err(ImportError::Cancelled);
        }
        progress.stage = month.label();
        on_progress(progress.clone());

        let mut stream = chesscom::month_stream(transport, month, cancel, config.policy)?;
        loop {
            if cancel.is_cancelled() {
                return Err(ImportError::Cancelled);
            }
            let element = match stream.next_element() {
                Ok(Some(element)) => element,
                Ok(None) => break,
                Err(error) => {
                    // A truncated month must fail the run, not be reported as
                    // success: the cursor may only advance once the whole
                    // window was read. Games already stored stay, and the next
                    // attempt re-reads the month and dedupes them.
                    return Err(ImportError::Parse(format!(
                        "the month was truncated: {error}"
                    )));
                }
            };
            outcome.seen += 1;
            match chesscom::parse_game(&element, &target.username) {
                Ok(Some(game)) => {
                    store(db, profile_id, target, &game, &config.filters, outcome)?;
                }
                // A variant or a game with no PGN: counted, not stored.
                Ok(None) => outcome.filtered += 1,
                Err(_) => outcome.malformed += 1,
            }
            progress.seen = outcome.seen;
            progress.added = outcome.added;
            progress.skipped = outcome.duplicates + outcome.filtered + outcome.malformed;
            on_progress(progress.clone());
            if reached_max(&config.filters, outcome) {
                break;
            }
        }
        if reached_max(&config.filters, outcome) {
            break;
        }
    }

    // Ratings are history the review screens can show, but a failure here must
    // not throw away games that were imported successfully.
    progress.stage = "ratings".into();
    on_progress(progress.clone());
    match chesscom::ratings(transport, &target.username, cancel, config.policy) {
        Ok(ratings) => {
            db.record_ratings(profile_id, target.account_id, &ratings)
                .map_err(storage)?;
            outcome.ratings = ratings.len() as u32;
        }
        Err(ImportError::Cancelled) => return Err(ImportError::Cancelled),
        Err(e) => outcome.warning = Some(format!("Ratings were not updated: {}", e.message())),
    }
    Ok(())
}

/// Lichess: one streamed export, read to the end.
#[allow(clippy::too_many_arguments)] // one platform sync loop; progress and outcome are separate outputs.
fn lichess_sync(
    db: &Db,
    profile_id: i64,
    config: &SyncConfig<'_>,
    transport: &dyn Transport,
    cancel: &Cancel,
    _run_id: i64,
    outcome: &mut SyncOutcome,
    progress: &mut SyncProgress,
    on_progress: &mut dyn FnMut(SyncProgress),
) -> Result<(), ImportError> {
    let target = &config.target;
    // The export is narrowed by the later of the cursor and the filter, then
    // filtered again locally when each game is parsed.
    let mut filters = config.filters.clone();
    filters.since = match (target.since, filters.since) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    let url = lichess::export_url(&target.username, &filters);
    let headers = lichess::auth_headers(config.token, config.format);

    progress.stage = if config.format == StreamFormat::NdJson {
        "streaming games".into()
    } else {
        "streaming PGN".into()
    };
    on_progress(progress.clone());

    let response = get_with_retry(transport, &url, &headers, cancel, config.policy)?;
    let reader = response.body;
    // The export is sorted oldest-first, so the last game with a rating is the
    // current one.
    let mut newest_rating: Option<(String, i64)> = None;

    match config.format {
        StreamFormat::NdJson => {
            let mut reader = reader;
            let mut line = String::new();
            loop {
                if cancel.is_cancelled() {
                    return Err(ImportError::Cancelled);
                }
                line.clear();
                let read = reader
                    .read_line(&mut line)
                    .map_err(|e| ImportError::Network(e.to_string()))?;
                if read == 0 {
                    break;
                }
                if line.trim().is_empty() {
                    continue;
                }
                outcome.seen += 1;
                match lichess::parse_game(&line, &target.username) {
                    Ok(Some(game)) => {
                        if let Some(rating) = game.player_elo() {
                            newest_rating = Some((
                                game.time_class
                                    .map(TimeClass::key)
                                    .unwrap_or("overall")
                                    .to_string(),
                                rating,
                            ));
                        }
                        store(db, profile_id, target, &game, &config.filters, outcome)?;
                    }
                    Ok(None) => outcome.filtered += 1,
                    Err(_) => outcome.malformed += 1,
                }
                progress.seen = outcome.seen;
                progress.added = outcome.added;
                progress.skipped = outcome.duplicates + outcome.filtered + outcome.malformed;
                on_progress(progress.clone());
                if reached_max(&config.filters, outcome) {
                    break;
                }
            }
        }
        StreamFormat::Pgn => {
            let mut splitter = PgnSplitter::new(reader);
            loop {
                if cancel.is_cancelled() {
                    return Err(ImportError::Cancelled);
                }
                let pgn = match splitter.next_game() {
                    Ok(Some(pgn)) => pgn,
                    Ok(None) => break,
                    Err(e) => return Err(ImportError::Network(e)),
                };
                outcome.seen += 1;
                match lichess::parse_pgn_game(&pgn, &target.username) {
                    Some(game) => {
                        store(db, profile_id, target, &game, &config.filters, outcome)?;
                    }
                    None => outcome.malformed += 1,
                }
                progress.seen = outcome.seen;
                progress.added = outcome.added;
                progress.skipped = outcome.duplicates + outcome.filtered + outcome.malformed;
                on_progress(progress.clone());
                if reached_max(&config.filters, outcome) {
                    break;
                }
            }
        }
    }

    // Lichess's export carries each game's ratings; a separate history call
    // would be a second pass over the account, so the rating is taken from the
    // newest game the stream produced.
    if let Some((category, rating)) = newest_rating {
        db.record_ratings(profile_id, target.account_id, &[(category, rating)])
            .map_err(storage)?;
        outcome.ratings = 1;
    }
    Ok(())
}

/// Store one parsed game, or count why it was not stored.
fn store(
    db: &Db,
    profile_id: i64,
    target: &AccountTarget,
    game: &ImportedGame,
    filters: &ImportFilters,
    outcome: &mut SyncOutcome,
) -> Result<(), ImportError> {
    if !game.is_standard() || game.pgn.trim().is_empty() {
        outcome.filtered += 1;
        return Ok(());
    }
    if !filters.matches(game) {
        outcome.filtered += 1;
        return Ok(());
    }
    match db
        .insert_imported_game(profile_id, target.account_id, target.platform, game)
        .map_err(storage)?
    {
        InsertOutcome::Added(_) => outcome.added += 1,
        InsertOutcome::Duplicate => outcome.duplicates += 1,
    }
    Ok(())
}

/// Whether the run has already stored its maximum number of games.
fn reached_max(filters: &ImportFilters, outcome: &SyncOutcome) -> bool {
    filters
        .max_games
        .is_some_and(|max| outcome.added + outcome.duplicates >= max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::library::{QueueState, SyncRun};
    use crate::import::PlayerResult;
    use crate::import::http::testing::FakeTransport;
    use shakmaty::Color;

    fn db_and_account(platform: Platform) -> (Db, i64, i64) {
        let db = Db::open_in_memory().unwrap();
        let profile = db.create_profile("Player", "").unwrap();
        let account = db.link_account(profile, platform, "Player").unwrap();
        (db, profile, account)
    }

    fn chesscom_game(url: &str, rated: bool, result: &str) -> String {
        serde_json::json!({
            "url": url,
            "pgn": "[Event \"Live Chess\"]\n[White \"Player\"]\n[Black \"Opponent\"]\n\
                    [Result \"1-0\"]\n[ECO \"B10\"]\n[Opening \"Caro-Kann Defense\"]\n\
                    [TimeControl \"600\"]\n\n1. e4 c6 2. d4 d5 1-0",
            "time_control": "600",
            "end_time": 1_709_366_400i64,
            "rated": rated,
            "time_class": "rapid",
            "rules": "chess",
            "uuid": url,
            "white": {"username": "Player", "rating": 1800, "result": result},
            "black": {"username": "Opponent", "rating": 1750, "result": "checkmated"}
        })
        .to_string()
    }

    fn month(urls: &str) -> String {
        format!(r#"{{"games":[{urls}]}}"#)
    }

    #[test]
    fn a_chesscom_month_is_imported_and_a_second_sync_adds_nothing() {
        let (db, profile, account) = db_and_account(Platform::ChessCom);
        let transport = FakeTransport::new();
        transport.ok(r#"{"archives":["https://api.chess.com/pub/player/Player/games/2024/03"]}"#);
        transport.ok(month(&format!(
            "{},{}",
            chesscom_game("https://www.chess.com/game/live/1", true, "win"),
            chesscom_game("https://www.chess.com/game/live/2", true, "win")
        )));
        transport.ok(r#"{"chess_rapid":{"last":{"rating":1800}}}"#);

        let mut progress_calls = 0;
        let outcome = {
            let target = AccountTarget {
                account_id: account,
                platform: Platform::ChessCom,
                username: "Player".into(),
                since: None,
            };
            let mut config = SyncConfig::new(target);
            config.policy = RetryPolicy::instant();
            let mut on_progress = |_p: SyncProgress| progress_calls += 1;
            sync_account(
                &db,
                profile,
                &config,
                &transport,
                &Cancel::new(),
                &mut on_progress,
            )
            .unwrap()
        };
        assert_eq!(outcome.added, 2);
        assert_eq!(outcome.duplicates, 0);
        assert_eq!(outcome.ratings, 1);
        assert!(progress_calls > 0, "the interface saw progress");
        assert_eq!(db.account_game_count(account).unwrap(), 2);
        assert_eq!(
            db.latest_ratings(profile, account).unwrap(),
            vec![("rapid".into(), 1800)]
        );
        assert_eq!(db.linked_accounts(profile).unwrap()[0].games, 2);
        assert!(db.linked_accounts(profile).unwrap()[0].has_synced());
        assert_eq!(db.sync_runs(profile, 5).unwrap()[0].status, "done");

        // Sync again: the same month is re-read and every game is a duplicate.
        let transport = FakeTransport::new();
        transport.ok(r#"{"archives":["https://api.chess.com/pub/player/Player/games/2024/03"]}"#);
        transport.ok(month(&format!(
            "{},{}",
            chesscom_game("https://www.chess.com/game/live/1", true, "win"),
            chesscom_game("https://www.chess.com/game/live/2", true, "win")
        )));
        transport.ok(r#"{"chess_rapid":{"last":{"rating":1800}}}"#);
        let target = AccountTarget {
            account_id: account,
            platform: Platform::ChessCom,
            username: "Player".into(),
            since: None,
        };
        let mut config = SyncConfig::new(target);
        config.policy = RetryPolicy::instant();
        let second = sync_account(
            &db,
            profile,
            &config,
            &transport,
            &Cancel::new(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(second.added, 0);
        assert_eq!(second.duplicates, 2);
        assert_eq!(db.account_game_count(account).unwrap(), 2, "still two rows");
    }

    #[test]
    fn the_cursor_keeps_old_months_out_of_an_incremental_sync() {
        let (db, profile, account) = db_and_account(Platform::ChessCom);
        let transport = FakeTransport::new();
        transport.ok(r#"{"archives":[
                "https://api.chess.com/pub/player/Player/games/2023/01",
                "https://api.chess.com/pub/player/Player/games/2024/03"
            ]}"#);
        // Only March is requested: the January URL would have been next in the
        // script if the cursor failed to exclude it.
        transport.ok(month(&chesscom_game(
            "https://www.chess.com/game/live/3",
            true,
            "win",
        )));
        transport.ok(r#"{"chess_rapid":{"last":{"rating":1800}}}"#);

        let target = AccountTarget {
            account_id: account,
            platform: Platform::ChessCom,
            username: "Player".into(),
            // Mid-February 2024.
            since: Some(crate::data::days_from_civil(2024, 2, 15) * 86_400),
        };
        let mut config = SyncConfig::new(target);
        config.policy = RetryPolicy::instant();
        let outcome = sync_account(
            &db,
            profile,
            &config,
            &transport,
            &Cancel::new(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(outcome.added, 1);
        let urls: Vec<String> = transport.requests().into_iter().map(|(u, _)| u).collect();
        assert!(
            !urls.iter().any(|u| u.contains("2023/01")),
            "January was excluded: {urls:?}"
        );
        assert!(urls.iter().any(|u| u.contains("2024/03")));
    }

    #[test]
    fn filters_exclude_games_before_they_are_stored() {
        let (db, profile, account) = db_and_account(Platform::ChessCom);
        let transport = FakeTransport::new();
        transport.ok(r#"{"archives":["https://api.chess.com/pub/player/Player/games/2024/03"]}"#);
        transport.ok(month(&format!(
            "{},{}",
            chesscom_game("https://www.chess.com/game/live/4", true, "win"),
            chesscom_game("https://www.chess.com/game/live/5", false, "win")
        )));
        transport.ok(r#"{"chess_rapid":{"last":{"rating":1800}}}"#);

        let target = AccountTarget {
            account_id: account,
            platform: Platform::ChessCom,
            username: "Player".into(),
            since: None,
        };
        let mut config = SyncConfig::new(target);
        config.policy = RetryPolicy::instant();
        config.filters = ImportFilters {
            rated_only: true,
            ..Default::default()
        };
        let outcome = sync_account(
            &db,
            profile,
            &config,
            &transport,
            &Cancel::new(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(outcome.added, 1);
        assert_eq!(outcome.filtered, 1);
        assert_eq!(db.account_game_count(account).unwrap(), 1);
    }

    #[test]
    fn a_chesscom_failure_is_recorded_against_the_run() {
        let (db, profile, account) = db_and_account(Platform::ChessCom);
        let transport = FakeTransport::new();
        transport.push(404, None, "");
        let target = AccountTarget {
            account_id: account,
            platform: Platform::ChessCom,
            username: "Nobody".into(),
            since: None,
        };
        let mut config = SyncConfig::new(target);
        config.policy = RetryPolicy::instant();
        let err = sync_account(
            &db,
            profile,
            &config,
            &transport,
            &Cancel::new(),
            &mut |_| {},
        )
        .unwrap_err();
        assert!(matches!(err, ImportError::NotFound(_)));
        let run: SyncRun = db.sync_runs(profile, 5).unwrap().remove(0);
        assert_eq!(run.status, "failed");
        assert!(run.error.unwrap().contains("Nobody"));
        // The cursor did not move, so the next attempt retries the same work.
        assert!(!db.linked_accounts(profile).unwrap()[0].has_synced());
    }

    #[test]
    fn a_malformed_game_is_counted_and_the_rest_still_import() {
        let (db, profile, account) = db_and_account(Platform::ChessCom);
        let transport = FakeTransport::new();
        transport.ok(r#"{"archives":["https://api.chess.com/pub/player/Player/games/2024/03"]}"#);
        transport.ok(month(&format!(
            "{{\"url\":\"https://www.chess.com/game/live/6\",\"pgn\":\"\",\"rules\":\"chess\"}},{}",
            chesscom_game("https://www.chess.com/game/live/7", true, "win")
        )));
        transport.ok(r#"{}"#);
        let target = AccountTarget {
            account_id: account,
            platform: Platform::ChessCom,
            username: "Player".into(),
            since: None,
        };
        let mut config = SyncConfig::new(target);
        config.policy = RetryPolicy::instant();
        let outcome = sync_account(
            &db,
            profile,
            &config,
            &transport,
            &Cancel::new(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(outcome.added, 1);
        assert_eq!(outcome.filtered, 1, "the headerless game was skipped");
        assert_eq!(outcome.seen, 2);
    }

    #[test]
    fn a_cancelled_sync_stops_and_keeps_what_it_stored() {
        let (db, profile, account) = db_and_account(Platform::ChessCom);
        let transport = FakeTransport::new();
        transport.ok(r#"{"archives":["https://api.chess.com/pub/player/Player/games/2024/03"]}"#);
        let cancel = Cancel::new();
        cancel.cancel();
        let target = AccountTarget {
            account_id: account,
            platform: Platform::ChessCom,
            username: "Player".into(),
            since: None,
        };
        let mut config = SyncConfig::new(target);
        config.policy = RetryPolicy::instant();
        let err =
            sync_account(&db, profile, &config, &transport, &cancel, &mut |_| {}).unwrap_err();
        assert_eq!(err, ImportError::Cancelled);
        let run = &db.sync_runs(profile, 5).unwrap()[0];
        assert_eq!(run.status, "cancelled");
        assert!(!db.linked_accounts(profile).unwrap()[0].has_synced());
    }

    fn lichess_line(id: &str, variant: &str, winner: &str) -> String {
        serde_json::json!({
            "id": id,
            "rated": true,
            "variant": variant,
            "speed": "blitz",
            "createdAt": 1_709_366_400_000i64,
            "lastMoveAt": 1_709_366_500_000i64,
            "players": {
                "white": {"user": {"name": "Player"}, "rating": 2100},
                "black": {"user": {"name": "Opponent"}, "rating": 2050}
            },
            "winner": winner,
            "opening": {"eco": "B10", "name": "Caro-Kann Defense"},
            "pgn": "[Event \"Rated Blitz game\"]\n[Site \"https://lichess.org/ID\"]\n\
                    [White \"Player\"]\n[Black \"Opponent\"]\n[Result \"1-0\"]\n\n1. e4 c6 1-0"
        })
        .to_string()
        .replace("ID", id)
    }

    #[test]
    fn a_lichess_stream_is_imported_line_by_line() {
        let (db, profile, account) = db_and_account(Platform::Lichess);
        let transport = FakeTransport::new();
        transport.ok(format!(
            "{}\n{}\n",
            lichess_line("aaaaaaaa", "standard", "white"),
            lichess_line("bbbbbbbb", "standard", "white")
        ));
        let target = AccountTarget {
            account_id: account,
            platform: Platform::Lichess,
            username: "Player".into(),
            since: None,
        };
        let mut config = SyncConfig::new(target);
        config.policy = RetryPolicy::instant();
        let outcome = sync_account(
            &db,
            profile,
            &config,
            &transport,
            &Cancel::new(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(outcome.added, 2);
        assert_eq!(db.account_game_count(account).unwrap(), 2);
        // The export URL asked for games newer than the cursor and nothing else.
        let url = transport.last_url().unwrap();
        assert!(url.contains("/api/games/user/Player?"), "{url}");
        assert!(url.contains("sort=dateAsc"), "{url}");
        // Ratings came from the games themselves.
        assert_eq!(
            db.latest_ratings(profile, account).unwrap(),
            vec![("blitz".to_string(), 2100)]
        );

        // A second run over the same stream adds nothing.
        let transport = FakeTransport::new();
        transport.ok(format!(
            "{}\n{}\n",
            lichess_line("aaaaaaaa", "standard", "white"),
            lichess_line("bbbbbbbb", "standard", "white")
        ));
        let mut config = SyncConfig::new(AccountTarget {
            account_id: account,
            platform: Platform::Lichess,
            username: "Player".into(),
            since: None,
        });
        config.policy = RetryPolicy::instant();
        let second = sync_account(
            &db,
            profile,
            &config,
            &transport,
            &Cancel::new(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(second.added, 0);
        assert_eq!(second.duplicates, 2);
    }

    #[test]
    fn a_lichess_variant_is_skipped() {
        let (db, profile, account) = db_and_account(Platform::Lichess);
        let transport = FakeTransport::new();
        transport.ok(format!(
            "{}\n",
            lichess_line("cccccccc", "chess960", "white")
        ));
        let target = AccountTarget {
            account_id: account,
            platform: Platform::Lichess,
            username: "Player".into(),
            since: None,
        };
        let mut config = SyncConfig::new(target);
        config.policy = RetryPolicy::instant();
        let outcome = sync_account(
            &db,
            profile,
            &config,
            &transport,
            &Cancel::new(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(outcome.added, 0);
        assert_eq!(outcome.filtered, 1);
        assert_eq!(db.account_game_count(account).unwrap(), 0);
    }

    #[test]
    fn a_rejected_token_is_not_retried_and_is_reported_without_the_token() {
        let (db, profile, account) = db_and_account(Platform::Lichess);
        let transport = FakeTransport::new();
        transport.push(401, None, "");
        let target = AccountTarget {
            account_id: account,
            platform: Platform::Lichess,
            username: "Player".into(),
            since: None,
        };
        let mut config = SyncConfig::new(target);
        config.policy = RetryPolicy::instant();
        config.token = Some("lip_verysecret");
        let err = sync_account(
            &db,
            profile,
            &config,
            &transport,
            &Cancel::new(),
            &mut |_| {},
        )
        .unwrap_err();
        assert_eq!(err, ImportError::Unauthorized);
        assert!(!err.message().contains("lip_"));
        assert!(
            !db.sync_runs(profile, 5).unwrap()[0]
                .error
                .as_deref()
                .unwrap()
                .contains("lip_")
        );
        // The token did travel as a header, not a query parameter.
        let (url, headers) = &transport.requests()[0];
        assert!(!url.contains("lip_"));
        assert!(
            headers
                .iter()
                .any(|(k, v)| k == "Authorization" && v.contains("lip_"))
        );
    }

    #[test]
    fn the_queue_can_be_built_with_the_same_filters_the_import_used() {
        let (db, profile, account) = db_and_account(Platform::ChessCom);
        let transport = FakeTransport::new();
        transport.ok(r#"{"archives":["https://api.chess.com/pub/player/Player/games/2024/03"]}"#);
        transport.ok(month(&chesscom_game(
            "https://www.chess.com/game/live/8",
            true,
            "win",
        )));
        transport.ok(r#"{}"#);
        let target = AccountTarget {
            account_id: account,
            platform: Platform::ChessCom,
            username: "Player".into(),
            since: None,
        };
        let mut config = SyncConfig::new(target);
        config.policy = RetryPolicy::instant();
        sync_account(
            &db,
            profile,
            &config,
            &transport,
            &Cancel::new(),
            &mut |_| {},
        )
        .unwrap();

        let filters = ImportFilters {
            rated_only: true,
            colour: Some(Color::White),
            result: Some(PlayerResult::Win),
            ..Default::default()
        };
        assert_eq!(db.enqueue_matching(profile, &filters, true).unwrap(), 1);
        let item = &db.queue(profile).unwrap()[0];
        assert_eq!(item.state, QueueState::Pending);
        assert_eq!(item.result.as_deref(), Some("1-0"));
        assert_eq!(item.title(), "Player vs Opponent");
    }

    /// Live-network verification of both importers. Skips itself unless
    /// `CT_LIVE_DB` names a scratch database path (CI sets it when the network
    /// is available); it deletes that file first and never touches the app's
    /// own database:
    ///
    /// ```text
    /// CT_LIVE_DB=/tmp/ct-live/chesstrainer/chess-trainer.sqlite \
    ///   cargo test import::sync::tests::live_import -- --nocapture
    /// ```
    #[test]
    fn live_import_chesscom_and_lichess() {
        use crate::data::Db;
        use crate::import::http::UreqTransport;
        use crate::import::lichess::StreamFormat;

        let Ok(path) = std::env::var("CT_LIVE_DB") else {
            eprintln!("CT_LIVE_DB not set; skipping the live import check");
            return;
        };
        let path = std::path::PathBuf::from(path);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let db = Db::open(&path).expect("scratch database");
        // The app boots the first profile, so seed the scratch database the same
        // way: keep the default profile when the schema created one, otherwise
        // make the only one.
        let profile = match db.profiles().unwrap().first() {
            Some(existing) => existing.id,
            None => db.create_profile("Player", "Knight").unwrap(),
        };
        let transport = UreqTransport::new();
        let cancel = Cancel::new();

        // ---- A. Chess.com: every monthly archive of a small real account ----
        let cc_id = db
            .link_account(profile, Platform::ChessCom, "chesscom")
            .unwrap();
        let target = AccountTarget {
            account_id: cc_id,
            platform: Platform::ChessCom,
            username: "chesscom".into(),
            since: None,
        };
        let config = SyncConfig::new(target);
        let first = sync_account(&db, profile, &config, &transport, &cancel, &mut |_| {})
            .expect("chess.com sync");
        eprintln!("chess.com first: {first:?}");
        assert!(
            first.added >= 15,
            "expected the standard games to import, got {}",
            first.added
        );
        assert!(
            first.filtered >= 3,
            "the crazyhouse games must be filtered out, got {}",
            first.filtered
        );
        assert_eq!(first.malformed, 0, "every real standard game parsed");
        assert_eq!(first.warning, None);
        assert_eq!(first.seen, first.added + first.filtered + first.malformed);
        let cc_stored = db.library(profile, 500).unwrap();
        assert_eq!(cc_stored.len() as u32, first.added);

        let ratings = db.latest_ratings(profile, cc_id).unwrap();
        eprintln!("chess.com ratings: {ratings:?}");
        assert!(!ratings.is_empty(), "rating history is recorded");

        let runs = db.sync_runs(profile, 10).unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].status, "done");
        assert_eq!(runs[0].games_added, first.added as i64);
        assert!(db.account(profile, cc_id).unwrap().unwrap().has_synced());

        // Re-read every archive from scratch: dedupe must hold by URL.
        let again = sync_account(&db, profile, &config, &transport, &cancel, &mut |_| {})
            .expect("chess.com re-sync");
        eprintln!("chess.com re-read: {again:?}");
        assert_eq!(again.added, 0);
        assert_eq!(again.duplicates, first.added);
        assert_eq!(db.library(profile, 500).unwrap().len() as u32, first.added);

        // ---- B. Lichess NDJSON, narrowed by date and count ----
        let li_id = db
            .link_account(profile, Platform::Lichess, "thibault")
            .unwrap();
        let since = crate::data::parse_date("2026-12-01");
        let filters = ImportFilters {
            since,
            max_games: Some(6),
            ..Default::default()
        };
        let li_target = AccountTarget {
            account_id: li_id,
            platform: Platform::Lichess,
            username: "thibault".into(),
            since: None,
        };
        let mut li_config = SyncConfig::new(li_target);
        li_config.filters = filters;
        li_config.format = StreamFormat::NdJson;
        let li_first = sync_account(&db, profile, &li_config, &transport, &cancel, &mut |_| {})
            .expect("lichess sync");
        eprintln!("lichess ndjson: {li_first:?}");
        assert!(
            (1..=6).contains(&li_first.added),
            "max_games must be respected, got {}",
            li_first.added
        );
        assert_eq!(li_first.malformed, 0, "every streamed game parsed");
        let all = db.library(profile, 500).unwrap();
        assert_eq!(all.len(), first.added as usize + li_first.added as usize);
        let since_unix = since.unwrap();
        let in_range = all
            .iter()
            .filter(|row| row.played_at.is_some_and(|t| t >= since_unix))
            .count();
        assert_eq!(
            in_range, li_first.added as usize,
            "the server and local date filter agree"
        );

        // Same export again with no cursor: everything is already stored.
        let mut li_again = li_config.clone();
        li_again.target.since = None;
        let dup = sync_account(&db, profile, &li_again, &transport, &cancel, &mut |_| {})
            .expect("lichess re-sync");
        eprintln!("lichess ndjson re-read: {dup:?}");
        assert_eq!(dup.added, 0);
        assert_eq!(dup.duplicates, li_first.added);

        // ---- C. Lichess PGN fallback over the same real account ----
        let mut pgn_config = li_config.clone();
        pgn_config.filters = ImportFilters {
            since,
            max_games: Some(12),
            ..Default::default()
        };
        pgn_config.format = StreamFormat::Pgn;
        pgn_config.target.since = None;
        let pgn = sync_account(&db, profile, &pgn_config, &transport, &cancel, &mut |_| {})
            .expect("lichess pgn sync");
        eprintln!("lichess pgn: {pgn:?}");
        assert_eq!(pgn.malformed, 0, "every streamed PGN parsed");
        assert!(
            pgn.added + pgn.duplicates >= li_first.added,
            "the PGN export covers the games already stored"
        );

        // ---- D. Ratings and sync history for both accounts ----
        let li_ratings = db.latest_ratings(profile, li_id).unwrap();
        eprintln!("lichess ratings: {li_ratings:?}");
        assert!(!li_ratings.is_empty(), "lichess ratings are recorded");
        // Five runs: two Chess.com, two Lichess NDJSON, one Lichess PGN.
        let runs = db.sync_runs(profile, 20).unwrap();
        assert_eq!(runs.len(), 5);
        assert!(runs.iter().all(|run| run.status == "done"));

        // ---- E. The queue, built with the same filter code ----
        let queued = db
            .enqueue_matching(profile, &ImportFilters::default(), true)
            .unwrap();
        let total = db.library(profile, 500).unwrap().len();
        eprintln!("queued: {queued}, library: {total}");
        assert_eq!(queued, total);
        let counts = db.queue_counts(profile).unwrap();
        assert_eq!(counts.pending, queued as i64);
        eprintln!("LIVE IMPORT OK: {total} games on profile {profile}");
    }
}

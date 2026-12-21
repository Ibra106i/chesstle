//! The one place that talks to the network.
//!
//! The importers do not know about `ureq`; they ask a [`Transport`] for a
//! response. That is what lets the whole import path, including rate-limit
//! handling and streaming, run in tests with no network at all, and it is why
//! a failed request is a typed error rather than a string from a library.

use std::io::{BufRead, BufReader};
use std::time::Duration;

use super::{Cancel, ImportError};

/// A response being read as a stream.
pub struct HttpResponse {
    pub status: u16,
    /// Seconds the platform asked us to wait, from `Retry-After`.
    pub retry_after: Option<u64>,
    pub body: Box<dyn BufRead>,
}

impl std::fmt::Debug for HttpResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpResponse")
            .field("status", &self.status)
            .field("retry_after", &self.retry_after)
            .finish_non_exhaustive()
    }
}

impl HttpResponse {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// Read the whole body. Only for small responses: a month of games or a
    /// full account export must be streamed instead.
    pub fn read_to_string(&mut self) -> Result<String, ImportError> {
        let mut out = String::new();
        std::io::Read::read_to_string(&mut self.body, &mut out)
            .map_err(|e| ImportError::Network(e.to_string()))?;
        Ok(out)
    }
}

/// Anything that can answer a GET.
pub trait Transport: Send + Sync {
    fn get(&self, url: &str, headers: &[(&str, String)]) -> Result<HttpResponse, ImportError>;
}

/// The real transport.
///
/// Non-2xx replies are handed back rather than raised, because a 429 with a
/// `Retry-After` is the one status this module needs to read, not catch.
pub struct UreqTransport {
    agent: ureq::Agent,
}

impl UreqTransport {
    pub fn new() -> Self {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            // An archive download is allowed to take its time, but not forever.
            .timeout_global(Some(Duration::from_secs(120)))
            // The public APIs ask for a descriptive agent; this is also what
            // keeps the app from looking like a browser to a rate limiter.
            .user_agent(concat!(
                "ChessTrainer/",
                env!("CARGO_PKG_VERSION"),
                " (local desktop app; +https://github.com/chess-trainer)"
            ))
            .build();
        Self {
            agent: ureq::Agent::new_with_config(config),
        }
    }
}

impl Default for UreqTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport for UreqTransport {
    fn get(&self, url: &str, headers: &[(&str, String)]) -> Result<HttpResponse, ImportError> {
        crate::ui_thread_guard!("network GET");
        #[cfg(feature = "capture-tool")]
        if crate::capture::network_blocked() {
            crate::capture::network_attempt();
            return Err(ImportError::Network(
                "network disabled during capture".into(),
            ));
        }
        let mut request = self.agent.get(url);
        for (name, value) in headers {
            request = request.header(*name, value.as_str());
        }
        let response = match request.call() {
            Ok(response) => response,
            Err(ureq::Error::StatusCode(code)) => {
                // Reachable only when a middleware re-enables status errors;
                // handled the same way as any other non-2xx reply.
                return Ok(HttpResponse {
                    status: code,
                    retry_after: None,
                    body: Box::new(BufReader::new(std::io::empty())),
                });
            }
            Err(e) => return Err(ImportError::Network(e.to_string())),
        };
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok());
        Ok(HttpResponse {
            status,
            retry_after,
            body: Box::new(BufReader::new(response.into_body().into_reader())),
        })
    }
}

/// How hard to try before giving up on one request.
#[derive(Clone, Copy, Debug)]
pub struct RetryPolicy {
    pub attempts: u32,
    pub base: Duration,
    pub max_wait: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            attempts: 4,
            base: Duration::from_secs(2),
            max_wait: Duration::from_secs(60),
        }
    }
}

impl RetryPolicy {
    /// No waiting between attempts, so a test of the retry path is instant.
    #[cfg(test)]
    pub fn instant() -> Self {
        Self {
            attempts: 4,
            base: Duration::ZERO,
            max_wait: Duration::ZERO,
        }
    }
}

/// GET with the platform's rate limits respected.
///
/// A 429 waits what the platform asked for (falling back to exponential
/// backoff), a 5xx and a dropped connection are retried, and 404/401 are
/// reported as themselves so the UI can say something true.
pub fn get_with_retry(
    transport: &dyn Transport,
    url: &str,
    headers: &[(&str, String)],
    cancel: &Cancel,
    policy: RetryPolicy,
) -> Result<HttpResponse, ImportError> {
    let mut attempt = 0;
    loop {
        if cancel.is_cancelled() {
            return Err(ImportError::Cancelled);
        }
        attempt += 1;
        let outcome = transport.get(url, headers);
        let (wait, error) = match outcome {
            Ok(response) if response.is_success() => return Ok(response),
            Ok(response) => {
                let wait = response
                    .retry_after
                    .map(Duration::from_secs)
                    .unwrap_or_else(|| backoff(policy, attempt));
                let error = match response.status {
                    401 | 403 => return Err(ImportError::Unauthorized),
                    404 => {
                        return Err(ImportError::NotFound(url.to_string()));
                    }
                    429 => ImportError::RateLimited,
                    500..=599 => ImportError::Network(format!(
                        "the platform returned HTTP {}",
                        response.status
                    )),
                    other => {
                        return Err(ImportError::Parse(format!(
                            "unexpected HTTP status {other}"
                        )));
                    }
                };
                (wait, error)
            }
            Err(e) if e.is_retryable() => (backoff(policy, attempt), e),
            Err(e) => return Err(e),
        };
        if attempt >= policy.attempts {
            return Err(error);
        }
        if !cancel.sleep(wait.min(policy.max_wait)) {
            return Err(ImportError::Cancelled);
        }
    }
}

/// 2s, 4s, 8s, … capped by the policy.
fn backoff(policy: RetryPolicy, attempt: u32) -> Duration {
    let factor = 1u32 << attempt.min(6);
    (policy.base * factor).min(policy.max_wait)
}

#[cfg(test)]
pub mod testing {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    /// A transport that answers from a script and remembers what it was asked.
    ///
    /// The script is a queue, so a test can say "429, then 200" and assert the
    /// retry happened, without a network or a clock.
    type ScriptedResponse = (u16, Option<u64>, String);
    type RecordedRequest = (String, Vec<(String, String)>);

    #[derive(Default)]
    pub struct FakeTransport {
        responses: Mutex<VecDeque<ScriptedResponse>>,
        requests: Mutex<Vec<RecordedRequest>>,
    }

    impl FakeTransport {
        pub fn new() -> Self {
            Self::default()
        }

        /// Queue one reply.
        pub fn push(&self, status: u16, retry_after: Option<u64>, body: impl Into<String>) {
            self.responses
                .lock()
                .unwrap()
                .push_back((status, retry_after, body.into()));
        }

        pub fn ok(&self, body: impl Into<String>) {
            self.push(200, None, body);
        }

        pub fn requests(&self) -> Vec<(String, Vec<(String, String)>)> {
            self.requests.lock().unwrap().clone()
        }

        pub fn request_count(&self) -> usize {
            self.requests.lock().unwrap().len()
        }

        pub fn last_url(&self) -> Option<String> {
            self.requests().last().map(|(url, _)| url.clone())
        }
    }

    impl Transport for FakeTransport {
        fn get(&self, url: &str, headers: &[(&str, String)]) -> Result<HttpResponse, ImportError> {
            self.requests.lock().unwrap().push((
                url.to_string(),
                headers
                    .iter()
                    .map(|(k, v)| ((*k).to_string(), v.clone()))
                    .collect(),
            ));
            let (status, retry_after, body) = self
                .responses
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or((500, None, String::new()));
            Ok(HttpResponse {
                status,
                retry_after,
                body: Box::new(BufReader::new(std::io::Cursor::new(body.into_bytes()))),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::FakeTransport;
    use super::*;

    #[test]
    fn a_successful_request_is_returned_with_its_body() {
        let transport = FakeTransport::new();
        transport.ok("hello");
        let mut response = get_with_retry(
            &transport,
            "https://example/x",
            &[("Accept", "application/json".into())],
            &Cancel::new(),
            RetryPolicy::instant(),
        )
        .unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.read_to_string().unwrap(), "hello");
        let (url, headers) = &transport.requests()[0];
        assert_eq!(url, "https://example/x");
        assert_eq!(headers[0].0, "Accept");
    }

    #[test]
    fn a_rate_limit_is_waited_out_and_the_request_repeated() {
        let transport = FakeTransport::new();
        transport.push(429, Some(0), "");
        transport.ok("second try");
        let response = get_with_retry(
            &transport,
            "https://example/x",
            &[],
            &Cancel::new(),
            RetryPolicy::instant(),
        )
        .unwrap();
        assert_eq!(transport.request_count(), 2, "the 429 was retried");
        assert!(response.is_success());
    }

    #[test]
    fn retries_run_out_and_report_the_real_cause() {
        let transport = FakeTransport::new();
        for _ in 0..4 {
            transport.push(429, Some(0), "");
        }
        let err = get_with_retry(
            &transport,
            "https://example/x",
            &[],
            &Cancel::new(),
            RetryPolicy::instant(),
        )
        .unwrap_err();
        assert_eq!(err, ImportError::RateLimited);
        assert_eq!(transport.request_count(), 4, "bounded attempts");
    }

    #[test]
    fn a_missing_player_is_not_retried() {
        let transport = FakeTransport::new();
        transport.push(404, None, "");
        let err = get_with_retry(
            &transport,
            "https://example/player/nobody",
            &[],
            &Cancel::new(),
            RetryPolicy::instant(),
        )
        .unwrap_err();
        assert!(matches!(err, ImportError::NotFound(_)));
        assert_eq!(transport.request_count(), 1);
    }

    #[test]
    fn a_rejected_token_is_reported_as_such() {
        let transport = FakeTransport::new();
        transport.push(401, None, "");
        let err = get_with_retry(
            &transport,
            "https://example/x",
            &[],
            &Cancel::new(),
            RetryPolicy::instant(),
        )
        .unwrap_err();
        assert_eq!(err, ImportError::Unauthorized);
        assert_eq!(transport.request_count(), 1);
    }

    #[test]
    fn a_server_error_is_retried_before_it_is_reported() {
        let transport = FakeTransport::new();
        transport.push(503, None, "");
        transport.ok("recovered");
        let response = get_with_retry(
            &transport,
            "https://example/x",
            &[],
            &Cancel::new(),
            RetryPolicy::instant(),
        )
        .unwrap();
        assert_eq!(transport.request_count(), 2);
        assert!(response.is_success());
    }

    #[test]
    fn cancellation_stops_a_retry_loop() {
        let cancel = Cancel::new();
        cancel.cancel();
        let transport = FakeTransport::new();
        let err = get_with_retry(
            &transport,
            "https://example/x",
            &[],
            &cancel,
            RetryPolicy::instant(),
        )
        .unwrap_err();
        assert_eq!(err, ImportError::Cancelled);
        assert_eq!(transport.request_count(), 0, "nothing was sent");
    }

    #[test]
    fn backoff_grows_and_is_capped() {
        let policy = RetryPolicy::default();
        assert_eq!(backoff(policy, 1), Duration::from_secs(4));
        assert_eq!(backoff(policy, 2), Duration::from_secs(8));
        assert_eq!(backoff(policy, 9), policy.max_wait);
    }
}

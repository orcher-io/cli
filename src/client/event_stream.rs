//! Server-sent events, read from an HTTP response.
//! <https://html.spec.whatwg.org/multipage/server-sent-events.html>

use crate::error::{CliError, Result};
use reqwest::header::{HeaderValue, ACCEPT, CONTENT_TYPE};
use reqwest::{RequestBuilder, Response};
use std::collections::VecDeque;
use std::time::Duration;
use tracing::{debug, warn};

/// The wait before the first reconnection, unless the server asks for another.
const RECONNECT_DELAY: Duration = Duration::from_millis(300);
/// The wait doubles after each failure, up to this.
const MAX_RECONNECT_DELAY: Duration = Duration::from_secs(5);
/// The longest wait that a server can ask for. It can't ask for a shorter one
/// than `RECONNECT_DELAY`, so a stream that keeps ending is not hammered.
const MAX_SERVER_DELAY: Duration = Duration::from_secs(60);
/// The most that one event can hold.
const MAX_EVENT_BYTES: usize = 16 * 1024 * 1024;

/// The events of a server-sent event stream. It reconnects when the
/// connection fails or ends, from the last event the server gave an id.
pub struct EventStream {
    request: RequestBuilder,
    response: Option<Response>,
    parser: Parser,
    events: VecDeque<String>,
    failures: u32,
}

impl EventStream {
    pub fn new(request: RequestBuilder) -> Self {
        Self {
            request: request.header(ACCEPT, "text/event-stream"),
            response: None,
            parser: Parser::default(),
            events: VecDeque::new(),
            failures: 0,
        }
    }

    /// The data of the next event. Fails when another try would not help: the
    /// server refuses the stream, or sends an event that is too large.
    pub async fn next(&mut self) -> Result<String> {
        loop {
            if let Some(data) = self.events.pop_front() {
                return Ok(data);
            }
            let Some(response) = &mut self.response else {
                self.connect().await?;
                continue;
            };
            match response.chunk().await {
                Ok(Some(chunk)) => self.events.extend(self.parser.feed(&chunk)?),
                Ok(None) => {
                    debug!("event stream ended; reconnecting");
                    self.response = None;
                    self.wait().await;
                }
                Err(e) => {
                    warn!("event stream failed: {}; reconnecting", e);
                    self.response = None;
                    self.wait().await;
                }
            }
        }
    }

    async fn connect(&mut self) -> Result<()> {
        let mut request = self.request.try_clone().ok_or_else(|| CliError::Network {
            message: "Failed to create the event stream's request".to_string(),
            source: None,
        })?;
        if !self.parser.last_id.is_empty() {
            // An id that no header can carry is left out.
            if let Ok(id) = HeaderValue::from_str(&self.parser.last_id) {
                request = request.header("Last-Event-ID", id);
            }
        }
        let response = match request.send().await {
            Ok(response) => response,
            Err(e) => {
                warn!("cannot reach the event stream: {}; trying again", e);
                self.wait().await;
                return Ok(());
            }
        };
        let endpoint = Some(response.url().path().to_string());
        let status = response.status();
        if matches!(status.as_u16(), 429 | 502 | 503 | 504) {
            warn!("the event stream answered {}; trying again", status);
            self.wait().await;
            return Ok(());
        }
        if !status.is_success() {
            return Err(CliError::Api {
                status: status.as_u16(),
                message: "the server refused the event stream".to_string(),
                endpoint,
            });
        }
        let is_event_stream = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("text/event-stream"));
        if !is_event_stream {
            return Err(CliError::Api {
                status: status.as_u16(),
                message: "the server did not answer with an event stream".to_string(),
                endpoint,
            });
        }
        debug!("event stream opened");
        self.failures = 0;
        self.parser.restart();
        self.response = Some(response);
        Ok(())
    }

    async fn wait(&mut self) {
        let first = self.parser.retry.unwrap_or(RECONNECT_DELAY);
        let delay = first.saturating_mul(1 << self.failures.min(10));
        self.failures += 1;
        tokio::time::sleep(delay.min(MAX_RECONNECT_DELAY.max(first))).await;
    }
}

/// Splits the bytes of an event stream into the data of its events.
#[derive(Default)]
struct Parser {
    /// The line that has not ended yet.
    line: Vec<u8>,
    /// Whether the last byte was a carriage return, so that a line feed after
    /// it ends no other line.
    after_cr: bool,
    /// Whether the first line has been read: only that one can start with a
    /// byte order mark.
    past_first_line: bool,
    /// The data lines of the event that has not ended yet.
    data: Option<String>,
    last_id: String,
    retry: Option<Duration>,
}

impl Parser {
    /// Drops what a connection left unfinished, before the next one.
    fn restart(&mut self) {
        self.line.clear();
        self.after_cr = false;
        self.past_first_line = false;
        self.data = None;
    }

    fn feed(&mut self, bytes: &[u8]) -> Result<Vec<String>> {
        let mut events = Vec::new();
        for &byte in bytes {
            let after_cr = std::mem::replace(&mut self.after_cr, byte == b'\r');
            match byte {
                b'\n' if after_cr => {}
                b'\r' | b'\n' => {
                    let line = std::mem::take(&mut self.line);
                    events.extend(self.end_line(&line));
                }
                _ => self.line.push(byte),
            }
            let size = self.line.len() + self.data.as_ref().map_or(0, String::len);
            if size > MAX_EVENT_BYTES {
                return Err(CliError::Network {
                    message: format!(
                        "the server sent an event larger than {} MiB",
                        MAX_EVENT_BYTES / (1024 * 1024)
                    ),
                    source: None,
                });
            }
        }
        Ok(events)
    }

    /// Takes a whole line in, and returns the event's data if it ends one.
    fn end_line(&mut self, mut line: &[u8]) -> Option<String> {
        if !std::mem::replace(&mut self.past_first_line, true) {
            line = line.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(line);
        }
        if line.is_empty() {
            return self.data.take();
        }
        let line = String::from_utf8_lossy(line);
        let (field, value) = line.split_once(':').unwrap_or((&line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "data" => match &mut self.data {
                Some(data) => {
                    data.push('\n');
                    data.push_str(value);
                }
                None => self.data = Some(value.to_string()),
            },
            "id" if !value.contains('\0') => self.last_id = value.to_string(),
            "retry" if value.bytes().all(|b| b.is_ascii_digit()) => {
                if let Ok(ms) = value.parse() {
                    let asked = Duration::from_millis(ms);
                    self.retry = Some(asked.clamp(RECONNECT_DELAY, MAX_SERVER_DELAY));
                }
            }
            // A comment (an empty field name), the event's type, or a field
            // that the format does not have.
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(stream: &[u8]) -> Vec<String> {
        Parser::default().feed(stream).unwrap()
    }

    #[test]
    fn lines_can_end_in_every_way_the_format_allows() {
        for end in ["\n", "\r\n", "\r"] {
            let stream = ["data: a", "data:b", "", ": ping", "", "data: c", "", ""].join(end);
            assert_eq!(parse(stream.as_bytes()), ["a\nb", "c"], "{end:?}");
        }
    }

    #[test]
    fn chunks_can_split_the_stream_anywhere() {
        let stream = "\u{feff}data: héllo\r\ndata: 2\r\n\r\ndata: 3\r\n\r\n".as_bytes();
        for at in 0..=stream.len() {
            let mut parser = Parser::default();
            let mut events = parser.feed(&stream[..at]).unwrap();
            events.extend(parser.feed(&stream[at..]).unwrap());
            assert_eq!(events, ["héllo\n2", "3"], "split at {at}");
        }
    }

    /// RUSTSEC-2026-0733: the library used before panicked on these.
    #[test]
    fn a_byte_order_mark_is_only_skipped_at_the_start() {
        assert_eq!(parse(b"\xEF\xBB\xBFdata: a\n\n"), ["a"]);
        assert_eq!(parse(b"\xEF\xBB\xBF"), [""; 0]);
        assert_eq!(parse(b"data: a\n\n\xEF\xBB\xBFdata: b\n\n"), ["a"]);
    }

    #[test]
    fn an_unfinished_event_is_not_reported() {
        assert_eq!(parse(b"data: a\n\ndata: b\n"), ["a"]);
        assert_eq!(parse(b"data: \xFF\n\n"), ["\u{fffd}"]);
    }

    #[test]
    fn the_servers_wait_is_kept_within_limits() {
        for (asked, used) in [("0", 300), ("2000", 2000), ("99999999999", 60_000)] {
            let mut parser = Parser::default();
            parser.feed(format!("retry: {asked}\n").as_bytes()).unwrap();
            assert_eq!(parser.retry, Some(Duration::from_millis(used)), "{asked}");
        }
    }

    #[test]
    fn an_event_that_is_too_large_is_an_error() {
        // As one line that never ends, and as many short ones.
        let line = [b"data: ".as_slice(), &vec![b'a'; MAX_EVENT_BYTES]].concat();
        let lines = b"data: 0123456789\n".repeat(MAX_EVENT_BYTES / 10);
        for stream in [line, lines] {
            let error = Parser::default().feed(&stream).unwrap_err();
            assert!(error.to_string().contains("larger than 16 MiB"), "{error}");
        }
        // The limit is for one event, not for the stream.
        let event = [
            b"data: ".as_slice(),
            &vec![b'a'; MAX_EVENT_BYTES / 2],
            b"\n\n",
        ]
        .concat();
        assert_eq!(parse(&event.repeat(3)).len(), 3);
    }

    #[tokio::test]
    async fn it_tries_again_while_the_server_is_unavailable() {
        for status in [429, 502, 503, 504] {
            let mut server = mockito::Server::new_async().await;
            let busy = server
                .mock("GET", "/")
                .with_status(status)
                .expect(1)
                .create_async()
                .await;
            let ready = server
                .mock("GET", "/")
                .with_header("content-type", "text/event-stream")
                .with_body("data: a\n\n")
                .create_async()
                .await;
            let mut events = EventStream::new(reqwest::Client::new().get(server.url()));
            assert_eq!(events.next().await.unwrap(), "a", "{status}");
            busy.assert_async().await;
            ready.assert_async().await;
        }
    }

    #[tokio::test]
    async fn it_reconnects_from_the_last_id() {
        let mut server = mockito::Server::new_async().await;
        let second = server
            .mock("GET", "/")
            .match_header("last-event-id", "7")
            .with_header("content-type", "text/event-stream; charset=utf-8")
            .with_body("data: b\n\n")
            .create_async()
            .await;
        let first = server
            .mock("GET", "/")
            .match_header("last-event-id", mockito::Matcher::Missing)
            .with_header("content-type", "text/event-stream")
            .with_body("retry: 1\nid: 7\ndata: a\n\ndata: cut off")
            .create_async()
            .await;
        let mut events = EventStream::new(reqwest::Client::new().get(server.url()));
        assert_eq!(events.next().await.unwrap(), "a");
        assert_eq!(events.next().await.unwrap(), "b");
        first.assert_async().await;
        second.assert_async().await;
    }

    #[tokio::test]
    async fn a_refused_stream_is_an_error() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/")
            .with_status(404)
            .create_async()
            .await;
        let mut events = EventStream::new(reqwest::Client::new().get(server.url()));
        let error = events.next().await.unwrap_err();
        assert!(
            matches!(error, CliError::Api { status: 404, .. }),
            "{error}"
        );
    }
}

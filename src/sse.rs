use anyhow::{Result, anyhow};
use reqwest::Response;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Reads JSON messages from a `text/event-stream` response.
pub struct SseReader {
    response: Response,
    parser: Parser,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Event {
    name: String,
    data: String,
}

#[derive(Default)]
struct Parser {
    buffer: Vec<u8>,
    event: Event,
}

impl SseReader {
    pub fn new(response: Response) -> Self {
        Self {
            response,
            parser: Parser::default(),
        }
    }

    /// Returns `None` when the stream ends. Dropping the future early loses no messages.
    pub async fn next<T: DeserializeOwned>(&mut self) -> Result<Option<T>> {
        loop {
            while let Some(event) = self.parser.next() {
                match &*event.name {
                    "ping" => {}
                    "error" => {
                        let body: Value = serde_json::from_str(&event.data).unwrap_or_default();
                        let message = body["message"].as_str().unwrap_or("Stream failed.");
                        return Err(anyhow!("{message}"));
                    }
                    _ => return Ok(Some(serde_json::from_str(&event.data)?)),
                }
            }
            match self.response.chunk().await? {
                Some(chunk) => self.parser.buffer.extend_from_slice(&chunk),
                None => return Ok(None),
            }
        }
    }
}

impl Parser {
    fn next(&mut self) -> Option<Event> {
        while let Some(end) = self.buffer.iter().position(|&byte| byte == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\r', '\n']);
            if let Some(name) = line.strip_prefix("event:") {
                self.event.name = name.trim().to_owned();
            } else if let Some(data) = line.strip_prefix("data:") {
                if !self.event.data.is_empty() {
                    self.event.data.push('\n');
                }
                self.event.data += data.trim_start();
            } else if line.is_empty() {
                let event = std::mem::take(&mut self.event);
                if !event.data.is_empty() {
                    return Some(event);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_events_split_at_any_byte() {
        let stream = ": comment\n\nevent: ping\ndata:\n\ndata: {\"line\":\"ፈጣን\"}\r\n\r\nevent: log\ndata: a\ndata: b\n\ndata: unfinished";
        let expected = [
            Event {
                name: String::new(),
                data: "{\"line\":\"ፈጣን\"}".into(),
            },
            Event {
                name: "log".into(),
                data: "a\nb".into(),
            },
        ];
        for split in 0..stream.len() {
            let (first, second) = stream.as_bytes().split_at(split);
            let mut parser = Parser::default();
            let mut events = Vec::new();
            for chunk in [first, second] {
                parser.buffer.extend_from_slice(chunk);
                events.extend(std::iter::from_fn(|| parser.next()));
            }
            assert_eq!(events, expected, "split at byte {split}");
        }
    }
}

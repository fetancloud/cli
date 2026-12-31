use std::net::{Ipv4Addr, Ipv6Addr};

use serde::Serialize;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct ZoneRecord {
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub content: String,
    pub ttl: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<u16>,
}

#[derive(Debug, Serialize)]
pub struct SkippedLine {
    pub line: usize,
    pub text: String,
    pub reason: String,
}

/// Reads a BIND zone file. Record names in the result are relative to `zone`.
pub fn parse_zone_file(text: &str, zone: &str) -> (Vec<ZoneRecord>, Vec<SkippedLine>) {
    let mut records = Vec::new();
    let mut skipped = Vec::new();
    let mut origin = zone.to_owned();
    let mut default_ttl = 3600;
    let mut name = "@".to_owned();

    for (index, line) in text.lines().enumerate() {
        let tokens = tokenize(line);
        let mut tokens = tokens.iter().map(String::as_str).peekable();
        match tokens.peek() {
            None => continue,
            Some(&"$ORIGIN") => {
                if let Some(value) = tokens.nth(1) {
                    origin = absolute(value, &origin, zone);
                }
                continue;
            }
            Some(&"$TTL") => {
                if let Some(ttl) = tokens.nth(1).and_then(|value| value.parse().ok()) {
                    default_ttl = ttl;
                }
                continue;
            }
            Some(directive) if directive.starts_with('$') => continue,
            Some(_) => {}
        }
        // An indented line belongs to the name above it.
        if !line.starts_with(char::is_whitespace)
            && let Some(value) = tokens.next()
        {
            name = relative(&absolute(value, &origin, zone), zone);
        }
        let mut ttl = default_ttl;
        while let Some(token) = tokens.peek() {
            if let Ok(value) = token.parse() {
                ttl = value;
            } else if !token.eq_ignore_ascii_case("IN") {
                break;
            }
            tokens.next();
        }
        let kind = tokens.next().unwrap_or_default().to_ascii_uppercase();
        // The zone manages these itself.
        if kind == "SOA" || (kind == "NS" && name == "@") {
            continue;
        }
        match parse_data(&kind, &tokens.collect::<Vec<_>>(), &origin) {
            Ok((content, priority)) => records.push(ZoneRecord {
                kind,
                name: name.clone(),
                content,
                ttl,
                priority,
            }),
            Err(reason) => skipped.push(SkippedLine {
                line: index + 1,
                text: line.trim().to_owned(),
                reason,
            }),
        }
    }
    (records, skipped)
}

/// Returns the content and priority of a record, or why it can't be imported.
fn parse_data(kind: &str, data: &[&str], origin: &str) -> Result<(String, Option<u16>), String> {
    match (kind, data) {
        ("A", [address, ..]) if address.parse::<Ipv4Addr>().is_ok() => {
            Ok(((*address).to_owned(), None))
        }
        ("A", _) => Err("Invalid IPv4 address".to_owned()),
        ("AAAA", [address, ..]) if address.parse::<Ipv6Addr>().is_ok() => {
            Ok(((*address).to_owned(), None))
        }
        ("AAAA", _) => Err("Invalid IPv6 address".to_owned()),
        ("CNAME" | "NS", [target, ..]) => Ok((host(target, origin), None)),
        ("CNAME" | "NS", []) => Err("Missing target".to_owned()),
        ("MX", [priority, server, ..]) if priority.parse::<u16>().is_ok() => {
            Ok((host(server, origin), priority.parse().ok()))
        }
        ("MX", _) => Err("Expected priority and mail server".to_owned()),
        ("TXT", []) => Err("Missing text".to_owned()),
        ("TXT", parts) => Ok((parts.concat(), None)),
        ("", _) => Err("Unreadable line".to_owned()),
        _ => Err(format!("{kind} records are not supported")),
    }
}

fn tokenize(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                if quoted {
                    tokens.push(std::mem::take(&mut current));
                }
                quoted = !quoted;
            }
            '\\' if quoted => current.extend(chars.next()),
            c if quoted => current.push(c),
            ';' => break,
            c if c.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// Returns the full name without its trailing dot.
fn absolute(name: &str, origin: &str, zone: &str) -> String {
    if name == "@" {
        return origin.to_owned();
    }
    if let Some(name) = name.strip_suffix('.') {
        return name.to_owned();
    }
    // Some exports leave out the trailing dot of full names.
    if name == zone || name.ends_with(&format!(".{zone}")) {
        return name.to_owned();
    }
    format!("{name}.{origin}")
}

fn relative(name: &str, zone: &str) -> String {
    if name == zone {
        return "@".to_owned();
    }
    let prefix = name
        .strip_suffix(zone)
        .and_then(|prefix| prefix.strip_suffix('.'));
    prefix.unwrap_or(name).to_owned()
}

/// Like [`absolute`], but takes a target with several labels as a full name.
fn host(target: &str, origin: &str) -> String {
    if target == "@" {
        return origin.to_owned();
    }
    if target.contains('.') {
        return target.trim_end_matches('.').to_owned();
    }
    format!("{target}.{origin}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_zone_file() {
        let text = r#"
$ORIGIN example.com.
$TTL 300
@ IN SOA ns1.example.com. admin.example.com. 1 2 3 4 5
@ IN NS ns1.example.com.
@ 3600 IN A 203.0.113.20
  IN AAAA 2001:db8::1
www IN CNAME @
@ IN MX 10 mail
@ IN TXT "v=spf1 mx " "-all; \"x\"" ; mail
_sip IN SRV 1 2 5060 sip.example.com.
bad IN A 300.0.0.1
$ORIGIN eu.example.com.
@ IN NS ns1.example.net.
api IN CNAME www.example.com.
full.example.com. 60 A 203.0.113.21
"#;
        let (records, skipped) = parse_zone_file(text, "example.com");
        let expected = [
            ("A", "@", "203.0.113.20", 3600, None),
            ("AAAA", "@", "2001:db8::1", 300, None),
            ("CNAME", "www", "example.com", 300, None),
            ("MX", "@", "mail.example.com", 300, Some(10)),
            ("TXT", "@", "v=spf1 mx -all; \"x\"", 300, None),
            ("NS", "eu", "ns1.example.net", 300, None),
            ("CNAME", "api.eu", "www.example.com", 300, None),
            ("A", "full", "203.0.113.21", 60, None),
        ];
        let expected = expected.map(|(kind, name, content, ttl, priority)| ZoneRecord {
            kind: kind.into(),
            name: name.into(),
            content: content.into(),
            ttl,
            priority,
        });
        assert_eq!(records, expected);
        let skipped: Vec<_> = skipped
            .iter()
            .map(|line| (line.line, &*line.reason))
            .collect();
        assert_eq!(
            skipped,
            [
                (11, "SRV records are not supported"),
                (12, "Invalid IPv4 address"),
            ]
        );
    }
}

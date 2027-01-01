use std::borrow::Cow;
use std::fmt::Display;
use std::io::{self, IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Result;
use comfy_table::{ContentArrangement, Table, presets};
use serde::Serialize;

const RED: u8 = 31;
const DIM: u8 = 2;

static CURSOR_HIDDEN: AtomicBool = AtomicBool::new(false);

/// Hides the stderr terminal cursor and restores it on drop.
pub struct CursorGuard;

impl CursorGuard {
    pub fn hide() -> Self {
        if !CURSOR_HIDDEN.swap(true, Ordering::SeqCst) {
            let mut stderr = io::stderr().lock();
            let _ = stderr.write_all(b"\x1b[?25l");
            let _ = stderr.flush();
        }
        Self
    }
}

impl Drop for CursorGuard {
    fn drop(&mut self) {
        restore_cursor();
    }
}

/// Restores the cursor if hidden. Safe to call from panic hooks and signal cleanup.
pub fn restore_cursor() {
    if CURSOR_HIDDEN.swap(false, Ordering::SeqCst) {
        let mut stderr = io::stderr().lock();
        let _ = stderr.write_all(b"\x1b[?25h");
        let _ = stderr.flush();
    }
}

pub fn print_error(err: &anyhow::Error) {
    print_styled(RED, format_args!("{err:#}"));
}

pub fn print_note(text: impl Display) {
    print_styled(DIM, text);
}

fn print_styled(style: u8, text: impl Display) {
    let mut stderr = io::stderr();
    let _ = if use_color(&stderr) {
        writeln!(stderr, "\x1b[{style}m{text}\x1b[0m")
    } else {
        writeln!(stderr, "{text}")
    };
}

fn use_color(stream: &impl IsTerminal) -> bool {
    stream.is_terminal()
        && std::env::var_os("NO_COLOR").is_none()
        && std::env::var_os("TERM").is_none_or(|term| term != "dumb")
}

pub fn print_json(value: &impl Serialize) -> Result<()> {
    writeln!(io::stdout(), "{}", serde_json::to_string_pretty(value)?)?;
    Ok(())
}

/// Prints a `FIELD`/`VALUE` table.
pub fn print_fields<'a>(fields: impl IntoIterator<Item = (&'a str, String)>) -> Result<()> {
    let rows = fields
        .into_iter()
        .map(|(field, value)| [field.to_owned(), value]);
    print_table(["FIELD", "VALUE"], rows)
}

pub fn print_table<const N: usize>(
    headers: [&str; N],
    rows: impl IntoIterator<Item = [String; N]>,
) -> Result<()> {
    let stdout = io::stdout();
    let table = render_table(headers, rows, terminal_width());
    let (header, rows) = table.split_once('\n').unwrap_or((&table, ""));
    if use_color(&stdout) {
        writeln!(&stdout, "\x1b[{DIM}m{header}\x1b[0m\n{rows}")?;
    } else {
        writeln!(&stdout, "{header}\n{rows}")?;
    }
    Ok(())
}

/// Returns `None` when the output isn't a terminal.
pub fn terminal_width() -> Option<u16> {
    if !io::stdout().is_terminal() {
        return None;
    }
    let (columns, _) = crossterm::terminal::size().ok()?;
    (columns > 0).then_some(columns)
}

fn render_table<const N: usize>(
    headers: [&str; N],
    rows: impl IntoIterator<Item = [String; N]>,
    width: Option<u16>,
) -> String {
    let mut table = Table::new();
    table.load_style(presets::NOTHING);
    if let Some(width) = width {
        table.set_width(width);
        table.set_content_arrangement(ContentArrangement::Dynamic);
    }
    table.set_header(headers);
    for row in rows {
        table.add_row(row.iter().map(|cell| escape_control(cell)));
    }
    for (index, column) in table.column_iter_mut().enumerate() {
        column.set_padding((u16::from(index > 0), u16::from(index + 1 < N)));
    }
    table.trim_fmt()
}

/// Makes text from the server safe to print: escapes control characters and expands tabs.
pub fn escape_control(text: &str) -> Cow<'_, str> {
    if !text.contains(|c: char| c.is_control() && c != '\n') {
        return Cow::Borrowed(text);
    }
    let mut escaped = String::with_capacity(text.len());
    for c in text.replace("\r\n", "\n").chars() {
        match c {
            '\t' => escaped += "    ",
            '\r' => escaped.push('\n'),
            c if c.is_control() && c != '\n' => escaped += &format!("\\x{:02x}", c as u32),
            c => escaped.push(c),
        }
    }
    Cow::Owned(escaped)
}

pub fn or_dash(value: Option<impl ToString>) -> String {
    value.map_or_else(|| "-".to_owned(), |value| value.to_string())
}

pub fn yes_no(value: bool) -> String {
    if value { "yes" } else { "no" }.to_owned()
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    match bytes as f64 {
        size if size < KB => format!("{bytes} B"),
        size if size < MB => format!("{:.1} KB", size / KB),
        size if size < GB => format!("{:.1} MB", size / MB),
        size => format!("{:.2} GB", size / GB),
    }
}

#[cfg(test)]
mod tests {
    use unicode_width::UnicodeWidthStr;

    use super::*;

    #[test]
    fn aligns_columns_without_outer_padding() {
        let rows = [
            ["app_1".to_owned(), "ፈጣን-api".to_owned()],
            ["app_22".to_owned(), "日本語".to_owned()],
        ];
        assert_eq!(
            render_table(["ID", "NAME"], rows, None),
            "ID      NAME\napp_1   ፈጣን-api\napp_22  日本語"
        );
    }

    #[test]
    fn wraps_and_escapes_untrusted_cells() {
        let rows = [[
            "line 1\nline 2 🚀".to_owned(),
            format!("ok\x1b[32m{}", "long ".repeat(20)),
        ]];
        let table = render_table(["NAME", "NOTE"], rows, Some(40));
        assert!(!table.contains('\x1b'));
        assert!(table.contains("line 2 🚀"));
        for line in table.lines() {
            assert!(line.width() <= 40, "{line}");
        }
    }
}

use std::io::{self, Write};

use anyhow::Result;
use comfy_table::{ContentArrangement, Table, presets};
use serde::Deserialize;
use serde_json::Value;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::output::{escape_control, terminal_width};

const PIPED_WIDTH: u16 = 120;
const MIN_WIDTH: u16 = 20;
const MIN_COLUMN_WIDTH: usize = 4;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    columns: Vec<Column>,
    rows: Vec<Row>,
    row_count: u64,
    rows_affected: u64,
    duration_ms: u64,
    truncated: bool,
}

#[derive(Debug, Deserialize)]
struct Column {
    name: String,
}

#[derive(Debug, Deserialize)]
struct Row {
    cells: Vec<Cell>,
}

#[derive(Debug, Deserialize)]
struct Cell {
    value: Value,
}

impl QueryResult {
    /// Prints the rows and returns a summary of them.
    pub fn print(&self) -> Result<String> {
        if self.columns.is_empty() {
            return Ok(format!(
                "{} row(s) affected ({}ms)",
                self.rows_affected, self.duration_ms
            ));
        }
        let table = self.render(terminal_width().unwrap_or(PIPED_WIDTH));
        writeln!(io::stdout(), "{table}")?;
        Ok(format!(
            "{} row(s) in {}ms{}",
            self.row_count,
            self.duration_ms,
            if self.truncated { " (truncated)" } else { "" }
        ))
    }

    /// Renders a table, or one block per row when the columns don't fit.
    fn render(&self, width: u16) -> String {
        let width = width.max(MIN_WIDTH);
        let headers: Vec<String> = self
            .columns
            .iter()
            .map(|column| escape_control(&column.name).into_owned())
            .collect();
        let rows: Vec<Vec<String>> = self
            .rows
            .iter()
            .map(|row| {
                row.cells
                    .iter()
                    .map(|cell| format_cell(&cell.value))
                    .collect()
            })
            .collect();
        if !fits(&headers, &rows, width.into()) {
            return render_blocks(&headers, &rows, width.into());
        }
        let mut table = Table::new();
        table.load_style(presets::UTF8_FULL_CONDENSED.with_rounded_corners());
        table.set_width(width);
        table.set_content_arrangement(ContentArrangement::Dynamic);
        table.set_header(headers);
        table.add_rows(rows);
        table.to_string()
    }
}

/// Quotes values that would otherwise look like NULL or an empty cell.
fn format_cell(value: &Value) -> String {
    match value {
        Value::Null => "NULL".to_owned(),
        Value::String(text) if text.is_empty() || text == "NULL" || text.starts_with('"') => {
            let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
            format!("\"{}\"", escape_control(&escaped))
        }
        Value::String(text) => escape_control(text).into_owned(),
        value => value.to_string(),
    }
}

fn text_width(text: &str) -> usize {
    text.lines().map(str::width).max().unwrap_or(0)
}

/// Whether a table keeps every column readable at this width.
fn fits(headers: &[String], rows: &[Vec<String>], width: usize) -> bool {
    if headers.len() == 1 || rows.is_empty() {
        return true;
    }
    let borders = 3 * headers.len() + 1;
    let (mut smallest, mut natural) = (borders, borders);
    for (index, header) in headers.iter().enumerate() {
        let widest_cell = rows.iter().map(|row| text_width(&row[index])).max();
        let column = text_width(header).max(widest_cell.unwrap_or(0));
        natural += column;
        smallest += column.min(text_width(header).clamp(MIN_COLUMN_WIDTH, 10));
    }
    smallest <= width && (headers.len() < 5 || natural <= width * 2)
}

fn render_blocks(headers: &[String], rows: &[Vec<String>], width: usize) -> String {
    let longest = headers.iter().map(|header| text_width(header)).max();
    let label_width = longest.unwrap_or(0).min((width / 3).min(28));
    let value_width = width - label_width - 3;

    let mut lines = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let title = format!("── Row {} ", index + 1);
        let rule = "─".repeat(width.saturating_sub(title.width()));
        lines.push(title + &rule);
        for (header, value) in headers.iter().zip(row) {
            let labels = wrap(header, label_width);
            let values = wrap(value, value_width);
            for index in 0..labels.len().max(values.len()) {
                let label = labels.get(index).map_or("", String::as_str);
                let value = values.get(index).map_or("", String::as_str);
                let padding = " ".repeat(label_width - label.width());
                lines.push(format!("{label}{padding} │ {value}"));
            }
        }
        lines.push(String::new());
    }
    lines.pop();
    lines.join("\n")
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let mut current = String::new();
        let mut current_width = 0;
        for c in line.chars() {
            let char_width = c.width().unwrap_or(0);
            if current_width + char_width > width {
                lines.push(std::mem::take(&mut current));
                current_width = 0;
            }
            current.push(c);
            current_width += char_width;
        }
        lines.push(current);
    }
    lines
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn result(columns: &[&str], rows: &[&[Option<&str>]]) -> QueryResult {
        let columns: Vec<_> = columns
            .iter()
            .map(|name| json!({ "name": name, "type": "text" }))
            .collect();
        let rows: Vec<_> = rows
            .iter()
            .map(|row| {
                let cells: Vec<_> = row.iter().map(|value| json!({ "value": value })).collect();
                json!({ "cells": cells })
            })
            .collect();
        serde_json::from_value(json!({
            "columns": columns,
            "rows": rows,
            "rowCount": rows.len(),
            "rowsAffected": 3,
            "durationMs": 11,
            "truncated": false,
        }))
        .unwrap()
    }

    fn render(result: &QueryResult, width: u16) -> String {
        let output = result.render(width);
        for line in output.lines() {
            assert!(line.width() <= width.into(), "over {width}: {line}");
        }
        output
    }

    #[test]
    fn tells_null_empty_and_literal_null_apart() {
        let output = render(
            &result(
                &["k", "v"],
                &[
                    &[Some("null"), None],
                    &[Some("empty"), Some("")],
                    &[Some("literal"), Some("NULL")],
                    &[Some("price"), Some("1.50")],
                ],
            ),
            80,
        );
        assert!(output.contains("│ null    ┆ NULL"), "{output}");
        assert!(output.contains("│ empty   ┆ \"\""), "{output}");
        assert!(output.contains("│ literal ┆ \"NULL\""), "{output}");
        assert!(output.contains("│ price   ┆ 1.50"), "{output}");
    }

    #[test]
    fn keeps_untrusted_wide_and_multiline_values_readable() {
        let create = "CREATE TABLE `users_ፈጣን` (\r\n\t`id` int COMMENT '🚀日本語 Cafe\u{301}'\r\n)";
        let rows = result(
            &["id", "id", "url", "definition", "untrusted"],
            &[&[
                Some("100"),
                Some("200"),
                Some("https://console.fetan.cloud/applications/app_0123456789/deployments/dep_1"),
                Some(create),
                Some("safe\x1b[31mred\x07end"),
            ]],
        );
        for width in [40, 80, 120, 240] {
            let output = render(&rows, width);
            assert!(!output.contains(['\r', '\t', '\x1b', '\x07']));
            for value in ["100", "200", "日", "red"] {
                assert!(output.contains(value), "{value} at {width}: {output}");
            }
        }
        assert!(render(&rows, 40).starts_with("── Row 1 ─"));
        assert!(render(&rows, 240).starts_with('╭'));
    }
}

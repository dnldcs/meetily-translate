use crate::summary::processor::contains_reasoning_marker;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::Value;
use whatlang::{detect, Lang};

static BLOCK_PREFIX: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^(?:[ \t]*(?:>[ \t]?|#{1,6}(?:[ \t]+|$)|(?:[-+*]|[0-9]{1,9}[.)])[ \t]+(?:\[[ xX]\][ \t]+)?))+").unwrap()
});
static MARKDOWN_RULE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"^(?:[-*_][ \t]*){3,}$|^=+[ \t]*$|^\|?[ \t]*:?-+:?[ \t]*(?:\|[ \t]*:?-+:?[ \t]*)+\|?$",
    )
    .unwrap()
});
static INLINE_SYNTAX: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"<!--[^\n]*?-->|</?[A-Za-z][^<>]*?>|<[^<>\s]+:[^<>\s]+>|(?:https?://|www\.)(?:[^\s<>\[\]()*\x60]+|\([^\s<>()]*\))+|[\w.+-]+@[\w.-]+\.[A-Za-z]{2,}|\\[[:punct:]]|&(?:[a-zA-Z]+|#[0-9]+|#x[0-9a-fA-F]+);|\x60+|\*+|_+|~{2,}|\^|\[\^[^\]\n]+\]|!\[|[\[\]|]|[ \t]+#+[ \t]*$"#).unwrap()
});
static URL: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?:https?://|www\.)[^\s<>]+|[\w.+-]+@[\w.-]+\.[A-Za-z]{2,}").unwrap()
});
static ORDERED_MARKER: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[0-9]{1,9}[.)][ \t]").unwrap());
static REFERENCE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\[([^\]\n]+)\]:").unwrap());

#[derive(Default)]
pub(super) struct Summary {
    parts: Vec<Part>,
}

enum Part {
    Literal(String),
    Text {
        plain: String,
        source: String,
    },
    ReferenceSuffix {
        label_start: usize,
        original: String,
        expanded: String,
    },
}

impl Summary {
    pub(super) fn parse(raw_result_json: &str) -> Result<Self, String> {
        let mut summary = Self::default();
        let value: Value = serde_json::from_str(raw_result_json)
            .map_err(|_| "The saved summary has invalid JSON.".to_string())?;
        if let Some(blocks) = value["summary_json"].as_array() {
            summary.blocks(blocks, "")?;
        } else if let Some(markdown) = value["markdown"].as_str() {
            summary.markdown(markdown)?;
        } else if let Some(legacy) = value.as_object() {
            let mut keys = Vec::new();
            if let Some(order) = value["_section_order"].as_array() {
                for key in order.iter().filter_map(Value::as_str) {
                    if !keys.contains(&key) {
                        keys.push(key);
                    }
                }
            }
            for key in legacy.keys().map(String::as_str) {
                if !keys.contains(&key) {
                    keys.push(key);
                }
            }
            for key in keys {
                if matches!(
                    key,
                    "MeetingName"
                        | "_section_order"
                        | "english_cache"
                        | "reasoning"
                        | "raw_summary"
                ) {
                    continue;
                }
                let section = &value[key];
                let Some(blocks) = section["blocks"].as_array() else {
                    continue;
                };
                if let Some(title) = section["title"].as_str() {
                    summary.literal(if key == "title" { "# " } else { "## " });
                    summary.plain(title)?;
                    summary.literal("\n\n");
                }
                for block in blocks {
                    if let Some(content) = block["content"].as_str() {
                        summary.literal(match block["type"].as_str() {
                            Some("heading1") => "### ",
                            Some("heading2") => "#### ",
                            Some("bullet") => "- ",
                            _ => "",
                        });
                        // The legacy editor displays the stored content as literal text.
                        summary.plain(content)?;
                        summary.literal("\n\n");
                    }
                }
            }
        }
        if summary.parts.iter().all(|part| match part {
            Part::Literal(text) => text.trim().is_empty(),
            Part::Text { .. } | Part::ReferenceSuffix { .. } => false,
        }) {
            return Err("The saved summary is empty.".to_string());
        }
        Ok(summary)
    }

    pub(super) fn texts(&self) -> Vec<String> {
        self.parts
            .iter()
            .filter_map(|part| match part {
                Part::Text { plain, .. } => Some(plain.clone()),
                Part::Literal(_) | Part::ReferenceSuffix { .. } => None,
            })
            .collect()
    }

    pub(super) fn is_english(&self) -> bool {
        let mut text = String::new();
        for part in &self.parts {
            let Part::Text { plain, .. } = part else {
                continue;
            };
            // A long English section must not mask a shorter non-English item.
            for sentence in plain.split(['.', '!', '?', ';', '\n']) {
                let letters = sentence
                    .chars()
                    .filter(|letter| letter.is_alphabetic())
                    .count();
                if letters < 8 {
                    continue;
                }
                if detect(sentence).is_some_and(|info| {
                    info.lang() != Lang::Eng
                        && (info.is_reliable() || (letters >= 20 && info.confidence() >= 0.25))
                }) {
                    return false;
                }
            }
            text.push_str(plain);
            text.push(' ');
        }
        text.trim().is_empty()
            || detect(&text)
                .is_some_and(|info| info.lang() == Lang::Eng && info.confidence() >= 0.25)
    }

    pub(super) fn render(&self, translated: &[String]) -> Result<String, String> {
        let mut rendered = String::new();
        let mut translations = translated.iter();
        let mut last_edit = None;
        for (index, part) in self.parts.iter().enumerate() {
            match part {
                Part::Literal(text) => rendered.push_str(text),
                Part::ReferenceSuffix {
                    label_start,
                    original,
                    expanded,
                } => {
                    rendered.push_str(if last_edit.is_some_and(|edited| edited >= *label_start) {
                        expanded
                    } else {
                        original
                    });
                }
                Part::Text { plain, source } => {
                    let text = translations
                        .next()
                        .ok_or("The summary translation is incomplete.")?;
                    if text.trim().is_empty() || contains_reasoning_marker(text) {
                        return Err("The summary translation contains invalid text.".to_string());
                    }
                    if text == plain {
                        rendered.push_str(source);
                    } else {
                        last_edit = Some(index);
                        rendered.push_str(&escape_text(
                            &text.split_whitespace().collect::<Vec<_>>().join(" "),
                        ));
                    }
                }
            }
        }
        if translations.next().is_some() {
            return Err("The summary translation returned extra text.".to_string());
        }
        Ok(rendered)
    }

    fn literal(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(Part::Literal(last)) = self.parts.last_mut() {
            last.push_str(text);
        } else {
            self.parts.push(Part::Literal(text.to_string()));
        }
    }

    fn text(&mut self, text: &str, escape_source: bool) -> Result<(), String> {
        if contains_reasoning_marker(text) {
            return Err("The saved summary contains unprocessed reasoning markup.".to_string());
        }
        let trimmed = text.trim();
        if !trimmed.chars().any(char::is_alphabetic) {
            self.literal(&if escape_source {
                escape_text(text)
            } else {
                text.to_string()
            });
            return Ok(());
        }
        self.literal(&text[..text.len() - text.trim_start().len()]);
        self.parts.push(Part::Text {
            plain: trimmed.to_string(),
            source: if escape_source {
                escape_text(trimmed)
            } else {
                trimmed.to_string()
            },
        });
        self.literal(&text[text.trim_end().len()..]);
        Ok(())
    }

    fn plain(&mut self, text: &str) -> Result<(), String> {
        let mut offset = 0;
        for url in URL.find_iter(text) {
            self.text(&text[offset..url.start()], true)?;
            self.literal(&escape_text(url.as_str()));
            offset = url.end();
        }
        self.text(&text[offset..], true)
    }

    fn markdown(&mut self, markdown: &str) -> Result<(), String> {
        if contains_reasoning_marker(markdown) {
            return Err("The saved summary contains unprocessed reasoning markup.".to_string());
        }
        let references: Vec<String> = markdown
            .lines()
            .filter_map(|line| REFERENCE.captures(line.trim_start()))
            .map(|captures| captures[1].to_lowercase())
            .collect();
        let mut fence = None;
        let mut comment = false;
        for line in markdown.split_inclusive('\n') {
            let content = line.trim_end_matches(['\r', '\n']);
            let prefix = BLOCK_PREFIX.find(content).map_or(0, |found| found.end());
            let body = &content[prefix..];
            let trimmed = body.trim_start();
            if comment || (trimmed.starts_with("<!--") && !trimmed.contains("-->")) {
                self.literal(line);
                comment = !trimmed.contains("-->");
                continue;
            }
            let marker = trimmed.chars().next().filter(|ch| matches!(ch, '`' | '~'));
            let fence_len = marker.map_or(0, |ch| {
                trimmed.chars().take_while(|part| *part == ch).count()
            });
            if let Some((ch, width)) = fence {
                self.literal(line);
                if marker == Some(ch)
                    && fence_len >= width
                    && trimmed[fence_len..].trim().is_empty()
                {
                    fence = None;
                }
            } else if fence_len >= 3 {
                self.literal(line);
                fence = marker.map(|ch| (ch, fence_len));
            } else if let Some(definition) = REFERENCE
                .captures(trimmed)
                .filter(|reference| reference[1].starts_with('^'))
            {
                let declaration_end =
                    content.len() - trimmed.len() + definition.get(0).unwrap().end();
                self.literal(&content[..declaration_end]);
                self.markdown_inline(&content[declaration_end..], &references)?;
                self.literal(&line[content.len()..]);
            } else if (prefix == 0 && (body.starts_with("    ") || body.starts_with('\t')))
                || REFERENCE.is_match(trimmed)
                || MARKDOWN_RULE.is_match(trimmed)
                || MARKDOWN_RULE.is_match(content.trim())
            {
                self.literal(line);
            } else {
                self.literal(&content[..prefix]);
                self.markdown_inline(body, &references)?;
                self.literal(&line[content.len()..]);
            }
        }
        Ok(())
    }

    fn markdown_inline(&mut self, mut line: &str, references: &[String]) -> Result<(), String> {
        while let Some(token) = INLINE_SYNTAX.find(line) {
            self.text(&line[..token.start()], false)?;
            let syntax = token.as_str();
            let tail = &line[token.end()..];
            let mut preserved = token.end();
            if syntax.starts_with('`') {
                if let Some(end) = closing_code_span(tail, syntax.len()) {
                    preserved += end;
                }
            } else if syntax == "]" {
                preserved += link_suffix_len(tail);
            }
            self.literal(&line[token.start()..preserved]);
            if matches!(syntax, "[" | "![") {
                if let Some(close) = tail.find(']') {
                    let label = &tail[..close];
                    let suffix = &tail[close + 1..];
                    let collapsed = suffix.starts_with("[]");
                    if !label.starts_with('^')
                        && !label.contains(['[', ']'])
                        && (collapsed || link_suffix_len(suffix) == 0)
                        && references.iter().any(|item| item == &label.to_lowercase())
                    {
                        let label_start = self.parts.len();
                        self.markdown_inline(label, &[])?;
                        self.literal("]");
                        self.parts.push(Part::ReferenceSuffix {
                            label_start,
                            original: if collapsed {
                                "[]".into()
                            } else {
                                String::new()
                            },
                            expanded: format!("[{label}]"),
                        });
                        preserved += close + 1 + if collapsed { 2 } else { 0 };
                    }
                }
            }
            line = &line[preserved..];
        }
        self.text(line, false)
    }

    fn blocks(&mut self, blocks: &[Value], indent: &str) -> Result<(), String> {
        let mut next_number = None;
        for block in blocks {
            let props = &block["props"];
            let content = &block["content"];
            let kind = block["type"].as_str().unwrap_or("paragraph");
            let marker = match kind {
                "heading" => format!(
                    "{} ",
                    "#".repeat(props["level"].as_u64().unwrap_or(1).clamp(1, 6) as usize)
                ),
                "bulletListItem" => "- ".to_string(),
                "numberedListItem" => {
                    let number = props["start"].as_u64().or(next_number).unwrap_or(1);
                    next_number = Some(number.saturating_add(1));
                    format!("{number}. ")
                }
                "checkListItem" => {
                    if props["checked"].as_bool() == Some(true) {
                        "- [x] ".into()
                    } else {
                        "- [ ] ".into()
                    }
                }
                "quote" => "> ".into(),
                "toggleListItem" => "- ".into(),
                _ => String::new(),
            };
            if kind != "numberedListItem" {
                next_number = None;
            }
            self.literal(indent);
            self.literal(&marker);
            match kind {
                "codeBlock" => {
                    let code = block_code(content);
                    let width = code.split(|ch| ch != '`').map(str::len).max().unwrap_or(0) + 1;
                    let fence = "`".repeat(width.max(3));
                    self.literal(&fence);
                    if let Some(language) = props["language"].as_str().filter(|language| {
                        language
                            .chars()
                            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '+'))
                    }) {
                        self.literal(language);
                    }
                    self.literal("\n");
                    for line in code.lines() {
                        self.literal(indent);
                        self.literal(line);
                        self.literal("\n");
                    }
                    self.literal(indent);
                    self.literal(&fence);
                }
                "table" => self.table(content, indent)?,
                "image" | "video" | "audio" | "file" => {
                    if let Some(url) = props["url"].as_str().filter(|url| !url.is_empty()) {
                        if kind == "image" {
                            self.literal("!");
                        }
                        self.literal("[");
                        self.plain(
                            props["caption"]
                                .as_str()
                                .filter(|caption| !caption.is_empty())
                                .or_else(|| props["name"].as_str())
                                .unwrap_or(""),
                        )?;
                        self.literal("]");
                        self.link_target(url);
                    }
                }
                "divider" => self.literal("---"),
                _ => self.inlines(content)?,
            }
            self.literal("\n");
            if let Some(children) = block["children"]
                .as_array()
                .filter(|children| !children.is_empty())
            {
                let padding = match kind {
                    "numberedListItem" => marker.len(),
                    "bulletListItem" | "checkListItem" | "toggleListItem" => 2,
                    _ => 0,
                };
                self.blocks(children, &format!("{indent}{}", " ".repeat(padding)))?;
            }
            if !kind.ends_with("ListItem") {
                self.literal("\n");
            }
        }
        Ok(())
    }

    fn inlines(&mut self, value: &Value) -> Result<(), String> {
        if let Some(text) = value.as_str() {
            return self.plain(text);
        }
        if let Some(inlines) = value.as_array() {
            for inline in inlines {
                match inline["type"].as_str() {
                    Some("link") => {
                        if let Some(href) = inline["href"].as_str() {
                            self.literal("[");
                            self.inlines(&inline["content"])?;
                            self.literal("]");
                            self.link_target(href);
                        } else {
                            self.inlines(&inline["content"])?;
                        }
                    }
                    Some("hardBreak") => self.literal("  \n"),
                    Some("text") | None => {
                        if let Some(text) = inline.as_str().or_else(|| inline["text"].as_str()) {
                            self.styled_text(text, &inline["styles"])?;
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn styled_text(&mut self, text: &str, styles: &Value) -> Result<(), String> {
        if styles["code"].as_bool() == Some(true) {
            let width = text.split(|ch| ch != '`').map(str::len).max().unwrap_or(0) + 1;
            let fence = "`".repeat(width);
            let pad = text.starts_with('`')
                || text.ends_with('`')
                || (text.starts_with(' ') && text.ends_with(' ') && !text.trim().is_empty());
            self.literal(&fence);
            if pad {
                self.literal(" ");
            }
            self.literal(text);
            if pad {
                self.literal(" ");
            }
            self.literal(&fence);
            return Ok(());
        }
        let core = text.trim();
        if core.is_empty() {
            return self.plain(text);
        }
        self.literal(&text[..text.len() - text.trim_start().len()]);
        let markers = [
            ("bold", "**", "**"),
            ("italic", "*", "*"),
            ("strike", "~~", "~~"),
            ("underline", "<u>", "</u>"),
        ];
        for (style, open, _) in markers {
            if styles[style].as_bool() == Some(true) {
                self.literal(open);
            }
        }
        self.plain(core)?;
        for (style, _, close) in markers.into_iter().rev() {
            if styles[style].as_bool() == Some(true) {
                self.literal(close);
            }
        }
        self.literal(&text[text.trim_end().len()..]);
        Ok(())
    }

    fn table(&mut self, content: &Value, indent: &str) -> Result<(), String> {
        let Some(rows) = content["rows"].as_array() else {
            return Ok(());
        };
        for (index, row) in rows.iter().enumerate() {
            let Some(cells) = row["cells"].as_array() else {
                continue;
            };
            if index != 0 {
                self.literal(indent);
            }
            self.literal("|");
            for cell in cells {
                self.literal(" ");
                self.inlines(if cell.is_object() {
                    &cell["content"]
                } else {
                    cell
                })?;
                self.literal(" |");
            }
            if index == 0 {
                self.literal("\n");
                self.literal(indent);
                self.literal("|");
                for _ in cells {
                    self.literal(" --- |");
                }
            }
            if index + 1 < rows.len() {
                self.literal("\n");
            }
        }
        Ok(())
    }

    fn link_target(&mut self, url: &str) {
        self.literal("(<");
        self.literal(
            &url.replace('<', "%3C")
                .replace('>', "%3E")
                .replace('\n', "%0A")
                .replace('\r', "%0D"),
        );
        self.literal(">)");
    }
}

fn escape_text(text: &str) -> String {
    let mut escaped = String::new();
    let ordered_marker = ORDERED_MARKER.find(text).map(|marker| marker.end() - 2);
    let mut line_start = true;
    for (offset, character) in text.char_indices() {
        if ordered_marker == Some(offset)
            || (line_start && matches!(character, '+' | '-'))
            || matches!(
                character,
                '\\' | '`'
                    | '*'
                    | '_'
                    | '{'
                    | '}'
                    | '['
                    | ']'
                    | '<'
                    | '>'
                    | '#'
                    | '!'
                    | '|'
                    | '~'
                    | '&'
            )
        {
            escaped.push('\\');
        }
        escaped.push(character);
        if character == '\n' {
            line_start = true;
        } else if !character.is_whitespace() {
            line_start = false;
        }
    }
    escaped
}

fn closing_code_span(tail: &str, width: usize) -> Option<usize> {
    let bytes = tail.as_bytes();
    let mut offset = 0;
    while offset < bytes.len() {
        if bytes[offset] != b'`' {
            offset += 1;
            continue;
        }
        let start = offset;
        while bytes.get(offset) == Some(&b'`') {
            offset += 1;
        }
        if offset - start == width {
            return Some(offset);
        }
    }
    None
}

fn link_suffix_len(tail: &str) -> usize {
    if tail.starts_with('[') {
        return tail.find(']').map_or(0, |close| close + 1);
    }
    if !tail.starts_with('(') {
        return 0;
    }
    let mut depth = 0;
    let mut escaped = false;
    let mut angle = false;
    let mut quote = None;
    let mut previous = '(';
    for (offset, ch) in tail.char_indices() {
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if let Some(delimiter) = quote {
            if ch == delimiter {
                quote = None;
            }
        } else if angle {
            angle = ch != '>';
        } else {
            match ch {
                '<' => angle = true,
                '\'' | '"' if previous.is_whitespace() => quote = Some(ch),
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return offset + 1;
                    }
                }
                _ => {}
            }
        }
        previous = ch;
    }
    0
}

fn block_code(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.to_string();
    }
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|inline| inline.as_str().or_else(|| inline["text"].as_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn markdown_round_trips_without_sending_syntax_or_link_targets() {
        let markdown = "## Decisiones\r\n\r\n- [x] **Aprobado**\n  - [Ver acta](https://example.com/reunión(a) \"Título\") y `identificador`.\n\n```sh\necho secreto\n```\n";
        let summary = Summary::parse(&json!({ "markdown": markdown }).to_string()).unwrap();
        assert_eq!(summary.texts(), ["Decisiones", "Aprobado", "Ver acta", "y"]);
        assert_eq!(summary.render(&summary.texts()).unwrap(), markdown);

        let translated = ["Decisions", "Approved", "Read the minutes", "and"].map(str::to_string);
        let rendered = summary.render(&translated).unwrap();
        assert_eq!(
            rendered,
            "## Decisions\r\n\r\n- [x] **Approved**\n  - [Read the minutes](https://example.com/reunión(a) \"Título\") and `identificador`.\n\n```sh\necho secreto\n```\n"
        );
    }

    #[test]
    fn blocknote_takes_precedence_and_preserves_nested_actions() {
        let raw = json!({
            "markdown": "Cached editor markdown",
            "MeetingName": "Metadata",
            "english_cache": {"markdown": "Stale English"},
            "summary_json": [
                {"type": "heading", "props": {"level": 2}, "content": [
                    {"type": "text", "text": "Decisiones"}
                ]},
                {"type": "checkListItem", "props": {"checked": true}, "content": [
                    {"type": "text", "text": "Aprobado", "styles": {"bold": true}}
                ], "children": [
                    {"type": "bulletListItem", "content": [
                        {"type": "link", "href": "https://example.com/path", "content": [
                            {"type": "text", "text": "Ver acta", "styles": {"italic": true}}
                        ]},
                        {"type": "text", "text": " "},
                        {"type": "text", "text": "clave", "styles": {"code": true}}
                    ]}
                ]}
            ]
        });
        let summary = Summary::parse(&raw.to_string()).unwrap();
        assert_eq!(summary.texts(), ["Decisiones", "Aprobado", "Ver acta"]);
        assert_eq!(
            summary.render(&summary.texts()).unwrap(),
            "## Decisiones\n\n- [x] **Aprobado**\n  - [*Ver acta*](<https://example.com/path>) `clave`\n"
        );
    }

    #[test]
    fn legacy_uses_the_saved_order_and_rejects_incomplete_translations() {
        let raw = json!({
            "_section_order": ["issues", "notes", "issues"],
            "MeetingName": "Metadata",
            "notes": {"title": "Notas", "blocks": [{"type": "text", "content": "Texto"}]},
            "issues": {"title": "Problemas", "blocks": [{"type": "bullet", "content": "Pendiente"}]}
        });
        let summary = Summary::parse(&raw.to_string()).unwrap();
        assert_eq!(
            summary.texts(),
            ["Problemas", "Pendiente", "Notas", "Texto"]
        );
        assert_eq!(
            summary.render(&summary.texts()).unwrap(),
            "## Problemas\n\n- Pendiente\n\n## Notas\n\nTexto\n\n"
        );
        assert!(summary.render(&[]).is_err());
    }

    #[test]
    fn shortcut_and_collapsed_reference_links_keep_their_original_targets() {
        let markdown = "[Acta] y [Plan][][^fuente]\n\n[Acta]: https://example.com/minutes\n[Plan]: https://example.com/plan\n[^fuente]: La grabación\n";
        let summary = Summary::parse(&json!({"markdown": markdown}).to_string()).unwrap();
        assert_eq!(summary.texts(), ["Acta", "y", "Plan", "La grabación"]);
        assert_eq!(summary.render(&summary.texts()).unwrap(), markdown);
        let translated = ["Minutes", "and", "Schedule", "The recording"].map(str::to_string);
        assert_eq!(
            summary.render(&translated).unwrap(),
            "[Minutes][Acta] and [Schedule][Plan][^fuente]\n\n[Acta]: https://example.com/minutes\n[Plan]: https://example.com/plan\n[^fuente]: The recording\n"
        );
    }

    #[test]
    fn mixed_content_is_not_treated_as_english() {
        let english = "The team approved the proposed changes after reviewing all of the evidence and discussing possible outcomes.";
        let spanish =
            "Mañana revisaremos las decisiones pendientes para preparar la próxima reunión.";
        let check = |markdown: String| {
            Summary::parse(&json!({"markdown": markdown}).to_string())
                .unwrap()
                .is_english()
        };
        assert!(check(english.to_string()));
        assert!(!check(format!("{}\n- {spanish}", english.repeat(5))));
    }
}

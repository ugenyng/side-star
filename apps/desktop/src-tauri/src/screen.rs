//! Reads an agent's terminal screen and finds the menu it is waiting on.

#[derive(Debug, Clone, PartialEq)]
pub enum MenuKind {
    Permission,
    Question,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    pub kind: MenuKind,
    pub question: String,
    pub command: Option<String>,
    pub options: Vec<String>,
    pub cursor: usize,
}

impl Menu {
    /// Option the user can pick to type their own answer instead.
    pub fn free_text_option(&self) -> Option<usize> {
        self.options.iter().position(|o| {
            let lower = o.to_lowercase();
            lower.starts_with("type something") || lower.starts_with("no, and tell")
        })
    }

    /// Keys that move the cursor to `target` and confirm it.
    pub fn keys_to_select(&self, target: usize) -> Vec<&'static str> {
        let mut keys = Vec::new();
        if target > self.cursor {
            keys.extend(std::iter::repeat("down").take(target - self.cursor));
        } else {
            keys.extend(std::iter::repeat("up").take(self.cursor - target));
        }
        keys
    }
}

const CURSORS: [char; 3] = ['❯', '›', '▶'];
const SCAN_LINES: usize = 45;

struct Line<'a> {
    text: &'a str,
    indent: usize,
}

fn clean(raw: &str) -> &str {
    raw.trim_end()
        .trim_start_matches('│')
        .trim_end_matches('│')
        .trim_end()
}

fn split_cursor(text: &str) -> Option<&str> {
    let mut chars = text.chars();
    let first = chars.next()?;
    if !CURSORS.contains(&first) {
        return None;
    }
    let rest = chars.as_str();
    if !rest.starts_with(' ') {
        return None;
    }
    let rest = rest.trim_start();
    if rest.is_empty() {
        None
    } else {
        Some(rest)
    }
}

fn split_number(text: &str) -> Option<(usize, &str)> {
    let digits: String = text.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() || digits.len() > 2 {
        return None;
    }
    let rest = &text[digits.len()..];
    let rest = rest.strip_prefix('.').or_else(|| rest.strip_prefix(')'))?;
    if !rest.starts_with(' ') {
        return None;
    }
    let label = rest.trim();
    if label.is_empty() {
        return None;
    }
    Some((digits.parse().ok()?, label))
}

fn is_separator(text: &str) -> bool {
    let t = text.trim();
    !t.is_empty() && t.chars().all(|c| matches!(c, '─' | '━' | '╌' | '-' | '═' | '╭' | '╮' | '╰' | '╯'))
}

fn strip_shortcut_hint(label: &str) -> String {
    let label = label.trim();
    if let Some(open) = label.rfind(" (") {
        let hint = &label[open + 2..];
        if let Some(inner) = hint.strip_suffix(')') {
            if inner.len() <= 3 && inner.chars().all(|c| c.is_ascii_alphabetic()) {
                return label[..open].trim_end().to_string();
            }
        }
    }
    label.to_string()
}

struct Option_ {
    line: usize,
    label: String,
    has_cursor: bool,
}

/// The lowest line that starts with a cursor glyph. An empty one is the agent's own
/// input box, which means nothing is being asked.
fn bottom_cursor_line(lines: &[Line]) -> Option<usize> {
    let idx = lines.iter().rposition(|l| {
        l.text
            .trim_start()
            .chars()
            .next()
            .map(|c| CURSORS.contains(&c))
            .unwrap_or(false)
    })?;
    split_cursor(lines[idx].text.trim_start())?;
    Some(idx)
}

fn numbered_options(lines: &[Line], cursor_line: usize) -> Option<(Vec<Option_>, usize)> {
    let mut found: Vec<(usize, usize, String, bool)> = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        let text = line.text.trim_start();
        let (body, has_cursor) = match split_cursor(text) {
            Some(rest) => (rest, idx == cursor_line),
            None => (text, false),
        };
        if let Some((num, label)) = split_number(body) {
            found.push((idx, num, label.to_string(), has_cursor));
        }
    }

    let cursor_pos = found.iter().position(|(_, _, _, c)| *c)?;
    let mut start = cursor_pos;
    while start > 0 && found[start - 1].1 + 1 == found[start].1 && found[start].0 - found[start - 1].0 <= 4 {
        start -= 1;
    }
    let mut end = cursor_pos;
    while end + 1 < found.len() && found[end].1 + 1 == found[end + 1].1 && found[end + 1].0 - found[end].0 <= 4 {
        end += 1;
    }
    if end == start || found[start].1 != 1 {
        return None;
    }

    let options: Vec<Option_> = found[start..=end]
        .iter()
        .map(|(line, _, label, has_cursor)| Option_ {
            line: *line,
            label: strip_shortcut_hint(label),
            has_cursor: *has_cursor,
        })
        .collect();
    let cursor = options.iter().position(|o| o.has_cursor)?;
    Some((options, cursor))
}

fn plain_options(lines: &[Line], cursor_line: usize) -> Option<(Vec<Option_>, usize)> {
    let line = &lines[cursor_line];
    let marker_len = line.text.trim_start().chars().next()?.len_utf8();
    let after_marker = &line.text.trim_start()[marker_len..];
    let column = line.indent + 1 + (after_marker.len() - after_marker.trim_start().len());

    let matches_column = |l: &Line| {
        !l.text.trim().is_empty() && l.indent == column && !is_separator(l.text)
    };

    let mut start = cursor_line;
    while start > 0 && matches_column(&lines[start - 1]) {
        start -= 1;
    }
    let mut end = cursor_line;
    while end + 1 < lines.len() && matches_column(&lines[end + 1]) {
        end += 1;
    }
    if end == start {
        return None;
    }

    let options: Vec<Option_> = (start..=end)
        .map(|idx| {
            let text = lines[idx].text.trim_start();
            let label = split_cursor(text).unwrap_or(text);
            Option_ {
                line: idx,
                label: strip_shortcut_hint(label),
                has_cursor: idx == cursor_line,
            }
        })
        .collect();
    Some((options, cursor_line - start))
}

fn is_agent_output(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with('⏺') || t.starts_with('•') || t.starts_with('✻') || split_cursor(t).is_some()
}

/// Paragraphs above the menu, top to bottom, until a separator or agent output.
fn context_above(lines: &[Line], first_option: usize) -> Vec<Vec<String>> {
    let mut paragraphs: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut idx = first_option;
    let mut seen = 0;
    while idx > 0 && seen < 16 {
        idx -= 1;
        seen += 1;
        let text = lines[idx].text;
        if is_separator(text) || is_agent_output(text) {
            break;
        }
        if text.trim().is_empty() {
            if !current.is_empty() {
                current.reverse();
                paragraphs.push(std::mem::take(&mut current));
            }
            continue;
        }
        current.push(text.trim().to_string());
    }
    if !current.is_empty() {
        current.reverse();
        paragraphs.push(current);
    }
    paragraphs.reverse();
    paragraphs
}

fn pick_question(paragraphs: &[Vec<String>]) -> String {
    let joined: Vec<String> = paragraphs.iter().map(|p| p.join(" ")).collect();
    for text in &joined {
        if let Some(end) = text.find('?') {
            let before = &text[..end + 1];
            // A sentence ends at a dot followed by a space, not at the dot in "note.txt".
            let start = [". ", ": "]
                .iter()
                .filter_map(|end| before.rfind(end))
                .max()
                .map(|i| i + 1)
                .unwrap_or(0);
            let question = before[start..].trim();
            if question.len() > 3 {
                return question.to_string();
            }
            return before.trim().to_string();
        }
    }
    paragraphs
        .iter()
        .find(|p| !p[0].starts_with('☐') && !p[0].starts_with('/'))
        .or_else(|| paragraphs.first())
        .map(|p| p[0].clone())
        .unwrap_or_default()
}

fn pick_command(paragraphs: &[Vec<String>]) -> Option<String> {
    for p in paragraphs {
        for line in p {
            if let Some(cmd) = line.strip_prefix("$ ") {
                return Some(cmd.trim().to_string());
            }
        }
    }
    let header = paragraphs
        .iter()
        .position(|p| p.len() == 1 && p[0].to_lowercase().ends_with(" command"))?;
    paragraphs.get(header + 1).map(|p| p[0].clone())
}

pub fn parse_menu(screen: &str) -> Option<Menu> {
    let all: Vec<&str> = screen.lines().collect();
    let skip = all.len().saturating_sub(SCAN_LINES);
    let lines: Vec<Line> = all[skip..]
        .iter()
        .map(|raw| {
            let text = clean(raw);
            Line {
                text,
                indent: text.len() - text.trim_start().len(),
            }
        })
        .collect();

    let cursor_line = bottom_cursor_line(&lines)?;
    let (options, cursor) = numbered_options(&lines, cursor_line)
        .or_else(|| plain_options(&lines, cursor_line))?;
    let paragraphs = context_above(&lines, options[0].line);
    let question = pick_question(&paragraphs);
    let command = pick_command(&paragraphs);
    let labels: Vec<String> = options.into_iter().map(|o| o.label).collect();

    let lower_q = question.to_lowercase();
    let kind = if command.is_some()
        || lower_q.contains("run the following")
        || lower_q.contains("want to proceed")
        || lower_q.contains("make this edit")
        || labels.iter().any(|l| {
            let lower = l.to_lowercase();
            lower.contains("don't ask again") || lower.contains("accept edits")
        })
    {
        MenuKind::Permission
    } else {
        MenuKind::Question
    };

    Some(Menu {
        kind,
        question,
        command,
        options: labels,
        cursor,
    })
}

/// Last message the agent wrote, for "finished" cards.
pub fn last_message(screen: &str) -> Option<String> {
    let lines: Vec<&str> = screen.lines().map(str::trim_end).collect();
    let start = lines.iter().rposition(|l| {
        let t = l.trim_start();
        t.starts_with("⏺ ") || t.starts_with("• ")
    })?;
    let mut parts = vec![lines[start].trim_start()[3..].trim().to_string()];
    for line in &lines[start + 1..] {
        let t = line.trim();
        if t.is_empty() || is_separator(t) || is_agent_output(t) {
            break;
        }
        parts.push(t.to_string());
        if parts.len() >= 4 {
            break;
        }
    }
    let text = parts.join(" ");
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn claude_edit_names_the_whole_file() {
        let menu = parse_menu(&fixture("claude_edit.txt")).unwrap();
        assert_eq!(menu.kind, MenuKind::Permission);
        assert_eq!(menu.question, "Do you want to make this edit to note.txt?");
        assert_eq!(menu.options.len(), 3);
        assert_eq!(menu.options[0], "Yes");
        assert_eq!(menu.cursor, 0);
    }

    #[test]
    fn codex_permission() {
        let menu = parse_menu(&fixture("codex_permission.txt")).unwrap();
        assert_eq!(menu.kind, MenuKind::Permission);
        assert_eq!(menu.question, "Would you like to run the following command?");
        assert_eq!(menu.command.as_deref(), Some("npm install stripe --no-audit --no-fund"));
        assert_eq!(
            menu.options,
            vec![
                "Yes, proceed",
                "Yes, and don't ask again for commands that start with `npm install`",
                "No, and tell Codex what to do differently",
            ]
        );
        assert_eq!(menu.cursor, 0);
        assert_eq!(menu.free_text_option(), Some(2));
    }

    #[test]
    fn claude_permission() {
        let menu = parse_menu(&fixture("claude_permission.txt")).unwrap();
        assert_eq!(menu.kind, MenuKind::Permission);
        assert_eq!(menu.question, "Do you want to proceed?");
        assert_eq!(menu.command.as_deref(), Some("npm install stripe --no-audit --no-fund"));
        assert_eq!(menu.options.len(), 3);
        assert_eq!(menu.options[2], "No, and tell Claude what to do differently");
    }

    #[test]
    fn claude_question() {
        let menu = parse_menu(&fixture("claude_question.txt")).unwrap();
        assert_eq!(menu.kind, MenuKind::Question);
        assert_eq!(menu.question, "Which layout for the pricing page?");
        assert_eq!(
            menu.options,
            vec![
                "Three tiers with a yearly toggle",
                "A single plan and price",
                "A comparison table",
                "Type something.",
                "Chat about this",
            ]
        );
        assert_eq!(menu.free_text_option(), Some(3));
        assert_eq!(menu.keys_to_select(1), vec!["down"]);
    }

    #[test]
    fn claude_trust() {
        let menu = parse_menu(&fixture("claude_trust.txt")).unwrap();
        assert_eq!(
            menu.question,
            "Is this a project you created or one you trust?"
        );
        assert_eq!(menu.options, vec!["No, exit", "Yes, I trust this folder"]);
        assert_eq!(menu.cursor, 0);
    }

    #[test]
    fn claude_automode() {
        let menu = parse_menu(&fixture("claude_automode.txt")).unwrap();
        assert_eq!(menu.question, "Make auto mode your default permission mode?");
        assert_eq!(menu.options.len(), 2);
    }

    #[test]
    fn codex_trust_and_hooks() {
        let trust = parse_menu(&fixture("codex_trust.txt")).unwrap();
        assert_eq!(trust.question, "Trust this folder?");
        assert_eq!(trust.options[0], "Trust and continue");

        let hooks = parse_menu(&fixture("codex_hooks.txt")).unwrap();
        assert_eq!(hooks.question, "Hooks need review");
        assert_eq!(hooks.options.len(), 3);
        assert_eq!(hooks.keys_to_select(2), vec!["down", "down"]);
    }

    #[test]
    fn idle_input_box_is_not_a_menu() {
        let claude = "──────────\n❯ Try \"edit <filepath> to...\"\n──────────\n  [Opus 5.5] | 5h: 10%\n";
        assert!(parse_menu(claude).is_none());
        let codex = "\n› Ask Codex to do anything\n\n  GPT-6-Astra low · /tmp\n";
        assert!(parse_menu(codex).is_none());
    }

    #[test]
    fn past_prompt_in_history_is_not_a_menu() {
        let screen = "❯ Use your AskUserQuestion tool to ask me: 'Which layout?' with 3 options\n  with a yearly toggle / A single plan. Do nothing else.\n  ⎿  PreToolUse hook error\n\n⏺ You picked A single plan.\n───────────\n❯ \n───────────\n";
        assert!(parse_menu(screen).is_none());
    }

    #[test]
    fn numbered_history_without_cursor_is_ignored() {
        let screen = "⏺ Plan:\n  1. Read files\n  2. Write tests\n\n❯ \n";
        assert!(parse_menu(screen).is_none());
    }

    #[test]
    fn finished_message() {
        let screen = "⏺ The command ran, and example.com returned HTTP 200:\n\n  HTTP/2 200\n\n✻ Brewed for 5s\n";
        assert_eq!(
            last_message(screen).as_deref(),
            Some("The command ran, and example.com returned HTTP 200:")
        );
    }
}

//! Pure batch rename rules and preview validation.
//!
//! This module intentionally does not touch the file system. The explorer collects the selected
//! entries and their timestamps, calls [`preview_local`], then turns the valid changed rows into one
//! `FileOp::RenameMany`. Keeping the preview pure means changing a rule can never rename a file.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
#[cfg(test)]
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct BatchPrefs {
    pub presets: Vec<(String, Vec<RuleEntry>)>,
    pub position: PanelPosition,
    pub width: u16,
}
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
pub(crate) enum PanelPosition {
    #[default]
    Auto,
    Right,
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum NameScope {
    #[default]
    Whole,
    Stem,
    Extension,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum Position {
    #[default]
    Prefix,
    Suffix,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum NumberStyle {
    #[default]
    Digits,
    LowerLetters,
    UpperLetters,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum NumberOrder {
    #[default]
    View,
    Modified,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum CaseMode {
    #[default]
    Lower,
    Upper,
    Title,
    Sentence,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum ExtensionMode {
    #[default]
    Lower,
    Set,
    Remove,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum DateSource {
    Modified,
    Created,
    #[default]
    Today,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum DateFormat {
    Compact,
    #[default]
    Dashed,
    Dotted,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum RemoveFrom {
    #[default]
    Left,
    Right,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) enum Rule {
    Replace {
        find: String,
        replace: String,
        regex: bool,
        ignore_case: bool,
        scope: NameScope,
        /// Zero replaces every match, one replaces the first match, and so on.
        nth: usize,
    },
    Affix {
        prefix: String,
        suffix: String,
    },
    Number {
        start: i64,
        step: i64,
        digits: usize,
        separator: String,
        position: Position,
        style: NumberStyle,
        order: NumberOrder,
    },
    Case {
        mode: CaseMode,
        scope: NameScope,
    },
    Extension {
        mode: ExtensionMode,
        new_extension: String,
    },
    Date {
        format: DateFormat,
        source: DateSource,
        position: Position,
        separator: String,
    },
    Template {
        template: String,
        start: i64,
        digits: usize,
        style: NumberStyle,
        order: NumberOrder,
    },
    Remove {
        at: usize,
        count: usize,
        from: RemoveFrom,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct RuleEntry {
    pub enabled: bool,
    pub rule: Rule,
}

impl RuleEntry {
    pub(crate) fn enabled(rule: Rule) -> Self {
        Self {
            enabled: true,
            rule,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct BatchInput {
    pub path: PathBuf,
    pub is_dir: bool,
    pub modified: Option<SystemTime>,
    pub created: Option<SystemTime>,
    /// Names already present in this item's parent directory, excluding selected inputs.
    pub occupied: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum PreviewStatus {
    Unchanged,
    Ready,
    Invalid(String),
    Conflict,
}

#[derive(Clone, Debug)]
pub(crate) struct PreviewItem {
    pub old_path: PathBuf,
    pub new_name: String,
    pub status: PreviewStatus,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PreviewReport {
    pub items: Vec<PreviewItem>,
    pub changed: usize,
    pub conflicts: usize,
    pub invalid: usize,
    /// A rule-level error blocks the whole operation. Invalid names only affect their own rows.
    pub rule_error: Option<String>,
}

fn compile(rule: &Rule) -> Result<Option<regex::Regex>, regex::Error> {
    let Rule::Replace {
        find,
        regex,
        ignore_case,
        ..
    } = rule
    else {
        return Ok(None);
    };
    if find.is_empty() {
        return Ok(None);
    }
    let pattern = if *regex {
        find.clone()
    } else {
        regex::escape(find)
    };
    regex::RegexBuilder::new(&pattern)
        .case_insensitive(*ignore_case)
        .build()
        .map(Some)
}

impl PreviewReport {
    pub(crate) fn can_apply(&self) -> bool {
        self.changed > 0 && self.conflicts == 0 && self.rule_error.is_none()
    }

    pub(crate) fn rename_items(&self) -> Vec<(PathBuf, String)> {
        self.items
            .iter()
            .filter(|i| matches!(i.status, PreviewStatus::Ready))
            .map(|i| (i.old_path.clone(), i.new_name.clone()))
            .collect()
    }
}

/// Apply enabled rules in order and classify each target without touching the disk.
#[cfg(test)]
fn preview(inputs: &[BatchInput], rules: &[RuleEntry]) -> PreviewReport {
    preview_local(inputs, rules, &|_| None)
}

pub(crate) fn preview_local(
    inputs: &[BatchInput],
    rules: &[RuleEntry],
    local: &dyn Fn(SystemTime) -> Option<[u16; 6]>,
) -> PreviewReport {
    let mut report = PreviewReport::default();
    let rules = rules
        .iter()
        .filter(|r| r.enabled)
        .map(|r| compile(&r.rule).map(|re| (&r.rule, re)))
        .collect::<Result<Vec<_>, _>>();
    let rules = match rules {
        Ok(rules) => rules,
        Err(error) => {
            report.invalid = inputs.len();
            report.rule_error = Some(format!("bad regular expression: {error}"));
            report.items = inputs
                .iter()
                .map(|input| PreviewItem {
                    old_path: input.path.clone(),
                    new_name: input
                        .path
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
                    status: PreviewStatus::Invalid(format!("bad regular expression: {error}")),
                })
                .collect();
            return report;
        }
    };
    let mut ranks: Vec<usize> = (0..inputs.len()).collect();
    if rules.iter().any(|(rule, _)| {
        matches!(
            rule,
            Rule::Number {
                order: NumberOrder::Modified,
                ..
            } | Rule::Template {
                order: NumberOrder::Modified,
                ..
            }
        )
    }) {
        let mut indices = ranks.clone();
        indices.sort_by_key(|&i| (inputs[i].modified.is_none(), inputs[i].modified));
        for (rank, i) in indices.into_iter().enumerate() {
            ranks[i] = rank;
        }
    }
    let today = SystemTime::now();
    let date = |time| local(time).unwrap_or_else(|| super::paste_data::utc_parts(time));
    let mut generated: HashMap<PathBuf, HashSet<String>> = HashMap::new();
    let mut occupied: HashMap<PathBuf, HashSet<String>> = HashMap::new();
    for input in inputs {
        if let (Some(parent), Some(name)) = (input.path.parent(), input.path.file_name()) {
            generated
                .entry(parent.to_path_buf())
                .or_default()
                .insert(name.to_string_lossy().to_lowercase());
        }
        let parent = input.path.parent().unwrap_or_else(|| Path::new(""));
        let names = occupied.entry(parent.to_path_buf()).or_default();
        names.extend(input.occupied.iter().map(|name| name.to_lowercase()));
    }
    for (index, input) in inputs.iter().enumerate() {
        let old_name = input
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut name = old_name.clone();
        for (rule, pattern) in &rules {
            let rank = if matches!(
                rule,
                Rule::Number {
                    order: NumberOrder::Modified,
                    ..
                } | Rule::Template {
                    order: NumberOrder::Modified,
                    ..
                }
            ) {
                ranks[index]
            } else {
                index
            };
            apply_rule(&mut name, input, rank, rule, pattern.as_ref(), today, &date);
        }
        let parent = input.path.parent().unwrap_or_else(|| Path::new(""));
        let status = if name == old_name {
            PreviewStatus::Unchanged
        } else if let Err(error) = arke_core::path::validate_file_name(&name) {
            report.invalid += 1;
            PreviewStatus::Invalid(error.to_string())
        } else {
            let key = name.to_lowercase();
            let names = generated.entry(parent.to_path_buf()).or_default();
            names.remove(&old_name.to_lowercase());
            let existing = occupied
                .get(parent)
                .is_some_and(|names| names.contains(&key));
            if existing || !names.insert(key) {
                // A rejected row keeps its old name on disk, so it remains an obstacle for
                // later rows in the same directory.
                names.insert(old_name.to_lowercase());
                report.conflicts += 1;
                PreviewStatus::Conflict
            } else {
                report.changed += 1;
                PreviewStatus::Ready
            }
        };
        report.items.push(PreviewItem {
            old_path: input.path.clone(),
            new_name: name,
            status,
        });
    }
    report
}

fn apply_rule(
    name: &mut String,
    input: &BatchInput,
    index: usize,
    rule: &Rule,
    pattern: Option<&regex::Regex>,
    today: SystemTime,
    local: &dyn Fn(SystemTime) -> [u16; 6],
) {
    if input.is_dir
        && matches!(
            rule,
            Rule::Extension { .. }
                | Rule::Case {
                    scope: NameScope::Extension,
                    ..
                }
                | Rule::Replace {
                    scope: NameScope::Extension,
                    ..
                }
        )
    {
        return;
    }
    let split_name = |name: &str| {
        if input.is_dir {
            (name.to_owned(), String::new())
        } else {
            split_name(name)
        }
    };
    let scoped = |name: &str, scope| {
        if input.is_dir {
            name.to_owned()
        } else {
            scoped(name, scope)
        }
    };
    let replace_scoped = |name: &mut String, scope, value| {
        if input.is_dir {
            *name = value;
        } else {
            replace_scoped(name, scope, value)
        }
    };
    match rule {
        Rule::Replace {
            replace,
            regex,
            scope,
            nth,
            ..
        } => {
            let Some(pattern) = pattern else { return };
            let target = scoped(name, *scope);
            let mut count = 0;
            let next = pattern.replace_all(&target, |caps: &regex::Captures<'_>| {
                count += 1;
                if *nth != 0 && count != *nth {
                    return caps[0].to_owned();
                }
                if !regex {
                    return replace.clone();
                }
                let mut out = String::new();
                caps.expand(replace, &mut out);
                out
            });
            replace_scoped(name, *scope, next.into_owned());
        }
        Rule::Affix { prefix, suffix } => {
            let (stem, ext) = split_name(name);
            *name = format!("{prefix}{stem}{suffix}{ext}");
        }
        Rule::Number {
            start,
            step,
            digits,
            separator,
            position,
            style,
            order: _,
        } => {
            let n = start.saturating_add(step.saturating_mul(index as i64));
            let number = format_number(n, *digits, *style);
            let (stem, ext) = split_name(name);
            *name = if *position == Position::Prefix {
                format!("{number}{separator}{stem}{ext}")
            } else {
                format!("{stem}{separator}{number}{ext}")
            };
        }
        Rule::Case { mode, scope } => {
            let target = apply_case(&scoped(name, *scope), *mode);
            replace_scoped(name, *scope, target);
        }
        Rule::Extension {
            mode,
            new_extension,
        } => {
            let (stem, ext) = split_name(name);
            *name = match mode {
                ExtensionMode::Lower => format!("{stem}{}", ext.to_lowercase()),
                ExtensionMode::Set => {
                    if new_extension.trim_start_matches('.').is_empty() {
                        stem
                    } else {
                        format!("{stem}.{}", new_extension.trim_start_matches('.'))
                    }
                }
                ExtensionMode::Remove => stem,
            };
        }
        Rule::Date {
            format,
            source,
            position,
            separator,
        } => {
            let stamp = match source {
                DateSource::Modified => input.modified,
                DateSource::Created => input.created,
                DateSource::Today => Some(today),
            };
            let Some(stamp) = stamp else { return };
            let [y, m, d, ..] = local(stamp);
            let date = match format {
                DateFormat::Compact => format!("{y:04}{m:02}{d:02}"),
                DateFormat::Dashed => format!("{y:04}-{m:02}-{d:02}"),
                DateFormat::Dotted => format!("{y:04}.{m:02}"),
            };
            let (stem, ext) = split_name(name);
            *name = if *position == Position::Prefix {
                format!("{date}{separator}{stem}{ext}")
            } else {
                format!("{stem}{separator}{date}{ext}")
            };
        }
        Rule::Template {
            template,
            start,
            digits,
            style,
            order: _,
        } => {
            let n = start.saturating_add(index as i64);
            let number = format_number(n, *digits, *style);
            let (stem, ext) = split_name(name);
            *name = render_template(template, &stem, &number, n, *style, &ext);
        }
        Rule::Remove { at, count, from } => {
            if *at == 0 || *count == 0 {
                return;
            }
            let (mut stem, ext) = split_name(name);
            let chars: Vec<char> = stem.chars().collect();
            if *at > chars.len() {
                return;
            }
            let (start, end) = if *from == RemoveFrom::Left {
                (at - 1, (at - 1).saturating_add(*count).min(chars.len()))
            } else {
                let end = chars.len() - at + 1;
                (end.saturating_sub(*count), end)
            };
            {
                stem = chars
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, c)| (i < start || i >= end).then_some(c))
                    .collect();
                *name = format!("{stem}{ext}");
            }
        }
    }
}

fn split_name(name: &str) -> (String, String) {
    let Some(dot) = name.rfind('.') else {
        return (name.into(), String::new());
    };
    if dot == 0 {
        return (name.into(), String::new());
    }
    (name[..dot].into(), name[dot..].into())
}

fn scoped(name: &str, scope: NameScope) -> String {
    let (stem, ext) = split_name(name);
    match scope {
        NameScope::Whole => name.into(),
        NameScope::Stem => stem,
        NameScope::Extension => ext.trim_start_matches('.').into(),
    }
}

fn replace_scoped(name: &mut String, scope: NameScope, value: String) {
    let (stem, ext) = split_name(name);
    *name = match scope {
        NameScope::Whole => value,
        NameScope::Stem => format!("{value}{ext}"),
        NameScope::Extension => {
            if value.is_empty() {
                stem
            } else {
                format!("{stem}.{value}")
            }
        }
    };
}

fn format_number(n: i64, digits: usize, style: NumberStyle) -> String {
    match style {
        NumberStyle::Digits => format!("{n:0width$}", width = digits.min(255)),
        NumberStyle::LowerLetters => letters(n, false),
        NumberStyle::UpperLetters => letters(n, true),
    }
}

fn letters(n: i64, upper: bool) -> String {
    if n < 1 {
        return n.to_string();
    }
    let mut n = n as u64;
    let mut out = String::new();
    while n > 0 {
        n -= 1;
        out.push((b'a' + (n % 26) as u8) as char);
        n /= 26;
    }
    let out: String = out.chars().rev().collect();
    if upper { out.to_uppercase() } else { out }
}

fn apply_case(value: &str, mode: CaseMode) -> String {
    match mode {
        CaseMode::Lower => value.to_lowercase(),
        CaseMode::Upper => value.to_uppercase(),
        CaseMode::Title => value
            .split_whitespace()
            .map(|w| {
                let mut c = w.chars();
                c.next().map_or_else(String::new, |f| {
                    f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase()
                })
            })
            .collect::<Vec<_>>()
            .join(" "),
        CaseMode::Sentence => {
            let mut c = value.chars();
            c.next().map_or_else(String::new, |f| {
                f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase()
            })
        }
    }
}

fn render_template(
    template: &str,
    stem: &str,
    number: &str,
    raw: i64,
    style: NumberStyle,
    ext: &str,
) -> String {
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push(chars.next().unwrap_or('\\')),
            '*' => out.push_str(stem),
            '#' => {
                let mut count = 1;
                while chars.peek() == Some(&'#') {
                    count += 1;
                    chars.next();
                }
                if style == NumberStyle::Digits && count > number.len() {
                    out.push_str(&format!("{raw:0width$}", width = count.min(255)));
                } else {
                    out.push_str(number);
                }
            }
            _ => out.push(c),
        }
    }
    format!("{out}{ext}")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input(name: &str) -> BatchInput {
        BatchInput {
            path: PathBuf::from(format!(r"C:\work\{name}")),
            is_dir: false,
            modified: Some(UNIX_EPOCH + std::time::Duration::from_secs(1_735_689_600)),
            created: None,
            occupied: vec![],
        }
    }
    #[test]
    fn replacement_and_scope_keep_extension() {
        let report = preview(
            &[input("draft.txt")],
            &[RuleEntry::enabled(Rule::Replace {
                find: "draft".into(),
                replace: "final".into(),
                regex: false,
                ignore_case: false,
                scope: NameScope::Stem,
                nth: 0,
            })],
        );
        assert_eq!(report.items[0].new_name, "final.txt");
        assert!(report.can_apply());
    }
    #[test]
    fn regex_capture_and_template() {
        let report = preview(
            &[input("IMG_042.jpg")],
            &[RuleEntry::enabled(Rule::Replace {
                find: r"IMG_(\d+)".into(),
                replace: "Photo-$1".into(),
                regex: true,
                ignore_case: false,
                scope: NameScope::Stem,
                nth: 0,
            })],
        );
        assert_eq!(report.items[0].new_name, "Photo-042.jpg");
    }
    #[test]
    fn conflict_and_invalid_are_blocked() {
        let mut i = input("a.txt");
        i.occupied = vec!["b.txt".into()];
        let report = preview(
            &[i],
            &[RuleEntry::enabled(Rule::Replace {
                find: "a".into(),
                replace: "b".into(),
                regex: false,
                ignore_case: false,
                scope: NameScope::Stem,
                nth: 0,
            })],
        );
        assert_eq!(report.conflicts, 1);
        let report = preview(
            &[input("a.txt")],
            &[RuleEntry::enabled(Rule::Replace {
                find: "a".into(),
                replace: "?".into(),
                regex: false,
                ignore_case: false,
                scope: NameScope::Stem,
                nth: 0,
            })],
        );
        assert_eq!(report.invalid, 1);
        let report = preview(
            &[input("a.txt"), input("b.txt")],
            &[
                RuleEntry::enabled(Rule::Replace {
                    find: "a".into(),
                    replace: "?".into(),
                    regex: false,
                    ignore_case: false,
                    scope: NameScope::Stem,
                    nth: 0,
                }),
                RuleEntry::enabled(Rule::Affix {
                    prefix: "x".into(),
                    suffix: String::new(),
                }),
            ],
        );
        assert!(report.can_apply());
        assert_eq!(report.rename_items().len(), 1);
        let report = preview(
            &[input("a.txt"), input("b.txt")],
            &[RuleEntry::enabled(Rule::Replace {
                find: "a".into(),
                replace: "b".into(),
                regex: false,
                ignore_case: false,
                scope: NameScope::Stem,
                nth: 0,
            })],
        );
        assert_eq!(report.conflicts, 1);
        assert_eq!(report.rename_items().len(), 0);
        let report = preview(
            &[input("a.txt")],
            &[RuleEntry::enabled(Rule::Replace {
                find: "[".into(),
                replace: "x".into(),
                regex: true,
                ignore_case: false,
                scope: NameScope::Stem,
                nth: 0,
            })],
        );
        assert!(report.rule_error.is_some());
        assert!(!report.can_apply());
        let report = preview(
            &[input("a.txt")],
            &[RuleEntry::enabled(Rule::Replace {
                find: "[".into(),
                replace: "x".into(),
                regex: true,
                ignore_case: false,
                scope: NameScope::Stem,
                nth: 0,
            })],
        );
        assert!(matches!(report.items[0].status, PreviewStatus::Invalid(_)));
    }
    #[test]
    fn folders_unicode_and_local_time() {
        let mut folder = input("版本.冬季");
        folder.is_dir = true;
        let rules = [
            Rule::Remove {
                at: 1,
                count: 1,
                from: RemoveFrom::Right,
            },
            Rule::Affix {
                prefix: "".into(),
                suffix: "天".into(),
            },
            Rule::Extension {
                mode: ExtensionMode::Set,
                new_extension: "png".into(),
            },
            Rule::Date {
                source: DateSource::Modified,
                position: Position::Prefix,
                format: DateFormat::Dotted,
                separator: "-".into(),
            },
        ]
        .map(RuleEntry::enabled);
        let report = preview_local(&[folder, input("冬季.txt")], &rules, &|_| {
            Some([2026, 12, 17, 8, 0, 0])
        });
        assert_eq!(report.items[0].new_name, "2026.12-版本.冬天");
        assert_eq!(report.items[1].new_name, "2026.12-冬天.png");
    }
    #[test]
    fn modified_order_is_stable_with_unknown_times_last() {
        let mut files = ["a", "b", "c", "d"].map(input);
        files[0].modified = None;
        files[2].modified = Some(UNIX_EPOCH);
        let report = preview(
            &files,
            &[RuleEntry::enabled(Rule::Template {
                template: r"v\#-##-*".into(),
                start: 1,
                digits: 1,
                style: NumberStyle::Digits,
                order: NumberOrder::Modified,
            })],
        );
        assert_eq!(
            report
                .items
                .iter()
                .map(|r| r.new_name.as_str())
                .collect::<Vec<_>>(),
            ["v#-04-a", "v#-02-b", "v#-01-c", "v#-03-d"]
        );
    }
    #[test]
    fn letters_dates_and_remove_work() {
        let report = preview(
            &[input("One.txt"), input("Two.txt")],
            &[RuleEntry::enabled(Rule::Number {
                start: 1,
                step: 1,
                digits: 2,
                separator: "-".into(),
                position: Position::Prefix,
                style: NumberStyle::LowerLetters,
                order: NumberOrder::View,
            })],
        );
        assert_eq!(report.items[1].new_name, "b-Two.txt");
        let report = preview(
            &[input("abcdef.txt")],
            &[RuleEntry::enabled(Rule::Remove {
                at: 2,
                count: 2,
                from: RemoveFrom::Left,
            })],
        );
        assert_eq!(report.items[0].new_name, "adef.txt");
    }
}

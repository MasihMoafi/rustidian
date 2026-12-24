//! Daily and periodic notes and source-preserving template variables; no work on idle frames.
use crate::vault::{Document, Result, Vault};
use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, Timelike};
use serde::{Deserialize, Serialize};
use std::{
    path::{Component, Path, PathBuf},
    sync::OnceLock,
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub templates: Templates,
    pub daily: Daily,
    pub unique: Unique,
    pub periodic: Periodic,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Templates {
    pub folder: String,
    pub date_format: String,
    pub time_format: String,
}

impl Default for Templates {
    fn default() -> Self {
        Self {
            folder: String::new(),
            date_format: "YYYY-MM-DD".into(),
            time_format: "HH:mm".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Daily {
    pub folder: String,
    pub format: String,
    pub template: String,
}

impl Default for Daily {
    fn default() -> Self {
        Self {
            folder: String::new(),
            format: "YYYY-MM-DD".into(),
            template: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Unique {
    pub folder: String,
    pub format: String,
    pub template: String,
}

impl Default for Unique {
    fn default() -> Self {
        Self {
            folder: String::new(),
            format: "YYYYMMDDHHmm".into(),
            template: String::new(),
        }
    }
}

/// The four non-daily note types of Obsidian's Periodic Notes community plugin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Periodicity {
    Weekly,
    Monthly,
    Quarterly,
    Yearly,
}

impl Periodicity {
    pub const ALL: [Self; 4] = [Self::Weekly, Self::Monthly, Self::Quarterly, Self::Yearly];

    pub fn label(self) -> &'static str {
        match self {
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
            Self::Quarterly => "quarterly",
            Self::Yearly => "yearly",
        }
    }

    /// The format the plugin uses when `format` is empty in its `data.json`.
    pub fn default_format(self) -> &'static str {
        match self {
            Self::Weekly => "gggg-[W]ww",
            Self::Monthly => "YYYY-MM",
            Self::Quarterly => "YYYY-[Q]Q",
            Self::Yearly => "YYYY",
        }
    }

    /// The plugin formats the start of the period, as Moment's `startOf` does.
    fn period_start(self, now: DateTime<FixedOffset>) -> DateTime<FixedOffset> {
        let date = now.date_naive();
        let start = match self {
            Self::Weekly => date - Duration::days(date.weekday().num_days_from_sunday().into()),
            Self::Monthly => NaiveDate::from_ymd_opt(date.year(), date.month(), 1).unwrap_or(date),
            Self::Quarterly => {
                NaiveDate::from_ymd_opt(date.year(), (date.month0() / 3) * 3 + 1, 1).unwrap_or(date)
            }
            Self::Yearly => NaiveDate::from_ymd_opt(date.year(), 1, 1).unwrap_or(date),
        };
        start
            .and_hms_opt(0, 0, 0)
            .and_then(|time| time.and_local_timezone(*now.offset()).single())
            .unwrap_or(now)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PeriodicNote {
    pub enabled: bool,
    pub format: String,
    pub folder: String,
    pub template: String,
}

/// Settings of the `.obsidian/plugins/periodic-notes/data.json` plugin file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Periodic {
    pub weekly: PeriodicNote,
    pub monthly: PeriodicNote,
    pub quarterly: PeriodicNote,
    pub yearly: PeriodicNote,
}

impl Periodic {
    fn get(&self, periodicity: Periodicity) -> &PeriodicNote {
        match periodicity {
            Periodicity::Weekly => &self.weekly,
            Periodicity::Monthly => &self.monthly,
            Periodicity::Quarterly => &self.quarterly,
            Periodicity::Yearly => &self.yearly,
        }
    }
}

fn relative(value: &str, empty: bool) -> Result<PathBuf> {
    let path = Path::new(value.trim());
    if (!empty && path.as_os_str().is_empty())
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        || crate::vault::is_ignored_path(path)
    {
        return Err("Choose a visible relative path inside this vault.".into());
    }
    Ok(path.to_owned())
}

impl Config {
    fn read_obsidian(
        root: &Path,
    ) -> (
        Result<Templates>,
        Result<Daily>,
        Result<Unique>,
        Result<Periodic>,
    ) {
        (
            crate::paths::read_obsidian(root, "templates.json"),
            crate::paths::read_obsidian(root, "daily-notes.json"),
            crate::paths::read_obsidian(root, "zk-prefixer.json"),
            crate::paths::read_obsidian_nested(root, "plugins/periodic-notes/data.json"),
        )
    }

    /// Import only the small note-creation settings, without writing .obsidian.
    pub fn from_obsidian(root: &Path) -> Result<Self> {
        let (templates, daily, unique, periodic) = Self::read_obsidian(root);
        Ok(Self {
            templates: templates?,
            daily: daily?,
            unique: unique?,
            periodic: periodic?,
        })
    }

    /// Keep valid independent settings and report each failed file without writing it.
    pub fn from_obsidian_partial(root: &Path) -> (Self, Vec<String>) {
        fn recover<T: Default>(value: Result<T>, name: &str, errors: &mut Vec<String>) -> T {
            value.unwrap_or_else(|error| {
                errors.push(format!("{name}: {error}"));
                T::default()
            })
        }
        let (templates, daily, unique, periodic) = Self::read_obsidian(root);
        let mut errors = Vec::new();
        let config = Self {
            templates: recover(templates, "templates.json", &mut errors),
            daily: recover(daily, "daily-notes.json", &mut errors),
            unique: recover(unique, "zk-prefixer.json", &mut errors),
            periodic: recover(periodic, "periodic-notes", &mut errors),
        };
        (config, errors)
    }

    /// The plugin's settings for one note type with its defaults applied:
    /// an empty `format` falls back to the plugin's format, and `folder` and
    /// `template` are trimmed as the plugin trims them.
    pub fn periodic_settings(&self, periodicity: Periodicity) -> PeriodicNote {
        let raw = self.periodic.get(periodicity);
        PeriodicNote {
            enabled: raw.enabled,
            format: if raw.format.is_empty() {
                periodicity.default_format().to_owned()
            } else {
                raw.format.clone()
            },
            folder: raw.folder.trim().to_owned(),
            template: raw.template.trim().to_owned(),
        }
    }

    /// The vault-relative path of the periodic note containing `now`.
    pub fn periodic_path(
        &self,
        periodicity: Periodicity,
        now: DateTime<FixedOffset>,
    ) -> Result<PathBuf> {
        let note = self.periodic_settings(periodicity);
        if !note.enabled {
            return Err(format!(
                "Enable {} notes in the Periodic Notes settings first.",
                periodicity.label()
            ));
        }
        let name = moment_format(
            periodicity.period_start(now),
            &note.format,
            periodicity.default_format(),
        );
        let path = crate::paths::markdown_name(
            &relative(&note.folder, true)?.join(relative(&name, false)?),
        );
        Ok(path)
    }

    /// Open the periodic note containing `now`, creating it in the configured
    /// folder from the configured template when missing; an existing note is
    /// never rewritten.
    pub fn create_periodic(
        &self,
        vault: &mut Vault,
        periodicity: Periodicity,
        now: DateTime<FixedOffset>,
    ) -> Result<PathBuf> {
        let path = self.periodic_path(periodicity, now)?;
        let absolute = vault.safe_path(&path, false)?;
        if absolute.exists() {
            vault.open_document(&path)?;
            return Ok(path);
        }
        let mut document = Document::new(path.clone());
        let template = self.periodic_settings(periodicity).template;
        if !template.is_empty() {
            let template = crate::paths::markdown_name(&relative(&template, false)?);
            document.text = self.render_template(vault, &template, &document.title(), now)?;
        }
        vault.save(&mut document)?;
        Ok(path)
    }

    pub fn template_paths(&self, vault: &Vault) -> Result<Vec<PathBuf>> {
        if self.templates.folder.trim().is_empty() {
            return Err("Set the template folder in Settings → Templates first.".into());
        }
        let folder = relative(&self.templates.folder, false)?;
        if !vault.folders.contains(&folder) {
            return Err("The template folder does not exist in this vault.".into());
        }
        Ok(vault
            .notes
            .iter()
            .filter(|note| note.path.starts_with(&folder) && crate::vault::is_markdown(&note.path))
            .map(|note| note.path.clone())
            .collect())
    }

    pub fn render_template(
        &self,
        vault: &Vault,
        path: &Path,
        title: &str,
        now: DateTime<FixedOffset>,
    ) -> Result<String> {
        let document = vault.open_document(path)?;
        Ok(self.expand(&document.text, title, now))
    }

    pub fn expand(&self, source: &str, title: &str, now: DateTime<FixedOffset>) -> String {
        static VARIABLES: OnceLock<regex::Regex> = OnceLock::new();
        VARIABLES
            .get_or_init(|| regex::Regex::new(r"\{\{(title|date|time)(?::([^}]*))?\}\}").unwrap())
            .replace_all(source, |captures: &regex::Captures<'_>| {
                let kind = &captures[1];
                if kind == "title" {
                    return if captures.get(2).is_none() {
                        title.to_owned()
                    } else {
                        captures[0].to_owned()
                    };
                }
                let default = if kind == "date" {
                    &self.templates.date_format
                } else {
                    &self.templates.time_format
                };
                let fallback = if kind == "date" {
                    "YYYY-MM-DD"
                } else {
                    "HH:mm"
                };
                moment_format(
                    now,
                    captures.get(2).map_or(default.as_str(), |m| m.as_str()),
                    fallback,
                )
            })
            .into_owned()
    }

    /// The day a link names when it points at a daily note that does not exist yet:
    /// its file name matches the daily format and it sits in the daily folder (or
    /// names no folder). Following it creates that day's note from the template.
    pub fn linked_daily_date(&self, from: &Path, target: &str) -> Option<NaiveDate> {
        let target = target.split(['#', '|']).next()?.trim();
        let target = crate::paths::decode(target).unwrap_or_else(|| target.to_owned());
        let target = Path::new(&target);
        let name = target.file_stem()?.to_str()?;
        let format = match self.daily.format.trim() {
            "" => "YYYY-MM-DD",
            format => format,
        };
        let pattern = format
            .replace("YYYY", "%Y")
            .replace("MM", "%m")
            .replace("DD", "%d");
        let date = NaiveDate::parse_from_str(name, &pattern).ok()?;
        let noon = date.and_hms_opt(12, 0, 0)?.and_utc().fixed_offset();
        if moment_format(noon, format, "YYYY-MM-DD") != name {
            return None;
        }
        let folder = Path::new(self.daily.folder.trim().trim_matches('/'));
        let parent = target
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty());
        let in_daily_folder = parent.is_none_or(|parent| {
            parent == folder
                || from
                    .parent()
                    .is_some_and(|base| base.join(parent) == folder)
        });
        in_daily_folder.then_some(date)
    }

    pub fn create_daily(&self, vault: &mut Vault, now: DateTime<FixedOffset>) -> Result<PathBuf> {
        let name = moment_format(now, self.daily.format.trim(), "YYYY-MM-DD");
        let path = relative(&self.daily.folder, true)?.join(relative(&name, false)?);
        let path = crate::paths::markdown_name(&path);
        let absolute = vault.safe_path(&path, false)?;
        if absolute.exists() {
            vault.open_document(&path)?;
            return Ok(path);
        }
        let mut document = Document::new(path.clone());
        if !self.daily.template.trim().is_empty() {
            let template = crate::paths::markdown_name(&relative(&self.daily.template, false)?);
            document.text = self.render_template(vault, &template, &document.title(), now)?;
        }
        vault.save(&mut document)?;
        Ok(path)
    }

    /// Whether `root` has its own daily-notes setup (Settings → Daily notes).
    pub fn has_daily_setup(root: &Path) -> bool {
        root.join(".obsidian/daily-notes.json").is_file()
    }

    pub fn uses_daily_setup(&self, root: &Path) -> bool {
        self.daily != Daily::default() || Self::has_daily_setup(root)
    }

    /// Today's note of the vault at root, created there from that vault's daily template
    /// when missing; an existing note is never rewritten. For a window whose own vault has
    /// no daily notes (7 Nov: the swarm-hackathon window opened an empty note instead of
    /// the default vault's day page).
    pub fn daily_in(root: &Path, now: DateTime<FixedOffset>) -> Result<PathBuf> {
        let (config, _) = Self::from_obsidian_partial(root);
        let name = moment_format(now, config.daily.format.trim(), "YYYY-MM-DD");
        let path = crate::paths::markdown_name(
            &relative(&config.daily.folder, true)?.join(relative(&name, false)?),
        );
        let root = root.canonicalize().map_err(|error| error.to_string())?;
        let file = crate::vault::safe_file_path(&root, &path, false)?;
        if file.is_file() {
            return Ok(file);
        }
        let title = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let text = if config.daily.template.trim().is_empty() {
            String::new()
        } else {
            let template = crate::paths::markdown_name(&relative(&config.daily.template, false)?);
            let template = crate::vault::safe_file_path(&root, &template, false)?;
            let source = std::fs::read_to_string(&template)
                .map_err(|error| format!("Cannot read the daily template: {error}"))?;
            config.expand(&source, &title, now)
        };
        let file = crate::vault::safe_file_path(&root, &path, true)?;
        let temporary = crate::vault::prepare_file(&file, text.as_bytes(), None)?;
        match temporary.persist_noclobber(&file) {
            Ok(_) => {}
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                // A concurrent creator may have won the race. Accept only a real note.
                if !crate::vault::safe_file_path(&root, &path, false)?.is_file() {
                    return Err("The daily note destination is not a file.".into());
                }
            }
            Err(error) => return Err(error.error.to_string()),
        }
        Ok(file)
    }

    pub fn create_unique(&self, vault: &mut Vault, now: DateTime<FixedOffset>) -> Result<PathBuf> {
        loop {
            let path = self.unique_path(vault, now)?;
            let absolute = vault.safe_path(&path, false)?;
            if !absolute.parent().is_some_and(Path::is_dir) {
                return Err("The unique-note folder does not exist in this vault.".into());
            }
            let mut document = Document::new(path.clone());
            if !self.unique.template.trim().is_empty() {
                let template =
                    crate::paths::markdown_name(&relative(&self.unique.template, false)?);
                document.text = self.render_template(vault, &template, &document.title(), now)?;
            }
            match vault.save(&mut document) {
                Ok(()) => return Ok(path),
                // A concurrent window may win this name after the check.
                // Atomic create left its bytes intact; choose another name.
                Err(_) if absolute.try_exists().unwrap_or(false) => {}
                Err(error) => return Err(error),
            }
        }
    }

    pub fn unique_link(&self, vault: &Vault, now: DateTime<FixedOffset>) -> Result<String> {
        let path = self.unique_path(vault, now)?;
        let name = Path::new(path.file_name().ok_or("Invalid unique-note name.")?);
        Ok(format!("[[{}]]", crate::paths::wiki_destination(name)))
    }

    fn unique_path(&self, vault: &Vault, now: DateTime<FixedOffset>) -> Result<PathBuf> {
        let folder = relative(&self.unique.folder, true)?;
        let mut stamp = now;
        let mut tried = std::collections::HashSet::new();
        loop {
            let name = moment_format(stamp, self.unique.format.trim(), "YYYYMMDDHHmm");
            if !tried.insert(name.clone()) {
                return Err(format!(
                    "Failed to generate a unique note with the format “{}”.",
                    self.unique.format
                ));
            }
            let path = crate::paths::markdown_name(&folder.join(relative(&name, false)?));
            let absolute = vault.safe_path(&path, false)?;
            if !absolute.try_exists().map_err(|error| error.to_string())? {
                return Ok(path);
            }
            stamp = stamp
                .checked_add_signed(Duration::minutes(1))
                .ok_or("Cannot advance the unique-note timestamp.")?;
        }
    }
}

pub fn random_note(vault: &Vault) -> Option<PathBuf> {
    let first = fastrand::choice(&vault.notes)?;
    if crate::vault::is_markdown(&first.path) {
        return Some(first.path.clone());
    }
    // Directly opened text documents can share the index after a save. Keep
    // selection uniform over Markdown when such documents are present.
    let mut notes = vault
        .notes
        .iter()
        .filter(|note| crate::vault::is_markdown(&note.path));
    let count = notes.clone().count();
    if count == 0 {
        None
    } else {
        notes
            .nth(fastrand::usize(..count))
            .map(|note| note.path.clone())
    }
}

/// Moment-style English tokens, including literal brackets and escaped letters.
/// This is used only for explicit commands, never for rendering or indexing.
pub fn moment_format(now: DateTime<FixedOffset>, pattern: &str, fallback: &str) -> String {
    const TOKENS: &[(&str, &str)] = &[
        ("YYYYYY", "extended-year"),
        ("YYYY", "%Y"),
        ("YY", "%y"),
        ("Y", "%Y"),
        ("MMMM", "%B"),
        ("MMM", "%b"),
        ("Mo", "ordinal-month"),
        ("MM", "%m"),
        ("M", "%-m"),
        ("DDDD", "%j"),
        ("DDDo", "ordinal-year"),
        ("DDD", "day-year"),
        ("Do", "ordinal"),
        ("DD", "%d"),
        ("D", "%-d"),
        ("dddd", "%A"),
        ("ddd", "%a"),
        ("dd", "weekday-short"),
        ("do", "ordinal-weekday"),
        ("d", "%w"),
        ("e", "%w"),
        ("HH", "%H"),
        ("H", "%-H"),
        ("hh", "%I"),
        ("h", "%-I"),
        ("kk", "hour-one-padded"),
        ("k", "hour-one"),
        ("mm", "%M"),
        ("m", "%-M"),
        ("ss", "%S"),
        ("s", "%-S"),
        ("ZZ", "%z"),
        ("Z", "%:z"),
        ("zz", "zone-long"),
        ("z", "zone"),
        ("A", "%p"),
        ("a", "%P"),
        ("GGGG", "%G"),
        ("GG", "%g"),
        ("WW", "%V"),
        ("Wo", "ordinal-iso-week"),
        ("W", "iso-week"),
        ("E", "%u"),
        ("gggg", "week-year"),
        ("gg", "short-week-year"),
        ("ww", "week-padded"),
        ("wo", "ordinal-week"),
        ("w", "week"),
        ("Qo", "ordinal-quarter"),
        ("Q", "quarter"),
        ("X", "unix"),
        ("x", "unix-millis"),
        ("LTS", "long-time"),
        ("LT", "short-time"),
        ("LLLL", "long-weekday"),
        ("LLL", "long-datetime"),
        ("LL", "long-date"),
        ("L", "numeric-date"),
        ("llll", "short-weekday"),
        ("lll", "short-datetime"),
        ("ll", "short-date"),
        ("l", "short-numeric-date"),
    ];
    fn ordinal(value: u32) -> String {
        let ending = if (11..=13).contains(&(value % 100)) {
            "th"
        } else {
            match value % 10 {
                1 => "st",
                2 => "nd",
                3 => "rd",
                _ => "th",
            }
        };
        format!("{value}{ending}")
    }
    let mut remaining = if pattern.is_empty() {
        fallback
    } else {
        pattern
    };
    let mut result = String::new();
    let date = now.date_naive();
    let week_start = |year| {
        NaiveDate::from_ymd_opt(year, 1, 1)
            .map(|first| first - Duration::days(first.weekday().num_days_from_sunday().into()))
    };
    let week_year = if week_start(now.year() + 1).is_some_and(|first| date >= first) {
        now.year() + 1
    } else {
        now.year()
    };
    let week = week_start(week_year).map_or(1, |first| (date - first).num_days() as u32 / 7 + 1);
    while !remaining.is_empty() {
        if remaining.starts_with('[')
            && let Some(end) = remaining.find(']')
        {
            result.push_str(&remaining[1..end]);
            remaining = &remaining[end + 1..];
            continue;
        }
        if remaining.starts_with('S') {
            let count = remaining
                .bytes()
                .take_while(|byte| *byte == b'S')
                .count()
                .min(9);
            let fraction = format!("{:03}000000", now.timestamp_subsec_millis());
            result.push_str(&fraction[..count]);
            remaining = &remaining[count..];
            continue;
        }
        if let Some(escaped) = remaining.strip_prefix('\\')
            && let Some(character) = escaped.chars().next()
        {
            result.push(character);
            remaining = &escaped[character.len_utf8()..];
            continue;
        }
        if let Some((token, format)) = TOKENS
            .iter()
            .find(|(token, _)| remaining.starts_with(token))
        {
            let value = match *format {
                "extended-year" => format!("{:+07}", now.year()),
                "ordinal-month" => ordinal(now.month()),
                "ordinal" => ordinal(now.day()),
                "ordinal-weekday" => ordinal(now.weekday().num_days_from_sunday()),
                "ordinal-year" => ordinal(now.ordinal()),
                "day-year" => now.ordinal().to_string(),
                "weekday-short" => now.format("%a").to_string()[..2].to_owned(),
                "hour-one" => if now.hour() == 0 { 24 } else { now.hour() }.to_string(),
                "hour-one-padded" => {
                    format!("{:02}", if now.hour() == 0 { 24 } else { now.hour() })
                }
                "iso-week" => now.iso_week().week().to_string(),
                "ordinal-iso-week" => ordinal(now.iso_week().week()),
                "week-year" => week_year.to_string(),
                "short-week-year" => format!("{:02}", week_year.rem_euclid(100)),
                "week" => week.to_string(),
                "week-padded" => format!("{week:02}"),
                "ordinal-week" => ordinal(week),
                "ordinal-quarter" => ordinal(now.month0() / 3 + 1),
                "zone" | "zone-long" => String::new(),
                "quarter" => (now.month0() / 3 + 1).to_string(),
                "unix" => now.timestamp().to_string(),
                "unix-millis" => now.timestamp_millis().to_string(),
                "long-time" => moment_format(now, "h:mm:ss A", ""),
                "short-time" => moment_format(now, "h:mm A", ""),
                "long-weekday" => moment_format(now, "dddd, MMMM D, YYYY h:mm A", ""),
                "long-datetime" => moment_format(now, "MMMM D, YYYY h:mm A", ""),
                "long-date" => moment_format(now, "MMMM D, YYYY", ""),
                "numeric-date" => moment_format(now, "MM/DD/YYYY", ""),
                "short-weekday" => moment_format(now, "ddd, MMM D, YYYY h:mm A", ""),
                "short-datetime" => moment_format(now, "MMM D, YYYY h:mm A", ""),
                "short-date" => moment_format(now, "MMM D, YYYY", ""),
                "short-numeric-date" => moment_format(now, "M/D/YYYY", ""),
                format => now.format(format).to_string(),
            };
            result.push_str(&value);
            remaining = &remaining[token.len()..];
        } else {
            let character = remaining.chars().next().unwrap();
            result.push(character);
            remaining = &remaining[character.len_utf8()..];
        }
    }
    result
}

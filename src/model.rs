//! UI-independent data model. Must not depend on `slint`.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const LIBRARY_VERSION: u32 = 4;
pub const SETTINGS_VERSION: u32 = 1;

/// Limits of what the forms take. `Library::migrate` brings older data into them.
pub const MAX_ROWS: u32 = 999;
pub const MAX_PIECES: u32 = 999;
pub const MAX_SKEINS: u32 = 99;
/// Grams and meters per skein.
pub const MAX_WEIGHT: u32 = 1000;
pub const MAX_LENGTH: u32 = 5000;
/// Hook sizes in hundredths of a millimeter: 0.5 to 30 mm.
pub const MIN_HOOK_SIZE: u32 = 50;
pub const MAX_HOOK_SIZE: u32 = 3000;
/// Characters: project names, names and fibers of yarn lines.
pub const LONG_NAME: usize = 60;
/// Characters: folders, parts, brands, colors and hook types.
pub const SHORT_NAME: usize = 40;
/// Characters of a color number.
pub const CODE_LEN: usize = 20;
/// Characters of notes.
pub const NOTES_LEN: usize = 5000;
/// Characters of the text of a row reminder.
pub const REMINDER_LEN: usize = 100;
/// Row reminders per part.
pub const MAX_REMINDERS: usize = 50;
/// How many rows ahead the next reminder is announced.
pub const REMINDER_AHEAD: u32 = 3;
/// Hours of time tracked or planned for a project.
pub const MAX_HOURS: u64 = 999;

pub const MIN_ZOOM: f32 = 1.0;
pub const MAX_ZOOM: f32 = 4.0;

/// The PDF of a project: the file and title of its pattern's PDF (`PatternPdf`, copied in by `Library`), and where
/// the project is in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pdf {
    /// File name inside the PDF directory of the data dir. Saved in the pattern since version 4.
    #[serde(default, skip_serializing)]
    pub file: String,
    /// Original file name, shown to the user.
    #[serde(default, skip_serializing)]
    pub title: String,
    #[serde(default)]
    pub page: u32,
    #[serde(default = "default_zoom")]
    pub zoom: f32,
    /// Scroll position as a fraction (0.0–1.0) of the scrollable range.
    #[serde(default)]
    pub scroll_x: f32,
    #[serde(default)]
    pub scroll_y: f32,
    #[serde(default)]
    pub show_line: bool,
    /// Reading line per page (0-based) as a fraction (0.0–1.0) of the page height.
    #[serde(default)]
    pub lines: BTreeMap<u32, f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Photo {
    /// File name inside the photo directory of the data dir.
    pub file: String,
    /// Unix timestamp in seconds.
    pub added: u64,
}

fn default_zoom() -> f32 {
    MIN_ZOOM
}

impl Pdf {
    pub fn new(file: String, title: String) -> Self {
        Self {
            file,
            title,
            page: 0,
            zoom: MIN_ZOOM,
            scroll_x: 0.0,
            scroll_y: 0.0,
            show_line: false,
            lines: BTreeMap::new(),
        }
    }

    pub fn set_view(&mut self, page: u32, zoom: f32, scroll_x: f32, scroll_y: f32) {
        self.page = page;
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.scroll_x = scroll_x.clamp(0.0, 1.0);
        self.scroll_y = scroll_y.clamp(0.0, 1.0);
    }

    pub fn line(&self, page: u32) -> Option<f32> {
        self.lines.get(&page).copied()
    }

    pub fn set_line(&mut self, page: u32, line: f32) {
        let line = if line.is_finite() {
            line.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.lines.insert(page, line);
    }

    /// Where the PDF is open: page, zoom, scroll position and reading lines.
    pub fn place(&self) -> PdfPlace {
        PdfPlace {
            page: self.page,
            zoom: self.zoom,
            scroll_x: self.scroll_x,
            scroll_y: self.scroll_y,
            lines: self.lines.clone(),
        }
    }

    /// Opens the PDF at `place`.
    fn go_to(&mut self, place: &PdfPlace) {
        self.set_view(place.page, place.zoom, place.scroll_x, place.scroll_y);
        self.lines.clear();
        for (&page, &line) in &place.lines {
            self.set_line(page, line);
        }
    }
}

/// The place in the PDF a part was read at last (`Part::place`), like the view fields of `Pdf`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PdfPlace {
    #[serde(default)]
    pub page: u32,
    #[serde(default = "default_zoom")]
    pub zoom: f32,
    #[serde(default)]
    pub scroll_x: f32,
    #[serde(default)]
    pub scroll_y: f32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub lines: BTreeMap<u32, f32>,
}

/// What the part dialog sets. A `quantity` of 0 counts as 1; `reminders` of `None` keeps those the part has.
#[derive(Clone, Copy, Debug, Default)]
pub struct PartSpec<'a> {
    pub name: &'a str,
    pub row_goal: Option<u32>,
    pub quantity: u32,
    pub reminders: Option<&'a [Reminder]>,
}

/// A note at certain rows of a part, e.g. "insert safety eyes" at row 12 or "increase" every 6 rows from row 4. It
/// is due when the counter shows one of its rows, in every piece of the part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    /// The rows as in a print dialog, written like `format_rows`: "12", "7-12", "3, 8, 15" or "4-" (from row 4 on).
    /// Reminders without (from development builds) are dropped on load.
    #[serde(default)]
    pub rows: String,
    /// Only every so many rows of each range, counted from its start: "4-" every 6 is 4, 10, 16 …
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<u32>,
    #[serde(default)]
    pub text: String,
}

/// A range of rows; `None` as the end means no end.
type RowRange = (u32, Option<u32>);

/// Ranges at most.
const MAX_ROW_RANGES: usize = 50;

/// Reads rows as typed in a print dialog: numbers and ranges ("7-12", "4-" from row 4 on) separated by commas or
/// semicolons, any spaces, "–" for "-". `None` if anything else is in it, a number is out of `1..=MAX_ROWS`, a range
/// ends before it starts, or there is no row at all.
pub fn parse_rows(text: &str) -> Option<Vec<RowRange>> {
    let number = |text: &str| {
        text.trim()
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=MAX_ROWS).contains(n))
    };
    let mut ranges = Vec::new();
    for part in text
        .split([',', ';'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        let range = match part.split_once(['-', '–', '—']) {
            None => {
                let row = number(part)?;
                (row, Some(row))
            }
            Some((from, to)) => {
                let from = number(from)?;
                let to = if to.trim().is_empty() {
                    None
                } else {
                    Some(number(to)?).filter(|to| *to >= from)?.into()
                };
                (from, to)
            }
        };
        ranges.push(range);
    }
    ranges.sort_unstable();
    ranges.dedup();
    (!ranges.is_empty() && ranges.len() <= MAX_ROW_RANGES).then_some(ranges)
}

/// Rows written the same way every time: "3, 7-12, 20-".
fn format_rows(ranges: &[RowRange]) -> String {
    ranges
        .iter()
        .map(|range| match range {
            (from, Some(to)) if from == to => from.to_string(),
            (from, Some(to)) => format!("{from}-{to}"),
            (from, None) => format!("{from}-"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

impl Reminder {
    /// A reminder within the limits, or `None` without a text or with rows `parse_rows` doesn't take.
    pub fn new(rows: &str, every: Option<u32>, text: &str) -> Option<Self> {
        let text = clean_name(text, REMINDER_LEN);
        let ranges = parse_rows(rows)?;
        if text.is_empty() {
            return None;
        }
        Some(Self {
            rows: format_rows(&ranges),
            // Every row is the same as none.
            every: every.filter(|n| *n > 1).map(|n| n.min(MAX_ROWS)),
            text,
        })
    }

    fn ranges(&self) -> Vec<RowRange> {
        parse_rows(&self.rows).unwrap_or_default()
    }

    /// The first row, for sorting.
    pub fn first(&self) -> u32 {
        self.ranges().first().map_or(0, |r| r.0)
    }

    /// Only a single row, e.g. "12".
    pub fn single(&self) -> bool {
        matches!(self.ranges().as_slice(), [(from, Some(to))] if from == to)
    }

    /// Whether the counter showing `row` should remind of it.
    pub fn due(&self, row: u32) -> bool {
        let step = self.every.unwrap_or(1);
        self.ranges().iter().any(|&(from, to)| {
            row >= from && to.is_none_or(|to| row <= to) && (row - from).is_multiple_of(step)
        })
    }

    /// The first row after `row` it is due at.
    pub fn next(&self, row: u32) -> Option<u32> {
        let step = self.every.unwrap_or(1);
        self.ranges()
            .iter()
            .filter_map(|&(from, to)| {
                let next = if row < from {
                    from
                } else {
                    from + ((row - from) / step + 1) * step
                };
                (next <= to.unwrap_or(MAX_ROWS)).then_some(next)
            })
            .min()
    }
}

/// The reminders of a part within the limits, sorted by their first row.
fn clean_reminders(reminders: &[Reminder]) -> Vec<Reminder> {
    let mut clean: Vec<Reminder> = reminders
        .iter()
        .filter_map(|r| Reminder::new(&r.rows, r.every, &r.text))
        .take(MAX_REMINDERS)
        .collect();
    clean.sort_by_key(Reminder::first);
    clean
}

impl<'a> PartSpec<'a> {
    pub fn new(name: &'a str, row_goal: Option<u32>) -> Self {
        Self {
            name,
            row_goal,
            ..Self::default()
        }
    }
}

fn one() -> u32 {
    1
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if"
)]
fn is_one(n: &u32) -> bool {
    *n == 1
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if"
)]
fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if"
)]
fn is_zero_u64(n: &u64) -> bool {
    *n == 0
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if"
)]
fn is_false(b: &bool) -> bool {
    !*b
}

/// Clamps tracked or planned seconds to `MAX_HOURS`.
fn clamp_time(seconds: u64) -> u64 {
    seconds.min(MAX_HOURS * 3600)
}

/// The PDF of a pattern.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatternPdf {
    /// File name inside the PDF directory of the data dir.
    pub file: String,
    /// Original file name, shown to the user.
    pub title: String,
}

/// A part of a pattern, e.g. the head of a toy; each project made from the pattern counts its rows (`Part`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PatternPart {
    pub id: u64,
    pub name: String,
    /// Target number of rows, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_goal: Option<u32>,
    /// How many times the part is made, e.g. 4 legs.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub quantity: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reminders: Vec<Reminder>,
}

impl PatternPart {
    fn new(id: u64, spec: &PartSpec) -> Self {
        let mut part = Self {
            id,
            name: String::new(),
            row_goal: None,
            quantity: 1,
            reminders: Vec::new(),
        };
        part.edit(spec);
        part
    }

    fn edit(&mut self, spec: &PartSpec) {
        self.name = clean_name(spec.name, SHORT_NAME);
        self.row_goal = spec.row_goal.filter(|g| *g > 0).map(|g| g.min(MAX_ROWS));
        self.quantity = spec.quantity.clamp(1, MAX_PIECES);
        if let Some(reminders) = spec.reminders {
            self.reminders = clean_reminders(reminders);
        }
    }

    fn spec(&self) -> PartSpec<'_> {
        PartSpec {
            name: &self.name,
            row_goal: self.row_goal,
            quantity: self.quantity,
            reminders: Some(&self.reminders),
        }
    }
}

/// What every project made from it shares: the PDF and the parts with their goals. A pattern stays in the library
/// when its projects are deleted, and a new project can be started from it at any time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pattern {
    pub id: u64,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf: Option<PatternPdf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<PatternPart>,
    /// Unix timestamps in seconds.
    pub created: u64,
    pub updated: u64,
}

impl Pattern {
    fn part_mut(&mut self, id: u64) -> Option<&mut PatternPart> {
        self.parts.iter_mut().find(|p| p.id == id)
    }

    /// Case-insensitive search in the name, the PDF's title and the part names.
    pub fn matches(&self, query: &str) -> bool {
        let title = self.pdf.as_ref().map_or_default(|p| p.title.clone());
        let mut texts = vec![&self.name, &title];
        texts.extend(self.parts.iter().map(|p| &p.name));
        contains(&texts, query)
    }
}

/// A piece of a project with its own row counter, e.g. the head of a toy. Name, goal and quantity come from the
/// part of its pattern (`PatternPart`, copied in by `Library`); the project keeps where it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub id: u64,
    /// Saved in the pattern since version 4, like `row_goal` and `quantity`.
    #[serde(default, skip_serializing)]
    pub name: String,
    #[serde(default)]
    pub row: u32,
    /// Target number of rows, if any.
    #[serde(default, skip_serializing)]
    pub row_goal: Option<u32>,
    /// How many times the part is made, e.g. 4 legs.
    #[serde(default = "one", skip_serializing)]
    pub quantity: u32,
    /// Pieces finished so far; `row` counts the piece after them.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pieces_done: u32,
    /// Saved in the pattern.
    #[serde(default, skip_serializing)]
    pub reminders: Vec<Reminder>,
    /// Where it was read last in the PDF, saved when another part becomes the active one (the active part's
    /// place is the project's `Pdf`). `None` until then: it starts at the PDF's last place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<PdfPlace>,
}

impl Part {
    fn new(id: u64, spec: &PartSpec) -> Self {
        let mut part = Self {
            id,
            name: String::new(),
            row: 0,
            row_goal: None,
            quantity: 1,
            pieces_done: 0,
            reminders: Vec::new(),
            place: None,
        };
        part.edit(spec);
        part
    }

    fn edit(&mut self, spec: &PartSpec) {
        self.name = clean_name(spec.name, SHORT_NAME);
        self.row_goal = spec.row_goal.filter(|g| *g > 0).map(|g| g.min(MAX_ROWS));
        self.quantity = spec.quantity.clamp(1, MAX_PIECES);
        self.pieces_done = self.pieces_done.min(self.quantity - 1);
        self.row = self.row.min(self.last_row());
        if let Some(reminders) = spec.reminders {
            self.reminders = clean_reminders(reminders);
        }
    }

    fn spec(&self) -> PartSpec<'_> {
        PartSpec {
            name: &self.name,
            row_goal: self.row_goal,
            quantity: self.quantity,
            reminders: Some(&self.reminders),
        }
    }

    /// The reminders due at the current row.
    pub fn due_reminders(&self) -> Vec<&Reminder> {
        self.reminders.iter().filter(|r| r.due(self.row)).collect()
    }

    /// The next row with a reminder that isn't due now, at most `REMINDER_AHEAD` rows ahead and not past the
    /// counter's end, and those reminders.
    pub fn upcoming_reminders(&self) -> Option<(u32, Vec<&Reminder>)> {
        let last = self.last_row().min(self.row + REMINDER_AHEAD);
        // One due now is already shown, e.g. through a range like "6-8".
        let ahead: Vec<&Reminder> = self.reminders.iter().filter(|r| !r.due(self.row)).collect();
        let next = ahead
            .iter()
            .filter_map(|r| r.next(self.row))
            .filter(|row| *row <= last)
            .min()?;
        Some((next, ahead.into_iter().filter(|r| r.due(next)).collect()))
    }

    /// The counter stops here: at the goal, or at `MAX_ROWS` without one.
    pub fn last_row(&self) -> u32 {
        self.row_goal.unwrap_or(MAX_ROWS)
    }

    /// Whether the current piece is done (its goal reached, or any row without a goal) and
    /// another one is left.
    pub fn can_start_next_piece(&self) -> bool {
        self.pieces_done + 1 < self.quantity && self.row >= self.row_goal.unwrap_or(1)
    }

    /// Rows done and rows planned for all pieces, if the part has a goal.
    pub fn progress(&self) -> Option<(u32, u32)> {
        self.row_goal.map(|goal| {
            (
                self.pieces_done * goal + self.row.min(goal),
                self.quantity * goal,
            )
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Planned,
    #[default]
    Active,
    Paused,
    Finished,
}

impl Status {
    /// Position in the project list: active first, then planned and paused, finished last.
    pub fn group(self) -> u8 {
        match self {
            Status::Active => 0,
            Status::Planned | Status::Paused => 1,
            Status::Finished => 2,
        }
    }
}

/// Which projects the list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StatusFilter {
    #[default]
    All,
    Active,
    Planned,
    Paused,
    Finished,
}

impl StatusFilter {
    pub fn allows(self, status: Status) -> bool {
        match self {
            StatusFilter::All => true,
            StatusFilter::Active => status == Status::Active,
            StatusFilter::Planned => status == Status::Planned,
            StatusFilter::Paused => status == Status::Paused,
            StatusFilter::Finished => status == Status::Finished,
        }
    }
}

/// Order of the projects within each status group of the list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProjectSort {
    /// Most recently used first.
    #[default]
    Recent,
    /// A to Z.
    Name,
    /// Most recently created first.
    Newest,
    /// Furthest along first; projects without a row goal last.
    Progress,
    /// Arranged by hand (`Project::position`).
    Custom,
}

/// Order of the patterns in the library.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PatternSort {
    /// Most recently used (changed, or a project made from it) first.
    #[default]
    Recent,
    /// A to Z.
    Name,
    /// Most recently added first.
    Newest,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: u64,
    pub name: String,
    /// The pattern it is made from (`Pattern`); 0 in data from before version 4.
    #[serde(default)]
    pub pattern: u64,
    /// The parts of its pattern, with the rows counted in this project.
    #[serde(default)]
    pub parts: Vec<Part>,
    /// The part opened last; the PDF view counts its rows.
    #[serde(default)]
    pub active_part: Option<u64>,
    #[serde(default)]
    pub pdf: Option<Pdf>,
    #[serde(default)]
    pub status: Status,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// Unix timestamps in seconds.
    pub created: u64,
    pub updated: u64,
    /// Place in the custom order (`ProjectSort::Custom`), smallest first.
    #[serde(default)]
    pub position: i64,
    /// The folder it is in; `None` is the top level of the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<u64>,
    /// Yarns from the stash, in the order they were added. Their skeins are taken out of the stash.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub yarns: Vec<ProjectYarn>,
    /// Hooks (ids), in the order they were added.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hooks: Vec<u64>,
    /// Photos of the project, in the order they were added.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub photos: Vec<Photo>,
    /// The project shows its time and the stopwatch (switched on in its menu).
    #[serde(default, skip_serializing_if = "is_false")]
    pub track_time: bool,
    /// Seconds tracked with the stopwatch, without the running stretch.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub time: u64,
    /// Planned seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_goal: Option<u64>,
    /// When the running stopwatch was started (Unix seconds); `None` while it is stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timer: Option<u64>,
    /// Version 1 counted rows per project. Only read for the migration.
    #[serde(default, skip_serializing, rename = "row")]
    legacy_row: Option<u32>,
    #[serde(default, skip_serializing, rename = "row_goal")]
    legacy_row_goal: Option<u32>,
}

impl Project {
    pub fn part(&self, id: u64) -> Option<&Part> {
        self.parts.iter().find(|p| p.id == id)
    }

    fn part_mut(&mut self, id: u64) -> Option<&mut Part> {
        self.parts.iter_mut().find(|p| p.id == id)
    }

    pub fn active(&self) -> Option<&Part> {
        self.active_part.and_then(|id| self.part(id))
    }

    /// Makes `part` the active part. The PDF keeps the place of the active part: the one it had is saved in it, and
    /// the PDF moves to where `part` was read last (or stays, if it never was).
    fn set_active(&mut self, part: u64) {
        if self.active_part == Some(part) || self.part(part).is_none() {
            return;
        }
        if let Some(place) = self.pdf.as_ref().map(Pdf::place)
            && let Some(old) = self.active_part.and_then(|id| self.part_mut(id))
        {
            old.place = Some(place);
        }
        self.active_part = Some(part);
        let place = self.part(part).and_then(|p| p.place.clone());
        if let (Some(pdf), Some(place)) = (self.pdf.as_mut(), place) {
            pdf.go_to(&place);
        }
    }

    /// Rows done and rows planned over all parts with a goal; rows beyond a goal don't count.
    pub fn progress(&self) -> (u32, u32) {
        self.parts
            .iter()
            .filter_map(Part::progress)
            .fold((0, 0), |(done, total), (d, g)| (done + d, total + g))
    }

    /// Takes the parts and the PDF of its pattern, keeping the rows counted and the place in the PDF (a new PDF
    /// starts at its first page).
    fn sync(&mut self, pattern: &Pattern) {
        let mut old = std::mem::take(&mut self.parts);
        self.parts = pattern
            .parts
            .iter()
            .map(|def| {
                let mut part = old
                    .iter()
                    .position(|p| p.id == def.id)
                    .map_or_else(|| Part::new(def.id, &def.spec()), |i| old.swap_remove(i));
                part.edit(&def.spec());
                part
            })
            .collect();
        if self.active_part.is_some_and(|id| self.part(id).is_none()) {
            self.active_part = None;
        }
        self.pdf = pattern.pdf.as_ref().and_then(|def| {
            // Saved projects have no file name: their PDF is the pattern's.
            let pdf = self
                .pdf
                .take()
                .filter(|pdf| pdf.file.is_empty() || pdf.file == def.file)?;
            Some(Pdf {
                file: def.file.clone(),
                title: def.title.clone(),
                ..pdf
            })
        });
        if self.pdf.is_none() {
            // A new PDF (or none): the places of the parts were in the old one.
            for part in &mut self.parts {
                part.place = None;
            }
            self.pdf = pattern
                .pdf
                .as_ref()
                .map(|def| Pdf::new(def.file.clone(), def.title.clone()));
        }
    }

    /// Seconds tracked, including the running stopwatch.
    pub fn elapsed(&self, now: u64) -> u64 {
        let running = self.timer.map_or(0, |start| now.saturating_sub(start));
        clamp_time(self.time.saturating_add(running))
    }

    /// Stops the stopwatch and adds its time.
    fn stop_timer(&mut self, now: u64) {
        self.time = self.elapsed(now);
        self.timer = None;
    }

    /// Case-insensitive search in the project and part names, and in the name of the status in
    /// the current language (from the start of a word, so "e" doesn't match every status).
    pub fn matches(&self, query: &str, status_name: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty()
            || self.name.to_lowercase().contains(&query)
            || self
                .parts
                .iter()
                .any(|p| p.name.to_lowercase().contains(&query))
            || status_name
                .to_lowercase()
                .split_whitespace()
                .any(|word| word.starts_with(query.as_str()))
            || status_name.to_lowercase().starts_with(&query)
    }
}

/// A yarn used in a project: full `skeins` and part of one (`opened`, in the yarn's units: grams or
/// tenths of a skein). Until the project is finished it is only planned and still in the stash; a
/// finished project used it up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectYarn {
    pub yarn: u64,
    pub skeins: u32,
    /// Development builds called it `grams`.
    #[serde(default, skip_serializing_if = "is_zero", alias = "grams")]
    pub opened: u32,
}

impl ProjectYarn {
    /// All of it in units, with the units per skein.
    pub fn units(&self, unit: u32) -> u32 {
        self.skeins.saturating_mul(unit).saturating_add(self.opened)
    }

    fn set_units(&mut self, units: u32, unit: u32) {
        let units = units.min(MAX_SKEINS.saturating_mul(unit));
        self.skeins = units / unit;
        self.opened = units % unit;
    }
}

/// What the form of a yarn line sets. Text is trimmed; empty fields and zeros mean unknown.
#[derive(Clone, Copy, Debug, Default)]
pub struct YarnLineSpec<'a> {
    pub brand: &'a str,
    pub name: &'a str,
    pub fiber: &'a str,
    /// Grams per skein.
    pub weight: Option<u32>,
    /// Meters per skein.
    pub length: Option<u32>,
    /// The hook sizes the maker suggests, in hundredths of a millimeter; one of them for a single size.
    pub hooks: (Option<u32>, Option<u32>),
    pub notes: &'a str,
}

/// What the form of a color sets. Text is trimmed.
#[derive(Clone, Copy, Debug, Default)]
pub struct YarnSpec<'a> {
    pub color: &'a str,
    pub color_code: &'a str,
    /// A key from `SWATCHES`.
    pub swatch: Option<&'a str>,
    pub notes: &'a str,
    /// What is in the stash, in units of the line's weight (`units_per_skein`).
    pub amount: u32,
}

/// The colors of the swatch palette, in the order the form shows them. The keys are stored, so the
/// palette can change; the UI has the colors in the same order (`Theme.yarn-colors`).
pub const SWATCHES: [&str; 24] = [
    "white",
    "cream",
    "beige",
    "camel",
    "brown",
    "black",
    "light-grey",
    "grey",
    "yellow",
    "mustard",
    "orange",
    "coral",
    "red",
    "burgundy",
    "light-pink",
    "pink",
    "lilac",
    "purple",
    "light-blue",
    "blue",
    "navy",
    "turquoise",
    "green",
    "olive",
];

/// Yarn is counted in grams if the weight of a skein is known, else in tenths of a skein. Returns how
/// many of these units make a skein.
pub fn units_per_skein(weight: Option<u32>) -> u32 {
    weight.filter(|w| *w > 0).unwrap_or(10)
}

/// Converts an amount of yarn when the units change, e.g. when the weight becomes known.
fn convert_units(units: u32, from: u32, to: u32) -> u32 {
    if from == to {
        return units;
    }
    let units = (u64::from(units) * u64::from(to) + u64::from(from) / 2) / u64::from(from);
    u32::try_from(units).unwrap_or(u32::MAX)
}

/// A yarn line in the stash, e.g. Schachenmayr Catania: what all its colors share. Without brand and
/// name, it collects leftovers nobody knows more about (there is only one such line).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct YarnLine {
    pub id: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub brand: String,
    /// The name of the yarn, e.g. "Catania".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Fiber content, e.g. "100% cotton".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fiber: String,
    /// Grams per skein.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<u32>,
    /// Meters per skein.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<u32>,
    /// The hook sizes the maker suggests, from the smallest, in hundredths of a millimeter (equal for
    /// a single size).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hooks: Option<(u32, u32)>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// Unix timestamp in seconds.
    #[serde(default)]
    pub created: u64,
}

impl YarnLine {
    fn edit(&mut self, spec: &YarnLineSpec) {
        self.brand = clean_name(spec.brand, SHORT_NAME);
        self.name = clean_name(spec.name, LONG_NAME);
        self.fiber = clean_name(spec.fiber, LONG_NAME);
        self.weight = spec.weight.filter(|w| *w > 0).map(|w| w.min(MAX_WEIGHT));
        self.length = spec.length.filter(|l| *l > 0).map(|l| l.min(MAX_LENGTH));
        let (from, to) = (valid_hook_size(spec.hooks.0), valid_hook_size(spec.hooks.1));
        self.hooks = match (from.or(to), to.or(from)) {
            (Some(a), Some(b)) => Some((a.min(b), a.max(b))),
            _ => None,
        };
        self.notes = clean_notes(spec.notes);
    }

    /// Brand and name, e.g. "Schachenmayr Catania"; empty for leftovers.
    pub fn title(&self) -> String {
        [self.brand.as_str(), self.name.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Units (grams or tenths) per skein.
    pub fn unit(&self) -> u32 {
        units_per_skein(self.weight)
    }

    /// Case-insensitive search in brand, name, fiber and notes.
    pub fn matches(&self, query: &str) -> bool {
        contains(&[&self.brand, &self.name, &self.fiber, &self.notes], query)
    }

    fn is_named(&self, brand: &str, name: &str) -> bool {
        same_name(&self.brand, brand) && same_name(&self.name, name)
    }
}

/// One color of a yarn line in the stash.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Yarn {
    pub id: u64,
    /// The `YarnLine` it belongs to.
    #[serde(default)]
    pub line: u64,
    /// Color name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
    /// The maker's color number, e.g. "112".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color_code: String,
    /// A key from `SWATCHES`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swatch: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// Full skeins in the stash, including what unfinished projects plan to use.
    #[serde(default)]
    pub quantity: u32,
    /// What is left of an opened skein, in units (`units_per_skein`): grams, or tenths of a skein.
    /// Development builds called it `rest` (grams).
    #[serde(default, skip_serializing_if = "is_zero", alias = "rest")]
    pub opened: u32,
    /// Unix timestamp in seconds.
    #[serde(default)]
    pub created: u64,
    /// The line's grams per skein, which set the units; `Library` keeps it in sync.
    #[serde(skip)]
    weight: Option<u32>,
    /// Development builds kept everything in the yarn; `Library::migrate` makes lines of it.
    #[serde(default, skip_serializing)]
    brand: String,
    #[serde(default, skip_serializing)]
    name: String,
    #[serde(default, skip_serializing)]
    fiber: String,
    #[serde(default, skip_serializing, rename = "weight")]
    legacy_weight: Option<u32>,
    #[serde(default, skip_serializing)]
    length: Option<u32>,
}

impl Yarn {
    /// Units (grams or tenths) per skein.
    pub fn unit(&self) -> u32 {
        units_per_skein(self.weight)
    }

    /// What is in the stash, in units.
    pub fn units(&self) -> u32 {
        self.quantity
            .saturating_mul(self.unit())
            .saturating_add(self.opened)
    }

    fn set_units(&mut self, units: u32) {
        let unit = self.unit();
        let units = units.min(MAX_SKEINS.saturating_mul(unit));
        self.quantity = units / unit;
        self.opened = units % unit;
    }

    /// Grams in the stash, if the weight of a skein is known.
    pub fn grams(&self) -> Option<u32> {
        self.weight.map(|_| self.units())
    }

    /// Whether the weight of a skein is known, so it can be counted in grams.
    pub fn has_weight(&self) -> bool {
        self.weight.is_some()
    }

    /// Nothing left in the stash.
    pub fn used_up(&self) -> bool {
        self.units() == 0
    }

    fn edit(&mut self, spec: &YarnSpec) {
        self.color = clean_name(spec.color, SHORT_NAME);
        self.color_code = clean_name(spec.color_code, CODE_LEN);
        self.swatch = spec
            .swatch
            .filter(|s| SWATCHES.contains(s))
            .map(str::to_string);
        self.notes = clean_notes(spec.notes);
        self.set_units(spec.amount);
    }

    /// Color name and number, e.g. "Black 112".
    pub fn label(&self) -> String {
        [self.color.as_str(), self.color_code.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Case-insensitive search in the color name, number and notes.
    pub fn matches(&self, query: &str) -> bool {
        contains(&[&self.color, &self.color_code, &self.notes], query)
    }
}

/// What the hook form sets. Text is trimmed.
#[derive(Clone, Copy, Debug, Default)]
pub struct HookSpec<'a> {
    /// Hundredths of a millimeter; the form needs one.
    pub size: Option<u32>,
    pub brand: &'a str,
    /// The kind of hook, e.g. "ergonomic" or "Tunisian".
    pub kind: &'a str,
}

/// A crochet hook.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hook {
    pub id: u64,
    /// Hundredths of a millimeter, e.g. 350 for 3.5 mm.
    pub size: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub brand: String,
    /// The kind of hook, e.g. "ergonomic" or "Tunisian".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// Unix timestamp in seconds.
    #[serde(default)]
    pub created: u64,
}

/// US size of a hook: the letter and number, and whether it is a steel hook (thread crochet),
/// whose numbers count the other way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsHookSize {
    pub name: &'static str,
    pub steel: bool,
}

/// US sizes by millimeters (hundredths), after the Craft Yarn Council. Sizes in between, e.g.
/// 2.5 or 3 mm, have no US size.
const US_HOOK_SIZES: &[(u32, &str, bool)] = &[
    (75, "14", true),
    (85, "13", true),
    (100, "12", true),
    (110, "11", true),
    (130, "10", true),
    (140, "9", true),
    (150, "8", true),
    (165, "7", true),
    (180, "6", true),
    (190, "5", true),
    (200, "4", true),
    (210, "3", true),
    (225, "B-1", false),
    (275, "C-2", false),
    (325, "D-3", false),
    (350, "E-4", false),
    (375, "F-5", false),
    (400, "G-6", false),
    (450, "7", false),
    (500, "H-8", false),
    (550, "I-9", false),
    (600, "J-10", false),
    (650, "K-10½", false),
    (800, "L-11", false),
    (900, "M/N-13", false),
    (1000, "N/P-15", false),
    (1500, "P/Q", false),
    (1575, "Q", false),
    (1900, "S", false),
];

impl Hook {
    /// The search on the hooks page: brand, type, or the size from its start ("3" finds 3 and 3.5 mm; "3,5"
    /// and "3.50" find 3.5 mm).
    pub fn matches(&self, query: &str) -> bool {
        let size_query = query.trim().replace(',', ".");
        let size_query = if size_query.contains('.') {
            size_query.trim_end_matches('0').trim_end_matches('.')
        } else {
            &size_query
        };
        let size = format!("{}.{:02}", self.size / 100, self.size % 100);
        let size = size.trim_end_matches('0').trim_end_matches('.');
        contains(&[&self.brand, &self.kind], query)
            || (!size_query.is_empty() && size.starts_with(size_query))
    }

    fn edit(&mut self, spec: &HookSpec) {
        if let Some(size) = valid_hook_size(spec.size) {
            self.size = size;
        }
        self.brand = clean_name(spec.brand, SHORT_NAME);
        self.kind = clean_name(spec.kind, SHORT_NAME);
    }

    /// Brand and kind, e.g. "Clover Amour"; empty if neither is known.
    pub fn title(&self) -> String {
        [self.brand.as_str(), self.kind.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// The US size of a hook of `size` hundredths of a millimeter, if it has one.
pub fn us_hook_size(size: u32) -> Option<UsHookSize> {
    US_HOOK_SIZES
        .iter()
        .find(|(mm, _, _)| *mm == size)
        .map(|&(_, name, steel)| UsHookSize { name, steel })
}

/// The size if the form takes it: from `MIN_HOOK_SIZE` to `MAX_HOOK_SIZE`.
pub fn valid_hook_size(size: Option<u32>) -> Option<u32> {
    size.filter(|s| (MIN_HOOK_SIZE..=MAX_HOOK_SIZE).contains(s))
}

/// A folder on the project list. Folders don't nest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub id: u64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Library {
    pub version: u32,
    pub next_id: u64,
    pub projects: Vec<Project>,
    /// The pattern library: every pattern, also those without a project.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patterns: Vec<Pattern>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<Folder>,
    /// The yarn stash: yarn lines and their colors.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub yarn_lines: Vec<YarnLine>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub yarns: Vec<Yarn>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hooks: Vec<Hook>,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            version: LIBRARY_VERSION,
            next_id: 1,
            projects: Vec::new(),
            patterns: Vec::new(),
            folders: Vec::new(),
            yarn_lines: Vec::new(),
            yarns: Vec::new(),
            hooks: Vec::new(),
        }
    }
}

impl Library {
    /// Brings data from older versions up to `LIBRARY_VERSION`.
    pub fn migrate(&mut self) {
        if self.version < 2 {
            for i in 0..self.projects.len() {
                let project = &mut self.projects[i];
                let (row, row_goal) = (project.legacy_row.take(), project.legacy_row_goal.take());
                if project.parts.is_empty() && (row.unwrap_or(0) > 0 || row_goal.is_some()) {
                    let name = project.name.clone();
                    let id = self.next_id();
                    let project = &mut self.projects[i];
                    let mut part = Part::new(id, &PartSpec::new(&name, row_goal));
                    part.row = row.unwrap_or(0);
                    project.parts.push(part);
                    project.active_part = Some(id);
                }
            }
        }
        // Until version 3, each project kept its PDF and its parts; now its pattern does. A project without a
        // pattern (also one that was deleted by hand) gets one of its own.
        for i in 0..self.projects.len() {
            if self.pattern(self.projects[i].pattern).is_none() {
                let id = self.next_id();
                let project = &mut self.projects[i];
                project.pattern = id;
                self.patterns.push(Pattern {
                    id,
                    name: project.name.clone(),
                    pdf: project
                        .pdf
                        .as_ref()
                        .filter(|pdf| !pdf.file.is_empty())
                        .map(|pdf| PatternPdf {
                            file: pdf.file.clone(),
                            title: pdf.title.clone(),
                        }),
                    parts: project
                        .parts
                        .iter()
                        .map(|part| PatternPart::new(part.id, &part.spec()))
                        .collect(),
                    created: project.created,
                    updated: project.updated,
                });
            }
        }
        // Projects in a folder that is gone are back at the top level.
        for i in 0..self.projects.len() {
            if let Some(folder) = self.projects[i].folder
                && self.folder(folder).is_none()
            {
                self.projects[i].folder = None;
            }
        }
        self.migrate_yarn_lines();
        // Until version 2, yarn came out of the stash as soon as a project got it; now only when the
        // project is finished.
        if self.version < 3 {
            for project in self
                .projects
                .iter()
                .filter(|p| p.status != Status::Finished)
            {
                for used in &project.yarns {
                    if let Some(yarn) = self.yarns.iter_mut().find(|y| y.id == used.yarn) {
                        let units = yarn.units().saturating_add(used.units(yarn.unit()));
                        yarn.set_units(units);
                    }
                }
            }
        }
        self.apply_limits();
        // Links to yarns and hooks that are gone.
        let yarns: Vec<u64> = self.yarns.iter().map(|y| y.id).collect();
        let hooks: Vec<u64> = self.hooks.iter().map(|h| h.id).collect();
        for project in &mut self.projects {
            project.yarns.retain(|y| yarns.contains(&y.yarn));
            project.hooks.retain(|h| hooks.contains(h));
        }
        self.version = LIBRARY_VERSION;
    }

    /// Brings data from before the limits of the forms (or edited by hand) into them, e.g. rows past
    /// the goal or 500 skeins. Safe to run again.
    fn apply_limits(&mut self) {
        for project in &mut self.projects {
            project.name = clean_name(&project.name, LONG_NAME);
            project.notes = clean_notes(&project.notes);
            project.time = clamp_time(project.time);
            project.time_goal = project.time_goal.filter(|g| *g > 0).map(clamp_time);
        }
        for pattern in &mut self.patterns {
            pattern.name = clean_name(&pattern.name, LONG_NAME);
            for part in &mut pattern.parts {
                let (name, reminders) = (part.name.clone(), part.reminders.clone());
                part.edit(&PartSpec {
                    name: &name,
                    row_goal: part.row_goal,
                    quantity: part.quantity,
                    reminders: Some(&reminders),
                });
            }
        }
        self.sync_patterns();
        for folder in &mut self.folders {
            folder.name = clean_name(&folder.name, SHORT_NAME);
        }
        let lines: Vec<YarnLine> = self.yarn_lines.clone();
        for line in &lines {
            self.edit_yarn_line(
                line.id,
                &YarnLineSpec {
                    brand: &line.brand,
                    name: &line.name,
                    fiber: &line.fiber,
                    weight: line.weight,
                    length: line.length,
                    hooks: line.hooks.map_or((None, None), |(from, to)| {
                        let clamp = |s: u32| Some(s.clamp(MIN_HOOK_SIZE, MAX_HOOK_SIZE));
                        (clamp(from), clamp(to))
                    }),
                    notes: &line.notes,
                },
            );
        }
        for yarn in &mut self.yarns {
            let (color, code, notes, swatch) = (
                yarn.color.clone(),
                yarn.color_code.clone(),
                yarn.notes.clone(),
                yarn.swatch.clone(),
            );
            yarn.edit(&YarnSpec {
                color: &color,
                color_code: &code,
                swatch: swatch.as_deref(),
                notes: &notes,
                amount: yarn.units(),
            });
        }
        for project in &mut self.projects {
            for used in &mut project.yarns {
                let unit = self
                    .yarns
                    .iter()
                    .find(|y| y.id == used.yarn)
                    .map_or(10, Yarn::unit);
                used.set_units(used.units(unit), unit);
            }
        }
        for hook in &mut self.hooks {
            hook.size = hook.size.clamp(MIN_HOOK_SIZE, MAX_HOOK_SIZE);
            hook.brand = clean_name(&hook.brand, SHORT_NAME);
            hook.kind = clean_name(&hook.kind, SHORT_NAME);
        }
    }

    fn next_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Creates a project with a new pattern of the same name.
    pub fn create(&mut self, name: &str, now: u64) -> u64 {
        let pattern = self.create_pattern(name, now);
        self.start_project(pattern, now)
            .expect("the pattern was just created")
    }

    /// Starts a new project from a pattern, named like it: planned, at row 0 of every part, the first part active.
    pub fn start_project(&mut self, pattern: u64, now: u64) -> Option<u64> {
        let name = self.pattern(pattern)?.name.clone();
        let id = self.next_id();
        // New projects go to the top of the custom order.
        let position = self.projects.iter().map(|p| p.position).min().unwrap_or(1) - 1;
        self.projects.push(Project {
            id,
            name,
            pattern,
            parts: Vec::new(),
            active_part: None,
            pdf: None,
            // A new project is planned; `Status::default()` is for data saved before projects had a status.
            status: Status::Planned,
            notes: String::new(),
            created: now,
            updated: now,
            position,
            folder: None,
            yarns: Vec::new(),
            hooks: Vec::new(),
            photos: Vec::new(),
            track_time: false,
            time: 0,
            time_goal: None,
            timer: None,
            legacy_row: None,
            legacy_row_goal: None,
        });
        self.sync_pattern(pattern);
        let project = self.get_mut(id)?;
        project.active_part = project.parts.first().map(|p| p.id);
        Some(id)
    }

    /// Starts the pattern of a project again: a new project in the same folder.
    pub fn make_again(&mut self, project: u64, now: u64) -> Option<u64> {
        let (pattern, folder) = self.get(project).map(|p| (p.pattern, p.folder))?;
        let id = self.start_project(pattern, now)?;
        self.move_to_folder(id, folder);
        Some(id)
    }

    pub fn pattern(&self, id: u64) -> Option<&Pattern> {
        self.patterns.iter().find(|p| p.id == id)
    }

    /// Mutable access to a pattern that also bumps its `updated`.
    fn touch_pattern(&mut self, id: u64, now: u64) -> Option<&mut Pattern> {
        let pattern = self.patterns.iter_mut().find(|p| p.id == id)?;
        pattern.updated = now;
        Some(pattern)
    }

    /// The pattern a project is made from.
    #[cfg(test)]
    pub fn pattern_of(&self, project: u64) -> Option<&Pattern> {
        self.pattern(self.get(project)?.pattern)
    }

    pub fn create_pattern(&mut self, name: &str, now: u64) -> u64 {
        let id = self.next_id();
        self.patterns.push(Pattern {
            id,
            name: clean_name(name, LONG_NAME),
            pdf: None,
            parts: Vec::new(),
            created: now,
            updated: now,
        });
        id
    }

    pub fn rename_pattern(&mut self, id: u64, name: &str, now: u64) -> bool {
        self.touch_pattern(id, now)
            .map(|p| p.name = clean_name(name, LONG_NAME))
            .is_some()
    }

    /// Removes a pattern no project is made from; the caller removes its PDF.
    pub fn remove_pattern(&mut self, id: u64) -> Option<Pattern> {
        if self.projects.iter().any(|p| p.pattern == id) {
            return None;
        }
        let index = self.patterns.iter().position(|p| p.id == id)?;
        Some(self.patterns.remove(index))
    }

    /// Sets or removes the PDF of a pattern, for every project made from it. Returns the PDF it had, whose file the
    /// caller removes.
    pub fn set_pattern_pdf(
        &mut self,
        id: u64,
        pdf: Option<PatternPdf>,
        now: u64,
    ) -> Option<PatternPdf> {
        let pattern = self.touch_pattern(id, now)?;
        let old = std::mem::replace(&mut pattern.pdf, pdf);
        self.sync_pattern(id);
        old
    }

    /// The projects made from a pattern, the newest first.
    pub fn projects_of(&self, pattern: u64) -> Vec<&Project> {
        let mut projects: Vec<_> = self
            .projects
            .iter()
            .filter(|p| p.pattern == pattern)
            .collect();
        projects.sort_by_key(|p| (std::cmp::Reverse(p.created), std::cmp::Reverse(p.id)));
        projects
    }

    /// When a pattern was last used: changed, or a project made from it.
    fn last_used(&self, pattern: &Pattern) -> u64 {
        self.projects
            .iter()
            .filter(|p| p.pattern == pattern.id)
            .map(|p| p.updated)
            .fold(pattern.updated, u64::max)
    }

    /// The patterns in the library matching `query`, in the order of `sort`.
    pub fn sorted_patterns(&self, query: &str, sort: PatternSort) -> Vec<&Pattern> {
        let mut patterns: Vec<_> = self.patterns.iter().filter(|p| p.matches(query)).collect();
        patterns.sort_by(|a, b| {
            match sort {
                PatternSort::Recent => self.last_used(b).cmp(&self.last_used(a)),
                PatternSort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                PatternSort::Newest => b.created.cmp(&a.created),
            }
            .then(b.id.cmp(&a.id))
        });
        patterns
    }

    /// Copies the PDF and the parts of every pattern into its projects.
    fn sync_patterns(&mut self) {
        for project in &mut self.projects {
            if let Some(pattern) = self.patterns.iter().find(|p| p.id == project.pattern) {
                project.sync(pattern);
            }
        }
    }

    /// Copies the PDF and the parts of a pattern into its projects.
    fn sync_pattern(&mut self, id: u64) {
        let Some(pattern) = self.patterns.iter().find(|p| p.id == id) else {
            return;
        };
        for project in self.projects.iter_mut().filter(|p| p.pattern == id) {
            project.sync(pattern);
        }
    }

    pub fn get(&self, id: u64) -> Option<&Project> {
        self.projects.iter().find(|p| p.id == id)
    }

    /// Mutable access without bumping `updated`, e.g. for the PDF scroll position.
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Project> {
        self.projects.iter_mut().find(|p| p.id == id)
    }

    /// Mutable access that also bumps `updated`.
    pub fn touch(&mut self, id: u64, now: u64) -> Option<&mut Project> {
        let project = self.projects.iter_mut().find(|p| p.id == id)?;
        project.updated = now;
        Some(project)
    }

    pub fn rename(&mut self, id: u64, name: &str, now: u64) -> bool {
        self.touch(id, now)
            .map(|p| p.name = clean_name(name, LONG_NAME))
            .is_some()
    }

    /// Finishing a project takes its yarn out of the stash; opening it again puts the yarn back.
    pub fn set_status(&mut self, id: u64, status: Status, now: u64) -> bool {
        let Some(project) = self.touch(id, now) else {
            return false;
        };
        let finished = (
            project.status == Status::Finished,
            status == Status::Finished,
        );
        project.status = status;
        if status != Status::Active {
            project.stop_timer(now);
        }
        let used = project.yarns.clone();
        if finished.0 != finished.1 {
            for used in used {
                if let Some(yarn) = self.yarns.iter_mut().find(|y| y.id == used.yarn) {
                    let units = used.units(yarn.unit());
                    yarn.set_units(if finished.1 {
                        yarn.units().saturating_sub(units)
                    } else {
                        yarn.units().saturating_add(units)
                    });
                }
            }
        }
        true
    }

    /// Starts the stopwatch of a project, which is then in progress, and stops the one of any other: you
    /// crochet one thing at a time.
    pub fn start_timer(&mut self, id: u64, now: u64) -> bool {
        if self.get(id).is_none() {
            return false;
        }
        for project in self.projects.iter_mut().filter(|p| p.id != id) {
            if project.timer.is_some() {
                project.stop_timer(now);
            }
        }
        if self.get(id).is_some_and(|p| p.status != Status::Active) {
            self.set_status(id, Status::Active, now);
        }
        let Some(project) = self.touch(id, now) else {
            return false;
        };
        project.timer.get_or_insert(now);
        true
    }

    pub fn stop_timer(&mut self, id: u64, now: u64) -> bool {
        self.get_mut(id).map(|p| p.stop_timer(now)).is_some()
    }

    /// Shows or hides the time of a project; hiding stops the stopwatch, but keeps the time.
    pub fn set_track_time(&mut self, id: u64, on: bool, now: u64) -> bool {
        self.get_mut(id)
            .map(|p| {
                p.track_time = on;
                if !on {
                    p.stop_timer(now);
                }
            })
            .is_some()
    }

    /// Sets the planned time, and corrects the time tracked (`None` keeps it); a running stopwatch goes
    /// on from there.
    pub fn set_time(&mut self, id: u64, time: Option<u64>, goal: Option<u64>, now: u64) -> bool {
        let Some(project) = self.touch(id, now) else {
            return false;
        };
        if let Some(time) = time {
            project.time = clamp_time(time);
            if project.timer.is_some() {
                project.timer = Some(now);
            }
        }
        project.time_goal = goal.filter(|g| *g > 0).map(clamp_time);
        true
    }

    /// Stops the stopwatch and sets the time to 0; the plan stays.
    pub fn reset_time(&mut self, id: u64, now: u64) -> bool {
        self.touch(id, now)
            .map(|p| {
                p.timer = None;
                p.time = 0;
            })
            .is_some()
    }

    /// Keeps line breaks, but drops whitespace at the start and end.
    pub fn set_notes(&mut self, id: u64, notes: &str, now: u64) -> bool {
        self.touch(id, now)
            .map(|p| p.notes = clean_notes(notes))
            .is_some()
    }

    pub fn add_photo(&mut self, project: u64, file: String, now: u64) -> bool {
        self.touch(project, now)
            .map(|p| p.photos.push(Photo { file, added: now }))
            .is_some()
    }

    pub fn remove_photo(&mut self, project: u64, file: &str, now: u64) -> Option<Photo> {
        let project = self.touch(project, now)?;
        let index = project.photos.iter().position(|p| p.file == file)?;
        Some(project.photos.remove(index))
    }

    /// Removes a project; its pattern stays in the library.
    pub fn remove(&mut self, id: u64) -> Option<Project> {
        let index = self.projects.iter().position(|p| p.id == id)?;
        Some(self.projects.remove(index))
    }

    /// Adds a part to the pattern of a project and makes it the active one there.
    pub fn add_part(&mut self, project: u64, spec: &PartSpec, now: u64) -> Option<u64> {
        let pattern = self.get(project)?.pattern;
        let id = self.add_pattern_part(pattern, spec, now)?;
        let project = self.touch(project, now)?;
        project.set_active(id);
        Some(id)
    }

    /// Adds a part to a pattern, for every project made from it.
    pub fn add_pattern_part(&mut self, pattern: u64, spec: &PartSpec, now: u64) -> Option<u64> {
        self.pattern(pattern)?;
        let id = self.next_id();
        self.touch_pattern(pattern, now)?
            .parts
            .push(PatternPart::new(id, spec));
        self.sync_pattern(pattern);
        Some(id)
    }

    /// Changes a part of the pattern of a project, for every project made from it.
    pub fn edit_part(&mut self, project: u64, part: u64, spec: &PartSpec, now: u64) -> bool {
        let Some(pattern) = self.touch(project, now).map(|p| p.pattern) else {
            return false;
        };
        self.edit_pattern_part(pattern, part, spec, now)
    }

    pub fn edit_pattern_part(
        &mut self,
        pattern: u64,
        part: u64,
        spec: &PartSpec,
        now: u64,
    ) -> bool {
        let edited = self
            .touch_pattern(pattern, now)
            .and_then(|p| p.part_mut(part))
            .map(|p| p.edit(spec))
            .is_some();
        self.sync_pattern(pattern);
        edited
    }

    /// Removes a part from the pattern of a project, and so from every project made from it.
    pub fn remove_part(&mut self, project: u64, part: u64, now: u64) -> Option<PatternPart> {
        let pattern = self.touch(project, now)?.pattern;
        self.remove_pattern_part(pattern, part, now)
    }

    pub fn remove_pattern_part(
        &mut self,
        pattern: u64,
        part: u64,
        now: u64,
    ) -> Option<PatternPart> {
        let parts = &mut self.touch_pattern(pattern, now)?.parts;
        let index = parts.iter().position(|p| p.id == part)?;
        let removed = parts.remove(index);
        self.sync_pattern(pattern);
        Some(removed)
    }

    pub fn activate_part(&mut self, project: u64, part: u64) -> bool {
        match self.get_mut(project) {
            Some(p) if p.part(part).is_some() => {
                p.set_active(part);
                true
            }
            _ => false,
        }
    }

    fn count(
        &mut self,
        project: u64,
        part: u64,
        now: u64,
        f: impl FnOnce(&mut Part),
    ) -> Option<u32> {
        self.get(project)?.part(part)?;
        let project = self.touch(project, now)?;
        project.set_active(part);
        let part = project.part_mut(part)?;
        f(part);
        Some(part.row)
    }

    pub fn increment(&mut self, project: u64, part: u64, now: u64) -> Option<u32> {
        let part = self.get(project)?.part(part)?;
        if part.row >= part.last_row() {
            return None;
        }
        let id = part.id;
        self.count(project, id, now, |p| p.row += 1)
    }

    /// One row back; at row 0 of a later piece, back to the last row of the piece before.
    pub fn decrement(&mut self, project: u64, part: u64, now: u64) -> Option<u32> {
        self.count(project, part, now, |p| {
            if p.row == 0 && p.pieces_done > 0 {
                p.pieces_done -= 1;
                p.row = p.row_goal.unwrap_or(0);
            } else {
                p.row = p.row.saturating_sub(1);
            }
        })
    }

    /// Starts over: row 0 of the first piece.
    pub fn reset(&mut self, project: u64, part: u64, now: u64) -> Option<u32> {
        self.count(project, part, now, |p| {
            p.row = 0;
            p.pieces_done = 0;
        })
    }

    /// Counts the current piece as done and starts the next one at row 0.
    pub fn next_piece(&mut self, project: u64, part: u64, now: u64) -> Option<u32> {
        if !self.get(project)?.part(part)?.can_start_next_piece() {
            return None;
        }
        self.count(project, part, now, |p| {
            p.pieces_done += 1;
            p.row = 0;
        })
    }

    pub fn folder(&self, id: u64) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    /// Folders by name.
    pub fn sorted_folders(&self) -> Vec<&Folder> {
        let mut folders: Vec<_> = self.folders.iter().collect();
        folders.sort_by_cached_key(|f| (f.name.to_lowercase(), f.id));
        folders
    }

    pub fn create_folder(&mut self, name: &str) -> u64 {
        let id = self.next_id();
        self.folders.push(Folder {
            id,
            name: clean_name(name, SHORT_NAME),
        });
        id
    }

    pub fn rename_folder(&mut self, id: u64, name: &str) -> bool {
        self.folders
            .iter_mut()
            .find(|f| f.id == id)
            .map(|f| f.name = clean_name(name, SHORT_NAME))
            .is_some()
    }

    /// Removes a folder; its projects go back to the top level.
    pub fn remove_folder(&mut self, id: u64) -> Option<Folder> {
        let index = self.folders.iter().position(|f| f.id == id)?;
        for project in &mut self.projects {
            if project.folder == Some(id) {
                project.folder = None;
            }
        }
        Some(self.folders.remove(index))
    }

    /// Puts a project into a folder, or back to the top level with `None`.
    pub fn move_to_folder(&mut self, project: u64, folder: Option<u64>) -> bool {
        if folder.is_some_and(|f| self.folder(f).is_none()) {
            return false;
        }
        self.get_mut(project).map(|p| p.folder = folder).is_some()
    }

    /// Number of projects in a folder.
    pub fn folder_size(&self, id: u64) -> usize {
        self.projects
            .iter()
            .filter(|p| p.folder == Some(id))
            .count()
    }

    /// Development builds kept brand, name, fiber and skein size in each yarn: those with the same
    /// make one line now. Also, a number as the color was the color number.
    fn migrate_yarn_lines(&mut self) {
        for i in 0..self.yarns.len() {
            let yarn = &mut self.yarns[i];
            if yarn.color_code.is_empty()
                && !yarn.color.is_empty()
                && yarn.color.chars().all(|c| c.is_ascii_digit())
            {
                yarn.color_code = std::mem::take(&mut yarn.color);
            }
            let line = yarn.line;
            if self.yarn_line(line).is_some() {
                continue;
            }
            let yarn = &mut self.yarns[i];
            let (brand, name, fiber) = (
                std::mem::take(&mut yarn.brand),
                std::mem::take(&mut yarn.name),
                std::mem::take(&mut yarn.fiber),
            );
            let weight = yarn.legacy_weight.take().filter(|w| *w > 0);
            let (length, created) = (yarn.length.take(), yarn.created);
            let found = self
                .yarn_lines
                .iter()
                .find(|l| l.is_named(&brand, &name) && l.weight == weight)
                .map(|l| l.id);
            let line = found.unwrap_or_else(|| {
                let id = self.next_id();
                let mut line = YarnLine {
                    id,
                    created,
                    ..YarnLine::default()
                };
                line.edit(&YarnLineSpec {
                    brand: &brand,
                    name: &name,
                    fiber: &fiber,
                    weight,
                    length,
                    ..YarnLineSpec::default()
                });
                self.yarn_lines.push(line);
                id
            });
            self.yarns[i].line = line;
        }
        self.sync_weights();
    }

    /// Copies the weight of each line into its colors, which count in its units.
    fn sync_weights(&mut self) {
        for i in 0..self.yarns.len() {
            self.yarns[i].weight = self.yarn_line(self.yarns[i].line).and_then(|l| l.weight);
        }
    }

    pub fn yarn(&self, id: u64) -> Option<&Yarn> {
        self.yarns.iter().find(|y| y.id == id)
    }

    pub fn yarn_line(&self, id: u64) -> Option<&YarnLine> {
        self.yarn_lines.iter().find(|l| l.id == id)
    }

    /// Adds a yarn line, or finds the one with the same brand and name (also the one for leftovers,
    /// without either).
    pub fn add_yarn_line(&mut self, spec: &YarnLineSpec, now: u64) -> u64 {
        if let Some(line) = self
            .yarn_lines
            .iter()
            .find(|l| l.is_named(spec.brand, spec.name))
        {
            return line.id;
        }
        let id = self.next_id();
        let mut line = YarnLine {
            id,
            created: now,
            ..YarnLine::default()
        };
        line.edit(spec);
        self.yarn_lines.push(line);
        id
    }

    /// Changes a yarn line. With a new weight, the amounts of its colors, in the stash and in
    /// projects, change their units, too.
    pub fn edit_yarn_line(&mut self, id: u64, spec: &YarnLineSpec) -> bool {
        let Some(line) = self.yarn_lines.iter_mut().find(|l| l.id == id) else {
            return false;
        };
        let from = line.unit();
        line.edit(spec);
        let (to, weight) = (line.unit(), line.weight);
        let colors: Vec<u64> = self
            .yarns
            .iter()
            .filter(|y| y.line == id)
            .map(|y| y.id)
            .collect();
        for yarn in self.yarns.iter_mut().filter(|y| y.line == id) {
            let units = convert_units(yarn.units(), from, to);
            yarn.weight = weight;
            yarn.set_units(units);
        }
        for project in &mut self.projects {
            for used in project
                .yarns
                .iter_mut()
                .filter(|u| colors.contains(&u.yarn))
            {
                let units = convert_units(used.units(from), from, to);
                used.set_units(units, to);
            }
        }
        true
    }

    /// Removes a yarn line with its colors, also from the projects.
    pub fn remove_yarn_line(&mut self, id: u64) -> Option<YarnLine> {
        let index = self.yarn_lines.iter().position(|l| l.id == id)?;
        let colors: Vec<u64> = self
            .yarns
            .iter()
            .filter(|y| y.line == id)
            .map(|y| y.id)
            .collect();
        for color in colors {
            self.remove_yarn(color);
        }
        Some(self.yarn_lines.remove(index))
    }

    /// Adds a color to a yarn line unless the line is missing or the color has neither name nor
    /// number.
    pub fn add_yarn(&mut self, line: u64, spec: &YarnSpec, now: u64) -> Option<u64> {
        let weight = self.yarn_line(line)?.weight;
        if !has_color(spec) {
            return None;
        }
        let id = self.next_id();
        let mut yarn = Yarn {
            id,
            line,
            created: now,
            weight,
            ..Yarn::default()
        };
        yarn.edit(spec);
        self.yarns.push(yarn);
        Some(id)
    }

    /// Changes a color; like `add_yarn`, it needs a name or number.
    pub fn edit_yarn(&mut self, id: u64, spec: &YarnSpec) -> bool {
        if !has_color(spec) {
            return false;
        }
        self.yarns
            .iter_mut()
            .find(|y| y.id == id)
            .map(|y| y.edit(spec))
            .is_some()
    }

    /// Sets what is in the stash of a color, in its units.
    pub fn set_yarn_units(&mut self, id: u64, units: u32) -> bool {
        self.yarns
            .iter_mut()
            .find(|y| y.id == id)
            .map(|y| y.set_units(units))
            .is_some()
    }

    /// Removes a color from the stash and from the projects that use it.
    pub fn remove_yarn(&mut self, id: u64) -> Option<Yarn> {
        let index = self.yarns.iter().position(|y| y.id == id)?;
        for project in &mut self.projects {
            project.yarns.retain(|y| y.yarn != id);
        }
        Some(self.yarns.remove(index))
    }

    /// What unfinished projects plan to use of a yarn, in its units.
    pub fn planned(&self, yarn: &Yarn) -> u32 {
        self.projects
            .iter()
            .filter(|p| p.status != Status::Finished)
            .flat_map(|p| &p.yarns)
            .filter(|u| u.yarn == yarn.id)
            .map(|u| u.units(yarn.unit()))
            .fold(0, u32::saturating_add)
    }

    /// What is in the stash of a yarn and not planned for a project, in its units.
    pub fn free(&self, yarn: &Yarn) -> u32 {
        yarn.units().saturating_sub(self.planned(yarn))
    }

    /// Sets how much of a stash yarn a project uses, in the yarn's units (`Yarn::unit`). It can't be more
    /// than is free in the stash; 0 takes the yarn off the project. An unfinished project only plans
    /// it, so the stash stays; a finished one used it, so the stash changes with it. Returns what the
    /// project uses now, or `None` if the project or the yarn doesn't exist.
    pub fn set_project_yarn(
        &mut self,
        project: u64,
        yarn: u64,
        units: u32,
        now: u64,
    ) -> Option<ProjectYarn> {
        let stash = self.yarn(yarn)?;
        let (unit, free) = (stash.unit(), self.free(stash));
        let current = self.get(project)?;
        let finished = current.status == Status::Finished;
        let used = current
            .yarns
            .iter()
            .find(|y| y.yarn == yarn)
            .map_or(0, |y| y.units(unit));
        let units = units.min(free.saturating_add(used));
        let mut new = ProjectYarn {
            yarn,
            skeins: 0,
            opened: 0,
        };
        new.set_units(units, unit);

        if finished {
            let stash = self.yarns.iter_mut().find(|y| y.id == yarn)?;
            let left = stash.units().saturating_add(used).saturating_sub(units);
            stash.set_units(left);
        }
        let project = self.touch(project, now)?;
        let index = project.yarns.iter().position(|y| y.yarn == yarn);
        match index {
            Some(i) if units == 0 => {
                project.yarns.remove(i);
            }
            Some(i) => project.yarns[i] = new,
            None if units > 0 => project.yarns.push(new),
            None => {}
        }
        Some(new)
    }

    /// The projects that use a yarn, by name.
    pub fn projects_with_yarn(&self, yarn: u64) -> Vec<&Project> {
        let mut projects: Vec<_> = self
            .projects
            .iter()
            .filter(|p| p.yarns.iter().any(|y| y.yarn == yarn))
            .collect();
        projects.sort_by_cached_key(|p| p.name.to_lowercase());
        projects
    }

    /// The yarn lines by brand and name, leftovers first.
    pub fn sorted_yarn_lines(&self) -> Vec<&YarnLine> {
        let mut lines: Vec<_> = self.yarn_lines.iter().collect();
        lines.sort_by_cached_key(|l| (l.brand.to_lowercase(), l.name.to_lowercase(), l.id));
        lines
    }

    /// The colors of a yarn line, by number (numerically where it is one), then by name.
    pub fn line_colors(&self, line: u64) -> Vec<&Yarn> {
        let mut colors: Vec<_> = self.yarns.iter().filter(|y| y.line == line).collect();
        colors.sort_by_cached_key(|y| (color_key(y), y.id));
        colors
    }

    /// All colors, line by line as `sorted_yarn_lines` and `line_colors` sort them.
    pub fn sorted_yarns(&self) -> Vec<&Yarn> {
        self.sorted_yarn_lines()
            .into_iter()
            .flat_map(|l| self.line_colors(l.id))
            .collect()
    }

    /// The brands in the stash, by name. Spelled as most lines spell them.
    pub fn brands(&self) -> Vec<String> {
        common_spellings(self.yarn_lines.iter().map(|l| l.brand.as_str()))
    }

    /// The brands of the hooks, like [`Library::brands`] for yarn.
    pub fn hook_brands(&self) -> Vec<String> {
        common_spellings(self.hooks.iter().map(|h| h.brand.as_str()))
    }

    /// The types of the hooks: those of hooks by `brand` if there are any, else all.
    pub fn hook_kinds(&self, brand: &str) -> Vec<String> {
        let brand = brand.trim().to_lowercase();
        let of_brand = || {
            self.hooks
                .iter()
                .filter(|h| h.brand.to_lowercase() == brand)
        };
        let kinds = common_spellings(of_brand().map(|h| h.kind.as_str()));
        if kinds.is_empty() {
            common_spellings(self.hooks.iter().map(|h| h.kind.as_str()))
        } else {
            kinds
        }
    }

    #[cfg(test)]
    pub fn hook(&self, id: u64) -> Option<&Hook> {
        self.hooks.iter().find(|h| h.id == id)
    }

    /// Adds a hook unless its size is missing or out of range.
    pub fn add_hook(&mut self, spec: &HookSpec, now: u64) -> Option<u64> {
        let size = valid_hook_size(spec.size)?;
        let id = self.next_id();
        let mut hook = Hook {
            id,
            size,
            brand: String::new(),
            kind: String::new(),
            created: now,
        };
        hook.edit(spec);
        self.hooks.push(hook);
        Some(id)
    }

    /// Changes a hook; like `add_hook`, it needs a size.
    pub fn edit_hook(&mut self, id: u64, spec: &HookSpec) -> bool {
        if valid_hook_size(spec.size).is_none() {
            return false;
        }
        self.hooks
            .iter_mut()
            .find(|h| h.id == id)
            .map(|h| h.edit(spec))
            .is_some()
    }

    /// Removes a hook, also from the projects that use it.
    pub fn remove_hook(&mut self, id: u64) -> Option<Hook> {
        let index = self.hooks.iter().position(|h| h.id == id)?;
        for project in &mut self.projects {
            project.hooks.retain(|h| *h != id);
        }
        Some(self.hooks.remove(index))
    }

    /// Adds a hook to a project or takes it off. Returns false if nothing changed.
    pub fn set_project_hook(&mut self, project: u64, hook: u64, used: bool, now: u64) -> bool {
        if !self.hooks.iter().any(|h| h.id == hook) {
            return false;
        }
        let Some(p) = self.get(project) else {
            return false;
        };
        if p.hooks.contains(&hook) == used {
            return false;
        }
        let Some(project) = self.touch(project, now) else {
            return false;
        };
        if used {
            project.hooks.push(hook);
        } else {
            project.hooks.retain(|h| *h != hook);
        }
        true
    }

    /// The hooks from the smallest, then by brand and kind.
    pub fn sorted_hooks(&self) -> Vec<&Hook> {
        let mut hooks: Vec<_> = self.hooks.iter().collect();
        hooks.sort_by_cached_key(|h| (h.size, h.brand.to_lowercase(), h.kind.to_lowercase(), h.id));
        hooks
    }

    /// Projects the filter allows, grouped by status (`Status::group`) and sorted within a group;
    /// ties go to the most recently used.
    pub fn sorted(&self, filter: StatusFilter, sort: ProjectSort) -> Vec<&Project> {
        let mut projects: Vec<_> = self
            .projects
            .iter()
            .filter(|p| filter.allows(p.status))
            .collect();
        projects.sort_by(|a, b| {
            let by = match sort {
                ProjectSort::Recent => Ordering::Equal,
                ProjectSort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                ProjectSort::Newest => b.created.cmp(&a.created),
                ProjectSort::Progress => progress_key(b).cmp(&progress_key(a)),
                ProjectSort::Custom => a.position.cmp(&b.position),
            };
            (a.status.group().cmp(&b.status.group()))
                .then(by)
                .then(b.updated.cmp(&a.updated))
                .then(b.id.cmp(&a.id))
        });
        projects
    }

    /// Moves project `id` to the place of `target` in the custom order, starting from the order of
    /// `from` (the current sort). Both must be in the same status group.
    pub fn move_project(&mut self, id: u64, target: u64, from: ProjectSort) -> bool {
        let mut order: Vec<u64> = self
            .sorted(StatusFilter::All, from)
            .iter()
            .map(|p| p.id)
            .collect();
        let (Some(a), Some(b)) = (self.get(id), self.get(target)) else {
            return false;
        };
        if id == target || a.status.group() != b.status.group() {
            return false;
        }
        let Some(index) = order.iter().position(|&p| p == id) else {
            return false;
        };
        let Some(to) = order.iter().position(|&p| p == target) else {
            return false;
        };
        order.remove(index);
        order.insert(to, id);
        for project in &mut self.projects {
            if let Some(position) = order.iter().position(|&p| p == project.id) {
                project.position = position as i64;
            }
        }
        true
    }
}

/// Progress in per mille, or `None` (sorted last) without any row goal.
fn progress_key(project: &Project) -> Option<u64> {
    let (done, total) = project.progress();
    (total > 0).then(|| u64::from(done) * 1000 / u64::from(total))
}

fn has_color(spec: &YarnSpec) -> bool {
    [spec.color, spec.color_code]
        .iter()
        .any(|s| !s.trim().is_empty())
}

/// Sorts colors by number (numerically where it is one), then by name; colors without a number last.
fn color_key(yarn: &Yarn) -> (bool, u64, String, String) {
    (
        yarn.color_code.is_empty(),
        yarn.color_code.parse().unwrap_or(u64::MAX),
        yarn.color_code.to_lowercase(),
        yarn.color.to_lowercase(),
    )
}

/// Case-insensitive search in some texts.
fn contains(texts: &[&String], query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty() || texts.iter().any(|s| s.to_lowercase().contains(&query))
}

/// Equal names, ignoring case and extra spaces.
pub fn same_name(a: &str, b: &str) -> bool {
    clean_name(a, usize::MAX).to_lowercase() == clean_name(b, usize::MAX).to_lowercase()
}

/// Without extra spaces, and at most `max` characters.
fn clean_name(name: &str, max: usize) -> String {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    clip(&name, max).trim_end().to_string()
}

/// Keeps line breaks, but drops whitespace at the start and end; at most `NOTES_LEN` characters.
fn clean_notes(notes: &str) -> String {
    clip(notes.trim(), NOTES_LEN).trim_end().to_string()
}

/// The first `max` characters.
fn clip(text: &str, max: usize) -> &str {
    text.char_indices()
        .nth(max)
        .map_or(text, |(i, _)| &text[..i])
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    System,
    De,
    En,
}

impl Language {
    /// Bundled translation to select; "en" is the untranslated source language.
    pub fn translation(self, system_locale: Option<&str>) -> &'static str {
        match self {
            Language::De => "de",
            Language::En => "en",
            Language::System => match system_locale {
                Some(locale) if locale.to_ascii_lowercase().starts_with("de") => "de",
                _ => "en",
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// Color of the reading line in the PDF view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineColor {
    /// Stands out from black text, white paper and most photos.
    #[default]
    Magenta,
    Red,
    Orange,
    Blue,
    Green,
}

/// How yarn amounts are counted and shown (Settings → Yarn).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum YarnUnit {
    #[default]
    Skeins,
    /// Grams, for yarns with a known weight per skein; the others stay in skeins.
    Grams,
}

/// How weights and lengths of yarn are shown and typed (Settings → Yarn); the data stays metric.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Measure {
    /// Grams and meters.
    Metric,
    /// Ounces and yards.
    Imperial,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub version: u32,
    #[serde(default)]
    pub language: Language,
    #[serde(default)]
    pub appearance: Appearance,
    #[serde(default = "default_true")]
    pub keep_screen_on: bool,
    #[serde(default)]
    pub line_color: LineColor,
    /// Volume up and down count rows while a counter is shown (Android).
    #[serde(default)]
    pub volume_keys: bool,
    /// A short vibration when a tab of the navigation bar or a counter button is tapped (Android).
    #[serde(default = "default_true")]
    pub haptics: bool,
    #[serde(default)]
    pub yarn_unit: YarnUnit,
    /// Chosen in the settings; until then it follows the system locale (`platform::uses_us_units`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measure: Option<Measure>,
    #[serde(default)]
    pub project_filter: StatusFilter,
    #[serde(default)]
    pub project_sort: ProjectSort,
    #[serde(default)]
    pub pattern_sort: PatternSort,
}

fn default_true() -> bool {
    true
}

impl Settings {
    /// Brings settings from older versions up to `SETTINGS_VERSION`, like `Library::migrate`: one step per
    /// version (`if self.version < N`), never removed.
    pub fn migrate(&mut self) {
        self.version = SETTINGS_VERSION;
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            language: Language::default(),
            appearance: Appearance::default(),
            keep_screen_on: true,
            line_color: LineColor::default(),
            volume_keys: false,
            haptics: true,
            yarn_unit: YarnUnit::Skeins,
            measure: None,
            project_filter: StatusFilter::default(),
            project_sort: ProjectSort::default(),
            pattern_sort: PatternSort::default(),
        }
    }
}

/// The distinct non-empty names, ignoring case, sorted, each in the spelling used most.
fn common_spellings<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen: BTreeMap<String, BTreeMap<&str, usize>> = BTreeMap::new();
    for name in names.filter(|n| !n.is_empty()) {
        *seen
            .entry(name.to_lowercase())
            .or_default()
            .entry(name)
            .or_default() += 1;
    }
    seen.into_values()
        .filter_map(|spellings| {
            let (name, _) = spellings
                .into_iter()
                .rev()
                .max_by_key(|(_, count)| *count)?;
            Some(name.to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_assigns_unique_ids_and_cleans_name() {
        let mut lib = Library::default();
        let a = lib.create("  Mütze   blau ", 10);
        let b = lib.create("Schal", 11);
        assert_ne!(a, b);
        assert_eq!(lib.get(a).unwrap().name, "Mütze blau");
        assert_eq!(lib.get(b).unwrap().parts, []);
    }

    #[test]
    fn ids_are_not_reused_after_remove() {
        let mut lib = Library::default();
        let a = lib.create("A", 0);
        lib.remove(a);
        assert_ne!(lib.create("B", 0), a);
    }

    #[test]
    fn parts_count_separately() {
        let mut lib = Library::default();
        let id = lib.create("Hase", 1);
        let head = lib
            .add_part(id, &PartSpec::new("Kopf", Some(22)), 2)
            .unwrap();
        let legs = lib
            .add_part(id, &PartSpec::new("Beine", Some(0)), 3)
            .unwrap();
        assert_eq!(lib.get(id).unwrap().active_part, Some(legs));
        assert_eq!(lib.get(id).unwrap().part(legs).unwrap().row_goal, None);

        assert_eq!(lib.decrement(id, head, 4), Some(0));
        assert_eq!(lib.increment(id, head, 5), Some(1));
        assert_eq!(lib.increment(id, head, 6), Some(2));
        assert_eq!(lib.increment(id, legs, 7), Some(1));
        let project = lib.get(id).unwrap();
        assert_eq!(project.part(head).unwrap().row, 2);
        assert_eq!((project.active_part, project.updated), (Some(legs), 7));

        assert_eq!(lib.reset(id, head, 8), Some(0));
        assert_eq!(lib.increment(id, 999, 9), None);
        assert_eq!(lib.get(id).unwrap().active_part, Some(head));
        assert!(lib.remove_part(id, legs, 10).is_some());
        assert_eq!(lib.get(id).unwrap().active_part, Some(head));
        assert!(lib.remove_part(id, head, 11).is_some());
        assert_eq!(lib.get(id).unwrap().active_part, None);
    }

    #[test]
    fn status_and_notes_are_kept_and_default_for_old_data() {
        let old = r#"{"version":2,"next_id":2,"projects":[
            {"id":1,"name":"Schal","created":0,"updated":0}]}"#;
        let mut lib: Library = serde_json::from_str(old).unwrap();
        let project = lib.get(1).unwrap();
        assert_eq!(
            (project.status, project.notes.as_str()),
            (Status::Active, "")
        );

        assert!(lib.set_status(1, Status::Finished, 3));
        assert!(lib.set_notes(1, "  Nadel 4\nWolle: Merino \n", 4));
        let json = serde_json::to_string(&lib).unwrap();
        let lib: Library = serde_json::from_str(&json).unwrap();
        let project = lib.get(1).unwrap();
        assert_eq!(project.status, Status::Finished);
        assert_eq!(project.notes, "Nadel 4\nWolle: Merino");
    }

    #[test]
    fn photos_are_added_removed_and_optional_on_disk() {
        let old = r#"{"version":3,"next_id":2,"projects":[
            {"id":1,"name":"Schal","created":0,"updated":0}]}"#;
        let mut lib: Library = serde_json::from_str(old).unwrap();
        assert_eq!(lib.get(1).unwrap().photos, []);
        assert!(!serde_json::to_string(&lib).unwrap().contains("photos"));

        assert!(lib.add_photo(1, "1-a.jpg".into(), 5));
        assert!(lib.add_photo(1, "1-b.jpg".into(), 6));
        assert!(!lib.add_photo(9, "9-a.jpg".into(), 6));
        let json = serde_json::to_string(&lib).unwrap();
        let mut lib: Library = serde_json::from_str(&json).unwrap();
        let project = lib.get(1).unwrap();
        assert_eq!(project.updated, 6);
        assert_eq!(
            project.photos,
            [
                Photo {
                    file: "1-a.jpg".into(),
                    added: 5
                },
                Photo {
                    file: "1-b.jpg".into(),
                    added: 6
                },
            ]
        );

        assert_eq!(lib.remove_photo(1, "1-a.jpg", 7).unwrap().added, 5);
        assert!(lib.remove_photo(1, "1-a.jpg", 8).is_none());
        assert_eq!(lib.get(1).unwrap().photos.len(), 1);
        lib.migrate();
        assert_eq!(lib.get(1).unwrap().photos.len(), 1);
    }

    #[test]
    fn migrates_project_rows_into_a_part() {
        let v1 = r#"{"version":1,"next_id":3,"projects":[
            {"id":1,"name":"Decke","row":7,"row_goal":40,"created":0,"updated":0},
            {"id":2,"name":"Neu","row":0,"created":0,"updated":0}]}"#;
        let mut lib: Library = serde_json::from_str(v1).unwrap();
        lib.migrate();
        assert_eq!(lib.version, LIBRARY_VERSION);
        let part = lib.get(1).unwrap().active().unwrap().clone();
        assert_eq!(
            (part.name.as_str(), part.row, part.row_goal),
            ("Decke", 7, Some(40))
        );
        assert_eq!(part.id, 3);
        assert_eq!(lib.get(2).unwrap().parts, []);
        // Saved data has no legacy fields left, so loading it again doesn't add a second part.
        let mut again: Library =
            serde_json::from_str(&serde_json::to_string(&lib).unwrap()).unwrap();
        again.migrate();
        assert_eq!(again, lib);
    }

    #[test]
    fn version_3_projects_get_a_pattern_of_their_own() {
        let v3 = r#"{"version":3,"next_id":4,"projects":[
            {"id":1,"name":"Hase","parts":[{"id":2,"name":"Kopf","row":5,"row_goal":20},
                {"id":3,"name":"Bein","row":2,"row_goal":8,"quantity":4,"pieces_done":1}],
             "active_part":3,"pdf":{"file":"1-a.pdf","title":"Hase.pdf","page":2,"lines":{"2":0.5}},
             "created":10,"updated":20}]}"#;
        let mut lib: Library = serde_json::from_str(v3).unwrap();
        lib.migrate();
        let project = lib.get(1).unwrap();
        let pattern = lib.pattern(project.pattern).unwrap();
        assert_eq!(pattern.id, 4);
        assert_eq!((pattern.name.as_str(), pattern.created), ("Hase", 10));
        let parts: Vec<_> = pattern
            .parts
            .iter()
            .map(|p| (p.id, p.name.as_str(), p.row_goal, p.quantity))
            .collect();
        assert_eq!(parts, [(2, "Kopf", Some(20), 1), (3, "Bein", Some(8), 4)]);
        assert_eq!(
            pattern.pdf,
            Some(PatternPdf {
                file: "1-a.pdf".into(),
                title: "Hase.pdf".into()
            })
        );
        // The project keeps its rows and its place in the PDF.
        assert_eq!(project.active().unwrap().name, "Bein");
        assert_eq!((project.parts[1].row, project.parts[1].pieces_done), (2, 1));
        let pdf = project.pdf.as_ref().unwrap();
        assert_eq!(
            (pdf.file.as_str(), pdf.page, pdf.line(2)),
            ("1-a.pdf", 2, Some(0.5))
        );

        // The project no longer saves what its pattern has, and loading it again adds nothing.
        let json = serde_json::to_string(&lib).unwrap();
        assert!(!json.contains(r#""name":"Kopf","row""#) && json.matches("1-a.pdf").count() == 1);
        let mut again: Library = serde_json::from_str(&json).unwrap();
        again.migrate();
        assert_eq!(again, lib);
    }

    #[test]
    fn projects_share_their_pattern() {
        let mut lib = Library::default();
        let first = lib.create("Hase", 1);
        let head = lib
            .add_part(first, &PartSpec::new("Kopf", Some(20)), 2)
            .unwrap();
        let legs = lib
            .add_part(first, &PartSpec::new("Bein", None), 3)
            .unwrap();
        lib.increment(first, head, 4);
        let pattern = lib.get(first).unwrap().pattern;
        let pdf = PatternPdf {
            file: "a.pdf".into(),
            title: "Hase.pdf".into(),
        };
        lib.set_pattern_pdf(pattern, Some(pdf), 5);
        lib.get_mut(first)
            .unwrap()
            .pdf
            .as_mut()
            .unwrap()
            .set_view(3, 2.0, 0.0, 0.5);
        lib.rename(first, "Hase für Mia", 6);
        let folder = lib.create_folder("Geschenke");
        lib.move_to_folder(first, Some(folder));

        // Made again: the same parts and PDF, fresh counters and place in the PDF, in the same folder.
        let second = lib.make_again(first, 7).unwrap();
        let project = lib.get(second).unwrap();
        assert_eq!(project.name, "Hase");
        assert_eq!(
            (project.pattern, project.status),
            (pattern, Status::Planned)
        );
        assert_eq!(project.folder, Some(folder));
        assert_eq!(project.active_part, Some(head));
        assert!(project.parts.iter().all(|p| p.row == 0));
        assert_eq!(project.pdf.as_ref().unwrap().page, 0);
        assert_eq!(project.pdf.as_ref().unwrap().file, "a.pdf");
        assert_eq!(lib.projects_of(pattern).len(), 2);

        // A change to the pattern reaches both; the rows stay each project's own.
        lib.edit_part(second, head, &PartSpec::new("Kopf", Some(4)), 8);
        assert_eq!(
            lib.get(first).unwrap().part(head).unwrap().row_goal,
            Some(4)
        );
        assert_eq!(lib.get(first).unwrap().part(head).unwrap().row, 1);
        let ears = lib
            .add_part(second, &PartSpec::new("Ohr", None), 9)
            .unwrap();
        assert!(lib.get(first).unwrap().part(ears).is_some());
        assert_eq!(lib.get(first).unwrap().active_part, Some(head));
        assert_eq!(lib.get(second).unwrap().active_part, Some(ears));
        lib.remove_part(second, head, 10);
        assert!(lib.get(second).unwrap().part(head).is_none());
        assert!(lib.get(first).unwrap().part(legs).is_some());
        assert_eq!(lib.get(first).unwrap().active_part, None);
        let pdf = PatternPdf {
            file: "b.pdf".into(),
            title: "Neu.pdf".into(),
        };
        let old = lib.set_pattern_pdf(pattern, Some(pdf), 11).unwrap();
        assert_eq!(old.file, "a.pdf");
        let view = lib.get(first).unwrap().pdf.clone().unwrap();
        assert_eq!((view.file.as_str(), view.page), ("b.pdf", 0));

        // The pattern stays when its projects go, and only then can be removed.
        assert!(lib.remove_pattern(pattern).is_none());
        lib.remove(first);
        lib.remove(second);
        assert!(lib.pattern(pattern).is_some());
        let projects = lib.start_project(pattern, 12).unwrap();
        assert_eq!(lib.get(projects).unwrap().parts.len(), 2);
        lib.remove(projects);
        assert_eq!(lib.remove_pattern(pattern).unwrap().id, pattern);
    }

    #[test]
    fn patterns_are_searched_and_sorted() {
        let mut lib = Library::default();
        let bunny = lib.create_pattern("Hase", 1);
        lib.add_pattern_part(bunny, &PartSpec::new("Ohr", None), 1);
        let blanket = lib.create_pattern("Decke", 2);
        let hat = lib.create_pattern("Mütze", 3);
        let names = |lib: &Library, query: &str, sort| -> Vec<u64> {
            lib.sorted_patterns(query, sort)
                .iter()
                .map(|p| p.id)
                .collect()
        };
        assert_eq!(names(&lib, "", PatternSort::Name), [blanket, bunny, hat]);
        assert_eq!(names(&lib, "", PatternSort::Newest), [hat, blanket, bunny]);
        assert_eq!(names(&lib, "ohr", PatternSort::Name), [bunny]);
        // A project made from a pattern makes it recent.
        let project = lib.start_project(bunny, 4).unwrap();
        lib.touch(project, 9);
        assert_eq!(names(&lib, "", PatternSort::Recent), [bunny, hat, blanket]);
    }

    #[test]
    fn recent_orders_by_last_use() {
        let mut lib = Library::default();
        let a = lib.create("A", 1);
        let b = lib.create("B", 2);
        assert_eq!(lib.sorted(StatusFilter::All, ProjectSort::Recent)[0].id, b);
        lib.rename(a, "A2", 3);
        assert_eq!(lib.sorted(StatusFilter::All, ProjectSort::Recent)[0].id, a);
    }

    #[test]
    fn new_projects_are_planned_and_old_ones_without_status_in_progress() {
        let mut lib = Library::default();
        let id = lib.create("Hat", 1);
        assert_eq!(lib.get(id).unwrap().status, Status::Planned);
        let old: Project =
            serde_json::from_str(r#"{"id":1,"name":"Old","created":1,"updated":1}"#).unwrap();
        assert_eq!(old.status, Status::Active);
    }

    #[test]
    fn recent_groups_and_filters_by_status() {
        let mut lib = Library::default();
        let done = lib.create("Done", 1);
        let planned = lib.create("Planned", 2);
        let active = lib.create("Active", 3);
        let paused = lib.create("Paused", 4);
        let newest = lib.create("Newest", 5);
        lib.set_status(done, Status::Finished, 10);
        lib.set_status(planned, Status::Planned, 6);
        lib.set_status(paused, Status::Paused, 7);
        lib.set_status(active, Status::Active, 8);
        lib.set_status(newest, Status::Active, 9);
        let ids = |filter| -> Vec<u64> {
            lib.sorted(filter, ProjectSort::Recent)
                .iter()
                .map(|p| p.id)
                .collect()
        };
        assert_eq!(
            ids(StatusFilter::All),
            [newest, active, paused, planned, done]
        );
        assert_eq!(ids(StatusFilter::Active), [newest, active]);
        assert_eq!(ids(StatusFilter::Planned), [planned]);
        assert_eq!(ids(StatusFilter::Paused), [paused]);
        assert_eq!(ids(StatusFilter::Finished), [done]);
    }

    #[test]
    fn sorted_orders_within_status_groups() {
        let mut lib = Library::default();
        let bunny = lib.create("bunny", 1);
        let hat = lib.create("Hat", 2);
        let scarf = lib.create("Scarf", 3);
        let blanket = lib.create("Blanket", 4);
        lib.add_part(bunny, &PartSpec::new("Head", Some(10)), 5);
        lib.add_part(hat, &PartSpec::new("Hat", Some(10)), 6);
        lib.add_part(scarf, &PartSpec::new("Scarf", None), 7);
        let head = lib.get(bunny).unwrap().parts[0].id;
        let crown = lib.get(hat).unwrap().parts[0].id;
        for _ in 0..3 {
            lib.increment(bunny, head, 8);
        }
        lib.increment(hat, crown, 9);
        lib.set_status(blanket, Status::Finished, 10);
        let ids = |sort| -> Vec<u64> {
            lib.sorted(StatusFilter::All, sort)
                .iter()
                .map(|p| p.id)
                .collect()
        };
        assert_eq!(ids(ProjectSort::Recent), [hat, bunny, scarf, blanket]);
        assert_eq!(ids(ProjectSort::Name), [bunny, hat, scarf, blanket]);
        assert_eq!(ids(ProjectSort::Newest), [scarf, hat, bunny, blanket]);
        assert_eq!(ids(ProjectSort::Progress), [bunny, hat, scarf, blanket]);
        assert_eq!(ids(ProjectSort::Custom), [scarf, hat, bunny, blanket]);
    }

    #[test]
    fn move_project_arranges_the_custom_order() {
        let mut lib = Library::default();
        let a = lib.create("A", 1);
        let b = lib.create("B", 2);
        let c = lib.create("C", 3);
        let done = lib.create("Done", 4);
        lib.set_status(done, Status::Finished, 5);
        let ids = |lib: &Library| -> Vec<u64> {
            lib.sorted(StatusFilter::All, ProjectSort::Custom)
                .iter()
                .map(|p| p.id)
                .collect()
        };
        // Starts from the name order and moves A down past C.
        assert!(lib.move_project(a, c, ProjectSort::Name));
        assert_eq!(ids(&lib), [b, c, a, done]);
        assert!(lib.move_project(a, b, ProjectSort::Custom));
        assert_eq!(ids(&lib), [a, b, c, done]);
        // Not across status groups.
        assert!(!lib.move_project(c, done, ProjectSort::Custom));
        assert_eq!(ids(&lib), [a, b, c, done]);
        // New projects go to the top.
        let d = lib.create("D", 6);
        assert_eq!(ids(&lib), [d, a, b, c, done]);
    }

    #[test]
    fn folders_hold_projects() {
        let mut lib = Library::default();
        let hat = lib.create("Hat", 1);
        let scarf = lib.create("Scarf", 2);
        let toys = lib.create_folder("  Toys  ");
        let gifts = lib.create_folder("gifts");
        assert_eq!(lib.folder(toys).unwrap().name, "Toys");
        let names: Vec<_> = lib.sorted_folders().iter().map(|f| f.id).collect();
        assert_eq!(names, [gifts, toys]);

        assert!(lib.move_to_folder(hat, Some(toys)));
        assert!(lib.move_to_folder(scarf, Some(toys)));
        assert!(!lib.move_to_folder(scarf, Some(999)), "no such folder");
        assert_eq!(lib.folder_size(toys), 2);
        assert!(lib.move_to_folder(scarf, None));
        assert_eq!(lib.folder_size(toys), 1);

        assert!(lib.rename_folder(toys, "Amigurumi"));
        assert_eq!(lib.folder(toys).unwrap().name, "Amigurumi");
        // Removing a folder keeps its projects.
        assert!(lib.remove_folder(toys).is_some());
        assert_eq!(lib.get(hat).unwrap().folder, None);
        assert_eq!(lib.projects.len(), 2);
        assert_ne!(lib.create_folder("New"), toys, "ids are not reused");
    }

    #[test]
    fn folders_are_kept_and_optional_on_disk() {
        let mut lib = Library::default();
        let hat = lib.create("Hat", 1);
        let json = serde_json::to_string(&lib).unwrap();
        assert!(!json.contains("folder"), "{json}");

        let toys = lib.create_folder("Toys");
        lib.move_to_folder(hat, Some(toys));
        let json = serde_json::to_string(&lib).unwrap();
        let mut again: Library = serde_json::from_str(&json).unwrap();
        again.migrate();
        assert_eq!(again, lib);
    }

    /// A yarn line for tests.
    fn add_line(lib: &mut Library, brand: &str, name: &str, weight: Option<u32>) -> u64 {
        let spec = YarnLineSpec {
            brand,
            name,
            weight,
            ..YarnLineSpec::default()
        };
        lib.add_yarn_line(&spec, 1)
    }

    /// A color for tests.
    fn add_color(lib: &mut Library, line: u64, color: &str, amount: u32) -> u64 {
        let spec = YarnSpec {
            color,
            amount,
            ..YarnSpec::default()
        };
        lib.add_yarn(line, &spec, 1).unwrap()
    }

    #[test]
    fn the_stash_holds_yarn_lines_with_colors() {
        let mut lib = Library::default();
        let hat = lib.create("Hat", 1);
        let spec = YarnLineSpec {
            brand: " Schachenmayr ",
            name: "Catania",
            fiber: "100% cotton",
            weight: Some(50),
            length: Some(125),
            // In any order.
            hooks: (Some(400), Some(250)),
            notes: " Soft\n",
        };
        let catania = lib.add_yarn_line(&spec, 5);
        assert_ne!(catania, hat, "ids are shared with projects");
        let line = lib.yarn_line(catania).unwrap();
        assert_eq!(line.title(), "Schachenmayr Catania");
        assert_eq!(
            (line.hooks, line.notes.as_str()),
            (Some((250, 400)), "Soft")
        );
        // One size, and sizes that aren't hook sizes.
        for (hooks, expected) in [
            ((None, Some(350)), Some((350, 350))),
            ((Some(0), Some(350)), Some((350, 350))),
            ((Some(0), None), None),
        ] {
            assert!(lib.edit_yarn_line(catania, &YarnLineSpec { hooks, ..spec }));
            assert_eq!(lib.yarn_line(catania).unwrap().hooks, expected);
        }
        // The same brand and name find the line.
        let again = YarnLineSpec {
            brand: "schachenmayr",
            name: " CATANIA",
            ..YarnLineSpec::default()
        };
        assert_eq!(lib.add_yarn_line(&again, 6), catania);

        let spec = YarnSpec {
            color: "Rosa  ",
            color_code: "0222",
            // In grams, since the line's weight is known.
            amount: 170,
            ..YarnSpec::default()
        };
        let rosa = lib.add_yarn(catania, &spec, 5).unwrap();
        let yarn = lib.yarn(rosa).unwrap();
        assert_eq!(yarn.label(), "Rosa 0222");
        assert_eq!(
            (yarn.quantity, yarn.opened, yarn.grams()),
            (3, 20, Some(170))
        );

        // A name or a number is needed, and a line.
        assert_eq!(lib.add_yarn(catania, &YarnSpec::default(), 7), None);
        assert_eq!(lib.add_yarn(99, &spec, 7), None);
        assert!(!lib.edit_yarn(rosa, &YarnSpec::default()));
        assert!(lib.set_yarn_units(rosa, 100));
        assert_eq!(lib.yarn(rosa).unwrap().units(), 100);

        // Leftovers: one line without brand and name, first in the list.
        let other = add_line(&mut lib, "", "", Some(0));
        assert_eq!(
            lib.yarn_line(other).unwrap().weight,
            None,
            "0 g means unknown"
        );
        assert_eq!(add_line(&mut lib, " ", "", None), other);
        let green = add_color(&mut lib, other, "Green", 10);
        let lines: Vec<_> = lib.sorted_yarn_lines().iter().map(|l| l.id).collect();
        assert_eq!(lines, [other, catania]);
        let sorted: Vec<_> = lib.sorted_yarns().iter().map(|y| y.id).collect();
        assert_eq!(sorted, [green, rosa]);

        // Deleting a line deletes its colors, also in projects.
        lib.set_project_yarn(hat, rosa, 50, 8);
        assert!(lib.remove_yarn_line(catania).is_some());
        assert!(lib.yarn(rosa).is_none());
        assert_eq!(lib.get(hat).unwrap().yarns, []);
        assert!(lib.remove_yarn(green).is_some());
        assert!(!lib.edit_yarn(green, &spec));
    }

    #[test]
    fn hooks_have_a_size() {
        let mut lib = Library::default();
        let hat = lib.create("Hat", 1);
        let spec = HookSpec {
            size: Some(350),
            brand: " Clover ",
            kind: "Amour  ergonomic",
        };
        let amour = lib.add_hook(&spec, 5).unwrap();
        assert_ne!(amour, hat, "ids are shared with projects");
        let hook = lib.hook(amour).unwrap();
        assert_eq!(
            (hook.size, hook.title().as_str()),
            (350, "Clover Amour ergonomic")
        );

        // A size is enough, but needed.
        let small = lib
            .add_hook(
                &HookSpec {
                    size: Some(200),
                    ..HookSpec::default()
                },
                6,
            )
            .unwrap();
        assert_eq!(lib.hook(small).unwrap().title(), "");
        for size in [None, Some(0), Some(MAX_HOOK_SIZE + 1)] {
            let spec = HookSpec { size, ..spec };
            assert_eq!(lib.add_hook(&spec, 7), None, "{size:?}");
            assert!(!lib.edit_hook(small, &spec), "{size:?}");
        }

        let big = lib
            .add_hook(
                &HookSpec {
                    size: Some(350),
                    brand: "Addi",
                    ..HookSpec::default()
                },
                8,
            )
            .unwrap();
        let sorted: Vec<_> = lib.sorted_hooks().iter().map(|h| h.id).collect();
        assert_eq!(sorted, [small, big, amour], "by size, then brand");

        assert!(lib.edit_hook(
            amour,
            &HookSpec {
                size: Some(400),
                ..spec
            }
        ));
        assert_eq!(lib.hook(amour).unwrap().size, 400);
        assert!(lib.remove_hook(amour).is_some());
        assert!(lib.hook(amour).is_none());
        assert!(!lib.edit_hook(amour, &spec));
    }

    #[test]
    fn hooks_are_kept_and_optional_on_disk() {
        let mut lib = Library::default();
        lib.create("Hat", 1);
        let json = serde_json::to_string(&lib).unwrap();
        assert!(!json.contains("hooks"), "{json}");

        lib.add_hook(
            &HookSpec {
                size: Some(450),
                ..HookSpec::default()
            },
            2,
        );
        let json = serde_json::to_string(&lib).unwrap();
        assert!(!json.contains("brand"), "empty fields are left out: {json}");
        let mut again: Library = serde_json::from_str(&json).unwrap();
        again.migrate();
        assert_eq!(again, lib);
    }

    #[test]
    fn us_hook_sizes() {
        let us = |size| us_hook_size(size).map(|s| (s.name, s.steel));
        assert_eq!(us(350), Some(("E-4", false)));
        assert_eq!(us(650), Some(("K-10½", false)));
        assert_eq!(us(150), Some(("8", true)));
        assert_eq!(us(300), None, "3 mm has no US size");
        assert!(
            US_HOOK_SIZES.windows(2).all(|w| w[0].0 < w[1].0),
            "sorted, no duplicates"
        );
    }

    #[test]
    fn projects_plan_yarn_and_use_it_when_finished() {
        let mut lib = Library::default();
        let hat = lib.create("Hat", 1);
        let scarf = lib.create("Scarf", 1);
        // No weight: counted in tenths of a skein.
        let line = add_line(&mut lib, "", "Catania", None);
        let catania = add_color(&mut lib, line, "Rosa", 30);
        let stash = |lib: &Library| {
            let yarn = lib.yarn(catania).unwrap();
            (yarn.units(), lib.planned(yarn), lib.free(yarn))
        };
        let used = |lib: &mut Library, project, units| {
            lib.set_project_yarn(project, catania, units, 5)
                .map(|u| (u.skeins, u.opened))
        };

        // Planned yarn stays in the stash.
        assert_eq!(used(&mut lib, hat, 15), Some((1, 5)), "1.5 skeins");
        assert_eq!(stash(&lib), (30, 15, 15));
        assert_eq!(lib.get(hat).unwrap().updated, 5);
        // No more than is free.
        assert_eq!(used(&mut lib, scarf, 40), Some((1, 5)));
        assert_eq!(stash(&lib), (30, 30, 0));
        assert_eq!(used(&mut lib, hat, 30), Some((1, 5)), "none free");
        let users: Vec<_> = lib
            .projects_with_yarn(catania)
            .iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(users, [hat, scarf]);

        // Giving some back, and 0 takes the yarn off the project.
        assert_eq!(used(&mut lib, hat, 5), Some((0, 5)));
        assert_eq!(stash(&lib), (30, 20, 10));
        assert_eq!(used(&mut lib, scarf, 0), Some((0, 0)));
        assert_eq!(stash(&lib), (30, 5, 25));
        assert_eq!(lib.get(scarf).unwrap().yarns, []);
        assert_eq!(used(&mut lib, 99, 1), None);
        assert_eq!(lib.set_project_yarn(hat, 99, 1, 6), None);

        // Finishing the hat uses its yarn up; paused is still unfinished.
        assert!(lib.set_status(hat, Status::Paused, 6));
        assert_eq!(stash(&lib), (30, 5, 25));
        assert!(lib.set_status(hat, Status::Finished, 7));
        assert_eq!(stash(&lib), (25, 0, 25));
        assert!(lib.set_status(hat, Status::Finished, 7));
        assert_eq!(stash(&lib), (25, 0, 25), "only once");
        // A finished project changes the stash with what it used.
        assert_eq!(used(&mut lib, hat, 10), Some((1, 0)));
        assert_eq!(stash(&lib), (20, 0, 20));
        assert_eq!(
            used(&mut lib, hat, 40),
            Some((3, 0)),
            "no more than is left"
        );
        assert_eq!(stash(&lib), (0, 0, 0));
        assert_eq!(used(&mut lib, hat, 20), Some((2, 0)));
        assert_eq!(stash(&lib), (10, 0, 10));
        // Opening it again puts the yarn back, planned.
        assert!(lib.set_status(hat, Status::Active, 8));
        assert_eq!(stash(&lib), (30, 20, 10));

        // Deleting an unfinished project frees its yarn, a finished one keeps the stash as it is.
        lib.set_project_yarn(scarf, catania, 10, 9);
        lib.remove(scarf);
        assert_eq!(stash(&lib), (30, 20, 10));
        lib.set_status(hat, Status::Finished, 9);
        lib.remove(hat);
        assert_eq!(stash(&lib), (10, 0, 10));

        // Taking yarn out by hand can leave less than is planned.
        let shawl = lib.create("Shawl", 10);
        lib.set_project_yarn(shawl, catania, 10, 10);
        lib.set_yarn_units(catania, 5);
        assert_eq!(stash(&lib), (5, 10, 0));

        // Deleting the yarn takes it off the projects.
        lib.remove_yarn(catania);
        assert_eq!(lib.get(shawl).unwrap().yarns, []);
    }

    #[test]
    fn migrate_puts_planned_yarn_back_into_the_stash() {
        // Version 2 took the yarn out of the stash when a project got it.
        let json = r#"{"version":2,"next_id":5,"projects":[
            {"id":1,"name":"Hat","created":1,"updated":1,"yarns":[{"yarn":4,"skeins":1}]},
            {"id":2,"name":"Scarf","status":"finished","created":1,"updated":1,"yarns":[{"yarn":4,"skeins":2}]}],
            "yarn_lines":[{"id":3,"name":"Catania"}],
            "yarns":[{"id":4,"line":3,"color":"Rosa","quantity":1,"opened":5}]}"#;
        let mut lib: Library = serde_json::from_str(json).unwrap();
        lib.migrate();
        let yarn = lib.yarn(4).unwrap();
        assert_eq!(
            (yarn.quantity, yarn.opened),
            (2, 5),
            "the hat's skein is back"
        );
        assert_eq!(lib.planned(yarn), 10);
        assert_eq!(lib.version, LIBRARY_VERSION);
        lib.migrate();
        assert_eq!(lib.yarn(4).unwrap().quantity, 2, "only once");
    }

    #[test]
    fn yarn_with_a_weight_is_counted_in_grams() {
        let mut lib = Library::default();
        let hat = lib.create("Hat", 1);
        let line = add_line(&mut lib, "Drops", "Paris", None);
        let paris = add_color(&mut lib, line, "Black", 24);
        let white = add_color(&mut lib, line, "White", 10);
        lib.set_project_yarn(hat, paris, 10, 2);
        let stash = |lib: &Library| {
            let y = lib.yarn(paris).unwrap();
            (y.quantity, y.opened, y.grams())
        };
        assert_eq!(
            stash(&lib),
            (2, 4, None),
            "2.4 skeins, the hat only plans one"
        );

        // The weight of the line becomes known: all its colors and what the hat used turn into
        // grams.
        let spec = YarnLineSpec {
            brand: "Drops",
            name: "Paris",
            weight: Some(50),
            ..YarnLineSpec::default()
        };
        assert!(lib.edit_yarn_line(line, &spec));
        assert_eq!(stash(&lib), (2, 20, Some(120)));
        assert_eq!(lib.yarn(white).unwrap().grams(), Some(50));
        assert_eq!(lib.get(hat).unwrap().yarns[0].units(50), 50);

        let used = lib.set_project_yarn(hat, paris, 83, 3).unwrap();
        assert_eq!((used.skeins, used.opened), (1, 33));
        assert_eq!(
            stash(&lib),
            (2, 20, Some(120)),
            "planned, still in the stash"
        );
        assert_eq!(convert_units(83, 50, 10), 17, "1.66 skeins are 1.7");
        assert!(!lib.edit_yarn_line(99, &spec));
    }

    #[test]
    fn projects_use_hooks() {
        let mut lib = Library::default();
        let hat = lib.create("Hat", 1);
        let hook = lib
            .add_hook(
                &HookSpec {
                    size: Some(350),
                    ..HookSpec::default()
                },
                1,
            )
            .unwrap();
        assert!(lib.set_project_hook(hat, hook, true, 2));
        assert!(!lib.set_project_hook(hat, hook, true, 3), "already there");
        assert_eq!(lib.get(hat).unwrap().hooks, [hook]);
        assert!(!lib.set_project_hook(hat, 99, true, 3));
        assert!(lib.set_project_hook(hat, hook, false, 3));
        assert_eq!(lib.get(hat).unwrap().hooks, Vec::<u64>::new());

        lib.set_project_hook(hat, hook, true, 4);
        lib.remove_hook(hook);
        assert_eq!(lib.get(hat).unwrap().hooks, Vec::<u64>::new());
    }

    #[test]
    fn materials_are_kept_and_links_to_missing_ones_dropped() {
        let mut lib = Library::default();
        let hat = lib.create("Hat", 1);
        let json = serde_json::to_string(&lib).unwrap();
        assert!(!json.contains("hooks"), "{json}");
        let line = add_line(&mut lib, "", "", None);
        let yarn = add_color(&mut lib, line, "Blue", 20);
        let hook = lib
            .add_hook(
                &HookSpec {
                    size: Some(400),
                    ..HookSpec::default()
                },
                1,
            )
            .unwrap();
        lib.set_project_yarn(hat, yarn, 15, 2);
        lib.set_project_hook(hat, hook, true, 2);
        let json = serde_json::to_string(&lib).unwrap();
        let mut again: Library = serde_json::from_str(&json).unwrap();
        again.migrate();
        assert_eq!(again, lib);

        // E.g. edited by hand: links to a yarn or hook that is gone are dropped.
        let mut broken: Library = serde_json::from_str(&json).unwrap();
        broken.yarns.clear();
        broken.yarn_lines.clear();
        broken.hooks.clear();
        broken.migrate();
        let project = broken.get(hat).unwrap();
        assert!(project.yarns.is_empty() && project.hooks.is_empty());
    }

    #[test]
    fn yarns_are_kept_and_optional_on_disk() {
        let mut lib = Library::default();
        lib.create("Hat", 1);
        let json = serde_json::to_string(&lib).unwrap();
        assert!(!json.contains("yarn"), "{json}");

        let catania = add_line(&mut lib, "", "Catania", Some(50));
        add_color(&mut lib, catania, "Rosa", 50);
        let json = serde_json::to_string(&lib).unwrap();
        assert!(
            !json.contains("brand") && !json.contains("color_code"),
            "empty fields are left out: {json}"
        );
        assert!(
            !json.contains("\"weight\":50,\"quantity"),
            "the weight is the line's: {json}"
        );
        let mut again: Library = serde_json::from_str(&json).unwrap();
        again.migrate();
        assert_eq!(again, lib);
        assert_eq!(again.yarns[0].grams(), Some(50));
    }

    #[test]
    fn migrate_drops_missing_folders() {
        let json = r#"{"version":2,"next_id":3,"folders":[{"id":2,"name":"Toys"}],"projects":[
            {"id":1,"name":"Hat","folder":7,"created":0,"updated":0},
            {"id":3,"name":"Bear","folder":2,"created":0,"updated":0}]}"#;
        let mut lib: Library = serde_json::from_str(json).unwrap();
        lib.migrate();
        assert_eq!(lib.get(1).unwrap().folder, None);
        assert_eq!(lib.get(3).unwrap().folder, Some(2));
    }

    #[test]
    fn migrate_makes_yarn_lines() {
        // Development builds kept everything in the yarn.
        let json = r#"{"version":2,"next_id":6,"projects":[
            {"id":5,"name":"Hat","created":0,"updated":0,"yarns":[{"yarn":2,"skeins":1}]}],"yarns":[
            {"id":1,"brand":"Drops","name":"Paris","color":"001","fiber":"Cotton","weight":50,"quantity":2},
            {"id":2,"brand":"drops","name":"paris","color":"Black 112","weight":50,"opened":20},
            {"id":3,"brand":"Drops","name":"Paris","color":"7","color_code":"8"},
            {"id":4,"color":"Green","quantity":1}]}"#;
        let mut lib: Library = serde_json::from_str(json).unwrap();
        lib.migrate();
        let lines: Vec<_> = lib
            .sorted_yarn_lines()
            .iter()
            .map(|l| (l.title(), l.fiber.as_str(), l.weight))
            .collect();
        // Without the same weight, they don't share the units, so they stay apart.
        assert_eq!(
            lines,
            [
                (String::new(), "", None),
                ("Drops Paris".to_string(), "Cotton", Some(50)),
                ("Drops Paris".to_string(), "", None),
            ]
        );
        let colors: Vec<_> = lib
            .sorted_yarns()
            .iter()
            .map(|y| (y.color.as_str(), y.color_code.as_str(), y.units()))
            .collect();
        // A number as the color is the color number.
        assert_eq!(
            colors,
            [
                ("Green", "", 10),
                ("", "001", 100),
                // The hat's skein is back: it is only planned.
                ("Black 112", "", 70),
                ("7", "8", 0)
            ]
        );
        assert_eq!(lib.yarns[0].line, lib.yarns[1].line);
        assert_eq!(lib.get(5).unwrap().yarns[0].units(50), 50);
        assert!(lib.next_id > 6);

        let json = serde_json::to_string(&lib).unwrap();
        let mut again: Library = serde_json::from_str(&json).unwrap();
        again.migrate();
        assert_eq!(again, lib, "only once");
    }

    #[test]
    fn yarns_keep_a_swatch_and_a_color_number() {
        let mut lib = Library::default();
        let line = add_line(&mut lib, "Drops", "Paris", None);
        let spec = YarnSpec {
            color: "Black",
            color_code: " 112 ",
            swatch: Some("black"),
            ..YarnSpec::default()
        };
        let black = lib.add_yarn(line, &spec, 1).unwrap();
        let yarn = lib.yarn(black).unwrap();
        assert_eq!(
            (yarn.color_code.as_str(), yarn.swatch.as_deref()),
            ("112", Some("black"))
        );
        let json = serde_json::to_string(&lib).unwrap();
        let again: Library = serde_json::from_str(&json).unwrap();
        assert_eq!(again, lib);

        // Unknown swatches are dropped; a number alone names a color.
        let spec = YarnSpec {
            color_code: "001",
            swatch: Some("chartreuse"),
            ..YarnSpec::default()
        };
        assert!(lib.edit_yarn(black, &spec));
        assert_eq!(lib.yarn(black).unwrap().swatch, None);
    }

    #[test]
    fn yarns_match_a_search() {
        let line = YarnLine {
            brand: "Drops".into(),
            name: "Paris".into(),
            fiber: "Cotton".into(),
            notes: "Soft".into(),
            ..YarnLine::default()
        };
        for query in ["", " drops ", "PAR", "cott", "soft"] {
            assert!(line.matches(query), "{query}");
        }
        assert!(!line.matches("wool"));
        let yarn = Yarn {
            color: "Black".into(),
            color_code: "112".into(),
            notes: "For skin".into(),
            ..Yarn::default()
        };
        for query in ["", "black", "11", "skin"] {
            assert!(yarn.matches(query), "{query}");
        }
        assert!(!yarn.matches("drops"));
    }

    #[test]
    fn hooks_match_brand_type_and_size() {
        let hook = Hook {
            id: 1,
            size: 350,
            brand: "Clover".into(),
            kind: "Amour".into(),
            created: 0,
        };
        assert!(hook.matches(""));
        assert!(hook.matches("clov"));
        assert!(hook.matches("amour"));
        assert!(hook.matches("3"));
        assert!(hook.matches("3,5"));
        assert!(hook.matches("3.50"));
        assert!(!hook.matches("3,25"));
        assert!(!hook.matches("4"));
        let whole = Hook { size: 1000, ..hook };
        assert!(whole.matches("10,0"));
        assert!(!whole.matches("1,5"));
    }

    #[test]
    fn hook_brands_and_kinds_are_suggested() {
        let mut lib = Library::default();
        for (size, brand, kind) in [
            (300, "Clover", "Amour"),
            (350, "clover", "Amour"),
            (400, "Clover", "Soft Touch"),
            (450, "Prym", "Ergonomics"),
            (500, "", ""),
        ] {
            let spec = HookSpec {
                size: Some(size),
                brand,
                kind,
            };
            lib.add_hook(&spec, 0);
        }
        // Not the yarn brands, and spelled as most hooks spell them.
        add_line(&mut lib, "Drops", "Paris", None);
        assert_eq!(lib.hook_brands(), ["Clover", "Prym"]);
        // The types of that brand, or all for a new one.
        assert_eq!(lib.hook_kinds(" CLOVER"), ["Amour", "Soft Touch"]);
        assert_eq!(
            lib.hook_kinds("Tulip"),
            ["Amour", "Ergonomics", "Soft Touch"]
        );
    }

    #[test]
    fn brands_and_colors_are_sorted() {
        let mut lib = Library::default();
        let paris = add_line(&mut lib, "Drops", "Paris", None);
        add_line(&mut lib, "drops", "Air", None);
        add_line(&mut lib, "drops", "Safran", None);
        add_line(&mut lib, "Schachenmayr", "Catania", None);
        add_line(&mut lib, "", "Wool", None);
        // The spelling most lines use.
        assert_eq!(lib.brands(), ["drops", "Schachenmayr"]);

        for (name, code) in [
            ("Black", "112"),
            ("White", "001"),
            ("Pink", ""),
            ("Red", "A3"),
        ] {
            let spec = YarnSpec {
                color: name,
                color_code: code,
                ..YarnSpec::default()
            };
            lib.add_yarn(paris, &spec, 1);
        }
        let colors: Vec<_> = lib
            .line_colors(paris)
            .iter()
            .map(|y| y.color.as_str())
            .collect();
        assert_eq!(colors, ["White", "Black", "Red", "Pink"], "by number");
    }

    #[test]
    fn progress_sums_parts_with_a_goal() {
        let mut lib = Library::default();
        let id = lib.create("Hase", 1);
        assert_eq!(lib.get(id).unwrap().progress(), (0, 0));
        let head = lib
            .add_part(id, &PartSpec::new("Kopf", Some(20)), 2)
            .unwrap();
        let ears = lib
            .add_part(id, &PartSpec::new("Ohren", Some(10)), 3)
            .unwrap();
        let free = lib.add_part(id, &PartSpec::new("Deko", None), 4).unwrap();
        for _ in 0..5 {
            lib.increment(id, head, 5);
        }
        for _ in 0..12 {
            lib.increment(id, ears, 6);
        }
        lib.increment(id, free, 7);
        assert_eq!(lib.get(id).unwrap().progress(), (15, 30));
    }

    #[test]
    fn rows_are_read_like_in_a_print_dialog() {
        assert_eq!(parse_rows("12"), Some(vec![(12, Some(12))]));
        assert_eq!(
            parse_rows(" 20- ; 3,7 – 12, 3,"),
            Some(vec![(3, Some(3)), (7, Some(12)), (20, None)])
        );
        for wrong in [
            "", " , ", "0", "1000", "12-7", "a", "3-4-5", "-4", "1.5", "4 6",
        ] {
            assert_eq!(parse_rows(wrong), None, "{wrong:?}");
        }
        let many = (1..=51)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",");
        assert_eq!(parse_rows(&many), None, "too many ranges");
    }

    #[test]
    fn reminders_are_due_at_their_rows() {
        let rows = |r: &Reminder| (1..=30).filter(|row| r.due(*row)).collect::<Vec<_>>();
        let once = Reminder::new("12", None, " Insert  eyes ").unwrap();
        assert_eq!(
            (once.rows.as_str(), once.text.as_str()),
            ("12", "Insert eyes")
        );
        assert!(once.single());
        assert_eq!(rows(&once), [12]);
        assert_eq!(
            (once.next(0), once.next(11), once.next(12)),
            (Some(12), Some(12), None)
        );

        let list = Reminder::new("9 ,7-8, 25-", Some(1), "18 sc").unwrap();
        assert_eq!((list.rows.as_str(), list.every), ("7-8, 9, 25-", None));
        assert!(!list.single());
        assert_eq!(rows(&list), [7, 8, 9, 25, 26, 27, 28, 29, 30]);
        assert_eq!((list.next(9), list.next(30)), (Some(25), Some(31)));

        let repeat = Reminder::new("4-", Some(6), "Increase").unwrap();
        assert_eq!(rows(&repeat), [4, 10, 16, 22, 28]);
        assert_eq!(
            (repeat.next(3), repeat.next(4), repeat.next(9)),
            (Some(4), Some(10), Some(10))
        );
        let until = Reminder::new("4-20, 25", Some(6), "Increase").unwrap();
        assert_eq!(rows(&until), [4, 10, 16, 25]);
        assert_eq!(until.next(16), Some(25));
        assert_eq!(until.next(25), None);

        // Within a range, only what isn't due now is announced.
        let part = Part {
            row: 6,
            row_goal: Some(10),
            reminders: vec![
                Reminder::new("6-8", None, "Stripes").unwrap(),
                Reminder::new("7", None, "Eyes").unwrap(),
            ],
            ..Part::new(1, &PartSpec::new("Kopf", None))
        };
        let upcoming = part.upcoming_reminders().unwrap();
        assert_eq!(
            (upcoming.0, upcoming.1[0].text.as_str(), upcoming.1.len()),
            (7, "Eyes", 1)
        );

        assert_eq!(Reminder::new("12", None, " "), None, "no text");
        assert_eq!(
            Reminder::new("12-11", None, "x"),
            None,
            "ends before it starts"
        );
        let long = Reminder::new("5", Some(5000), &"x".repeat(200)).unwrap();
        assert_eq!(long.every, Some(MAX_ROWS));
        assert_eq!(long.text.chars().count(), REMINDER_LEN);
    }

    #[test]
    fn reminders_of_development_builds_are_dropped() {
        let mut lib = Library::default();
        let id = lib.create("Hase", 1);
        let reminders = [Reminder::new("2", None, "Eyes").unwrap()];
        let spec = PartSpec {
            reminders: Some(&reminders),
            ..PartSpec::new("Kopf", None)
        };
        let head = lib.add_part(id, &spec, 2).unwrap();
        let json = serde_json::to_string(&lib)
            .unwrap()
            .replace(r#""rows":"2""#, r#""row":2"#);
        let mut lib: Library = serde_json::from_str(&json).unwrap();
        lib.migrate();
        assert_eq!(lib.get(id).unwrap().part(head).unwrap().reminders, []);
    }

    #[test]
    fn reminders_belong_to_the_pattern_and_count_in_every_piece() {
        let mut lib = Library::default();
        let first = lib.create("Hase", 1);
        let reminders = [
            Reminder::new("4-", Some(2), "Increase").unwrap(),
            Reminder::new("2", None, "Eyes").unwrap(),
        ];
        let spec = PartSpec {
            quantity: 2,
            reminders: Some(&reminders),
            ..PartSpec::new("Ohr", Some(6))
        };
        let ear = lib.add_part(first, &spec, 2).unwrap();
        let second = lib.make_again(first, 3).unwrap();
        let part = |lib: &Library, id| lib.get(id).unwrap().part(ear).unwrap().clone();
        assert_eq!(
            part(&lib, second).reminders[0].text,
            "Eyes",
            "sorted by row"
        );

        let texts = |part: &Part| {
            part.due_reminders()
                .iter()
                .map(|r| r.text.clone())
                .collect::<Vec<_>>()
        };
        let upcoming = |part: &Part| {
            part.upcoming_reminders()
                .map(|(row, rs)| (row, rs.iter().map(|r| r.text.clone()).collect::<Vec<_>>()))
        };
        assert_eq!(
            upcoming(&part(&lib, first)),
            Some((2, vec!["Eyes".to_string()]))
        );
        lib.increment(first, ear, 4);
        lib.increment(first, ear, 4);
        assert_eq!(texts(&part(&lib, first)), ["Eyes"]);
        assert_eq!(
            upcoming(&part(&lib, first)),
            Some((4, vec!["Increase".to_string()]))
        );
        lib.increment(first, ear, 4);
        lib.increment(first, ear, 4);
        assert_eq!(texts(&part(&lib, first)), ["Increase"]);
        assert_eq!(
            upcoming(&part(&lib, first)),
            None,
            "due now, so not announced again"
        );
        lib.increment(first, ear, 4);
        lib.increment(first, ear, 4);
        assert_eq!(upcoming(&part(&lib, first)), None, "not past the goal");
        // The next piece starts over.
        lib.next_piece(first, ear, 5);
        assert_eq!(
            upcoming(&part(&lib, first)),
            Some((2, vec!["Eyes".to_string()]))
        );
        assert!(
            texts(&part(&lib, second)).is_empty(),
            "the other project counts on its own"
        );

        // Editing without reminders keeps them; an empty list removes them, in every project.
        lib.edit_part(first, ear, &PartSpec::new("Ohr", Some(6)), 6);
        assert_eq!(part(&lib, second).reminders.len(), 2);
        let json = serde_json::to_string(&lib).unwrap();
        assert_eq!(
            json.matches("Increase").count(),
            1,
            "saved once, in the pattern"
        );
        let mut loaded: Library = serde_json::from_str(&json).unwrap();
        loaded.migrate();
        assert_eq!(
            part(&loaded, second).reminders,
            part(&lib, second).reminders
        );
        lib.edit_part(
            first,
            ear,
            &PartSpec {
                reminders: Some(&[]),
                ..PartSpec::new("Ohr", Some(6))
            },
            7,
        );
        assert_eq!(part(&lib, second).reminders, []);
    }

    #[test]
    fn parts_made_several_times() {
        let mut lib = Library::default();
        let id = lib.create("Hase", 1);
        let legs = PartSpec {
            quantity: 4,
            ..PartSpec::new("Bein", Some(3))
        };
        let leg = lib.add_part(id, &legs, 2).unwrap();
        let part = |lib: &Library| lib.get(id).unwrap().part(leg).unwrap().clone();
        assert_eq!(lib.get(id).unwrap().progress(), (0, 12));
        assert_eq!(
            lib.next_piece(id, leg, 3),
            None,
            "the goal isn't reached yet"
        );

        for _ in 0..4 {
            lib.increment(id, leg, 4);
        }
        assert_eq!(
            lib.get(id).unwrap().progress(),
            (3, 12),
            "extra rows don't count"
        );
        assert_eq!(lib.next_piece(id, leg, 5), Some(0));
        lib.increment(id, leg, 6);
        assert_eq!((part(&lib).pieces_done, part(&lib).row), (1, 1));
        assert_eq!(lib.get(id).unwrap().progress(), (4, 12));

        lib.decrement(id, leg, 7);
        assert_eq!(
            lib.decrement(id, leg, 8),
            Some(3),
            "back to the last row of leg 1"
        );
        assert_eq!(part(&lib).pieces_done, 0);

        for _ in 0..3 {
            lib.next_piece(id, leg, 9);
            for _ in 0..3 {
                lib.increment(id, leg, 9);
            }
        }
        assert_eq!(lib.get(id).unwrap().progress(), (12, 12));
        assert_eq!(lib.next_piece(id, leg, 10), None, "no fifth leg");

        let fewer = PartSpec {
            quantity: 2,
            ..legs
        };
        lib.edit_part(id, leg, &fewer, 11);
        assert_eq!(part(&lib).pieces_done, 1);
        lib.reset(id, leg, 12);
        assert_eq!((part(&lib).pieces_done, part(&lib).row), (0, 0));
    }

    #[test]
    fn the_counter_stops_at_the_goal() {
        let mut lib = Library::default();
        let id = lib.create("Hase", 1);
        let head = lib
            .add_part(id, &PartSpec::new("Kopf", Some(2)), 2)
            .unwrap();
        assert_eq!(lib.increment(id, head, 3), Some(1));
        assert_eq!(lib.increment(id, head, 4), Some(2));
        assert_eq!(lib.increment(id, head, 5), None, "the goal is reached");
        assert_eq!(lib.get(id).unwrap().updated, 4, "nothing changed");

        // A lower goal moves the row down, a larger one than allowed stops at the limit.
        lib.edit_part(id, head, &PartSpec::new("Kopf", Some(1)), 6);
        assert_eq!(lib.get(id).unwrap().part(head).unwrap().row, 1);
        let spec = PartSpec {
            quantity: 5000,
            ..PartSpec::new("Kopf", Some(5000))
        };
        lib.edit_part(id, head, &spec, 7);
        let part = lib.get(id).unwrap().part(head).unwrap();
        assert_eq!((part.row_goal, part.quantity), (Some(MAX_ROWS), MAX_PIECES));

        // Without a goal at `MAX_ROWS`.
        let ear = lib.add_part(id, &PartSpec::new("Ohr", None), 8).unwrap();
        lib.get_mut(id).unwrap().part_mut(ear).unwrap().row = MAX_ROWS - 1;
        assert_eq!(lib.increment(id, ear, 9), Some(MAX_ROWS));
        assert_eq!(lib.increment(id, ear, 10), None);
    }

    #[test]
    fn forms_keep_to_the_limits() {
        let mut lib = Library::default();
        let long = "a".repeat(100);
        let id = lib.create(&long, 1);
        assert_eq!(lib.get(id).unwrap().name.chars().count(), LONG_NAME);
        lib.set_notes(id, &"ü".repeat(6000), 2);
        assert_eq!(lib.get(id).unwrap().notes.chars().count(), NOTES_LEN);
        let folder = lib.create_folder(&long);
        assert_eq!(lib.folder(folder).unwrap().name.chars().count(), SHORT_NAME);
        assert_eq!(clean_name("ab  cd", 3), "ab", "no space at the end");

        let spec = YarnLineSpec {
            brand: &long,
            name: &long,
            weight: Some(2000),
            length: Some(9000),
            ..YarnLineSpec::default()
        };
        let line = lib.add_yarn_line(&spec, 3);
        let stored = lib.yarn_line(line).unwrap();
        assert_eq!(
            (stored.brand.len(), stored.name.len()),
            (SHORT_NAME, LONG_NAME)
        );
        assert_eq!(
            (stored.weight, stored.length),
            (Some(MAX_WEIGHT), Some(MAX_LENGTH))
        );
        let color = YarnSpec {
            color: "Rosa",
            color_code: &long,
            amount: 500 * MAX_WEIGHT,
            ..YarnSpec::default()
        };
        let rosa = lib.add_yarn(line, &color, 4).unwrap();
        let yarn = lib.yarn(rosa).unwrap();
        assert_eq!((yarn.quantity, yarn.opened), (MAX_SKEINS, 0));
        assert_eq!(yarn.color_code.len(), CODE_LEN);

        for size in [0, 40, 3001, 9999] {
            assert_eq!(valid_hook_size(Some(size)), None, "{size}");
        }
        assert_eq!(valid_hook_size(Some(50)), Some(50));
        assert_eq!(valid_hook_size(Some(3000)), Some(3000));
    }

    #[test]
    fn migrate_brings_old_data_into_the_limits() {
        let long = "x".repeat(80);
        let json = format!(
            r#"{{"version":3,"next_id":9,"projects":[
            {{"id":1,"name":"{long}","created":1,"updated":1,"status":"finished",
              "parts":[{{"id":2,"name":"Kopf","row":20,"row_goal":14}},
                       {{"id":3,"name":"Ohr","row":5000,"quantity":2000,"pieces_done":1500}}],
              "yarns":[{{"yarn":6,"skeins":300}}]}}],
            "folders":[{{"id":4,"name":"{long}"}}],
            "yarn_lines":[{{"id":5,"name":"Catania","weight":2000,"hooks":[10,9000]}}],
            "yarns":[{{"id":6,"line":5,"color":"Rosa","quantity":500}}],
            "hooks":[{{"id":7,"size":99900}},{{"id":8,"size":10,"brand":"{long}"}}]}}"#
        );
        let mut lib: Library = serde_json::from_str(&json).unwrap();
        lib.migrate();
        let project = lib.get(1).unwrap();
        assert_eq!(project.name.len(), LONG_NAME);
        assert_eq!(project.part(2).unwrap().row, 14, "rows past the goal");
        let ear = project.part(3).unwrap();
        assert_eq!(
            (ear.row, ear.quantity, ear.pieces_done),
            (MAX_ROWS, MAX_PIECES, MAX_PIECES - 1)
        );
        assert_eq!(lib.folder(4).unwrap().name.len(), SHORT_NAME);
        let line = lib.yarn_line(5).unwrap();
        assert_eq!(
            (line.weight, line.hooks),
            (Some(MAX_WEIGHT), Some((MIN_HOOK_SIZE, MAX_HOOK_SIZE)))
        );
        let yarn = lib.yarn(6).unwrap();
        assert_eq!(
            (yarn.quantity, yarn.opened),
            (MAX_SKEINS, 0),
            "skeins stay skeins"
        );
        let used = lib.get(1).unwrap().yarns[0];
        assert_eq!((used.skeins, used.opened), (MAX_SKEINS, 0));
        let sizes: Vec<_> = lib.hooks.iter().map(|h| h.size).collect();
        assert_eq!(sizes, [MAX_HOOK_SIZE, MIN_HOOK_SIZE]);
        assert_eq!(lib.hooks[1].brand.len(), SHORT_NAME);

        let before = lib.clone();
        lib.migrate();
        assert_eq!(lib, before, "safe to run again");
    }

    #[test]
    fn without_a_goal_any_row_finishes_a_piece() {
        let mut lib = Library::default();
        let id = lib.create("Hase", 1);
        let spec = PartSpec {
            quantity: 2,
            ..PartSpec::new("Ohr", None)
        };
        let ear = lib.add_part(id, &spec, 2).unwrap();
        assert_eq!(lib.next_piece(id, ear, 3), None);
        lib.increment(id, ear, 4);
        assert_eq!(lib.next_piece(id, ear, 5), Some(0));
        assert_eq!(lib.decrement(id, ear, 6), Some(0));
        assert_eq!(lib.get(id).unwrap().part(ear).unwrap().pieces_done, 0);
    }

    #[test]
    fn old_parts_are_made_once() {
        // The second counter of earlier test builds is dropped.
        let part: Part = serde_json::from_str(
            r#"{"id": 1, "name": "Kopf", "row": 3, "counter": {"name": "Rapport", "count": 2}}"#,
        )
        .unwrap();
        assert_eq!((part.quantity, part.pieces_done), (1, 0));
        let json = serde_json::to_string(&part).unwrap();
        assert!(
            !json.contains("quantity") && !json.contains("counter"),
            "{json}"
        );
    }

    #[test]
    fn matches_project_and_part_names() {
        let mut lib = Library::default();
        let id = lib.create("Hase Hoppel", 1);
        lib.add_part(id, &PartSpec::new("Kopf", None), 2);
        let project = lib.get(id).unwrap();
        assert!(project.matches("", ""));
        assert!(project.matches(" hoppel ", ""));
        assert!(project.matches("KOPF", ""));
        assert!(!project.matches("Schal", ""));
    }

    #[test]
    fn matches_the_status_name_from_the_start_of_a_word() {
        let mut lib = Library::default();
        let id = lib.create("Mütze", 1);
        let project = lib.get(id).unwrap();
        assert!(project.matches("fertig", "Fertig"));
        assert!(project.matches("arbeit", "In Arbeit"));
        assert!(project.matches("in arb", "In Arbeit"));
        assert!(!project.matches("ertig", "Fertig"));
        assert!(!project.matches("fertig", "In Arbeit"));
    }

    #[test]
    fn pdf_view_is_clamped() {
        let mut pdf = Pdf::new("1.pdf".into(), "x.pdf".into());
        pdf.set_view(3, 10.0, -1.0, 2.0);
        assert_eq!(
            (pdf.page, pdf.zoom, pdf.scroll_x, pdf.scroll_y),
            (3, MAX_ZOOM, 0.0, 1.0)
        );
    }

    #[test]
    fn each_part_keeps_its_place_in_the_pdf() {
        let mut lib = Library::default();
        let id = lib.create("Hase", 1);
        let head = lib.add_part(id, &PartSpec::new("Kopf", None), 2).unwrap();
        let pattern = lib.get(id).unwrap().pattern;
        let pdf = PatternPdf {
            file: "a.pdf".into(),
            title: "Hase.pdf".into(),
        };
        lib.set_pattern_pdf(pattern, Some(pdf.clone()), 3);
        let view = |lib: &mut Library| lib.get(id).unwrap().pdf.clone().unwrap();
        let set = |lib: &mut Library, page, line| {
            let pdf = lib.get_mut(id).unwrap().pdf.as_mut().unwrap();
            pdf.set_view(page, 2.0, 0.0, 0.5);
            pdf.set_line(page, line);
        };
        set(&mut lib, 2, 0.25);

        // A new part starts where the PDF is; the head keeps its place.
        let legs = lib.add_part(id, &PartSpec::new("Bein", None), 4).unwrap();
        assert_eq!(view(&mut lib).page, 2);
        set(&mut lib, 6, 0.75);
        lib.activate_part(id, head);
        let shown = view(&mut lib);
        assert_eq!(
            (shown.page, shown.line(2), shown.line(6)),
            (2, Some(0.25), None)
        );
        lib.increment(id, legs, 5);
        assert_eq!(view(&mut lib).page, 6, "counting a part goes to its place");

        // The places are saved with the project, and only there.
        let json = serde_json::to_string(&lib).unwrap();
        let mut again: Library = serde_json::from_str(&json).unwrap();
        again.migrate();
        assert_eq!(again, lib);
        again.activate_part(id, head);
        assert_eq!(again.get(id).unwrap().pdf.as_ref().unwrap().page, 2);

        // Another PDF starts over for every part.
        lib.set_pattern_pdf(
            pattern,
            Some(PatternPdf {
                file: "b.pdf".into(),
                ..pdf
            }),
            6,
        );
        assert!(lib.get(id).unwrap().parts.iter().all(|p| p.place.is_none()));
        lib.activate_part(id, head);
        assert_eq!(view(&mut lib).page, 0);
    }

    #[test]
    fn parts_saved_without_a_place_start_at_the_place_of_the_pdf() {
        let mut lib: Library = serde_json::from_str(
            r#"{"version":4,"next_id":9,"patterns":[{"id":1,"name":"Hase","pdf":{"file":"a.pdf","title":"Hase.pdf"},
               "parts":[{"id":2,"name":"Kopf"},{"id":3,"name":"Bein"}],"created":1,"updated":1}],
               "projects":[{"id":4,"name":"Hase","pattern":1,"parts":[{"id":2,"row":3},{"id":3}],"active_part":2,
               "pdf":{"page":4,"zoom":2.0},"created":1,"updated":1}]}"#,
        )
        .unwrap();
        lib.migrate();
        lib.activate_part(4, 3);
        let pdf = lib.get(4).unwrap().pdf.as_ref().unwrap();
        assert_eq!((pdf.page, pdf.zoom), (4, 2.0));
        lib.get_mut(4)
            .unwrap()
            .pdf
            .as_mut()
            .unwrap()
            .set_view(1, 1.0, 0.0, 0.0);
        lib.activate_part(4, 2);
        assert_eq!(lib.get(4).unwrap().pdf.as_ref().unwrap().page, 4);
    }

    #[test]
    fn reading_line_is_clamped() {
        let mut pdf = Pdf::new("1.pdf".into(), "x.pdf".into());
        pdf.set_line(2, 1.5);
        assert_eq!(pdf.line(2), Some(1.0));
        pdf.set_line(2, f32::NAN);
        assert_eq!(pdf.line(2), Some(0.0));
        assert_eq!(pdf.line(0), None);
    }

    #[test]
    fn reading_line_is_kept_per_page() {
        let mut pdf = Pdf::new("1.pdf".into(), "x.pdf".into());
        pdf.set_line(0, 0.25);
        pdf.set_line(1, 0.75);
        let json = serde_json::to_string(&pdf).unwrap();
        let pdf: Pdf = serde_json::from_str(&json).unwrap();
        assert_eq!((pdf.line(0), pdf.line(1)), (Some(0.25), Some(0.75)));
    }

    #[test]
    fn the_timer_adds_up_and_one_runs_at_a_time() {
        let mut lib = Library::default();
        let hat = lib.create("Mütze", 1);
        let scarf = lib.create("Schal", 1);
        assert!(lib.start_timer(hat, 10));
        assert_eq!(
            lib.get(hat).unwrap().status,
            Status::Active,
            "starting puts it in progress"
        );
        assert_eq!(lib.get(hat).unwrap().elapsed(40), 30);
        lib.start_timer(scarf, 70);
        let hat = lib.get(hat).unwrap();
        assert_eq!((hat.timer, hat.elapsed(1000)), (None, 60));
        lib.set_status(scarf, Status::Paused, 100);
        let scarf = lib.get(scarf).unwrap();
        assert_eq!((scarf.timer, scarf.time), (None, 30));
    }

    #[test]
    fn correcting_and_resetting_the_time() {
        let mut lib = Library::default();
        let id = lib.create("Schal", 1);
        lib.start_timer(id, 100);
        lib.set_time(id, Some(3600), Some(MAX_HOURS * 3600 + 1), 500);
        let project = lib.get(id).unwrap();
        assert_eq!(project.elapsed(560), 3660, "goes on from the new time");
        assert_eq!(project.time_goal, Some(MAX_HOURS * 3600));
        lib.set_time(id, None, None, 600);
        assert_eq!(lib.get(id).unwrap().elapsed(600), 3700, "kept");
        lib.set_time(id, None, Some(7200), 600);
        lib.set_track_time(id, true, 600);
        lib.set_track_time(id, false, 650);
        let project = lib.get(id).unwrap();
        assert_eq!(
            (project.timer, project.time),
            (None, 3750),
            "hiding stops it"
        );
        assert!(lib.reset_time(id, 700));
        let project = lib.get(id).unwrap();
        assert_eq!((project.timer, project.elapsed(800)), (None, 0));
        assert_eq!(project.time_goal, Some(7200), "the plan stays");
        let json = serde_json::to_string(&lib).unwrap();
        lib.reset_time(id, 700);
        lib.set_time(id, None, None, 700);
        let json_empty = serde_json::to_string(&lib).unwrap();
        assert!(json.contains("time_goal") && !json_empty.contains("time"));
    }

    #[test]
    fn system_language_falls_back_to_english() {
        assert_eq!(Language::System.translation(Some("de-AT")), "de");
        assert_eq!(Language::System.translation(Some("fr_FR")), "en");
        assert_eq!(Language::System.translation(None), "en");
        assert_eq!(Language::De.translation(Some("en-US")), "de");
    }

    #[test]
    fn settings_without_a_measure_stay_without() {
        let json = serde_json::to_string(&Settings::default()).unwrap();
        assert!(!json.contains("measure"));
        let mut settings: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(settings.measure, None);
        settings.measure = Some(Measure::Imperial);
        let json = serde_json::to_string(&settings).unwrap();
        assert!(json.contains(r#""measure":"imperial""#));
    }
}

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod model;
mod storage;
mod updater;

use std::cell::RefCell;
use std::rc::Rc;

use chrono::{Duration, Local, NaiveDate};
use slint::{Color, ModelRc, SharedString, VecModel};

use model::{Data, Entry, Hours, Person};
use storage::Storage;

slint::include_modules!();

const GITHUB_URL: &str = "https://github.com/ejms07";
const SPONSOR_URL: &str = "https://github.com/sponsors/ejms07";
const POSITIONS: &[&str] = &[
    "CE", "PC", "PI", "IP", "FI", "SI", "OR", "SP", "MO", "IE", "MTP",
];

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Dashboard,
    Personnel,
    Summary,
    Experience,
}

#[derive(Clone, Default)]
struct PersonDraft {
    id: Option<u64>,
    position_legacy: String,
}

#[derive(Clone, Default)]
struct EntryDraft {
    original_date: Option<NaiveDate>,
}

struct TrackerApp {
    storage: Option<Storage>,
    data: Data,
    error: Option<String>,
    notice: Option<String>,
    selected: Option<u64>,
    page: Page,
    person_draft: Option<PersonDraft>,
    entry_draft: Option<EntryDraft>,
    confirm_person_delete: bool,
    confirm_entry_delete: Option<NaiveDate>,
    about_error: Option<String>,
    guide_directory: Option<tempfile::TempDir>,
    help_error: Option<String>,
}

impl TrackerApp {
    fn new() -> Self {
        let (storage, data, error) = match Storage::open() {
            Ok((storage, data)) => (Some(storage), data, None),
            Err(error) => (None, Data::default(), Some(error)),
        };
        let selected = data.people.first().map(|p| p.id);
        Self {
            storage,
            data,
            error,
            notice: None,
            selected,
            page: Page::Dashboard,
            person_draft: None,
            entry_draft: None,
            confirm_person_delete: false,
            confirm_entry_delete: None,
            about_error: None,
            guide_directory: None,
            help_error: None,
        }
    }

    fn commit(&mut self, data: Data, message: &str) -> bool {
        let Some(storage) = &self.storage else {
            self.error = Some("Data storage is unavailable; changes were not saved.".into());
            return false;
        };
        match storage.save(&data) {
            Ok(()) => {
                self.data = data;
                self.error = None;
                self.notice = Some(message.into());
                true
            }
            Err(error) => {
                self.error = Some(error);
                self.notice = None;
                false
            }
        }
    }

    fn selected_person(&self) -> Option<&Person> {
        self.data
            .people
            .iter()
            .find(|p| Some(p.id) == self.selected)
    }

    fn select_person(&mut self, index: i32) {
        if let Some(person) = self.data.people.get(index.max(0) as usize) {
            self.selected = Some(person.id);
            self.cancel_forms();
        }
    }

    fn cancel_forms(&mut self) {
        self.person_draft = None;
        self.entry_draft = None;
        self.confirm_person_delete = false;
        self.confirm_entry_delete = None;
    }

    fn new_person(&mut self) {
        self.person_draft = Some(PersonDraft::default());
        self.entry_draft = None;
        self.error = None;
        self.notice = None;
    }

    fn edit_person(&mut self) {
        let Some(person) = self.selected_person() else {
            return;
        };
        self.person_draft = Some(PersonDraft {
            id: Some(person.id),
            position_legacy: (!POSITIONS.contains(&person.position.as_str()))
                .then(|| person.position.clone())
                .unwrap_or_default(),
        });
        self.entry_draft = None;
        self.error = None;
    }

    fn save_person_from_window(&mut self, window: &MainWindow) {
        let Some(draft) = self.person_draft.clone() else {
            return;
        };
        let position_index = window.get_person_position();
        let Some(position) = POSITIONS.get(position_index.max(0) as usize) else {
            self.error = Some("Select a position from the list before saving.".into());
            return;
        };
        if position_index < 0 {
            self.error = Some("Select a position from the list before saving.".into());
            return;
        }
        let (previous_combat, previous_flight) = match (
            parse_number(&window.get_previous_combat(), "previous combat hours"),
            parse_hours_window(window, true),
        ) {
            (Ok(combat), Ok(flight)) => (combat, flight),
            (Err(error), _) | (_, Err(error)) => {
                self.error = Some(error);
                return;
            }
        };
        let mut data = self.data.clone();
        let id = match draft.id {
            Some(id) => id,
            None => match data.next_id() {
                Ok(id) => id,
                Err(error) => {
                    self.error = Some(error);
                    return;
                }
            },
        };
        let entries = data
            .people
            .iter()
            .find(|person| person.id == id)
            .map(|person| person.entries.clone())
            .unwrap_or_default();
        let person = Person {
            id,
            name: window.get_person_name().trim().to_owned(),
            position: (*position).to_owned(),
            birth_month: window.get_person_birth_month().clamp(0, 12) as u32,
            previous_combat,
            previous_flight,
            entries,
        };
        if let Err(error) = person.validate() {
            self.error = Some(error);
            return;
        }
        if let Some(existing) = data.people.iter_mut().find(|person| person.id == id) {
            *existing = person;
        } else {
            data.people.push(person);
        }
        if self.commit(data, "Personnel profile saved.") {
            self.selected = Some(id);
            self.person_draft = None;
        }
    }

    fn new_entry(&mut self) {
        if self.selected_person().is_some() {
            self.entry_draft = Some(EntryDraft::default());
            self.person_draft = None;
            self.confirm_entry_delete = None;
            self.error = None;
        }
    }

    fn edit_entry(&mut self, index: i32) {
        let date = self.record_date(index);
        let Some(entry) = self
            .selected_person()
            .and_then(|person| person.entries.iter().find(|entry| Some(entry.date) == date))
        else {
            return;
        };
        self.entry_draft = Some(EntryDraft {
            original_date: Some(entry.date),
        });
        self.person_draft = None;
        self.confirm_entry_delete = None;
    }

    fn save_entry_from_window(&mut self, window: &MainWindow) {
        let Some(draft) = self.entry_draft.clone() else {
            return;
        };
        let date = match NaiveDate::parse_from_str(&window.get_entry_date(), "%Y-%m-%d") {
            Ok(date) => date,
            Err(_) => {
                self.error = Some("Enter a valid date in YYYY-MM-DD format.".into());
                return;
            }
        };
        let (duty, adjustment, flight) = match (
            parse_number(&window.get_entry_duty(), "duty hours"),
            parse_number(&window.get_entry_adjustment(), "30-day adjustment"),
            parse_hours_window(window, false),
        ) {
            (Ok(duty), Ok(adjustment), Ok(flight)) => (duty, adjustment, flight),
            (Err(error), _, _) | (_, Err(error), _) | (_, _, Err(error)) => {
                self.error = Some(error);
                return;
            }
        };
        let entry = Entry {
            date,
            duty,
            flight,
            adjustment,
            remarks: window.get_entry_remarks().trim().to_owned(),
        };
        if let Err(error) = entry.validate() {
            self.error = Some(error);
            return;
        }
        let mut data = self.data.clone();
        let Some(person) = data.people.iter_mut().find(|p| Some(p.id) == self.selected) else {
            self.error = Some("Select a person before saving a record.".into());
            return;
        };
        if person
            .entries
            .iter()
            .any(|entry| entry.date == date && Some(entry.date) != draft.original_date)
        {
            self.error =
                Some("A record already exists for that date. Edit that record instead.".into());
            return;
        }
        if let Some(original) = draft.original_date {
            let Some(index) = person
                .entries
                .iter()
                .position(|entry| entry.date == original)
            else {
                self.error = Some("The original record no longer exists.".into());
                return;
            };
            person.entries.remove(index);
        }
        person.entries.push(entry);
        person.entries.sort_by_key(|entry| entry.date);
        if self.commit(data, "Daily record saved.") {
            self.entry_draft = None;
        }
    }

    fn delete_person(&mut self) {
        let mut data = self.data.clone();
        data.people
            .retain(|person| Some(person.id) != self.selected);
        if self.commit(data, "Personnel profile and its records deleted.") {
            self.selected = self.data.people.first().map(|person| person.id);
            self.cancel_forms();
        }
    }

    fn record_date(&self, index: i32) -> Option<NaiveDate> {
        let entries = &self.selected_person()?.entries;
        index
            .try_into()
            .ok()
            .and_then(|index: usize| entries.iter().rev().nth(index))
            .map(|entry| entry.date)
    }

    fn delete_entry(&mut self, index: i32) {
        let date = self.record_date(index);
        let Some(date) = date else {
            return;
        };
        let mut data = self.data.clone();
        let Some(person) = data.people.iter_mut().find(|p| Some(p.id) == self.selected) else {
            return;
        };
        person.entries.retain(|entry| entry.date != date);
        if self.commit(data, "Daily record deleted.") {
            self.confirm_entry_delete = None;
            self.entry_draft = None;
        }
    }

    fn open_help(&mut self, open: impl FnOnce(&str) -> std::io::Result<()>) {
        let result = (|| -> Result<(), String> {
            let directory = match &mut self.guide_directory {
                Some(directory) => directory,
                slot @ None => slot.insert(
                    tempfile::Builder::new()
                        .prefix("fighter-management-guide-")
                        .tempdir()
                        .map_err(|error| format!("Could not create a temporary folder: {error}"))?,
                ),
            };
            let path = directory.path().join("user-guide.html");
            if !path.is_file() {
                std::fs::write(&path, include_bytes!("user-guide.html"))
                    .map_err(|error| format!("Could not write the guide: {error}"))?;
            }
            let path = path
                .to_str()
                .ok_or_else(|| "The guide path is not valid Unicode.".to_owned())?;
            open(path).map_err(|error| format!("Could not open the browser: {error}"))
        })();
        self.help_error = result
            .err()
            .map(|error| format!("Unable to open the user guide. {error}"));
    }

    fn open_about_link(&mut self, url: &str, open: impl FnOnce(&str) -> std::io::Result<()>) {
        self.about_error = open(url)
            .err()
            .map(|error| format!("Could not open link: {error}"));
    }
}

fn parse_number(value: &str, label: &str) -> Result<f64, String> {
    value
        .trim()
        .parse::<f64>()
        .map_err(|_| format!("Enter a valid number for {label}."))
}

fn parse_hours_window(window: &MainWindow, previous: bool) -> Result<Hours, String> {
    let (day, night, nvg, nvs, weather) = if previous {
        (
            window.get_previous_day(),
            window.get_previous_night(),
            window.get_previous_nvg(),
            window.get_previous_nvs(),
            window.get_previous_weather(),
        )
    } else {
        (
            window.get_entry_day(),
            window.get_entry_night(),
            window.get_entry_nvg(),
            window.get_entry_nvs(),
            window.get_entry_weather(),
        )
    };
    Ok(Hours {
        day: parse_number(&day, "day hours")?,
        night: parse_number(&night, "night hours")?,
        nvg: parse_number(&nvg, "NVG hours")?,
        nvs: parse_number(&nvs, "NVS hours")?,
        weather: parse_number(&weather, "H / Wx hours")?,
    })
}

fn hours(value: f64) -> String {
    format!("{value:.2}")
}

fn month_name(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "Unspecified",
    }
}

fn status(person: &Person, today: NaiveDate) -> (String, Color) {
    let metrics = person.metrics(today);
    if metrics.duty_flag || metrics.flight_flag {
        (
            format!("{} - RED: test flag today", person.name),
            Color::from_rgb_u8(255, 132, 132),
        )
    } else if (0..30).any(|days| person.entry(today - Duration::days(days)).is_none()) {
        (
            format!("{} - YELLOW: incomplete records", person.name),
            Color::from_rgb_u8(255, 213, 92),
        )
    } else {
        (
            format!("{} - GREEN: no test flag today", person.name),
            Color::from_rgb_u8(112, 218, 157),
        )
    }
}

fn date_label(date: Option<NaiveDate>) -> String {
    date.map_or_else(|| "—".into(), |date| date.to_string())
}

fn date_age(date: Option<NaiveDate>, today: NaiveDate) -> String {
    date.map_or_else(
        || "—".into(),
        |date| format!("{date} ({} days)", (today - date).num_days()),
    )
}

fn summary_report(data: &Data, today: NaiveDate) -> String {
    if data.people.is_empty() {
        return "Add personnel and records to see the summary.".into();
    }
    let mut report = format!(
        "{:<30} {:<8} {:>8} {:>8} {:<10}",
        "Person", "Type", "14 days", "30 days", "Last rest"
    );
    for days in 1..=30 {
        report.push_str(&format!(
            " {:>5}",
            (today - Duration::days(days)).format("%m-%d")
        ));
    }
    report.push('\n');
    for person in &data.people {
        let (d14, f14) = person.summary_hours(today, 14);
        let (d30, f30) = person.summary_hours(today, 30);
        for flight in [false, true] {
            report.push_str(&format!(
                "{:<30} {:<8} {:>8} {:>8} {:<10}",
                if flight {
                    String::new()
                } else {
                    status(person, today).0
                },
                if flight { "Flight" } else { "Duty" },
                hours(if flight { f14 } else { d14 }),
                hours(if flight { f30 } else { d30 }),
                if flight {
                    String::new()
                } else {
                    date_label(person.last_reset(today - Duration::days(1)))
                },
            ));
            for days in 1..=30 {
                let date = today - Duration::days(days);
                let value = person
                    .entry(date)
                    .map(|entry| {
                        hours(if flight {
                            entry.flight.total()
                        } else {
                            entry.duty
                        })
                    })
                    .unwrap_or_else(|| "—".into());
                report.push_str(&format!(" {value:>5}"));
            }
            report.push('\n');
        }
    }
    report
}

fn experience_report(data: &Data, today: NaiveDate) -> String {
    if data.people.is_empty() {
        return "Add personnel and records to see the report.".into();
    }
    let mut report = format!(
        "{:<9} {:<30} {:>12} {:>13} {:>12} {:>10} {:>10} {:>11} {:>15} {:>13} {:>12} {:<12}\n",
        "Position",
        "Name",
        "Total flight",
        "Logged / AOR",
        "Logged NVG",
        "Crew score",
        "NVD score",
        "Total NVG",
        "Previous combat",
        "Combat total",
        "Last NVG",
        "Birth month"
    );
    for person in &data.people {
        let nvg_logged: f64 = person
            .entries
            .iter()
            .filter(|entry| entry.date <= today)
            .map(|entry| entry.flight.nvg)
            .sum();
        report.push_str(&format!(
            "{:<9} {:<30} {:>12} {:>13} {:>12} {:>10} {:>10} {:>11} {:>15} {:>13} {:>12} {:<12}\n",
            person.position,
            status(person, today).0,
            hours(person.total_flight(today)),
            hours(person.logged_flight(today)),
            hours(nvg_logged),
            person.crew_score(today),
            person
                .nvd_crew_score(today)
                .map_or_else(|| "—".into(), |score| score.to_string()),
            hours(person.total_nvg(today)),
            hours(person.previous_combat),
            hours(person.previous_combat + person.logged_flight(today)),
            date_label(person.last_nvg(today)),
            month_name(person.birth_month),
        ));
    }
    report
}

fn refresh(window: &MainWindow, state: &TrackerApp) {
    let today = Local::now().date_naive();
    window.set_page(match state.page {
        Page::Dashboard => 0,
        Page::Personnel => 1,
        Page::Summary => 2,
        Page::Experience => 3,
    });
    window.set_storage_available(state.storage.is_some());
    window.set_error(state.error.clone().unwrap_or_default().into());
    window.set_notice(state.notice.clone().unwrap_or_default().into());
    window.set_help_error(state.help_error.clone().unwrap_or_default().into());
    window.set_about_error(state.about_error.clone().unwrap_or_default().into());
    window.set_saved_path(
        state
            .storage
            .as_ref()
            .map(|storage| format!("Saved locally: {}", storage.path().display()))
            .unwrap_or_default()
            .into(),
    );
    window.set_personnel_count(state.data.people.len().to_string().into());
    window.set_records_count(
        state
            .data
            .people
            .iter()
            .map(|person| person.entries.len())
            .sum::<usize>()
            .to_string()
            .into(),
    );
    window.set_flags_count(
        state
            .data
            .people
            .iter()
            .filter(|person| {
                let metrics = person.metrics(today);
                metrics.duty_flag || metrics.flight_flag
            })
            .count()
            .to_string()
            .into(),
    );
    window.set_missing_count(
        state
            .data
            .people
            .iter()
            .filter(|person| person.entry(today).is_none())
            .count()
            .to_string()
            .into(),
    );
    let options: Vec<SharedString> = state
        .data
        .people
        .iter()
        .map(|person| SharedString::from(status(person, today).0))
        .collect();
    window.set_person_options(ModelRc::new(VecModel::from(options)));
    let indicator_lines: Vec<IndicatorRow> = state
        .data
        .people
        .iter()
        .map(|person| {
            let (text, color) = status(person, today);
            IndicatorRow {
                text: text.into(),
                color,
            }
        })
        .collect();
    window.set_indicator_lines(ModelRc::new(VecModel::from(indicator_lines)));
    let selected_index = state
        .selected
        .and_then(|id| state.data.people.iter().position(|person| person.id == id))
        .map_or(-1, |index| index as i32);
    window.set_selected_person_index(selected_index);
    if let Some(person) = state.selected_person() {
        let (label, color) = status(person, today);
        let metrics = person.metrics(today);
        let has_today = person.entry(today).is_some();
        window.set_selected_indicator(label.into());
        window.set_selected_color(color);
        window.set_selected_position(person.position.clone().into());
        window.set_selected_birth_month(month_name(person.birth_month).into());
        window.set_duty_today(
            if has_today {
                hours(metrics.daily_duty)
            } else {
                "No entry".into()
            }
            .into(),
        );
        window.set_flight_today(
            if has_today {
                hours(metrics.daily_flight)
            } else {
                "No entry".into()
            }
            .into(),
        );
        window.set_flight_month(hours(metrics.monthly_flight).into());
        window.set_total_flight(hours(person.total_flight(today)).into());
        window.set_personnel_detail(
            format!(
                "Duty 14d: {}  |  Duty 30d: {}  |  Flight 14d: {}  |  Flight 30d adjusted: {}\nLast flight: {}  |  Last NVG: {}  |  Last NVS: {}  |  Last zero-duty day: {}\nDerived duty/flight flag count: {}",
                hours(metrics.duty14),
                hours(metrics.duty30),
                hours(metrics.flight14),
                hours(metrics.flight30),
                date_age(person.last_flight(today), today),
                date_age(person.last_nvg(today), today),
                date_age(person.last_nvs(today), today),
                date_age(person.last_reset(today), today),
                person.flag_count(today),
            )
            .into(),
        );
        let records = person
            .entries
            .iter()
            .rev()
            .map(|entry| RecordRow {
                date: entry.date.to_string().into(),
                duty: hours(entry.duty).into(),
                day: hours(entry.flight.day).into(),
                night: hours(entry.flight.night).into(),
                nvg: hours(entry.flight.nvg).into(),
                nvs: hours(entry.flight.nvs).into(),
                weather: hours(entry.flight.weather).into(),
                adjustment: hours(entry.adjustment).into(),
                remarks: entry.remarks.clone().into(),
                color: Color::from_rgb_u8(225, 232, 241),
            })
            .collect::<Vec<_>>();
        window.set_records(ModelRc::new(VecModel::from(records)));
    } else {
        window.set_records(ModelRc::new(VecModel::from(Vec::<RecordRow>::new())));
    }
    window.set_person_form_visible(state.person_draft.is_some());
    window.set_entry_form_visible(state.entry_draft.is_some());
    window.set_person_editing(
        state
            .person_draft
            .as_ref()
            .and_then(|draft| draft.id)
            .is_some(),
    );
    window.set_entry_editing(
        state
            .entry_draft
            .as_ref()
            .and_then(|draft| draft.original_date)
            .is_some(),
    );
    window.set_position_legacy(
        state
            .person_draft
            .as_ref()
            .map(|draft| draft.position_legacy.clone())
            .unwrap_or_default()
            .into(),
    );
    window.set_confirm_person_delete(state.confirm_person_delete);
    window.set_confirm_entry_index(
        state
            .confirm_entry_delete
            .and_then(|date| {
                state.selected_person().and_then(|person| {
                    person
                        .entries
                        .iter()
                        .rev()
                        .position(|entry| entry.date == date)
                })
            })
            .map_or(-1, |index| index as i32),
    );
    window.set_summary_text(summary_report(&state.data, today).into());
    window.set_experience_text(experience_report(&state.data, today).into());
}

fn load_person_form(window: &MainWindow, state: &TrackerApp) {
    let Some(draft) = &state.person_draft else {
        return;
    };
    let person = draft
        .id
        .and_then(|id| state.data.people.iter().find(|person| person.id == id));
    window.set_person_name(person.map(|p| p.name.as_str()).unwrap_or("").into());
    window.set_person_position(
        person
            .and_then(|p| {
                POSITIONS
                    .iter()
                    .position(|position| *position == p.position)
            })
            .map_or(if person.is_some() { -1 } else { 2 }, |index| index as i32),
    );
    window.set_person_birth_month(person.map_or(0, |person| person.birth_month as i32));
    window.set_previous_combat(hours(person.map_or(0.0, |p| p.previous_combat)).into());
    let flight = person.map(|p| &p.previous_flight);
    window.set_previous_day(hours(flight.map_or(0.0, |f| f.day)).into());
    window.set_previous_night(hours(flight.map_or(0.0, |f| f.night)).into());
    window.set_previous_nvg(hours(flight.map_or(0.0, |f| f.nvg)).into());
    window.set_previous_nvs(hours(flight.map_or(0.0, |f| f.nvs)).into());
    window.set_previous_weather(hours(flight.map_or(0.0, |f| f.weather)).into());
}

fn load_entry_form(window: &MainWindow, state: &TrackerApp) {
    let Some(draft) = &state.entry_draft else {
        return;
    };
    let entry = draft.original_date.and_then(|date| {
        state
            .selected_person()
            .and_then(|person| person.entry(date))
    });
    window.set_entry_date(
        entry
            .map(|entry| entry.date.to_string())
            .unwrap_or_else(|| Local::now().date_naive().to_string())
            .into(),
    );
    window.set_entry_duty(hours(entry.map_or(0.0, |entry| entry.duty)).into());
    window.set_entry_adjustment(hours(entry.map_or(0.0, |entry| entry.adjustment)).into());
    window.set_entry_remarks(entry.map_or("", |entry| entry.remarks.as_str()).into());
    window.set_entry_day(hours(entry.map_or(0.0, |entry| entry.flight.day)).into());
    window.set_entry_night(hours(entry.map_or(0.0, |entry| entry.flight.night)).into());
    window.set_entry_nvg(hours(entry.map_or(0.0, |entry| entry.flight.nvg)).into());
    window.set_entry_nvs(hours(entry.map_or(0.0, |entry| entry.flight.nvs)).into());
    window.set_entry_weather(hours(entry.map_or(0.0, |entry| entry.flight.weather)).into());
}

fn start_update_check(window: &MainWindow) {
    if window.get_update_busy() || !updater::supported_platform() {
        return;
    }
    window.set_update_busy(true);
    window.set_update_available(false);
    window.set_update_status("Checking GitHub Releases for updates…".into());
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let result = updater::check_for_update(env!("CARGO_PKG_VERSION"));
        let _ = slint::invoke_from_event_loop(move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.set_update_busy(false);
            match result {
                Ok(Some(update)) => {
                    window.set_update_available(true);
                    window.set_update_version(update.version.to_string().into());
                    window.set_update_asset_id(update.asset_id.to_string().into());
                    window.set_update_asset_url(update.asset_url.into());
                    window.set_update_status(
                        format!("Version {} is available.", update.version).into(),
                    );
                }
                Ok(None) => {
                    window.set_update_available(false);
                    window.set_update_version(String::new().into());
                    window.set_update_asset_id(String::new().into());
                    window.set_update_asset_url(String::new().into());
                    window.set_update_status(
                        format!(
                            "Fighter Management Tracker {} is current.",
                            env!("CARGO_PKG_VERSION")
                        )
                        .into(),
                    );
                }
                Err(error) => {
                    window.set_update_available(false);
                    window.set_update_status(format!("Update check failed: {error}").into());
                }
            }
        });
    });
}

fn start_update_install(window: &MainWindow) {
    if window.get_update_busy() || !window.get_update_available() {
        return;
    }
    let version = match semver::Version::parse(&window.get_update_version()) {
        Ok(version) => version,
        Err(error) => {
            window.set_update_status(format!("Could not install update: {error}").into());
            return;
        }
    };
    let update = updater::AvailableUpdate {
        version,
        asset_id: match window.get_update_asset_id().parse::<u64>() {
            Ok(asset_id) => asset_id,
            Err(error) => {
                window.set_update_status(
                    format!("Could not install update: invalid release asset ID: {error}").into(),
                );
                return;
            }
        },
        asset_url: window.get_update_asset_url().to_string(),
    };
    window.set_update_busy(true);
    window.set_update_status(format!("Downloading version {}…", update.version).into());
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let progress_weak = weak.clone();
        let result = updater::prepare_update(&update, move |downloaded, total| {
            let progress_weak = progress_weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(window) = progress_weak.upgrade() {
                    let progress = total.map_or_else(
                        || format!("{downloaded} bytes downloaded"),
                        |total| {
                            format!(
                                "Downloading update… {:.0}% ({} of {} bytes)",
                                downloaded as f64 * 100.0 / total as f64,
                                downloaded,
                                total
                            )
                        },
                    );
                    window.set_update_status(progress.into());
                }
            });
        });
        let _ = slint::invoke_from_event_loop(move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            match result {
                Ok(prepared) => {
                    window.set_update_status("Update staged. Starting the installer…".into());
                    match updater::launch_helper(&prepared) {
                        Ok(()) => {
                            window.set_update_status(
                                "Update installed. Restarting Fighter Management Tracker…".into(),
                            );
                            if let Err(error) = slint::quit_event_loop() {
                                window.set_update_busy(false);
                                window.set_update_status(
                                    format!(
                                        "The update helper started, but the current app could not quit: {error}"
                                    )
                                    .into(),
                                );
                            }
                        }
                        Err(error) => {
                            window.set_update_busy(false);
                            let cleanup_error = prepared.cleanup().err();
                            let status = cleanup_error.map_or_else(
                                || format!("Could not launch update installer: {error}"),
                                |cleanup_error| {
                                    format!(
                                        "Could not launch update installer: {error}. {cleanup_error}"
                                    )
                                },
                            );
                            window.set_update_status(status.into());
                        }
                    }
                }
                Err(error) => {
                    window.set_update_busy(false);
                    window.set_update_status(format!("Update installation failed: {error}").into());
                }
            }
        });
    });
}

fn connect(window: &MainWindow, state: Rc<RefCell<TrackerApp>>) {
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_navigate(move |page| {
            let mut state = state.borrow_mut();
            if state.person_draft.is_none() && state.entry_draft.is_none() {
                state.page = match page {
                    1 => Page::Personnel,
                    2 => Page::Summary,
                    3 => Page::Experience,
                    _ => Page::Dashboard,
                };
                state.notice = None;
            }
            if let Some(window) = weak.upgrade() {
                refresh(&window, &state);
            }
        });
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_select_person(move |index| {
            let mut state = state.borrow_mut();
            state.select_person(index);
            if let Some(window) = weak.upgrade() {
                refresh(&window, &state);
            }
        });
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_add_person(move || {
            let mut state = state.borrow_mut();
            state.new_person();
            if let Some(window) = weak.upgrade() {
                load_person_form(&window, &state);
                refresh(&window, &state);
            }
        });
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_edit_person(move || {
            let mut state = state.borrow_mut();
            state.edit_person();
            if let Some(window) = weak.upgrade() {
                load_person_form(&window, &state);
                refresh(&window, &state);
            }
        });
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_save_person(move || {
            let mut state = state.borrow_mut();
            if let Some(window) = weak.upgrade() {
                state.save_person_from_window(&window);
                refresh(&window, &state);
            }
        });
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_cancel_person(move || {
            state.borrow_mut().person_draft = None;
            if let Some(window) = weak.upgrade() {
                refresh(&window, &state.borrow());
            }
        });
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_request_delete_person(move || {
            state.borrow_mut().confirm_person_delete = true;
            if let Some(window) = weak.upgrade() {
                refresh(&window, &state.borrow());
            }
        });
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_cancel_delete_person(move || {
            state.borrow_mut().confirm_person_delete = false;
            if let Some(window) = weak.upgrade() {
                refresh(&window, &state.borrow());
            }
        });
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_delete_person(move || {
            let mut state = state.borrow_mut();
            state.delete_person();
            if let Some(window) = weak.upgrade() {
                refresh(&window, &state);
            }
        });
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_add_entry(move || {
            let mut state = state.borrow_mut();
            state.new_entry();
            if let Some(window) = weak.upgrade() {
                load_entry_form(&window, &state);
                refresh(&window, &state);
            }
        });
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_edit_entry(move |index| {
            let mut state = state.borrow_mut();
            state.edit_entry(index);
            if let Some(window) = weak.upgrade() {
                load_entry_form(&window, &state);
                refresh(&window, &state);
            }
        });
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_save_entry(move || {
            let mut state = state.borrow_mut();
            if let Some(window) = weak.upgrade() {
                state.save_entry_from_window(&window);
                refresh(&window, &state);
            }
        });
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_cancel_entry(move || {
            state.borrow_mut().entry_draft = None;
            if let Some(window) = weak.upgrade() {
                refresh(&window, &state.borrow());
            }
        });
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_request_delete_entry(move |index| {
            let mut state = state.borrow_mut();
            state.confirm_entry_delete = state.record_date(index);
            if let Some(window) = weak.upgrade() {
                refresh(&window, &state);
            }
        });
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_cancel_delete_entry(move || {
            state.borrow_mut().confirm_entry_delete = None;
            if let Some(window) = weak.upgrade() {
                refresh(&window, &state.borrow());
            }
        });
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_delete_entry(move |index| {
            let mut state = state.borrow_mut();
            state.delete_entry(index);
            if let Some(window) = weak.upgrade() {
                refresh(&window, &state);
            }
        });
    }
    {
        let state = state.clone();
        let weak = window.as_weak();
        window.on_open_help(move || {
            let mut state = state.borrow_mut();
            state.open_help(webbrowser::open);
            if let Some(window) = weak.upgrade() {
                refresh(&window, &state);
            }
        });
    }
    for (set_callback, url) in [(true, GITHUB_URL), (false, SPONSOR_URL)] {
        let state = state.clone();
        let weak = window.as_weak();
        let action = move || {
            let mut state = state.borrow_mut();
            state.open_about_link(url, webbrowser::open);
            if let Some(window) = weak.upgrade() {
                refresh(&window, &state);
            }
        };
        if set_callback {
            window.on_open_github(action);
        } else {
            window.on_open_sponsor(action);
        }
    }
    {
        let weak = window.as_weak();
        window.on_check_for_updates(move || {
            if let Some(window) = weak.upgrade() {
                start_update_check(&window);
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_install_update(move || {
            if let Some(window) = weak.upgrade() {
                start_update_install(&window);
            }
        });
    }
}

fn main() -> Result<(), slint::PlatformError> {
    #[cfg(windows)]
    {
        let arguments: Vec<_> = std::env::args_os().collect();
        if arguments
            .get(1)
            .is_some_and(|argument| argument == "--update-helper")
        {
            if let Err(error) = updater::run_helper(&arguments[2..]) {
                updater::report_helper_error(&error);
                std::process::exit(1);
            }
            return Ok(());
        }
    }
    let window = MainWindow::new()?;
    window.set_update_supported(updater::supported_platform());
    window.set_update_status(if updater::supported_platform() {
        "Checking for updates shortly…".into()
    } else {
        "Automatic updates are supported only on Windows x64 and ARM64.".into()
    });
    let state = Rc::new(RefCell::new(TrackerApp::new()));
    connect(&window, state.clone());
    refresh(&window, &state.borrow());
    #[cfg(windows)]
    {
        let weak = window.as_weak();
        std::thread::spawn(move || {
            if let Err(error) = updater::cleanup_legacy_staging() {
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(window) = weak.upgrade() {
                        window.set_update_status(
                            format!("The app started, but old updater cleanup failed: {error}")
                                .into(),
                        );
                    }
                });
            }
        });
    }
    let mut post_update_cleanup = false;
    #[cfg(windows)]
    {
        let arguments: Vec<_> = std::env::args_os().collect();
        if arguments
            .get(1)
            .is_some_and(|argument| argument == "--post-update-cleanup")
        {
            post_update_cleanup = true;
            window.set_update_status("Finishing update cleanup…".into());
            let weak = window.as_weak();
            let cleanup_arguments = arguments[2..].to_vec();
            std::thread::spawn(move || {
                let result = updater::cleanup_update_files(&cleanup_arguments);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(window) = weak.upgrade() {
                        window.set_update_status(
                            result
                                .map(|()| "The update completed successfully.".to_owned())
                                .unwrap_or_else(|error| {
                                    format!(
                                        "The update completed, but cleanup could not finish: {error}"
                                    )
                                })
                                .into(),
                        );
                    }
                });
            });
        }
    }
    if updater::supported_platform() && !post_update_cleanup {
        start_update_check(&window);
    }
    window.run()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_test_app() -> TrackerApp {
        TrackerApp {
            storage: None,
            data: Data::default(),
            error: None,
            notice: None,
            selected: None,
            page: Page::Dashboard,
            person_draft: None,
            entry_draft: None,
            confirm_person_delete: false,
            confirm_entry_delete: None,
            about_error: None,
            guide_directory: None,
            help_error: None,
        }
    }

    #[test]
    fn help_opens_embedded_guide_and_reports_browser_errors() {
        let mut app = empty_test_app();
        let mut opened_path = None;
        app.open_help(|path| {
            assert_eq!(std::fs::read(path)?, include_bytes!("user-guide.html"));
            opened_path = Some(std::path::PathBuf::from(path));
            Ok(())
        });
        assert!(app.help_error.is_none());
        let path = opened_path.unwrap();
        assert!(path.is_file());
        app.open_help(|_| Err(std::io::Error::other("No browser")));
        assert!(app.help_error.as_deref().unwrap().contains("No browser"));
        drop(app);
        assert!(!path.exists());
    }

    #[test]
    fn about_links_report_browser_errors_and_recover() {
        let mut app = empty_test_app();
        app.open_about_link(SPONSOR_URL, |url| {
            assert_eq!(url, SPONSOR_URL);
            Err(std::io::Error::other("No browser"))
        });
        assert!(app.about_error.as_deref().unwrap().contains("No browser"));
        app.open_about_link(GITHUB_URL, |url| {
            assert_eq!(url, GITHUB_URL);
            Ok(())
        });
        assert!(app.about_error.is_none());
    }

    #[test]
    fn test_indicators_follow_flags_and_record_completeness() {
        let today = NaiveDate::from_ymd_opt(2024, 2, 1).unwrap();
        let mut person = Person {
            id: 99,
            name: "Test person".into(),
            position: "PI".into(),
            birth_month: 0,
            previous_combat: 0.0,
            previous_flight: Hours::default(),
            entries: (0..29)
                .map(|days| Entry {
                    date: today - Duration::days(days),
                    duty: 0.0,
                    flight: Hours::default(),
                    adjustment: 0.0,
                    remarks: String::new(),
                })
                .collect(),
        };
        assert!(status(&person, today).0.contains("YELLOW"));
        person.entries.push(Entry {
            date: today - Duration::days(29),
            duty: 0.0,
            flight: Hours::default(),
            adjustment: 0.0,
            remarks: String::new(),
        });
        assert!(status(&person, today).0.contains("GREEN"));
        person.entries[0].duty = 13.0;
        assert!(status(&person, today).0.contains("RED"));
    }

    #[test]
    fn reports_include_entered_records_and_calculations() {
        let today = NaiveDate::from_ymd_opt(2024, 1, 31).unwrap();
        let mut data = Data::default();
        data.people.push(Person {
            id: 1,
            name: "Entered person".into(),
            position: "PI".into(),
            birth_month: 0,
            previous_combat: 2.0,
            previous_flight: Hours {
                day: 100.0,
                ..Hours::default()
            },
            entries: vec![Entry {
                date: today - Duration::days(1),
                duty: 8.0,
                flight: Hours {
                    day: 3.0,
                    ..Hours::default()
                },
                adjustment: 0.0,
                remarks: "Entered record".into(),
            }],
        });
        let summary = summary_report(&data, today);
        assert!(summary.contains("Last rest"));
        assert!(summary.contains("8.00"));
        assert!(summary.contains("3.00"));
        let experience = experience_report(&data, today);
        assert!(experience.contains("Crew score"));
        assert!(experience.contains("103.00"));
        assert!(experience.contains("Entered person - YELLOW"));
    }

    #[test]
    fn app_saves_edits_and_reopens_records_without_a_workbook() {
        let dir = tempfile::tempdir().unwrap();
        let (storage, data) = Storage::open_at(dir.path().into()).unwrap();
        let mut app = TrackerApp {
            storage: Some(storage),
            data,
            error: None,
            notice: None,
            selected: None,
            page: Page::Personnel,
            person_draft: Some(PersonDraft::default()),
            entry_draft: None,
            confirm_person_delete: false,
            confirm_entry_delete: None,
            about_error: None,
            guide_directory: None,
            help_error: None,
        };
        let mut data = app.data.clone();
        let id = data.next_id().unwrap();
        data.people.push(Person {
            id,
            name: "Example".into(),
            position: "PI".into(),
            birth_month: 0,
            previous_combat: 0.0,
            previous_flight: Hours::default(),
            entries: vec![],
        });
        assert!(app.commit(data, "saved"));
        app.selected = Some(id);
        app.new_entry();
        drop(app);
        let (_, reloaded) = Storage::open_at(dir.path().into()).unwrap();
        assert_eq!(reloaded.people[0].name, "Example");
    }
}

mod model;
mod storage;

use chrono::{Duration, Local, NaiveDate};
use eframe::egui::{self, Color32, RichText};

use model::{Data, Entry, Hours, Person};
use storage::Storage;

const ACCENT: Color32 = Color32::from_rgb(112, 190, 255);
const WARNING: Color32 = Color32::from_rgb(255, 190, 92);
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

struct PersonDraft {
    id: Option<u64>,
    name: String,
    position: String,
    birth_month: u32,
    previous_combat: f64,
    previous_flight: Hours,
}

impl PersonDraft {
    fn new() -> Self {
        Self {
            id: None,
            name: String::new(),
            position: "PI".into(),
            birth_month: 0,
            previous_combat: 0.0,
            previous_flight: Hours::default(),
        }
    }

    fn from_person(person: &Person) -> Self {
        Self {
            id: Some(person.id),
            name: person.name.clone(),
            position: person.position.clone(),
            birth_month: person.birth_month,
            previous_combat: person.previous_combat,
            previous_flight: person.previous_flight.clone(),
        }
    }
}

struct EntryDraft {
    original_date: Option<NaiveDate>,
    date: String,
    duty: f64,
    flight: Hours,
    adjustment: f64,
    remarks: String,
}

impl EntryDraft {
    fn new(date: NaiveDate) -> Self {
        Self {
            original_date: None,
            date: date.to_string(),
            duty: 0.0,
            flight: Hours::default(),
            adjustment: 0.0,
            remarks: String::new(),
        }
    }

    fn from_entry(entry: &Entry) -> Self {
        Self {
            original_date: Some(entry.date),
            date: entry.date.to_string(),
            duty: entry.duty,
            flight: entry.flight.clone(),
            adjustment: entry.adjustment,
            remarks: entry.remarks.clone(),
        }
    }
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
    about_open: bool,
    about_error: Option<String>,
    guide_directory: Option<tempfile::TempDir>,
    help_error: Option<String>,
}

impl TrackerApp {
    fn new(ctx: &egui::Context) -> Self {
        ctx.set_theme(egui::Theme::Dark);
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(16, 24, 39);
        visuals.window_fill = Color32::from_rgb(24, 36, 55);
        visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(34, 48, 69);
        visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(48, 69, 97);
        visuals.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(225, 232, 241);
        visuals.widgets.inactive.fg_stroke.color = Color32::from_rgb(225, 232, 241);
        visuals.selection.bg_fill = Color32::from_rgb(34, 89, 134);
        ctx.set_visuals(visuals);
        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(12.0, 9.0);
        style.spacing.button_padding = egui::vec2(14.0, 8.0);
        if let Some(font) = style.text_styles.get_mut(&egui::TextStyle::Body) {
            font.size = 15.0;
        }
        if let Some(font) = style.text_styles.get_mut(&egui::TextStyle::Button) {
            font.size = 15.0;
        }
        ctx.set_style(style);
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
            about_open: false,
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

    fn select_person(&mut self, id: u64) {
        self.selected = Some(id);
        self.person_draft = None;
        self.entry_draft = None;
        self.confirm_person_delete = false;
        self.confirm_entry_delete = None;
    }

    fn save_person(&mut self) {
        let Some(draft) = &self.person_draft else {
            return;
        };
        if !POSITIONS.contains(&draft.position.as_str()) {
            self.error = Some("Select a position from the list before saving.".into());
            return;
        }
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
            .find(|p| p.id == id)
            .map(|p| p.entries.clone())
            .unwrap_or_default();
        let person = Person {
            id,
            name: draft.name.trim().to_owned(),
            position: draft.position.trim().to_owned(),
            birth_month: draft.birth_month,
            previous_combat: draft.previous_combat,
            previous_flight: draft.previous_flight.clone(),
            entries,
        };
        if let Err(error) = person.validate() {
            self.error = Some(error);
            return;
        }
        if let Some(existing) = data.people.iter_mut().find(|p| p.id == id) {
            *existing = person;
        } else {
            data.people.push(person);
        }
        if self.commit(data, "Personnel profile saved.") {
            self.selected = Some(id);
            self.person_draft = None;
        }
    }

    fn save_entry(&mut self) {
        let Some(draft) = &self.entry_draft else {
            return;
        };
        let date = match NaiveDate::parse_from_str(&draft.date, "%Y-%m-%d") {
            Ok(date) => date,
            Err(_) => {
                self.error = Some("Enter a valid date in YYYY-MM-DD format.".into());
                return;
            }
        };
        let entry = Entry {
            date,
            duty: draft.duty,
            flight: draft.flight.clone(),
            adjustment: draft.adjustment,
            remarks: draft.remarks.trim().to_owned(),
        };
        if let Err(error) = entry.validate() {
            self.error = Some(error);
            return;
        }
        let original_date = draft.original_date;
        let mut data = self.data.clone();
        let Some(person) = data.people.iter_mut().find(|p| Some(p.id) == self.selected) else {
            self.error = Some("Select a person before saving a record.".into());
            return;
        };
        if person
            .entries
            .iter()
            .any(|e| e.date == date && Some(e.date) != original_date)
        {
            self.error =
                Some("A record already exists for that date. Edit that record instead.".into());
            return;
        }
        if let Some(original) = original_date {
            let Some(index) = person.entries.iter().position(|e| e.date == original) else {
                self.error = Some("The original record no longer exists.".into());
                return;
            };
            person.entries.remove(index);
        }
        person.entries.push(entry);
        person.entries.sort_by_key(|e| e.date);
        if self.commit(data, "Daily record saved.") {
            self.entry_draft = None;
            self.confirm_entry_delete = None;
        }
    }

    fn delete_person(&mut self) {
        let mut data = self.data.clone();
        data.people
            .retain(|person| Some(person.id) != self.selected);
        if self.commit(data, "Personnel profile and its records deleted.") {
            self.selected = self.data.people.first().map(|p| p.id);
            self.confirm_person_delete = false;
            self.person_draft = None;
            self.entry_draft = None;
        }
    }

    fn delete_entry(&mut self, date: NaiveDate) {
        let mut data = self.data.clone();
        let Some(person) = data.people.iter_mut().find(|p| Some(p.id) == self.selected) else {
            self.error = Some("Select a person first.".into());
            return;
        };
        person.entries.retain(|entry| entry.date != date);
        if self.commit(data, "Daily record deleted.") {
            self.confirm_entry_delete = None;
            self.entry_draft = None;
        }
    }

    fn navigation(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("navigation")
            .resizable(false)
            .exact_width(235.0)
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(11, 18, 30))
                    .inner_margin(16.0),
            )
            .show(ctx, |ui| {
                ui.add_space(12.0);
                ui.label(RichText::new("FIGHTER").size(23.0).strong().color(ACCENT));
                ui.label(RichText::new("MANAGEMENT TRACKER").size(11.0).strong());
                ui.label(
                    RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                        .small()
                        .weak(),
                );
                ui.add_space(26.0);
                for (page, label) in [
                    (Page::Dashboard, "Overview"),
                    (Page::Personnel, "Personnel & records"),
                    (Page::Summary, "30-day summary"),
                    (Page::Experience, "Experience report"),
                ] {
                    let can_navigate = (self.person_draft.is_none() && self.entry_draft.is_none())
                        || page == self.page;
                    if ui
                        .add_enabled(
                            can_navigate,
                            egui::Button::new(label)
                                .selected(self.page == page)
                                .min_size(egui::vec2(195.0, 38.0)),
                        )
                        .clicked()
                    {
                        self.page = page;
                        self.notice = None;
                    }
                    ui.add_space(5.0);
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    ui.label(RichText::new("LOCAL DATA").size(9.0).weak());
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(egui::Button::new("Help").min_size(egui::vec2(91.0, 38.0)))
                            .clicked()
                        {
                            self.open_help(webbrowser::open);
                        }
                        if ui
                            .add(egui::Button::new("About").min_size(egui::vec2(91.0, 38.0)))
                            .clicked()
                        {
                            self.about_open = true;
                            self.about_error = None;
                        }
                    });
                });
            });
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

    fn about_window(&mut self, ctx: &egui::Context) {
        let mut selected_link = None;
        egui::Window::new("About Fighter Management Tracker")
            .open(&mut self.about_open)
            .resizable(false)
            .show(ctx, |ui| {
                ui.heading("Fighter Management Tracker");
                ui.label(concat!("Version ", env!("CARGO_PKG_VERSION")));
                ui.add_space(8.0);
                ui.label("A standalone Rust desktop tracker.");
                ui.label("Licensed under the MIT License.");
                ui.colored_label(WARNING, "Not approved for flight or duty decisions.");
                ui.label("Calculations and indicators are for testing only and are unvalidated.");
                ui.label("Select Help for the offline user guide.");
                ui.separator();
                ui.label(RichText::new("Connect").strong());
                if ui
                    .link("GitHub: @ejms07")
                    .on_hover_text(GITHUB_URL)
                    .clicked()
                {
                    selected_link = Some(GITHUB_URL);
                }
                if ui
                    .link("Sponsor @ejms07")
                    .on_hover_text(SPONSOR_URL)
                    .clicked()
                {
                    selected_link = Some(SPONSOR_URL);
                }
                ui.label(
                    RichText::new(
                        "A GitHub Sponsors profile must be enabled to accept sponsorships.",
                    )
                    .small()
                    .weak(),
                );
                if let Some(error) = &self.about_error {
                    ui.colored_label(Color32::LIGHT_RED, error);
                }
            });
        if let Some(url) = selected_link {
            self.open_about_link(url, webbrowser::open);
        }
    }

    fn open_about_link(&mut self, url: &str, open: impl FnOnce(&str) -> std::io::Result<()>) {
        self.about_error = open(url)
            .err()
            .map(|error| format!("Could not open link: {error}"));
    }

    fn dashboard(&mut self, ui: &mut egui::Ui, today: NaiveDate) {
        title(
            ui,
            "Overview",
            "A local workspace for test personnel and activity.",
        );
        ui.horizontal_wrapped(|ui| {
            card(ui, "PERSONNEL", &self.data.people.len().to_string(), ACCENT);
            let entries: usize = self.data.people.iter().map(|p| p.entries.len()).sum();
            card(ui, "DAILY RECORDS", &entries.to_string(), ACCENT);
            let flagged = self
                .data
                .people
                .iter()
                .filter(|person| {
                    let metrics = person.metrics(today);
                    metrics.duty_flag || metrics.flight_flag
                })
                .count();
            card(ui, "TEST FLAGS TODAY", &flagged.to_string(), WARNING);
            let missing = self
                .data
                .people
                .iter()
                .filter(|person| person.entry(today).is_none())
                .count();
            card(ui, "NO RECORD TODAY", &missing.to_string(), WARNING);
        });
        if !self.data.people.is_empty() {
            ui.add_space(16.0);
            ui.heading("Test indicators");
            ui.label("RED: test flag today. YELLOW: missing a record in the 30 days including today. GREEN: no test flag today and 30 days recorded. These are not risk assessments.");
            for person in &self.data.people {
                ui.label(person_label(person, today));
            }
        }
        ui.add_space(16.0);
        ui.heading("Get started");
        if self.data.people.is_empty() {
            ui.label("Your tracker starts empty. Add a person, then record duty and flight hours.");
            if ui.button("Add first person").clicked() {
                self.page = Page::Personnel;
                self.person_draft = Some(PersonDraft::new());
            }
        } else {
            ui.label("Add or update test personnel and daily records.");
            if ui.button("Open personnel").clicked() {
                self.page = Page::Personnel;
            }
        }
        ui.add_space(12.0);
        if let Some(storage) = &self.storage {
            ui.label(
                RichText::new(format!("Saved locally: {}", storage.path().display()))
                    .small()
                    .weak(),
            );
        }
    }

    fn personnel(&mut self, ui: &mut egui::Ui, today: NaiveDate) {
        title(
            ui,
            "Personnel & records",
            "Manage profiles and record one activity entry per date.",
        );
        if self.person_draft.is_some() {
            self.person_form(ui);
            return;
        }
        if self.entry_draft.is_some() {
            if let Some(person) = self.selected_person() {
                ui.label(person_label(person, today).strong());
            }
            self.entry_form(ui);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let name = self.selected_person().map_or_else(
                || RichText::new("Select a person"),
                |p| person_label(p, today),
            );
            egui::ComboBox::from_id_salt("person_select")
                .selected_text(name)
                .show_ui(ui, |ui| {
                    let choices: Vec<_> = self
                        .data
                        .people
                        .iter()
                        .map(|p| (p.id, person_label(p, today)))
                        .collect();
                    for (id, name) in choices {
                        if ui
                            .selectable_label(self.selected == Some(id), name)
                            .clicked()
                        {
                            self.select_person(id);
                        }
                    }
                });
            if ui.button("+ Add person").clicked() {
                self.person_draft = Some(PersonDraft::new());
                self.entry_draft = None;
            }
            if let Some(person) = self.selected_person().cloned() {
                if ui.button("Edit profile").clicked() {
                    self.person_draft = Some(PersonDraft::from_person(&person));
                    self.entry_draft = None;
                }
                if ui.button("Delete person").clicked() {
                    self.confirm_person_delete = true;
                }
            }
        });
        if self.confirm_person_delete {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(WARNING, "Delete this person and all their records?");
                if ui.button("Confirm delete").clicked() {
                    self.delete_person();
                }
                if ui.button("Cancel").clicked() {
                    self.confirm_person_delete = false;
                }
            });
        }
        if self.person_draft.is_some() {
            self.person_form(ui);
            return;
        }
        let Some(person) = self.selected_person().cloned() else {
            ui.add_space(20.0);
            ui.label("Add a person to begin.");
            return;
        };
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.heading(person_label(&person, today));
            ui.label(RichText::new(&person.position).color(ACCENT));
            ui.label(format!("Birth month: {}", month_name(person.birth_month)));
        });
        {
            let metrics = person.metrics(today);
            let has_today = person.entry(today).is_some();
            ui.horizontal_wrapped(|ui| {
                card(
                    ui,
                    "DUTY TODAY",
                    &if has_today {
                        hours(metrics.daily_duty)
                    } else {
                        "No entry".into()
                    },
                    if metrics.duty_flag { WARNING } else { ACCENT },
                );
                card(
                    ui,
                    "FLIGHT TODAY",
                    &if has_today {
                        hours(metrics.daily_flight)
                    } else {
                        "No entry".into()
                    },
                    if metrics.flight_flag { WARNING } else { ACCENT },
                );
                card(
                    ui,
                    "FLIGHT THIS MONTH",
                    &hours(metrics.monthly_flight),
                    ACCENT,
                );
                card(
                    ui,
                    "TOTAL FLIGHT",
                    &hours(person.total_flight(today)),
                    ACCENT,
                );
            });
            ui.label(format!(
                "Duty 14d: {}  |  Duty 30d: {}  |  Flight 14d: {}  |  Flight 30d adjusted: {}",
                hours(metrics.duty14),
                hours(metrics.duty30),
                hours(metrics.flight14),
                hours(metrics.flight30)
            ));
            ui.label(format!(
                "Last flight: {}  |  Last NVG: {}  |  Last NVS: {}  |  Last zero-duty day: {}",
                date_age(person.last_flight(today), today),
                date_age(person.last_nvg(today), today),
                date_age(person.last_nvs(today), today),
                date_age(person.last_reset(today), today)
            ));
            ui.label(format!(
                "Derived duty/flight flag count: {}",
                person.flag_count(today)
            ));
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.heading("Daily records");
            if ui.button("+ Add record").clicked() {
                self.entry_draft = Some(EntryDraft::new(today));
                self.confirm_entry_delete = None;
            }
        });
        if self.entry_draft.is_some() {
            self.entry_form(ui);
            return;
        }
        if let Some(date) = self.confirm_entry_delete {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(WARNING, format!("Delete the record for {date}?"));
                if ui.button("Confirm delete").clicked() {
                    self.delete_entry(date);
                }
                if ui.button("Cancel").clicked() {
                    self.confirm_entry_delete = None;
                }
            });
        }
        if person.entries.is_empty() {
            ui.label("No records yet.");
            return;
        }
        egui::ScrollArea::horizontal().show(ui, |ui| {
            egui::Grid::new("records")
                .striped(true)
                .spacing([18.0, 8.0])
                .show(ui, |ui| {
                    for h in [
                        "Date",
                        "Duty",
                        "Day",
                        "Night",
                        "NVG",
                        "NVS",
                        "H/Wx",
                        "Adjustment",
                        "Remarks",
                        "",
                    ] {
                        ui.strong(h);
                    }
                    ui.end_row();
                    for entry in person.entries.iter().rev() {
                        ui.label(entry.date.to_string());
                        ui.label(hours(entry.duty));
                        for v in [
                            entry.flight.day,
                            entry.flight.night,
                            entry.flight.nvg,
                            entry.flight.nvs,
                            entry.flight.weather,
                            entry.adjustment,
                        ] {
                            ui.label(hours(v));
                        }
                        ui.label(&entry.remarks);
                        ui.horizontal(|ui| {
                            if ui.add(egui::Button::new("Edit").small()).clicked() {
                                self.entry_draft = Some(EntryDraft::from_entry(entry));
                                self.confirm_entry_delete = None;
                            }
                            if ui.add(egui::Button::new("Delete").small()).clicked() {
                                self.confirm_entry_delete = Some(entry.date);
                            }
                        });
                        ui.end_row();
                    }
                });
        });
    }

    fn person_form(&mut self, ui: &mut egui::Ui) {
        let Some(draft) = &mut self.person_draft else {
            return;
        };
        ui.separator();
        ui.heading(if draft.id.is_some() {
            "Edit profile"
        } else {
            "New person"
        });
        egui::Grid::new("person_form")
            .num_columns(2)
            .show(ui, |ui| {
                ui.label("Name");
                ui.text_edit_singleline(&mut draft.name);
                ui.end_row();
                ui.label("Position");
                let valid_position = POSITIONS.contains(&draft.position.as_str());
                egui::ComboBox::from_id_salt("position")
                    .selected_text(if valid_position {
                        draft.position.as_str()
                    } else {
                        "Select a position"
                    })
                    .show_ui(ui, |ui| {
                        for &position in POSITIONS {
                            if ui
                                .selectable_label(draft.position == position, position)
                                .clicked()
                            {
                                draft.position = position.to_owned();
                            }
                        }
                    });
                ui.end_row();
                if !POSITIONS.contains(&draft.position.as_str()) {
                    ui.label("");
                    ui.colored_label(
                        WARNING,
                        format!(
                            "Previous value: {}. Select a listed position.",
                            draft.position
                        ),
                    );
                    ui.end_row();
                }
                ui.label("Birth month");
                egui::ComboBox::from_id_salt("birth_month")
                    .selected_text(month_name(draft.birth_month))
                    .show_ui(ui, |ui| {
                        for month in 0..=12 {
                            ui.selectable_value(&mut draft.birth_month, month, month_name(month));
                        }
                    });
                ui.end_row();
                ui.label("Previous combat hours");
                hour_input(ui, &mut draft.previous_combat, false);
                ui.end_row();
            });
        ui.label(RichText::new("Previous flight hours").strong());
        hours_form(ui, &mut draft.previous_flight, "previous_hours");
        ui.horizontal(|ui| {
            if ui.button("Save profile").clicked() {
                self.save_person();
            }
            if ui.button("Cancel").clicked() {
                self.person_draft = None;
            }
        });
    }

    fn entry_form(&mut self, ui: &mut egui::Ui) {
        let Some(draft) = &mut self.entry_draft else {
            return;
        };
        ui.separator();
        ui.heading(if draft.original_date.is_some() {
            "Edit daily record"
        } else {
            "New daily record"
        });
        egui::Grid::new("entry_form").num_columns(2).show(ui, |ui| {
            ui.label("Date (YYYY-MM-DD)");
            ui.text_edit_singleline(&mut draft.date);
            ui.end_row();
            ui.label("Duty hours");
            hour_input(ui, &mut draft.duty, false);
            ui.end_row();
            ui.label("30-day adjustment");
            hour_input(ui, &mut draft.adjustment, true);
            ui.end_row();
            ui.label("Remarks");
            ui.text_edit_singleline(&mut draft.remarks);
            ui.end_row();
        });
        ui.label(RichText::new("Flight hours").strong());
        hours_form(ui, &mut draft.flight, "entry_hours");
        ui.label(RichText::new("Enter zero duty explicitly for a rest day. Adjustments affect the prototype 30-day flight total.").small().weak());
        ui.horizontal(|ui| {
            if ui.button("Save record").clicked() {
                self.save_entry();
            }
            if ui.button("Cancel").clicked() {
                self.entry_draft = None;
            }
        });
    }

    fn summary(&mut self, ui: &mut egui::Ui, today: NaiveDate) {
        title(
            ui,
            "30-day summary",
            "Daily values and totals for the 30 days before today.",
        );
        if self.data.people.is_empty() {
            ui.label("Add personnel and records to see the summary.");
            return;
        }
        egui::ScrollArea::horizontal().show(ui, |ui| {
            egui::Grid::new("summary")
                .striped(true)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    for h in ["Person", "Type", "14 days", "30 days", "Last rest"] {
                        ui.strong(h);
                    }
                    for days in 1..=30 {
                        ui.strong((today - Duration::days(days)).format("%m-%d").to_string());
                    }
                    ui.end_row();
                    for person in &self.data.people {
                        let (d14, f14) = person.summary_hours(today, 14);
                        let (d30, f30) = person.summary_hours(today, 30);
                        for flight in [false, true] {
                            if flight {
                                ui.label("");
                            } else {
                                ui.label(person_label(person, today));
                            }
                            ui.label(if flight { "Flight" } else { "Duty" });
                            ui.label(hours(if flight { f14 } else { d14 }));
                            ui.label(hours(if flight { f30 } else { d30 }));
                            ui.label(if flight {
                                String::new()
                            } else {
                                date_label(person.last_reset(today - Duration::days(1)))
                            });
                            for days in 1..=30 {
                                let date = today - Duration::days(days);
                                ui.label(
                                    person
                                        .entry(date)
                                        .map(|e| {
                                            hours(if flight { e.flight.total() } else { e.duty })
                                        })
                                        .unwrap_or_else(|| "—".into()),
                                );
                            }
                            ui.end_row();
                        }
                    }
                });
        });
        ui.label(RichText::new("— means no record; 0.0 is an explicitly recorded zero. Totals exclude today and do not apply reset adjustments.").small().weak());
    }

    fn experience(&self, ui: &mut egui::Ui, today: NaiveDate) {
        title(
            ui,
            "Experience report",
            "Flight experience and crew-selection values from local records.",
        );
        if self.data.people.is_empty() {
            ui.label("Add personnel and records to see the report.");
            return;
        }
        egui::ScrollArea::horizontal().show(ui, |ui| {
            egui::Grid::new("experience")
                .striped(true)
                .spacing([18.0, 9.0])
                .show(ui, |ui| {
                    for h in [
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
                        "Birth month",
                    ] {
                        ui.strong(h);
                    }
                    ui.end_row();
                    for p in &self.data.people {
                        let nvg_logged: f64 = p
                            .entries
                            .iter()
                            .filter(|e| e.date <= today)
                            .map(|e| e.flight.nvg)
                            .sum();
                        ui.label(&p.position);
                        ui.label(person_label(p, today));
                        ui.label(hours(p.total_flight(today)));
                        ui.label(hours(p.logged_flight(today)));
                        ui.label(hours(nvg_logged));
                        ui.label(p.crew_score(today).to_string());
                        ui.label(
                            p.nvd_crew_score(today)
                                .map_or_else(|| "—".into(), |score| score.to_string()),
                        );
                        ui.label(hours(p.total_nvg(today)));
                        ui.label(hours(p.previous_combat));
                        ui.label(hours(p.previous_combat + p.logged_flight(today)));
                        ui.label(date_label(p.last_nvg(today)));
                        ui.label(month_name(p.birth_month));
                        ui.end_row();
                    }
                });
        });
        ui.label(RichText::new("Logged hours correspond to the workbook's AOR columns. NVD scoring uses days since the last NVG flight instead of the date value used by the workbook; no score is shown without a recorded NVG flight.").small().weak());
    }

    fn safety_banner(&self, ui: &mut egui::Ui) {
        ui.colored_label(
            WARNING,
            "TESTING ONLY — NOT APPROVED FOR FLIGHT OR DUTY DECISIONS",
        );
        ui.label("Calculations, flags, and colors are unvalidated prototypes and may be incorrect. Do not use them for flight, duty, staffing, or other operational decisions.");
        ui.label("Colors are test indicators, not risk assessments. A green indicator does not mean safe or cleared.");
        ui.label("Records are stored as plain JSON without app-level access controls or an audit history. Do not enter controlled information unless the app and system are approved for it.");
        if let Some(error) = &self.error {
            ui.colored_label(Color32::LIGHT_RED, error);
        }
        if let Some(error) = &self.help_error {
            ui.colored_label(Color32::LIGHT_RED, error);
        }
        if let Some(notice) = &self.notice {
            ui.colored_label(ACCENT, notice);
        }
    }
}

impl eframe::App for TrackerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.navigation(ctx);
        egui::TopBottomPanel::top("safety")
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(49, 39, 27))
                    .inner_margin(10.0),
            )
            .show(ctx, |ui| {
                self.safety_banner(ui);
            });
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.storage.is_none() {
                ui.heading("Unable to open local data");
                ui.label("No changes can be made until the storage error above is resolved. Close any other running copy, then restart.");
                return;
            }
            let today = Local::now().date_naive();
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                match self.page {
                    Page::Dashboard => self.dashboard(ui, today),
                    Page::Personnel => self.personnel(ui, today),
                    Page::Summary => self.summary(ui, today),
                    Page::Experience => self.experience(ui, today),
                }
            });
            self.about_window(ctx);
        });
    }
}

fn title(ui: &mut egui::Ui, heading: &str, subtitle: &str) {
    ui.add_space(8.0);
    ui.heading(RichText::new(heading).size(27.0));
    ui.label(RichText::new(subtitle).weak());
    ui.add_space(12.0);
}

fn person_label(person: &Person, today: NaiveDate) -> RichText {
    let metrics = person.metrics(today);
    let (label, color) = if metrics.duty_flag || metrics.flight_flag {
        ("RED: test flag today", Color32::from_rgb(255, 132, 132))
    } else if (0..30).any(|days| person.entry(today - Duration::days(days)).is_none()) {
        (
            "YELLOW: incomplete records",
            Color32::from_rgb(255, 213, 92),
        )
    } else {
        (
            "GREEN: no test flag today",
            Color32::from_rgb(112, 218, 157),
        )
    };
    RichText::new(format!("{} - {label}", person.name)).color(color)
}

fn card(ui: &mut egui::Ui, label: &str, value: &str, color: Color32) {
    egui::Frame::new()
        .fill(Color32::from_rgb(28, 42, 62))
        .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(49, 66, 91)))
        .corner_radius(10.0)
        .inner_margin(16.0)
        .show(ui, |ui| {
            ui.set_min_width(150.0);
            ui.label(RichText::new(label).size(10.0).weak());
            ui.label(RichText::new(value).size(24.0).strong().color(color));
        });
}

fn hours(value: f64) -> String {
    format!("{value:.2}")
}

fn hour_input(ui: &mut egui::Ui, value: &mut f64, signed: bool) {
    let minimum = if signed { -100_000.0 } else { 0.0 };
    ui.add(
        egui::DragValue::new(value)
            .speed(0.1)
            .range(minimum..=100_000.0)
            .max_decimals(2),
    );
}

fn hours_form(ui: &mut egui::Ui, hours: &mut Hours, id: &str) {
    egui::Grid::new(id).num_columns(2).show(ui, |ui| {
        for (label, value) in [
            ("Day", &mut hours.day),
            ("Night", &mut hours.night),
            ("NVG", &mut hours.nvg),
            ("NVS", &mut hours.nvs),
            ("H / Wx", &mut hours.weather),
        ] {
            ui.label(label);
            hour_input(ui, value, false);
            ui.end_row();
        }
    });
}

fn date_label(date: Option<NaiveDate>) -> String {
    date.map_or_else(|| "—".into(), |d| d.to_string())
}

fn date_age(date: Option<NaiveDate>, today: NaiveDate) -> String {
    date.map_or_else(
        || "—".into(),
        |d| format!("{d} ({} days)", (today - d).num_days()),
    )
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

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Fighter Management Tracker",
        options,
        Box::new(|creation_context| Ok(Box::new(TrackerApp::new(&creation_context.egui_ctx)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_colored(mut view: impl FnMut(&mut egui::Ui)) -> Vec<(String, Color32)> {
        fn collect(shape: &egui::Shape, text: &mut Vec<(String, Color32)>) {
            match shape {
                egui::Shape::Text(shape) => {
                    if let Some(section) = shape.galley.job.sections.first() {
                        text.push((shape.galley.text().to_owned(), section.format.color));
                    }
                }
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        collect(shape, text);
                    }
                }
                _ => {}
            }
        }

        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1600.0, 1000.0),
            )),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| view(ui));
        });
        let mut text = Vec::new();
        for shape in &output.shapes {
            collect(&shape.shape, &mut text);
        }
        text
    }

    fn render_text(view: impl FnMut(&mut egui::Ui)) -> Vec<String> {
        render_colored(view)
            .into_iter()
            .map(|(text, _)| text)
            .collect()
    }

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
            about_open: false,
            about_error: None,
            guide_directory: None,
            help_error: None,
        }
    }

    #[test]
    fn help_opens_embedded_guide_and_reports_browser_errors() {
        let mut app = empty_test_app();
        app.error = Some("Storage is unavailable".into());
        let mut opened_path = None;
        app.open_help(|path| {
            let contents = std::fs::read(path)?;
            assert_eq!(contents, include_bytes!("user-guide.html"));
            opened_path = Some(std::path::PathBuf::from(path));
            Ok(())
        });
        assert!(app.help_error.is_none());
        let path = opened_path.unwrap();
        assert!(path.is_file());

        app.open_help(|_| Err(std::io::Error::other("No browser")));
        let banner = render_text(|ui| app.safety_banner(ui)).join("\n");
        assert!(banner.contains("Storage is unavailable"));
        assert!(banner.contains("Unable to open the user guide"));
        assert!(banner.contains("No browser"));

        std::fs::remove_file(&path).unwrap();
        app.open_help(|path| {
            assert!(std::path::Path::new(path).is_file());
            Ok(())
        });
        assert!(app.help_error.is_none());
        drop(app);
        assert!(!path.exists());
    }

    #[test]
    fn about_links_report_browser_errors_and_recover() {
        let mut app = empty_test_app();
        app.open_about_link(SPONSOR_URL, |url| {
            assert_eq!(url, "https://github.com/sponsors/ejms07");
            Err(std::io::Error::other("No browser"))
        });
        assert!(app.about_error.as_deref().unwrap().contains("No browser"));
        app.open_about_link(GITHUB_URL, |url| {
            assert_eq!(url, "https://github.com/ejms07");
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
        let yellow = render_colored(|ui| {
            ui.label(person_label(&person, today));
        });
        assert!(yellow.contains(&(
            "Test person - YELLOW: incomplete records".into(),
            Color32::from_rgb(255, 213, 92),
        )));
        person.entries.push(Entry {
            date: today - Duration::days(29),
            duty: 0.0,
            flight: Hours::default(),
            adjustment: 0.0,
            remarks: String::new(),
        });
        let green = render_colored(|ui| {
            ui.label(person_label(&person, today));
        });
        assert!(green.contains(&(
            "Test person - GREEN: no test flag today".into(),
            Color32::from_rgb(112, 218, 157),
        )));
        person.entries.pop();
        person.entries[0].duty = 13.0;
        let red = render_colored(|ui| {
            ui.label(person_label(&person, today));
        });
        assert!(red.contains(&(
            "Test person - RED: test flag today".into(),
            Color32::from_rgb(255, 132, 132),
        )));
        person.entries[0].duty = 8.0;
        person.entries[0].flight.day = 7.0;
        person.entries[0].flight.night = 1.0;
        assert!(render_text(|ui| {
            ui.label(person_label(&person, today));
        })
        .contains(&"Test person - RED: test flag today".to_string()));
        person.entries.remove(0);
        let no_today = render_text(|ui| {
            ui.label(person_label(&person, today));
        });
        assert!(no_today.contains(&"Test person - YELLOW: incomplete records".to_string()));
    }

    #[test]
    fn entered_test_records_are_editable_and_used_in_calculated_views() {
        let dir = tempfile::tempdir().unwrap();
        let (storage, mut data) = Storage::open_at(dir.path().into()).unwrap();
        let date = NaiveDate::from_ymd_opt(2024, 1, 31).unwrap();
        data.people.push(Person {
            id: 1,
            name: "Entered person".into(),
            position: "PI".into(),
            birth_month: 0,
            previous_combat: 0.0,
            previous_flight: Hours::default(),
            entries: vec![
                Entry {
                    date: date - Duration::days(1),
                    duty: 8.0,
                    flight: Hours {
                        day: 3.0,
                        ..Hours::default()
                    },
                    adjustment: 0.0,
                    remarks: "Entered record".into(),
                },
                Entry {
                    date,
                    duty: 13.0,
                    flight: Hours {
                        day: 2.0,
                        ..Hours::default()
                    },
                    adjustment: 0.0,
                    remarks: String::new(),
                },
            ],
        });
        data.people.push(Person {
            id: 2,
            name: "Missing record".into(),
            position: "PC".into(),
            birth_month: 0,
            previous_combat: 0.0,
            previous_flight: Hours::default(),
            entries: vec![],
        });
        storage.save(&data).unwrap();
        let saved_before = std::fs::read(storage.path()).unwrap();
        let mut app = TrackerApp {
            storage: Some(storage),
            data,
            error: None,
            notice: None,
            selected: Some(1),
            page: Page::Dashboard,
            person_draft: None,
            entry_draft: None,
            confirm_person_delete: false,
            confirm_entry_delete: None,
            about_open: false,
            about_error: None,
            guide_directory: None,
            help_error: None,
        };
        let banner = render_text(|ui| app.safety_banner(ui)).join("\n");
        assert!(banner.contains("NOT APPROVED FOR FLIGHT OR DUTY DECISIONS"));
        assert!(banner.contains("TESTING ONLY"));
        assert!(banner.contains("not risk assessments"));
        assert!(banner.contains("green indicator does not mean safe"));
        let dashboard_lines = render_text(|ui| app.dashboard(ui, date));
        for label in ["TEST FLAGS TODAY", "NO RECORD TODAY"] {
            assert!(dashboard_lines
                .windows(2)
                .any(|pair| pair[0] == label && pair[1] == "1"));
        }
        let dashboard = dashboard_lines.join("\n");
        assert!(dashboard.contains("TEST FLAGS TODAY"));
        assert!(dashboard.contains("NO RECORD TODAY"));
        assert!(dashboard.contains("Entered person - RED: test flag today"));
        assert!(dashboard.contains("Missing record - YELLOW: incomplete records"));
        let personnel = render_text(|ui| app.personnel(ui, date)).join("\n");
        assert!(personnel.contains("DUTY TODAY"));
        assert!(personnel.contains("Entered record"));
        assert!(personnel.contains("Entered person - RED: test flag today"));
        let summary = render_text(|ui| app.summary(ui, date)).join("\n");
        assert!(summary.contains("Last rest"));
        assert!(summary.contains("Entered person - RED: test flag today"));
        assert!(summary.contains("8.00"));
        let experience = render_text(|ui| app.experience(ui, date)).join("\n");
        assert!(experience.contains("Crew score"));
        assert!(experience.contains("Entered person - RED: test flag today"));
        assert!(experience.contains("5.00"));
        assert_eq!(
            std::fs::read(app.storage.as_ref().unwrap().path()).unwrap(),
            saved_before
        );
        let entry = app.selected_person().unwrap().entry(date).unwrap().clone();
        app.entry_draft = Some(EntryDraft::from_entry(&entry));
        app.entry_draft.as_mut().unwrap().duty = 8.0;
        app.save_entry();
        assert!(render_text(|ui| app.dashboard(ui, date))
            .join("\n")
            .contains("Entered person - YELLOW: incomplete records"));
        drop(app);
        let (_, reloaded) = Storage::open_at(dir.path().into()).unwrap();
        assert_eq!(reloaded.people[0].entry(date).unwrap().duty, 8.0);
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
            person_draft: Some(PersonDraft::new()),
            entry_draft: None,
            confirm_person_delete: false,
            confirm_entry_delete: None,
            about_open: false,
            about_error: None,
            guide_directory: None,
            help_error: None,
        };
        app.person_draft.as_mut().unwrap().name = "Example".into();
        app.save_person();
        assert_eq!(app.data.people.len(), 1);
        let date = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let mut draft = EntryDraft::new(date);
        draft.duty = 8.0;
        draft.flight.day = 3.25;
        app.entry_draft = Some(draft);
        app.save_entry();
        assert_eq!(app.selected_person().unwrap().entries.len(), 1);
        app.entry_draft = Some(EntryDraft::new(date));
        app.save_entry();
        assert!(app.error.as_ref().unwrap().contains("already exists"));
        assert_eq!(app.selected_person().unwrap().entries[0].flight.day, 3.25);
        let saved = app.selected_person().unwrap().entries[0].clone();
        app.entry_draft = Some(EntryDraft::from_entry(&saved));
        app.entry_draft.as_mut().unwrap().date = "2024-01-02".into();
        app.save_entry();
        assert_eq!(
            app.selected_person().unwrap().entries[0].date,
            date + Duration::days(1)
        );

        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.dashboard(ui, date);
                app.personnel(ui, date);
                app.summary(ui, date);
                app.experience(ui, date);
            });
        });
        drop(app);
        let (_, reloaded) = Storage::open_at(dir.path().into()).unwrap();
        assert_eq!(reloaded.people[0].entries[0].flight.day, 3.25);
        assert_eq!(reloaded.people[0].entries[0].date.to_string(), "2024-01-02");
    }

    #[test]
    fn positions_are_selected_from_list_without_losing_legacy_values() {
        let dir = tempfile::tempdir().unwrap();
        let (storage, mut data) = Storage::open_at(dir.path().into()).unwrap();
        data.people.push(Person {
            id: 1,
            name: "Example".into(),
            position: "Legacy".into(),
            birth_month: 0,
            previous_combat: 0.0,
            previous_flight: Hours::default(),
            entries: vec![],
        });
        storage.save(&data).unwrap();
        let draft = PersonDraft::from_person(&data.people[0]);
        let mut app = TrackerApp {
            storage: Some(storage),
            data,
            error: None,
            notice: None,
            selected: Some(1),
            page: Page::Personnel,
            person_draft: Some(draft),
            entry_draft: None,
            confirm_person_delete: false,
            confirm_entry_delete: None,
            about_open: false,
            about_error: None,
            guide_directory: None,
            help_error: None,
        };
        app.save_person();
        assert!(app.error.as_ref().unwrap().contains("Select a position"));
        assert_eq!(app.selected_person().unwrap().position, "Legacy");

        for position in [
            "CE", "PC", "PI", "IP", "FI", "SI", "OR", "SP", "MO", "IE", "MTP",
        ] {
            let mut draft = PersonDraft::from_person(app.selected_person().unwrap());
            draft.position = position.into();
            app.person_draft = Some(draft);
            app.save_person();
            assert!(app.error.is_none());
            assert_eq!(app.selected_person().unwrap().position, position);
        }
        drop(app);
        let (_, reloaded) = Storage::open_at(dir.path().into()).unwrap();
        assert_eq!(reloaded.people[0].position, "MTP");
    }
}

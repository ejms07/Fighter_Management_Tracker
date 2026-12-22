use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Hours {
    pub day: f64,
    pub night: f64,
    pub nvg: f64,
    pub nvs: f64,
    pub weather: f64,
}

impl Hours {
    pub fn total(&self) -> f64 {
        round_hours(self.day + self.night + self.nvg + self.nvs + self.weather)
    }

    fn values(&self) -> [f64; 5] {
        [self.day, self.night, self.nvg, self.nvs, self.weather]
    }

    pub fn valid(&self) -> bool {
        self.values().iter().all(|v| valid_hours(*v) && *v >= 0.0)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Entry {
    pub date: NaiveDate,
    pub duty: f64,
    pub flight: Hours,
    pub adjustment: f64,
    pub remarks: String,
}

impl Entry {
    pub fn validate(&self) -> Result<(), String> {
        if !(1900..=9999).contains(&self.date.year()) {
            return Err("The record date must be between 1900 and 9999.".into());
        }
        if !valid_hours(self.duty) || !(0.0..=24.0).contains(&self.duty) {
            return Err(
                "Duty hours must be between 0 and 24, with at most two decimal places.".into(),
            );
        }
        if !self.flight.valid() || self.flight.values().iter().any(|v| *v > self.duty) {
            return Err(
                "Each flight category must have at most two decimal places, be non-negative, and not exceed duty hours.".into(),
            );
        }
        if !valid_hours(self.adjustment) || self.adjustment > self.duty {
            return Err("The reset adjustment must be between -100000 and duty hours, with at most two decimal places.".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Person {
    pub id: u64,
    pub name: String,
    pub position: String,
    pub birth_month: u32,
    pub previous_combat: f64,
    pub previous_flight: Hours,
    pub entries: Vec<Entry>,
}

impl Person {
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("Enter a name.".into());
        }
        if self.birth_month > 12 {
            return Err("Birth month must be between 1 and 12, or unspecified.".into());
        }
        if !valid_hours(self.previous_combat)
            || self.previous_combat < 0.0
            || !self.previous_flight.valid()
        {
            return Err(
                "Previous hours must be between 0 and 100000, with at most two decimal places."
                    .into(),
            );
        }
        let mut dates = std::collections::BTreeSet::new();
        for entry in &self.entries {
            entry.validate()?;
            if !dates.insert(entry.date) {
                return Err("A person cannot have two records for the same date.".into());
            }
        }
        Ok(())
    }

    pub fn entry(&self, date: NaiveDate) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.date == date)
    }

    pub fn total_flight(&self, through: NaiveDate) -> f64 {
        round_hours(
            self.previous_flight.total()
                + self
                    .entries
                    .iter()
                    .filter(|e| e.date <= through)
                    .map(|e| e.flight.total())
                    .sum::<f64>(),
        )
    }

    pub fn logged_flight(&self, through: NaiveDate) -> f64 {
        round_hours(
            self.entries
                .iter()
                .filter(|e| e.date <= through)
                .map(|e| e.flight.total())
                .sum(),
        )
    }

    pub fn total_nvg(&self, through: NaiveDate) -> f64 {
        round_hours(
            self.previous_flight.nvg
                + self
                    .entries
                    .iter()
                    .filter(|e| e.date <= through)
                    .map(|e| e.flight.nvg)
                    .sum::<f64>(),
        )
    }

    pub fn last_flight(&self, through: NaiveDate) -> Option<NaiveDate> {
        self.entries
            .iter()
            .filter(|e| e.date <= through && e.flight.total() > 0.0)
            .map(|e| e.date)
            .max()
    }

    pub fn last_nvg(&self, through: NaiveDate) -> Option<NaiveDate> {
        self.entries
            .iter()
            .filter(|e| e.date <= through && e.flight.nvg > 0.0)
            .map(|e| e.date)
            .max()
    }

    pub fn last_nvs(&self, through: NaiveDate) -> Option<NaiveDate> {
        self.entries
            .iter()
            .filter(|e| e.date <= through && e.flight.nvs > 0.0)
            .map(|e| e.date)
            .max()
    }

    pub fn last_reset(&self, through: NaiveDate) -> Option<NaiveDate> {
        self.entries
            .iter()
            .filter(|e| e.date <= through && e.duty == 0.0)
            .map(|e| e.date)
            .max()
    }

    pub fn metrics(&self, date: NaiveDate) -> Metrics {
        let start14 = date - Duration::days(13);
        let start30 = date - Duration::days(29);
        let last_zero = self
            .entries
            .iter()
            .filter(|e| e.date >= start14 && e.date <= date && e.duty == 0.0)
            .map(|e| e.date)
            .max();
        let double_reset = self
            .entries
            .iter()
            .filter(|e| e.date >= start30 && e.date <= date && e.duty == 0.0)
            .filter(|e| {
                self.entry(e.date - Duration::days(1))
                    .is_some_and(|prev| prev.duty == 0.0)
            })
            .map(|e| e.date)
            .max();
        let duty14_start = last_zero.map_or(start14, |d| d.max(start14));
        let duty30_start = double_reset.map_or(start30, |d| d.max(start30));
        let in_window = |e: &&Entry, start| e.date >= start && e.date <= date;
        let duty14 = round_hours(
            self.entries
                .iter()
                .filter(|e| in_window(e, duty14_start))
                .map(|e| e.duty)
                .sum(),
        );
        let duty30 = round_hours(
            self.entries
                .iter()
                .filter(|e| in_window(e, duty30_start))
                .map(|e| e.duty)
                .sum(),
        );
        let flight14 = round_hours(
            self.entries
                .iter()
                .filter(|e| in_window(e, start14))
                .map(|e| e.flight.total())
                .sum(),
        );
        let flight30 = round_hours(
            self.entries
                .iter()
                .filter(|e| in_window(e, start30))
                .map(|e| e.flight.total() + e.adjustment)
                .sum(),
        );
        let monthly_flight = round_hours(
            self.entries
                .iter()
                .filter(|e| {
                    e.date <= date && e.date.year() == date.year() && e.date.month() == date.month()
                })
                .map(|e| e.flight.total())
                .sum(),
        );
        let entry = self.entry(date);
        let daily_duty = entry.map_or(0.0, |e| e.duty);
        let daily_flight = entry.map_or(0.0, |e| e.flight.total());
        let duty_flag =
            entry.is_some_and(|_| daily_duty > 12.0 || duty14 > 120.0 || duty30 > 360.0);
        let flight_flag = entry.is_some_and(|e| {
            e.flight.nvg > 5.0
                || e.flight.nvs > 5.0
                || daily_flight > 8.0
                || flight14 > 60.0
                || flight30 > 90.0
                || ((e.flight.night > 0.0 || e.flight.nvg > 0.0 || e.flight.nvs > 0.0)
                    && daily_flight > 6.0)
        });
        Metrics {
            daily_duty,
            duty14,
            duty30,
            daily_flight,
            flight14,
            flight30,
            monthly_flight,
            duty_flag,
            flight_flag,
        }
    }

    pub fn summary_hours(&self, today: NaiveDate, days: i64) -> (f64, f64) {
        let start = today - Duration::days(days);
        let (duty, flight) = self
            .entries
            .iter()
            .filter(|e| e.date >= start && e.date < today)
            .fold((0.0, 0.0), |(duty, flight), e| {
                (duty + e.duty, flight + e.flight.total())
            });
        (round_hours(duty), round_hours(flight))
    }

    pub fn flag_count(&self, through: NaiveDate) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.date <= through)
            .map(|entry| {
                let metrics = self.metrics(entry.date);
                usize::from(metrics.duty_flag) + usize::from(metrics.flight_flag)
            })
            .sum()
    }

    pub fn crew_score(&self, date: NaiveDate) -> u8 {
        let total = self.total_flight(date);
        let logged = self.logged_flight(date);
        let base = if total < 500.0 {
            5
        } else if total < 1000.0 {
            4
        } else if total < 2000.0 {
            3
        } else {
            2
        };
        base - if logged < 25.0 {
            0
        } else if logged < 50.0 {
            1
        } else {
            2
        }
    }

    pub fn nvd_crew_score(&self, date: NaiveDate) -> Option<i32> {
        let age = (date - self.last_nvg(date)?).num_days();
        let nvg = self.total_nvg(date);
        let experience = if nvg >= 200.0 {
            5
        } else if nvg < 25.0 {
            0
        } else {
            (nvg / 50.0).floor() as i32 + 1
        };
        let currency = if age > 60 {
            4
        } else if age == 0 {
            0
        } else {
            ((age + 14) / 15 - 1) as i32
        };
        Some(4 - experience + currency)
    }
}

fn valid_hours(value: f64) -> bool {
    value.is_finite()
        && value.abs() <= 100_000.0
        && ((value * 100.0).round() - value * 100.0).abs() < 0.000_001
}

fn round_hours(value: f64) -> f64 {
    let rounded = (value * 100.0).round() / 100.0;
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

#[derive(Debug)]
pub struct Metrics {
    pub daily_duty: f64,
    pub duty14: f64,
    pub duty30: f64,
    pub daily_flight: f64,
    pub flight14: f64,
    pub flight30: f64,
    pub monthly_flight: f64,
    pub duty_flag: bool,
    pub flight_flag: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Data {
    pub version: u32,
    pub people: Vec<Person>,
}

impl Default for Data {
    fn default() -> Self {
        Self {
            version: 1,
            people: Vec::new(),
        }
    }
}

impl Data {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err(format!("Unsupported data version {}.", self.version));
        }
        let mut ids = std::collections::BTreeSet::new();
        for person in &self.people {
            person.validate()?;
            if person.id == 0 || !ids.insert(person.id) {
                return Err("Personnel identifiers must be unique and nonzero.".into());
            }
        }
        Ok(())
    }

    pub fn next_id(&self) -> Result<u64, String> {
        self.people
            .iter()
            .map(|p| p.id)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| "No more personnel identifiers are available.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2024, 1, day).unwrap()
    }
    fn person() -> Person {
        Person {
            id: 1,
            name: "Test".into(),
            position: "PI".into(),
            birth_month: 0,
            previous_combat: 0.0,
            previous_flight: Hours::default(),
            entries: Vec::new(),
        }
    }
    fn entry(day: u32, duty: f64, flight: f64) -> Entry {
        Entry {
            date: date(day),
            duty,
            flight: Hours {
                day: flight,
                ..Hours::default()
            },
            adjustment: 0.0,
            remarks: String::new(),
        }
    }

    #[test]
    fn windows_reset_only_on_explicit_consecutive_rest_days() {
        let mut p = person();
        p.entries = vec![entry(1, 10.0, 4.0), entry(2, 0.0, 0.0), entry(3, 10.0, 4.0)];
        let m = p.metrics(date(3));
        assert_eq!((m.duty14, m.duty30), (10.0, 20.0));
        p.entries.push(entry(4, 0.0, 0.0));
        p.entries.push(entry(5, 0.0, 0.0));
        p.entries.push(entry(6, 8.0, 3.0));
        let m = p.metrics(date(6));
        assert_eq!((m.duty14, m.duty30, m.flight14), (8.0, 8.0, 11.0));
    }

    #[test]
    fn rolling_windows_and_summary_have_distinct_date_boundaries() {
        let mut p = person();
        p.entries = vec![entry(1, 8.0, 2.0), entry(2, 8.0, 3.0), entry(15, 8.0, 4.0)];
        let m = p.metrics(date(15));
        assert_eq!(m.flight14, 7.0);
        assert_eq!(m.flight30, 9.0);
        assert_eq!(p.summary_hours(date(15), 14), (16.0, 5.0));
    }

    #[test]
    fn workbook_thresholds_and_night_rule_use_strict_comparisons() {
        let mut p = person();
        let mut e = entry(1, 12.0, 6.0);
        e.flight.night = 0.1;
        p.entries.push(e);
        let m = p.metrics(date(1));
        assert!(!m.duty_flag);
        assert!(m.flight_flag);
        p.entries[0].duty = 12.1;
        assert!(p.metrics(date(1)).duty_flag);
    }

    #[test]
    fn duplicate_dates_and_invalid_hours_are_rejected() {
        let mut p = person();
        p.entries = vec![entry(1, 5.0, 2.0), entry(1, 6.0, 2.0)];
        assert!(p.validate().is_err());
        p.entries.pop();
        p.entries[0].flight.day = 6.0;
        assert!(p.validate().is_err());
        p.entries[0].flight.day = 2.001;
        assert!(p.validate().is_err());
    }

    #[test]
    fn experience_scores_use_boundaries_and_known_nvg_dates() {
        let mut p = person();
        assert_eq!(p.nvd_crew_score(date(1)), None);
        p.previous_flight.day = 500.0;
        assert_eq!(p.crew_score(date(1)), 4);
        let mut e = entry(1, 10.0, 0.0);
        e.flight.nvg = 5.0;
        p.entries.push(e);
        assert_eq!(p.nvd_crew_score(date(1)), Some(4));
        assert_eq!(p.nvd_crew_score(date(16)), Some(4));
        assert_eq!(p.nvd_crew_score(date(17)), Some(5));
        let after_sixty = NaiveDate::from_ymd_opt(2024, 3, 2).unwrap();
        assert_eq!(p.nvd_crew_score(after_sixty), Some(8));
    }

    #[test]
    fn missing_daily_record_does_not_create_a_flag_or_reset() {
        let mut p = person();
        for day in 1..=11 {
            p.entries.push(entry(day, 12.0, 0.0));
        }
        let m = p.metrics(date(12));
        assert_eq!(m.duty14, 132.0);
        assert!(!m.duty_flag);
        assert_eq!(p.last_reset(date(12)), None);
    }

    #[test]
    fn flag_count_counts_duty_and_flight_independently() {
        let mut p = person();
        let mut e = entry(1, 13.0, 8.5);
        e.flight.nvg = 0.1;
        p.entries.push(e);
        assert_eq!(p.flag_count(date(1)), 2);
    }

    #[test]
    fn decimal_addition_does_not_create_a_false_threshold_flag() {
        let mut p = person();
        for day in 1..=7 {
            p.entries.push(entry(day, 8.0, 7.45));
        }
        p.entries.push(entry(8, 8.0, 7.85));
        let metrics = p.metrics(date(8));
        assert_eq!(metrics.flight14, 60.0);
        assert!(!metrics.flight_flag);
    }
}

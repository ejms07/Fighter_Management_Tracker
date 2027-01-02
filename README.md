# Fighter Management Tracker

Current version: **0.1.0-preview.5**.

A standalone Rust desktop tracker built with **Slint 1.19.1** for Windows,
macOS, and Linux. It does not
open or require an Excel workbook. Start with an empty roster, add personnel,
and record duty and flight hours. Data stays on the local computer.

**Testing only; not approved for operational use.** The source workbook contains
inconsistent labels, formulas, and date ranges. Calculations, flags, colors,
and reports use entered test records but have not been independently validated.
Do not use the app for flight, duty, staffing, or other operational decisions.

Records are stored as plain JSON. The app does not provide app-level access
controls or an audit history, and its daily totals do not capture duty start and
end times. Do not enter controlled information unless both the app and system
are approved for it.

## Features

- Add, edit, and delete personnel and daily records, including day, night, NVG,
  NVS, H/Wx, duty, a signed reset adjustment, and remarks.
- Enter previous flight hours, previous combat hours, position, and birth month.
- The overview, personnel metrics, 30-day summary, and experience report use
  the entered records and are available for testing only.
- Names show test indicators: **red** means a current prototype duty or flight
  flag; **yellow** means no current flag and at least one missing daily record
  in the 30 days including today; **green** means no current flag and a record
  for each of those 30 days. Red takes precedence over missing records. The
  indicators are not risk assessments; green does not mean safe or cleared.
  The completeness check verifies only record presence, not correctness.
- Use **About** to see the version and links to the GitHub profile and GitHub
  Sponsors. On Windows x64 and ARM64, the app checks GitHub Releases at
  startup; About also provides **Check for updates** and, when a newer matching
  portable release is found, **Install update**. Updates preserve the separate
  local JSON data file and restart the app after replacement. Other platforms
  compile and run without the automatic updater. Updates from the public
  repository require no GitHub token. An optional `GH_TOKEN` or `GITHUB_TOKEN`
  is accepted from the launching environment for authenticated GitHub access
  but is never stored or embedded. Use **Help** to open the offline HTML user guide in the default
  browser. The guide is embedded in the app and its temporary browser copy is
  available while the app remains open. The GitHub links require a connection.
- Save changes immediately to a local JSON file. The overview shows its path.
  Close the app before copying that file for a backup. Only one app instance can
  write to a data directory at a time; invalid data is not overwritten.

The app starts empty; it does not import the workbook's existing personnel or
history. Record a zero-duty day explicitly. A missing day is not a rest day.
Choose a position from CE, PC, PI, IP, FI, SI, OR, SP, MO, IE, or MTP. Existing
profiles with another position retain it until edited; choose a listed position
when saving those profiles.
Hours support up to two decimal places. Each flight category may not exceed the
day's duty hours, matching the workbook's input validation.

## Unvalidated calculation notes

The following describes the prototype test logic, not approved rules. It must
not be used for operational decisions without an authoritative policy, resolved
reset and time-boundary requirements, representative acceptance cases, and
independent verification and operational approval.

- Current windows included the selected day. Duty used up to 14 calendar days
  after the last recorded zero-duty day and up to 30 days after the last pair of
  consecutive recorded zero-duty days. Missing dates do not trigger a reset.
- A current flag is only calculated when a record exists for today. Missing
  records can make totals and flags incomplete; the overview separately shows
  how many people have no record today.
- Flight windows use the latest 14 and 30 calendar days. Signed adjustments on
  records inside the 30-day window are added to the 30-day flight total.
- The 30-day summary instead shows the 14 and 30 days *before* today, without
  reset adjustments. A dash means no record, not zero.
- The source labels some columns “10 Day” while their formulas sum 14 days. The
  app calls these windows 14-day windows. It uses the formula's duty-30 flag
  threshold of **greater than 360**, not the workbook header's 336.
- Workbook flags are represented by these strict comparisons: duty over 12 in a
  day, 120 in 14 days, or 360 in 30 days; flight over 8 in a day, 60 in 14
  days, or 90 in adjusted 30 days; NVG or NVS over 5 in a day; or total daily
  flight over 6 when night, NVG, or NVS flight is recorded.
- The workbook's flight reset formulas change partway through its fixed date
  grid. The app uses the consistent window and adjustment rules above instead.
  Its derived flag count is not a verified match for the workbook's extension
  counter; the countdown is not reproduced.
- Logged flight represents the workbook's AOR flight total. The NVD score uses
  days since the last recorded NVG flight because the workbook's report passes a
  date into a formula expecting days. It is unavailable without an NVG date.
  Neither this interpretation nor the resulting score is operationally validated.

## Build and run

Install Rust 1.100.1 (the verified toolchain) and the native build prerequisites
for your platform, then run:

```text
cargo build --release
```

The executable is written to `target/release` (with an `.exe` extension on
Windows) and does not require the Rust toolchain to run. It still relies on
platform-provided operating system and graphics components. Slint 1.19.1 is
the current stable UI version selected for compatibility with Rust 1.100.1;
`ui/app.slint` is compiled by `build.rs` using `slint-build`. Linux builds may
require development packages for native windowing dependencies, and the
executable may need `chmod +x` after copying it to Linux. Windows x64 has been
smoke-tested. Windows ARM64 and Linux x64 have been cross-built but not tested
on their target systems. macOS has not been built or tested.

## License

This project is licensed under the MIT License. See [LICENSE](LICENSE).

Prebuilt Windows x64 and ARM64 single-file executables are published on the
[GitHub Releases](https://github.com/ejms07/Fighter_Management_Tracker/releases)
page, packaged as `Fighter_Management_Tracker-<version>-windows-x64.zip` or
`...-arm64.zip`. The in-app updater accepts only the exact root executable
inside the ZIP for the running architecture and reports network, archive,
download, and installation errors. If replacement cannot be completed, keep
the existing installation and download a release manually. Release checks use
the public GitHub API and release assets; no credential is required.
The Windows release builds statically link the MSVC runtime; they still
depend on Windows and its graphics components. The embedded user guide does
not require a separate file.

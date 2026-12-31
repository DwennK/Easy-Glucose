<p align="center"><img src="assets/icon.png" alt="" width="86"></p>
<h1 align="center">Easy Glucose</h1>
<p align="center">Follow your glucose in a compact desktop window, a floating widget, the MacBook notch, or the macOS menu bar.</p>
<p align="center"><a href=".github/workflows/build.yml"><img src="https://github.com/DwennK/Easy-Glucose/actions/workflows/build.yml/badge.svg" alt="Native builds and tests"></a> · Rust + GPUI · macOS and Windows · <a href="LICENSE">MIT License</a></p>

<p align="center"><a href="#download">Download</a> · <a href="#try-the-demo">Try the demo</a> · <a href="#three-views">Explore the views</a> · <a href="#detected-patterns">Detected patterns</a> · <a href="#connect-a-data-source">Connect a data source</a> · <a href="#build-from-source">Build from source</a></p>

<p align="center"><img src="docs/images/dashboard.png" width="720" alt="Easy Glucose showing a simulated glucose reading, a trend arrow and 12 hours of history in mmol/L."></p>

## Download

Choose the download for your computer from the [latest release](https://github.com/DwennK/Easy-Glucose/releases/latest).

| Platform | Download | Open |
| --- | --- | --- |
| Mac with Apple silicon | [macOS ARM64](https://github.com/DwennK/Easy-Glucose/releases/latest/download/Easy-Glucose-aarch64-apple-darwin.zip) | Unzip and move **Easy Glucose.app** to Applications. |
| Mac with an Intel processor | [macOS Intel](https://github.com/DwennK/Easy-Glucose/releases/latest/download/Easy-Glucose-x86_64-apple-darwin.zip) | Unzip and move **Easy Glucose.app** to Applications. |
| Windows x64 installer | [Easy Glucose Setup](https://github.com/DwennK/Easy-Glucose/releases/latest/download/Easy-Glucose-Setup.exe) | Run the installer. |
| Windows x64 portable | [Windows x64](https://github.com/DwennK/Easy-Glucose/releases/latest/download/Easy-Glucose-x86_64-pc-windows-msvc.zip) | Extract the entire archive and run the app from the extracted folder. |

**Updating Easy Glucose** — Open **Settings → Advanced → Updates**, choose **Check for updates**, then **Install and restart**. If your build has no update controls, quit Easy Glucose and install the download for your platform. Version 2 uses your existing settings and local history.

The macOS apps are ad hoc signed and have not been notarized by Apple. The Windows executable is unsigned.

## Try the demo

Open Easy Glucose and choose **Try the demo** on the welcome screen, or find it under **Settings → Advanced**. Both screenshots use the built-in demo with fictional readings.

To run the demo from source, install Rust via rustup and your platform’s build tools, then run:

```sh
git clone https://github.com/DwennK/Easy-Glucose.git
cd Easy-Glucose
cargo run --release --locked -- --demo
```

To view your own readings, open **Settings → Sources**, choose your provider and sign in. Easy Glucose shows how old each reading is. Use it as a secondary display and rely on your sensor’s official app for alarms and treatment decisions.

In **Settings → Alerts**, enable the events you want on this computer and choose a sound and playback intensity for each. Each alert defaults to its Dexcom G7 sound. Soft, Medium, and Intense play three distinct recordings. Select **Listen** to preview a sound or import a personal WAV. Sound names follow the app’s selected language. Desktop alerts use readings received while Easy Glucose is running. The demo supports sound previews.

## Three views

**Dashboard.** Open **My glucose** for your latest reading and history. Use **Statistics** to compare periods and [track recurring patterns](#detected-patterns). Open **Settings** to manage your sources and display.

**Floating widget.** Select **Floating window** to show or hide it. Drag by the reading or toolbar, use the hour button to cycle through periods, or click the arrow to return to the dashboard.

<p align="center"><img src="docs/images/widget.png" width="320" alt="Floating GPUI widget showing a simulated reading with a trend arrow, time, change and chart."></p>

**macOS primary display.** Open **Settings → Display → Primary display** to choose one location. The previews use a sample reading in your selected unit.

| Mode | With a camera notch | Without a camera notch |
| --- | --- | --- |
| Automatic (default) | Notch | Menu bar reading |
| Menu bar | Menu bar reading | Menu bar reading |
| Notch | Notch | Menu bar icon only |
| Icon only | Menu bar icon only | Menu bar icon only |

Automatic follows display changes, including closing the laptop while using an external monitor. Upgrades select Automatic if the notch was previously enabled and Menu bar otherwise. **Additional displays** controls the floating window, dashboard at startup and WidgetKit sharing where available.

**Menu bar.** Choose the value alone, add the trend, or include the unit or recent change alongside the trend. Click the reading or icon for a compact preview. Press Esc or click outside to close it.

**MacBook notch.** Click to open the dashboard. Hover to see history and change the period. Choose whether to show the trend, recent change and range color. Older readings always show a clock instead of the trend and change. Hover expansion and brief expansion on alerts can each be disabled independently of alerts. The animation respects Reduce Motion and the battery setting.

Choose **3, 6, 12, or 24 hours** in the history chart. The dashboard, widget and menu bar preview share the selected period. Each dot is a sensor reading. Red dots fall below your low guide and amber dots rise above your high guide. Gaps in the data remain visible. Hover over a chart to inspect a reading and its time.

The dashboard shows the latest value and trend arrow on the left. On the right, the change compares the last two readings when they are close enough in time. Readings at least ten minutes old are marked as stale, even when the connection is working.

On Windows, turn on **Show glucose above the clock** in Display settings or the system tray menu. The translucent widget shows the latest reading, its age, and the change since the previous reading when available. Drag the reading to move it anywhere on the primary screen, including over the taskbar. The app remembers its position. Click the reading to open the graph.

Right-click the notch or menu bar item on macOS, or open the Windows system tray menu to access the main window, settings, and floating widget, or to quit the app.

## Customize your floating widget

Open **Settings → Display**. The app remembers your widget layout. The Windows clock overlay has separate controls.

- **Minimal mode** shows just the value and trend arrow. Demo and stale readings remain labeled. A stale reading hides the trend arrow and change.
- **Background opacity** adjusts the surface without fading the text. Set it to 0% and turn off blur for a completely clear background. Enabling blur on an opaque background starts at 55%. Native blur depends on macOS or Windows 11 backdrop support and system transparency settings. Without it the background keeps its selected opacity.
- **Expand on hover** temporarily reveals the full chart and details. Moving away restores your layout. In full mode, choose the toolbar, trend, unit, measurement time, age, change and chart under **Widget contents**.
- **Click through widget** sends clicks to the window underneath. With **Expand on hover** also enabled, native mouse events trigger layout only when the pointer crosses the widget edge. A timer is used if event registration fails. To move the widget again, turn it off in Display settings or right-click the notch, menu bar item or system tray icon and uncheck it.
- Drag near a work area edge to snap into place. With multiple displays, choose a display to restore its saved size and position, or drag to a new location. A missing display temporarily falls back to the primary one.
- **Reduce effects on battery** is on by default. Battery power temporarily disables backdrop blur and chart halos and limits drag updates to about 30 per second. Plugging in restores your preferences. Source polling and alerts keep their normal schedules.

The dashboard, preview and floating widget share cached chart geometry. Windows reported as hidden by the OS skip scheduled repaints and redraw when shown again. macOS also detects fully covered windows.

## macOS desktop and Notification Center

The [signed WidgetKit build](#building-with-widgetkit) includes a small native widget. Open **Settings → Display → Share the latest reading with WidgetKit**, then add **Easy Glucose** from the macOS widget gallery. Sharing is off by default. Adding widgets to the desktop requires macOS 14 or later.

Only the latest formatted reading, trend, unit, measurement and expiry times, and display labels are shared in the local App Group. Disabling sharing, disconnecting or clearing the history removes the snapshot. Isolated profiles using `EASY_GLUCOSE_DATA_DIR` cannot publish to the group.

Check the measurement time. [macOS controls widget refreshes](https://developer.apple.com/documentation/widgetkit/keeping-a-widget-up-to-date/) and may show an earlier snapshot even after a change. The timeline schedules the value and trend to disappear ten minutes after measurement. Use the app for the most recent sync and keep it running to receive updates.

## Statistics and exports

Open **Statistics** in the dashboard toolbar. Select Today, 7, 14, 30, 90 or 365 calendar days including today, or choose two dates within the last 366 days. The current day ends at the time of the report. For these selections, Previous period shifts both boundaries back by the selected number of calendar days, preserving the local cut-off time. **Month, Quarter and Year** compare the last completed calendar period with the one before it, including months of unequal length and leap years. Use the arrows to explore older periods. Night covers 00:00–06:00 local time. Each hourly point is the average for that hour across the selected days. Hover for details. Darker calendar cells indicate more observed time in range. Gray cells and dashes mean unavailable data.

Statistics use the active source’s local history. Check **Settings → Advanced** for the retention period (90 days on new installations). Longer periods can contain gaps, especially for the previous period. Increasing retention cannot recover deleted readings. Demo mode includes 90 simulated days.

- The range includes both chart guides. Between consecutive samples at most 7 min 30 s apart, elapsed time is assigned to the first reading and clipped to the selected window. Longer gaps and time beyond the last reading are excluded. Sparse streams can therefore have readings but zero covered time.
- Low, in-range and high percentages divide by the covered time. Coverage divides that time by the entire elapsed window, including gaps and missing days. Check coverage before comparing periods. This is a local estimate, not the sensor’s reported uptime.
- Mean and coefficient of variation (100 × population standard deviation / mean) use numeric readings, one vote each. CV needs at least two readings. Sensor limits count toward time only if they establish a definite zone.
- **Export → PDF** saves the summary, comparison, nightly and hourly statistics and daily table. **CSV** includes summary rows, selected readings, offsets and clipped intervals. A carry_in row records an interval crossing the start without disclosing the earlier value. Raw measurements and guides use mg/dL, means use the selected unit, and durations use seconds. Times are start-inclusive and end-exclusive. Both files contain health information and are saved locally without encryption.

### Detected patterns

Open **Statistics → Detected patterns** just below the time-in-range summary. To try it with 90 days of fictional readings, [run the demo from source](#try-the-demo). This feature was added after v2.2.0.

1. **Choose a period.** Start with **7 days** or **14 days**. Up to three patterns appear automatically. Choose **Show all** if more are available.
2. **Expand a pattern.** Each gray curve represents one day. The blue line shows the median wherever at least three days have readings. Hover over a curve to see the date and value. The figures below the chart cover the shaded time window.
3. **Select Track pattern** to pin that time window and see up to four weeks ending on the last selected date. For hourly patterns, a check means the pattern occurred, a blank means it did not, and a dash means there was too little data. Hover over a day for its mean and time in range.

For example, **Nighttime lows · 03:00–05:00 · 5 / 6 days** means that five of the six days with enough data had at least 15 consecutive minutes below your low guide in that window. If you selected seven days, one day had too little data to count.

**Weekly tracking** uses the history already on this computer. To build up four weeks of history, keep at least **30 days** under **Settings → Advanced**. Each account, person or site has its own tracked windows, and the demo keeps a separate list. Select **Stop tracking** to unpin a pattern. Clearing the active history or disconnecting also removes its tracked windows.

<details>
<summary>How Easy Glucose detects and compares patterns</summary>

These rules describe how the app groups readings. They use your chart guides where applicable and are not clinical thresholds.

The app checks two-hour windows starting every 30 minutes in local time and keeps one window per pattern type. A day counts if numeric readings cover at least 80% of that window. Gaps and sensor limits interrupt episodes. An hourly pattern must occur on at least five days and on at least 60% of eligible days. Tracked and declining patterns can stay visible below that threshold.

| Pattern | What counts |
| --- | --- |
| Nighttime lows | At least 15 consecutive minutes below your low guide between 00:00 and 06:00. |
| High readings | At least 15 consecutive minutes above your high guide. |
| Prolonged highs | At least 90 consecutive minutes above your high guide. |
| Low then high | At least 15 consecutive minutes below the low guide followed by at least 15 consecutive minutes above the high guide in the same uninterrupted window. |
| Morning rise | A net rise of at least 36 mg/dL (2 mmol/L) in an uninterrupted window between 05:00 and 10:00. |
| Repeated drops | A net drop of at least 36 mg/dL (2 mmol/L) in an uninterrupted window at any time of day. |
| Wide swings | A gap of at least 72 mg/dL (4 mmol/L) between the lowest and highest values in an uninterrupted window. |
| Stable period | At least 90% of observed time in range, with at most 36 mg/dL (2 mmol/L) between the lowest and highest values. |
| Weekend vs weekdays | Weekend and weekday averages differ by at least 18 mg/dL (1 mmol/L). Each eligible day has equal weight. At least two weekend days and three weekdays are required. |
| Time in range change | Time in range differs from the previous period by at least 10 percentage points. |

Both full-day comparisons use days with at least 80% numeric coverage. The time-in-range comparison and status badges require at least five eligible days covering at least 70% of the dates in each period.

- **New** means the pattern meets the detection rule now but did not in the previous period.
- **Recurring** means the pattern met the rule in both periods and its frequency held steady or increased.
- **Less frequent** means the pattern met the rule in the previous period and occurred on a smaller share of eligible days this time. For weekends, the app compares the size of the weekend–weekday difference instead of frequency.

</details>

Easy Glucose analyzes these patterns locally. They describe past readings without inferring causes or predicting future values. They do not trigger alerts or appear in PDF or CSV exports.

## Local history and encrypted backups

In **Settings → Advanced → History on this computer**, choose 7, 14, 30, 90, 183, 365 or 731 days, or **Unlimited**. Click a finite duration to enter a custom number of days. Upgrading preserves your saved duration. Confirming a shorter period discards expired readings for the active source. Other sources are pruned when opened. Unlimited keeps accumulating data until you clear it or disconnect. Disk and memory use grow with history.

For two complete 30-day periods, allow at least 60 days of readings. For two complete calendar years plus the current partial year, choose Unlimited. The coverage column shows how much data was actually available.

The app stores readings and the account fingerprint as encrypted blocks in SQLite. Each provider's key lives in macOS Keychain or Windows Credential Manager. When the matching source opens, the app migrates its legacy JSON history and verifies the new copy before removing the original file. Older versions cannot read this format. Settings, PDF and CSV exports remain unencrypted.

- **Back up** the active source's readings with a separate password of at least 12 characters. Enter it twice and choose a new file. Keep the password separately. It cannot be recovered. The file contains no login, preferences or tracked patterns. Backups are manual and limited to 512 MiB per file.
- **Merge backup** after connecting to the same source, account and person (including the same site and access token for Nightscout). Enter the backup password once and select the .egbackup file. Local readings win at matching timestamps. If retention would exclude part of the file, increase it first. An invalid backup leaves existing readings untouched.
- Keep an encrypted backup before moving computers. Copying SQLite alone will not transfer its key. Clearing history or disconnecting does not delete exported files or backups.

## Connect a data source

| Source | What you need |
| --- | --- |
| **Dexcom Share** | Use the sensor wearer’s Dexcom account and select its region. Enable Share in Dexcom and add at least one follower. |
| **FreeStyle Libre · LibreLinkUp** | Use a LibreLinkUp account that has accepted a sharing invitation. If several people share data with you, choose whose readings to display. |
| **Nightscout / Nocturne** | Enter the site’s HTTPS URL. For a private site, provide a read token. Public sites work without a token. API secret authentication is also available. |

Credentials are stored in macOS Keychain or Windows Credential Manager. Easy Glucose keeps a separate local history for each source and associates it with the relevant account, person, or site. **Settings → Advanced → Clear history** removes the active source’s local readings. Your sign-in and scheduled sync are preserved. The provider may return recent readings again on the next sync. The Dexcom Share and LibreLinkUp connections use unofficial protocols. [How the connectors work and their limitations (in French)](docs/sources.md)

## Languages and units

The interface uses your system language by default. You can change it on the welcome screen or under **Settings → Display → Language** without restarting. You can display readings in **mmol/L** or **mg/dL** in any language.

**20 languages** — English, Français, Deutsch, Italiano, Español, Português, Čeština, Dansk, Magyar, Nederlands, Norsk bokmål, Polski, Română, Slovenčina, Suomi, Svenska, Türkçe, Ελληνικά, Български, Українська.

## Build from source

The project follows stable Rust via rustup. Run `rustup update stable` to match CI. On macOS, install the Xcode Command Line Tools. GPUI compiles Metal shaders at runtime. On Windows, install Visual Studio Build Tools with C++ and the Windows SDK including `fxc.exe`. Python 3 is only required for packaging.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
python3 scripts/licenses.py
python3 scripts/package.py
```

On macOS, open `dist/Easy Glucose.app`. On Windows, run the two packaging scripts with `python`, then open `dist/Easy-Glucose-Windows/Easy Glucose.exe`. [Build and distribution guide (in French)](docs/distribution.md)

### Building with WidgetKit

The host and extension must be signed by the same Apple team for [App Group access](https://developer.apple.com/documentation/xcode/accessing-app-group-containers). This produces a separate standalone bundle in `dist/WidgetKit/Easy Glucose.app`. The ad hoc Velopack downloads do not include the extension. If multiple Apple Development certificates are available, set `EG_SIGN_IDENTITY` to the desired identity name or SHA-1 fingerprint.

```sh
cargo build --release --locked --features widgetkit
python3 scripts/licenses.py
python3 scripts/package.py --widgetkit
```

## Code layout

| Path | Purpose |
| --- | --- |
| [src/core.rs](src/core.rs) | Unit conversions, glucose trends, reading age, and reading selection. |
| [src/sources](src/sources) · [src/dexcom.rs](src/dexcom.rs) | Provider clients, authentication, and reading retrieval. |
| [src/services.rs](src/services.rs) · [src/storage.rs](src/storage.rs) | Background synchronization, caching, and persistence. |
| [src/statistics.rs](src/statistics.rs) · [src/habits.rs](src/habits.rs) · [src/ui/statistics](src/ui/statistics) | Time coverage, pattern detection, charts and weekly tracking. |
| [src/ui](src/ui) · [src/platform](src/platform) | Native GPUI interface, floating widget, and menu bar integration. |
| [locales](locales) | One catalog per language. The build checks that every message has a translation. |

Provider tests use local servers and simulated data. [Architecture (in French)](docs/architecture.md) · [Validation (in French)](docs/validation.md) · [Third-party licenses](THIRD_PARTY.md)

The text input in [src/ui/input.rs](src/ui/input.rs) is adapted from Zed Industries’ GPUI 0.3.0 example `examples/input.rs` under the Apache License 2.0. The distribution includes the license in `licenses/gpui-0.3.0/LICENSE-APACHE`.

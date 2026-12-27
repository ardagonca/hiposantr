# Hiposantr

A Windows desktop app that shows the earthquake history of Türkiye and its surroundings in 3D, at true depth. It is written in Rust, needs no server, and opens offline once the catalog has been downloaded.

*Hiposantr is Turkish for hypocenter, the point underground where an earthquake starts.*

**[Download the latest version for Windows](https://github.com/ardagonca/hiposantr/releases/latest)** · [Installation](#installation) · [Controls](#controls)

> Hiposantr is a tool for exploring past records. It does not predict earthquakes.

![36,446 earthquakes from 1900 to today in Hiposantr: 3D scene on the left, magnitude of completeness and b-value on the right, timeline at the bottom](docs/screenshot.png)

## Features

- **True depth:** Earthquakes are drawn at their position underground, with the same scale on all three axes. Color shows depth and size shows magnitude.
- **Catalog from 1900 onwards:** Records inside 35–43°N, 25–46°E are downloaded from USGS and stored on your computer in a DuckDB file.
- **Downloads that survive interruptions:** If the app closes halfway, the download continues from where it stopped. You can also pause it at any time.
- **Updates and record history:** New and changed records are fetched at every start and with the "Refresh" button. Earlier versions of a changed record are kept, and the "Knowledge cut" menu shows the catalog as it was known at an earlier date.
- **Timeline:** Play through a date range or drag the cursor back and forth. Earthquakes of M6.5 and above are marked on the bar.
- **Earthquake selection:** Click an earthquake to see its details and record history.
- **Magnitude of completeness (Mc):** The magnitude above which the catalog can be considered complete, calculated for the selected magnitude type and the period up to the cursor. If there is too little data, the app says so.
- **b-value and clusters:** The b-value is shown with its uncertainty. Earthquakes are separated into clustered and background events with the Zaliapin–Ben-Zion method and compared with Gardner–Knopoff. The [validation report](docs/dogrulama.md) (in Turkish) shows how well the methods perform.
- **Parquet export:** The selected knowledge cut is written to Parquet files that other tools can open.
- **Missing data stays visible:** Earthquakes with unknown depth are left out of the scene, but their number is shown. Parts of the catalog that could not be downloaded are reported as errors.
- **English and Turkish:** The interface follows the Windows display language at first. The button in the top right corner switches it, and the app remembers your choice.
- **Room for large catalogs:** In tests with 250,000 synthetic earthquakes, 95% of frames took 24 ms or less ([how it was measured](docs/dogrulama.md), in Turkish).

## Installation

1. Download `hiposantr-…-windows-x64.zip` from the [latest release](https://github.com/ardagonca/hiposantr/releases/latest).
2. Extract the zip to a folder and open `hiposantr.exe`. There is nothing to install.

The file is not signed, so Windows SmartScreen may show a warning. Choose "More info", then "Run anyway".

The download starts by itself the first time you open the app. The catalog is saved to `%LOCALAPPDATA%\Hiposantr\catalog.duckdb`, and Parquet exports go to the same folder under names starting with `katalog-`. To remove the app, delete `hiposantr.exe` and that folder.

### Building from source

You need:

- Windows 11
- A current stable version of [Rust](https://rustup.rs/)
- Visual Studio Build Tools with the "Desktop development with C++" workload

```sh
git clone https://github.com/ardagonca/hiposantr.git
cd hiposantr
cargo run --release
```

DuckDB is compiled from source too, so the first build is slow and can take more than 20 minutes.

## Controls

| Action | Mouse | Keyboard |
|---|---|---|
| Rotate | Drag with the left button | |
| Pan | Drag with the right or middle button | `W` `A` `S` `D` or arrow keys |
| Zoom | Wheel | `+` / `-` |
| View from above / from the side | | `T` / `Y` |
| Reset the view | | `R` |
| Select an earthquake / clear the selection | Click it / click empty space | – / `Esc` |
| Play / stop | "Play" button | Space |

## How it works

```mermaid
flowchart LR
    USGS[USGS FDSN] -->|GeoJSON| NET[Network worker]
    NET --> CAT[Catalog worker]
    CAT <--> DB[(DuckDB)]
    CAT --> UI[Interface: egui]
    UI --> SCENE[3D scene: wgpu]
```

Network and database work runs on separate threads, so the interface never waits for it. The download is split into yearly slices, and slices that come close to the USGS limit of 20,000 records per query are split in two. The records of a slice and its "done" mark are written in the same transaction, so a half-finished slice never looks complete.

| File | Purpose |
|---|---|
| [`src/main.rs`](src/main.rs) | Window, status and legend |
| [`src/catalog.rs`](src/catalog.rs) | Download flow, slice splitting, retries |
| [`src/ingest.rs`](src/ingest.rs) | GeoJSON parsing and validation |
| [`src/store.rs`](src/store.rs) | DuckDB tables and transactions |
| [`src/scene.rs`](src/scene.rs) | Coordinate transform, camera, earthquake selection, GPU drawing |
| [`src/timeline.rs`](src/timeline.rs) | Date range and playback |
| [`src/mine.rs`](src/mine.rs) | Mc, b-value and clustering |
| [`src/analysis.rs`](src/analysis.rs) | Analysis worker, cancellation and debouncing |
| [`src/lang.rs`](src/lang.rs) | Interface language and the saved choice |
| [`src/bench.rs`](src/bench.rs) | Tests and timings that run the whole app without a window |
| [`tools/paket.py`](tools/paket.py) | Builds the release package |

## Roadmap

- [x] **M0:** Window and data source decisions
- [x] **M1:** 3D scene with real earthquakes
- [x] **M2:** Local catalog that survives interruptions
- [x] **M3:** Catalog updates, record history and Parquet export
- [x] **M4:** Timeline, earthquake selection, coastlines and magnitude of completeness (Mc)
- [x] **M5:** b-value and earthquake clusters ([known limits and what was not measured](docs/dogrulama.md), in Turkish)
- [x] **1.0:** First release for Windows
- [x] **1.1:** English interface
- [ ] **Next:** Active fault lines and a vertical cross-section through the earthquakes

## Development

```sh
cargo fmt --check
cargo clippy --all-targets
cargo test
```

The tests never use the network. They run on saved USGS responses in `tests/fixtures` and on a fake source. One test draws the whole app without opening a window, so it needs a working graphics driver.

The detailed documents are in Turkish: [implementation plan](PLAN.md), [architecture](docs/mimari.md), [analysis methods](docs/madencilik.md), [interface design](docs/arayuz.md) and [data sources](docs/kaynaklar.md). They also describe features that have not been built yet.

## Data sources

Earthquake data comes from the [USGS FDSN Event Web Service](https://earthquake.usgs.gov/fdsnws/event/1/). Coastlines are from [Natural Earth](https://www.naturalearthdata.com/) (public domain, [details](assets/README.md) in Turkish). How many small earthquakes were recorded varies by period, so few earthquakes in the early years does not mean that few happened.

## License

Hiposantr's code is released under the [MIT license](LICENSE). The licenses of third-party components are in `UCUNCU-TARAF-LISANSLARI.txt` inside the release package, which `python tools/paket.py` builds.

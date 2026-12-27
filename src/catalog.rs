use crate::{
    ingest::{self, Batch},
    store::{Progress, Slice, Store, Window},
};
use chrono::{DateTime, Datelike, SecondsFormat, Utc};
use std::{
    hash::{BuildHasher, RandomState},
    io::Read,
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

pub fn utc(ms: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .expect("valid UTC milliseconds")
        .to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn annual_windows(end: i64) -> Vec<Window> {
    let year = DateTime::<Utc>::from_timestamp_millis(end)
        .expect("valid UTC milliseconds")
        .year();
    let jan = |year| {
        chrono::NaiveDate::from_ymd_opt(year, 1, 1)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis()
    };
    (1900..=year)
        .map(|year| Window {
            start: jan(year),
            end: (jan(year + 1) - 1).min(end),
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Count,
    Query,
}

#[derive(Debug)]
struct FetchError {
    status: Option<u16>,
    message: String,
    retry_after_ms: i64,
    limit: bool,
    transient: bool,
}

impl FetchError {
    fn invalid(message: impl Into<String>) -> Self {
        Self {
            status: None,
            message: message.into(),
            retry_after_ms: 0,
            limit: false,
            transient: false,
        }
    }
    fn network(message: impl Into<String>) -> Self {
        Self {
            transient: true,
            ..Self::invalid(message)
        }
    }
}

enum Reply {
    Count(usize),
    Query(Batch),
}

fn retry_after(value: Option<&str>, now: i64) -> i64 {
    let Some(value) = value else {
        return 0;
    };
    if let Ok(seconds) = value.parse::<i64>() {
        return seconds.saturating_mul(1000).max(0);
    }
    DateTime::parse_from_rfc2822(value)
        .map_or(0, |date| date.timestamp_millis().saturating_sub(now).max(0))
}

fn decode(
    kind: Kind,
    status: u16,
    retry_after_ms: i64,
    mut body: impl Read,
) -> Result<Reply, FetchError> {
    if status == 204 {
        return Ok(match kind {
            Kind::Count => Reply::Count(0),
            Kind::Query => Reply::Query(Batch {
                raw_count: 0,
                events: Vec::new(),
            }),
        });
    }
    if status != 200 {
        let mut message = String::new();
        let _ = body.take(8192).read_to_string(&mut message);
        let lower = message.to_ascii_lowercase();
        let limit = status == 400
            && (lower.contains("20000") || lower.contains("20,000"))
            && (lower.contains("limit") || lower.contains("exceed") || lower.contains("maximum"));
        return Err(FetchError {
            status: Some(status),
            message: format!("HTTP {status}: {message}"),
            retry_after_ms,
            limit,
            transient: status == 429 || (500..600).contains(&status),
        });
    }
    match kind {
        Kind::Query => {
            let mut bytes = Vec::new();
            body.read_to_end(&mut bytes)
                .map_err(|err| FetchError::network(err.to_string()))?;
            ingest::parse_batch(bytes.as_slice())
                .map(Reply::Query)
                .map_err(FetchError::invalid)
        }
        Kind::Count => {
            let mut text = String::new();
            body.read_to_string(&mut text)
                .map_err(|err| FetchError::network(err.to_string()))?;
            let count = text
                .trim()
                .parse::<usize>()
                .ok()
                .or_else(|| {
                    serde_json::from_str::<serde_json::Value>(&text)
                        .ok()?
                        .get("count")?
                        .as_u64()?
                        .try_into()
                        .ok()
                })
                .ok_or_else(|| {
                    FetchError::invalid(t!("Geçersiz USGS sayımı", "Invalid USGS count"))
                })?;
            Ok(Reply::Count(count))
        }
    }
}

trait Source {
    fn fetch(
        &mut self,
        kind: Kind,
        window: Window,
        updated_after: Option<i64>,
    ) -> Result<Reply, FetchError>;
}

fn url(kind: Kind, window: Window, updated_after: Option<i64>) -> String {
    let (endpoint, extra) = match kind {
        Kind::Count => ("count", ""),
        Kind::Query => ("query", "&limit=20000"),
    };
    let updated = updated_after.map_or_else(String::new, |ms| format!("&updatedafter={}", utc(ms)));
    format!("{}{endpoint}?format=geojson&eventtype=earthquake&starttime={}&endtime={}&minlatitude=35&maxlatitude=43&minlongitude=25&maxlongitude=46{extra}{updated}", ingest::USGS, utc(window.start), utc(window.end))
}

struct HttpSource {
    agent: ureq::Agent,
}
impl Source for HttpSource {
    fn fetch(
        &mut self,
        kind: Kind,
        window: Window,
        updated_after: Option<i64>,
    ) -> Result<Reply, FetchError> {
        let response = match self
            .agent
            .get(&url(kind, window, updated_after))
            .set(
                "User-Agent",
                concat!("hiposantr/", env!("CARGO_PKG_VERSION")),
            )
            .call()
        {
            Ok(response) | Err(ureq::Error::Status(_, response)) => response,
            Err(err) => return Err(FetchError::network(err.to_string())),
        };
        let status = response.status();
        let retry = retry_after(response.header("Retry-After"), now_ms());
        decode(kind, status, retry, response.into_reader())
    }
}

// Only this worker performs HTTP and parses responses; the caller owns DuckDB.
struct Network {
    tx: mpsc::SyncSender<(Kind, Window, Option<i64>)>,
    rx: mpsc::Receiver<Result<Reply, FetchError>>,
}
impl Network {
    fn start() -> Self {
        let (tx, requests) = mpsc::sync_channel(1);
        let (responses, rx) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let mut source = HttpSource {
                agent: ureq::AgentBuilder::new()
                    .timeout(Duration::from_secs(30))
                    .build(),
            };
            while let Ok((kind, window, updated_after)) = requests.recv() {
                if responses
                    .send(source.fetch(kind, window, updated_after))
                    .is_err()
                {
                    break;
                }
            }
        });
        Self { tx, rx }
    }
}
impl Source for Network {
    fn fetch(
        &mut self,
        kind: Kind,
        window: Window,
        updated_after: Option<i64>,
    ) -> Result<Reply, FetchError> {
        self.tx
            .send((kind, window, updated_after))
            .map_err(|err| FetchError::network(err.to_string()))?;
        self.rx
            .recv()
            .map_err(|err| FetchError::network(err.to_string()))?
    }
}

fn split(
    store: &mut Store,
    slice: &Slice,
    attempts: u32,
    retry_at: i64,
    reason: &str,
) -> duckdb::Result<()> {
    if let Some(children) = slice.window.split() {
        store.split(slice, children, attempts, retry_at, Some(reason))
    } else {
        store.fail(
            slice,
            attempts,
            retry_at,
            &t!(
                "Tek milisaniye bölünemiyor: {reason}",
                "Cannot split a single millisecond: {reason}"
            ),
        )
    }
}

fn failure(store: &mut Store, slice: &Slice, err: FetchError, now: i64) -> duckdb::Result<()> {
    if err.limit {
        return split(store, slice, slice.attempts, 0, &err.message);
    }
    let attempts = slice.attempts + 1;
    if !err.transient || attempts > 5 {
        return store.fail(
            slice,
            attempts,
            now.saturating_add(err.retry_after_ms),
            &err.message,
        );
    }
    let consecutive = if err.status == Some(503) {
        slice.consecutive_503 + 1
    } else {
        0
    };
    let base = 1000_i64 << (attempts - 1);
    // Random jitter, capped at 25% of the exponential interval.
    let jitter = (RandomState::new().hash_one((now, slice.window.start, attempts))
        % (base as u64 / 4 + 1)) as i64;
    let retry_at = now.saturating_add((base + jitter).max(err.retry_after_ms));
    if consecutive >= 2 {
        return split(store, slice, attempts, retry_at, &err.message);
    }
    store.retry(slice, attempts, consecutive, retry_at, &err.message)
}

// One durable slice step. A retry always restarts with count and the same interval.
fn step(
    store: &mut Store,
    source: &mut impl Source,
    slice: &Slice,
    clock: impl Fn() -> i64,
) -> duckdb::Result<bool> {
    let window = slice.window;
    store.activate(window)?;
    match source.fetch(Kind::Count, window, slice.updated_after) {
        Ok(Reply::Count(count)) if count > 19_000 => {
            split(
                store,
                slice,
                slice.attempts,
                0,
                &t!("USGS sayımı 19.000 üzerinde", "USGS count is above 19,000"),
            )?;
            return Ok(false);
        }
        Ok(Reply::Count(_)) => {}
        Ok(Reply::Query(_)) => unreachable!("count response"),
        Err(err) => {
            failure(store, slice, err, clock())?;
            return Ok(false);
        }
    }
    match source.fetch(Kind::Query, window, slice.updated_after) {
        Ok(Reply::Query(batch)) => {
            if batch.raw_count >= 20_000 {
                split(
                    store,
                    slice,
                    slice.attempts,
                    0,
                    &t!("USGS sorgu sınırı 20.000", "USGS query limit of 20,000"),
                )?;
                return Ok(false);
            }
            if batch.events.iter().any(|event| {
                event.origin_time_ms < window.start
                    || event.origin_time_ms > window.end
                    || !(35.0..=43.0).contains(&event.latitude)
                    || !(25.0..=46.0).contains(&event.longitude)
            }) {
                store.fail(
                    slice,
                    slice.attempts,
                    0,
                    &t!(
                        "USGS kaydı sorgu aralığının dışında",
                        "USGS record outside the requested range"
                    ),
                )?;
                return Ok(false);
            }
            store.commit(window, &batch.events, clock())?;
            Ok(true)
        }
        Ok(Reply::Count(_)) => unreachable!("query response"),
        Err(err) => {
            failure(store, slice, err, clock())?;
            Ok(false)
        }
    }
}

pub enum Command {
    Pause,
    Resume,
    Refresh,
    Cut(Option<i64>),
    Export,
    History(String),
}

pub type History = (String, Vec<(i64, ingest::Event)>);

pub struct Snapshot {
    pub progress: Progress,
    pub events: Option<Vec<ingest::Event>>,
    pub cut: Option<i64>,
    pub cuts: Vec<i64>,
    pub exported: Option<Result<PathBuf, String>>,
    pub history: Option<History>,
}

pub type Message = Result<Snapshot, String>;

pub fn data_dir() -> Result<PathBuf, String> {
    let profile = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .ok_or_else(|| t!("Kullanıcı profili bulunamadı", "User profile not found"))?;
    let dir = PathBuf::from(profile).join("Hiposantr");
    std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    Ok(dir)
}

pub fn start(ctx: &eframe::egui::Context) -> (mpsc::Sender<Command>, mpsc::Receiver<Message>) {
    let (commands, rx) = mpsc::channel();
    let (tx, messages) = mpsc::sync_channel(2);
    let ctx = ctx.clone();
    thread::spawn(move || {
        let publish = |message| {
            let sent = tx.send(message).is_ok();
            ctx.request_repaint();
            sent
        };
        let result = run(&rx, &publish);
        if let Err(err) = result {
            publish(Err(err));
        }
    });
    (commands, messages)
}

fn snapshot(store: &Store, cut: Option<i64>, events: bool) -> Result<Snapshot, String> {
    Ok(Snapshot {
        progress: store.progress().map_err(|err| err.to_string())?,
        events: if events {
            Some(store.events(cut).map_err(|err| err.to_string())?)
        } else {
            None
        },
        cut,
        cuts: store.cuts().map_err(|err| err.to_string())?,
        exported: None,
        history: None,
    })
}

fn run(
    commands: &mpsc::Receiver<Command>,
    publish: &impl Fn(Message) -> bool,
) -> Result<(), String> {
    let path = data_dir()?.join("catalog.duckdb");
    let mut store = Store::open(&path).map_err(|err| err.to_string())?;
    let now = now_ms();
    store
        .initialize(now, &annual_windows(now))
        .map_err(|err| err.to_string())?;
    let mut cut = None;
    if !publish(Ok(snapshot(&store, cut, true)?)) {
        return Ok(());
    }
    // The local catalog is already on screen; every start then asks for changes.
    if store.refresh(now).map_err(|err| err.to_string())?
        && !publish(Ok(snapshot(&store, cut, false)?))
    {
        return Ok(());
    }
    let mut source = None;
    loop {
        let state = store.progress().map_err(|err| err.to_string())?;
        let next = if state.status == "running" {
            store.next().map_err(|err| err.to_string())?
        } else {
            None
        };
        let delay = next
            .as_ref()
            .map_or(1000, |slice| (slice.retry_at - now_ms()).clamp(0, 1000));
        match commands.recv_timeout(Duration::from_millis(delay as u64)) {
            Ok(command) => {
                let mut exported = None;
                let mut history = None;
                let mut reload = false;
                match command {
                    Command::Pause => store.pause(),
                    Command::Resume => store.resume(),
                    Command::Refresh => store.refresh(now_ms()).map(|_| ()),
                    Command::Cut(selected) => {
                        cut = selected;
                        reload = true;
                        Ok(())
                    }
                    Command::History(id) => store.history(&id, cut).map(|rows| {
                        history = Some((id, rows));
                    }),
                    Command::Export => {
                        let now = now_ms();
                        let dir = path.with_file_name(format!("katalog-{now}"));
                        exported = Some(store.export(&dir, cut, now).map(|()| dir));
                        Ok(())
                    }
                }
                .map_err(|err| err.to_string())?;
                let mut message = snapshot(&store, cut, reload)?;
                message.exported = exported;
                message.history = history;
                if !publish(Ok(message)) {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Some(slice) = next.filter(|slice| slice.retry_at <= now_ms()) {
                    let changed = step(
                        &mut store,
                        source.get_or_insert_with(Network::start),
                        &slice,
                        now_ms,
                    )
                    .map_err(|err| err.to_string())?;
                    if !publish(Ok(snapshot(&store, cut, changed && cut.is_none())?)) {
                        break;
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::VecDeque, fs, path::Path};

    struct Fake {
        replies: VecDeque<Result<Reply, FetchError>>,
        calls: Vec<(Kind, Window)>,
        updated_after: Vec<Option<i64>>,
    }
    impl Fake {
        fn new(replies: Vec<Result<Reply, FetchError>>) -> Self {
            Self {
                replies: replies.into(),
                calls: Vec::new(),
                updated_after: Vec::new(),
            }
        }
    }
    impl Source for Fake {
        fn fetch(
            &mut self,
            kind: Kind,
            window: Window,
            updated_after: Option<i64>,
        ) -> Result<Reply, FetchError> {
            self.calls.push((kind, window));
            self.updated_after.push(updated_after);
            self.replies.pop_front().expect("unexpected HTTP request")
        }
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("deprem-m2-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir.join("catalog.duckdb")
    }
    fn setup(path: &Path, window: Window) -> Store {
        let mut store = Store::open(path).unwrap();
        store.initialize(window.end, &[window]).unwrap();
        store
    }
    fn count(n: usize) -> Result<Reply, FetchError> {
        decode(Kind::Count, 200, 0, n.to_string().as_bytes())
    }
    fn empty() -> Result<Reply, FetchError> {
        decode(
            Kind::Query,
            200,
            0,
            &include_bytes!("../tests/fixtures/empty.geojson")[..],
        )
    }
    fn error(kind: Kind, status: u16, delay: i64, body: &str) -> Result<Reply, FetchError> {
        decode(kind, status, delay, body.as_bytes())
    }
    fn run_step(store: &mut Store, fake: &mut Fake, now: i64) -> bool {
        let slice = store.next().unwrap().unwrap();
        step(store, fake, &slice, || now).unwrap()
    }
    fn clean(path: &Path) {
        fs::remove_file(path).unwrap();
        fs::remove_dir(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn annual_boundaries_and_count_split_cover_every_millisecond() {
        let end = DateTime::parse_from_rfc3339("1901-01-01T00:00:00.001Z")
            .unwrap()
            .timestamp_millis();
        let years = annual_windows(end);
        assert_eq!(years.len(), 2);
        assert_eq!(years[0].end + 1, years[1].start);
        assert_eq!(years[1].end, end);
        let path = temp("count");
        let window = Window { start: 10, end: 13 };
        let mut store = setup(&path, window);
        let mut fake = Fake::new(vec![count(19_001), count(0), empty(), count(0), empty()]);
        assert!(!run_step(&mut store, &mut fake, 100));
        assert_eq!(store.progress().unwrap().total, 2);
        assert!(run_step(&mut store, &mut fake, 100));
        assert!(run_step(&mut store, &mut fake, 100));
        assert_eq!(
            fake.calls,
            vec![
                (Kind::Count, window),
                (Kind::Count, Window { start: 10, end: 11 }),
                (Kind::Query, Window { start: 10, end: 11 }),
                (Kind::Count, Window { start: 12, end: 13 }),
                (Kind::Query, Window { start: 12, end: 13 })
            ]
        );
        let progress = store.progress().unwrap();
        assert_eq!(
            (progress.done, progress.rows, progress.status.as_str()),
            (2, 0, "complete")
        );
        drop(store);
        clean(&path);
    }

    #[test]
    fn query_limit_and_limit_http_400_split() {
        let path = temp("limit");
        let window = Window { start: 10, end: 17 };
        let mut store = setup(&path, window);
        // Deterministic synthetic response at USGS's exact limit.
        let features:Vec<_>=(0..20_000).map(|i| serde_json::json!({"id":format!("synthetic-{i}"),"properties":{"type":"earthquake","time":10,"mag":4.0},"geometry":{"type":"Point","coordinates":[37.0,38.0,10.0]}})).collect();
        let body=serde_json::json!({"type":"FeatureCollection","features":features,"metadata":{"count":20_000}}).to_string();
        let mut fake = Fake::new(vec![
            count(19_000),
            decode(Kind::Query, 200, 0, body.as_bytes()),
            count(1),
            error(
                Kind::Query,
                400,
                0,
                "Search exceeds maximum limit of 20000 events",
            ),
        ]);
        assert!(!run_step(&mut store, &mut fake, 100));
        assert_eq!(store.progress().unwrap().total, 2);
        assert!(!run_step(&mut store, &mut fake, 100));
        assert_eq!(store.progress().unwrap().total, 3);
        assert!(store.events(None).unwrap().is_empty());
        drop(store);
        clean(&path);
    }

    #[test]
    fn retry_after_429_and_repeated_503_survive_restart() {
        let path = temp("retry");
        let window = Window { start: 10, end: 17 };
        let mut store = setup(&path, window);
        let mut fake = Fake::new(vec![
            error(Kind::Count, 429, 12_000, "rate limit"),
            error(Kind::Count, 503, 0, "busy"),
            error(Kind::Count, 503, 0, "busy"),
            count(0),
            empty(),
            count(0),
            empty(),
        ]);
        assert!(!run_step(&mut store, &mut fake, 1000));
        let next = store.next().unwrap().unwrap();
        assert_eq!((next.attempts, next.retry_at), (1, 13_000));
        drop(store);
        let mut store = setup(&path, window);
        let next = store.next().unwrap().unwrap();
        assert_eq!((next.attempts, next.retry_at), (1, 13_000));
        assert!(!run_step(&mut store, &mut fake, 13_000));
        let next = store.next().unwrap().unwrap();
        assert_eq!(next.consecutive_503, 1);
        assert!(!run_step(&mut store, &mut fake, next.retry_at));
        let child = store.next().unwrap().unwrap();
        assert_eq!(
            (child.attempts, child.window),
            (3, Window { start: 10, end: 13 })
        );
        assert!(child.retry_at > next.retry_at);
        assert!(run_step(&mut store, &mut fake, child.retry_at));
        assert!(run_step(&mut store, &mut fake, child.retry_at));
        assert_eq!(store.progress().unwrap().status, "complete");
        assert_eq!(retry_after(Some("12"), 0), 12_000);
        assert_eq!(
            retry_after(Some("Thu, 01 Jan 1970 00:00:12 GMT"), 0),
            12_000
        );
        drop(store);
        clean(&path);
    }

    #[test]
    fn exhausted_budget_bad_400_and_indivisible_slice_stay_failed() {
        let path = temp("failed");
        let window = Window { start: 10, end: 10 };
        let mut store = setup(&path, window);
        let mut fake = Fake::new(
            (0..6)
                .map(|_| error(Kind::Count, 429, 0, "rate limit"))
                .collect(),
        );
        for _ in 0..6 {
            let now = store.next().unwrap().unwrap().retry_at;
            assert!(!run_step(&mut store, &mut fake, now));
        }
        assert_eq!(store.progress().unwrap().failed, 1);
        assert_eq!(store.progress().unwrap().status, "paused");
        store.resume().unwrap();
        let mut fake = Fake::new(vec![
            error(Kind::Count, 400, 0, "unrelated invalid request"),
            count(19_001),
        ]);
        assert!(!run_step(&mut store, &mut fake, 0));
        assert_eq!(store.progress().unwrap().failed, 1);
        store.resume().unwrap();
        assert!(!run_step(&mut store, &mut fake, 0));
        assert_eq!(store.progress().unwrap().failed, 1);
        assert_eq!(store.progress().unwrap().done, 0);
        drop(store);
        clean(&path);
    }

    #[test]
    fn fixture_catalog_opens_offline_and_invalid_response_does_not_commit() {
        let path = temp("offline-fixture");
        let window = Window {
            start: 1675641600000,
            end: 1675900799999,
        };
        let mut store = setup(&path, window);
        let mut fake = Fake::new(vec![
            count(316),
            decode(Kind::Query, 200, 0, b"{invalid".as_slice()),
        ]);
        assert!(!run_step(&mut store, &mut fake, 100));
        assert_eq!(store.progress().unwrap().done, 0);
        assert_eq!(store.progress().unwrap().failed, 1);
        store.resume().unwrap();
        let fixture = &include_bytes!("../tests/fixtures/turkey_2023_02_06_08.geojson")[..];
        let mut fake = Fake::new(vec![count(316), decode(Kind::Query, 200, 0, fixture)]);
        assert!(run_step(&mut store, &mut fake, 200));
        // Fetching the same records again must not add revisions.
        let before = store.revision_count();
        store.activate(window).unwrap();
        let again = ingest::parse_batch(fixture).unwrap().events;
        store.commit(window, &again, 300).unwrap();
        assert_eq!((before, store.revision_count()), (316, 316));
        drop(store);
        // This is the same first snapshot used by the app, before it creates the network worker.
        let reopened = setup(&path, window);
        let data = snapshot(&reopened, None, true).unwrap();
        let events = data.events.unwrap();
        assert_eq!(events.len(), 316);
        assert_eq!(data.progress.status, "complete");
        let first = events
            .iter()
            .find(|event| event.id == "us6000jllz")
            .unwrap();
        assert_eq!(
            (first.latitude, first.longitude, first.depth_km),
            (37.2256, 37.0143, Some(10.0))
        );
        assert!(reopened.next().unwrap().is_none());
        drop(reopened);
        clean(&path);
    }

    #[test]
    fn retry_after_is_global_even_with_other_pending_slices() {
        let path = temp("global-delay");
        let first = Window { start: 10, end: 19 };
        let second = Window { start: 20, end: 29 };
        let mut store = Store::open(&path).unwrap();
        store.initialize(29, &[first, second]).unwrap();
        let mut fake = Fake::new(vec![error(Kind::Count, 429, 12000, "rate limit")]);
        assert!(!run_step(&mut store, &mut fake, 1000));
        assert_eq!(store.next().unwrap().unwrap().retry_at, 13000);
        drop(store);
        let reopened = Store::open(&path).unwrap();
        assert_eq!(reopened.next().unwrap().unwrap().retry_at, 13000);
        drop(reopened);
        clean(&path);
    }

    #[test]
    fn updates_keep_a_b_a_history_and_repeats_add_nothing() {
        const DAY: i64 = 86_400_000;
        let path = temp("history");
        let mut store = setup(&path, Window { start: 0, end: DAY });
        // Synthetic record: the depth goes 10 -> 7 -> 10 km while the source time advances.
        let version = |depth: f64, updated: i64| {
            let body = serde_json::json!({"type":"FeatureCollection","features":[{"id":"synthetic-aba","properties":{"type":"earthquake","time":5,"updated":updated,"mag":4.0},"geometry":{"type":"Point","coordinates":[37.0,38.0,depth]}}]});
            decode(Kind::Query, 200, 0, body.to_string().as_bytes())
        };
        // An unfinished run must neither restart nor move the cursor.
        assert!(!store.refresh(2 * DAY).unwrap());
        let mut fake = Fake::new(vec![count(1), version(10.0, 1)]);
        assert!(run_step(&mut store, &mut fake, 2 * DAY));
        assert_eq!(fake.updated_after, [None, None]);
        for (day, depth, updated, previous_end) in
            [(3, 7.0, 2, 1), (4, 10.0, 3, 3), (5, 10.0, 3, 4)]
        {
            assert!(store.refresh(day * DAY).unwrap());
            // An interrupted update continues with the same filter after a restart.
            drop(store);
            store = Store::open(&path).unwrap();
            let mut fake = Fake::new(vec![count(1), version(depth, updated)]);
            assert!(run_step(&mut store, &mut fake, day * DAY));
            assert_eq!(fake.updated_after, [Some((previous_end - 1) * DAY); 2]);
            assert_eq!(
                fake.calls[0].1,
                Window {
                    start: 0,
                    end: day * DAY
                }
            );
        }
        assert_eq!(store.revision_count(), 3);
        // The repeated download is complete but adds no cut.
        assert_eq!(store.cuts().unwrap(), [4 * DAY, 3 * DAY, 2 * DAY]);
        let depths = [Some(2 * DAY), Some(3 * DAY), Some(4 * DAY), None]
            .map(|cut| store.events(cut).unwrap()[0].depth_km.unwrap());
        assert_eq!(depths, [10.0, 7.0, 10.0, 10.0]);
        assert!(store.events(Some(DAY)).unwrap().is_empty());
        let history = |cut| {
            let rows = store.history("synthetic-aba", cut).unwrap();
            rows.iter()
                .map(|(recorded, event)| (recorded / DAY, event.depth_km.unwrap()))
                .collect::<Vec<_>>()
        };
        assert_eq!(history(None), [(2, 10.0), (3, 7.0), (4, 10.0)]);
        assert_eq!(history(Some(3 * DAY)), [(2, 10.0), (3, 7.0)]);
        let window = Window { start: 0, end: DAY };
        assert!(
            url(Kind::Count, window, Some(0)).ends_with("&updatedafter=1970-01-01T00:00:00.000Z")
        );
        assert!(!url(Kind::Query, window, None).contains("updatedafter"));
        drop(store);
        clean(&path);
    }
}

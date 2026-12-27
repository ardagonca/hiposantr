use crate::ingest::Event;
use duckdb::{params, Connection, Result, Transaction};
use std::{collections::HashMap, path::Path};

const OVERLAP_MS: i64 = 24 * 60 * 60 * 1000;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS run (
    run_id BIGINT PRIMARY KEY, source VARCHAR NOT NULL, t_ms BIGINT NOT NULL,
    filters VARCHAR NOT NULL, status VARCHAR NOT NULL, not_before_ms BIGINT NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS slice (
    run_id BIGINT NOT NULL, start_ms BIGINT NOT NULL, end_ms BIGINT NOT NULL,
    status VARCHAR NOT NULL, attempts INTEGER NOT NULL DEFAULT 0,
    consecutive_503 INTEGER NOT NULL DEFAULT 0, retry_at_ms BIGINT NOT NULL DEFAULT 0,
    error VARCHAR, row_count BIGINT, committed_ms BIGINT,
    PRIMARY KEY (run_id, start_ms, end_ms)
);
CREATE TABLE IF NOT EXISTS revision (
    seq_id BIGINT PRIMARY KEY, source VARCHAR NOT NULL, ext_id VARCHAR NOT NULL,
    origin_time_ms BIGINT NOT NULL, source_updated_ms BIGINT, local_recorded_ms BIGINT NOT NULL,
    lat DOUBLE NOT NULL, lon DOUBLE NOT NULL, depth_km DOUBLE, mag DOUBLE,
    mag_type VARCHAR, status VARCHAR, raw_json VARCHAR NOT NULL
);
ALTER TABLE run ADD COLUMN IF NOT EXISTS updated_after_ms BIGINT;
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub start: i64,
    pub end: i64,
}

impl Window {
    pub fn split(self) -> Option<[Self; 2]> {
        if self.start >= self.end {
            return None;
        }
        let mid = self.start + (self.end - self.start) / 2;
        Some([
            Self {
                start: self.start,
                end: mid,
            },
            Self {
                start: mid + 1,
                end: self.end,
            },
        ])
    }
}

#[derive(Clone, Debug)]
pub struct Slice {
    pub window: Window,
    pub attempts: u32,
    pub consecutive_503: u32,
    pub retry_at: i64,
    pub updated_after: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct Progress {
    pub total: i64,
    pub done: i64,
    pub failed: i64,
    pub rows: i64,
    pub last_commit: Option<i64>,
    pub status: String,
    pub error: Option<String>,
    pub retry_at: i64,
    pub attempts: i64,
}

fn event(r: &duckdb::Row<'_>) -> Result<Event> {
    Ok(Event {
        id: r.get(0)?,
        longitude: r.get(1)?,
        latitude: r.get(2)?,
        depth_km: r.get(3)?,
        magnitude: r.get(4)?,
        origin_time_ms: r.get(5)?,
        source_updated_ms: r.get(6)?,
        mag_type: r.get(7)?,
        status: r.get(8)?,
        raw_json: r.get(9)?,
    })
}

pub struct Store {
    conn: Connection,
    run: i64,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        conn.execute(
            "UPDATE slice SET status='pending' WHERE status='active'",
            [],
        )?;
        let run = conn.query_row("SELECT COALESCE(MAX(run_id),1) FROM run", [], |r| r.get(0))?;
        Ok(Self { conn, run })
    }

    pub fn initialize(&mut self, end: i64, windows: &[Window]) -> Result<()> {
        let exists: bool = self
            .conn
            .query_row("SELECT EXISTS(SELECT 1 FROM run)", [], |r| r.get(0))?;
        if exists {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO run (run_id,source,t_ms,filters,status) VALUES (1,'usgs',?,'35..43N,25..46E; earthquake','running')",
            [end],
        )?;
        for window in windows {
            Self::insert_slice(&tx, self.run, *window, 0, 0, None)?;
        }
        tx.commit()
    }

    /// Starts an update run up to `now`. Only a complete run advances the cursor.
    pub fn refresh(&mut self, now: i64) -> Result<bool> {
        let (end, status): (i64, String) = self.conn.query_row(
            "SELECT t_ms,status FROM run WHERE run_id=?",
            [self.run],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if status != "complete" || now <= end {
            return Ok(false);
        }
        let start = self
            .conn
            .query_row("SELECT MIN(start_ms) FROM slice", [], |r| r.get(0))?;
        let run = self.run + 1;
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO run (run_id,source,t_ms,filters,status,updated_after_ms) SELECT ?,source,?,filters,'running',? FROM run WHERE run_id=?",
            params![run, now, end - OVERLAP_MS, self.run],
        )?;
        // Changes are few, so one window is enough; the usual limits still split it.
        Self::insert_slice(&tx, run, Window { start, end: now }, 0, 0, None)?;
        tx.commit()?;
        self.run = run;
        Ok(true)
    }

    fn insert_slice(
        tx: &Transaction<'_>,
        run: i64,
        window: Window,
        attempts: u32,
        retry_at: i64,
        error: Option<&str>,
    ) -> Result<()> {
        tx.execute("INSERT INTO slice (run_id,start_ms,end_ms,status,attempts,retry_at_ms,error) VALUES (?,?,?,'pending',?,?,?)", params![run, window.start, window.end, attempts, retry_at, error])?;
        Ok(())
    }

    pub fn next(&self) -> Result<Option<Slice>> {
        let mut stmt = self.conn.prepare("SELECT start_ms,end_ms,attempts,consecutive_503,GREATEST(retry_at_ms,not_before_ms) AS due,updated_after_ms FROM slice JOIN run USING (run_id) WHERE run_id=? AND slice.status='pending' ORDER BY due,start_ms LIMIT 1")?;
        let mut rows = stmt.query([self.run])?;
        rows.next()?
            .map(|r| -> Result<Slice> {
                Ok(Slice {
                    window: Window {
                        start: r.get(0)?,
                        end: r.get(1)?,
                    },
                    attempts: r.get(2)?,
                    consecutive_503: r.get(3)?,
                    retry_at: r.get(4)?,
                    updated_after: r.get(5)?,
                })
            })
            .transpose()
    }

    pub fn activate(&self, window: Window) -> Result<()> {
        self.conn.execute(
            "UPDATE slice SET status='active' WHERE run_id=? AND start_ms=? AND end_ms=?",
            params![self.run, window.start, window.end],
        )?;
        Ok(())
    }

    pub fn split(
        &mut self,
        slice: &Slice,
        children: [Window; 2],
        attempts: u32,
        retry_at: i64,
        error: Option<&str>,
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM slice WHERE run_id=? AND start_ms=? AND end_ms=?",
            params![self.run, slice.window.start, slice.window.end],
        )?;
        for child in children {
            Self::insert_slice(&tx, self.run, child, attempts, retry_at, error)?;
        }
        tx.execute(
            "UPDATE run SET not_before_ms=GREATEST(not_before_ms,?) WHERE run_id=?",
            [retry_at, self.run],
        )?;
        tx.commit()
    }

    pub fn retry(
        &mut self,
        slice: &Slice,
        attempts: u32,
        consecutive_503: u32,
        retry_at: i64,
        error: &str,
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE slice SET status='pending',attempts=?,consecutive_503=?,retry_at_ms=?,error=? WHERE run_id=? AND start_ms=? AND end_ms=?", params![attempts,consecutive_503,retry_at,error,self.run,slice.window.start,slice.window.end])?;
        tx.execute(
            "UPDATE run SET not_before_ms=GREATEST(not_before_ms,?) WHERE run_id=?",
            [retry_at, self.run],
        )?;
        tx.commit()
    }

    pub fn fail(&mut self, slice: &Slice, attempts: u32, retry_at: i64, error: &str) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE slice SET status='failed',attempts=?,error=? WHERE run_id=? AND start_ms=? AND end_ms=?",
            params![attempts, error, self.run, slice.window.start, slice.window.end],
        )?;
        tx.execute(
            "UPDATE run SET status='paused',not_before_ms=GREATEST(not_before_ms,?) WHERE run_id=?",
            [retry_at, self.run],
        )?;
        tx.commit()
    }

    fn write_slice(
        tx: &Transaction<'_>,
        run: i64,
        window: Window,
        events: &[Event],
        now: i64,
    ) -> Result<()> {
        tx.query_row(
            "SELECT start_ms FROM slice WHERE run_id=? AND status='active' AND start_ms=? AND end_ms=?",
            params![run, window.start, window.end],
            |row| row.get::<_, i64>(0),
        )?;
        // USGS joins ids with commas itself, so no id contains one.
        let ids: Vec<&str> = events.iter().map(|event| event.id.as_str()).collect();
        let mut latest: HashMap<String, (String, Option<i64>)> = HashMap::new();
        let mut stmt = tx.prepare("SELECT ext_id,raw_json,source_updated_ms FROM revision WHERE source='usgs' AND ext_id IN (SELECT unnest(string_split(?,','))) ORDER BY seq_id")?;
        let mut rows = stmt.query([ids.join(",")])?;
        while let Some(row) = rows.next()? {
            latest.insert(row.get(0)?, (row.get(1)?, row.get(2)?));
        }
        let mut seq: i64 =
            tx.query_row("SELECT COALESCE(MAX(seq_id),0) FROM revision", [], |r| {
                r.get(0)
            })?;
        // Row-by-row INSERT took about 0.3 s per event; the appender joins this transaction.
        let mut appender = tx.appender("revision")?;
        for event in events {
            let content = (event.raw_json.clone(), event.source_updated_ms);
            if latest.get(&event.id) == Some(&content) {
                continue;
            }
            latest.insert(event.id.clone(), content);
            seq += 1;
            appender.append_row(params![
                seq,
                "usgs",
                event.id,
                event.origin_time_ms,
                event.source_updated_ms,
                now,
                event.latitude,
                event.longitude,
                event.depth_km,
                event.magnitude,
                event.mag_type,
                event.status,
                event.raw_json
            ])?;
        }
        appender.flush()?;
        drop(appender);
        tx.execute("UPDATE slice SET status='done',row_count=?,committed_ms=?,error=NULL WHERE run_id=? AND start_ms=? AND end_ms=?", params![events.len() as i64,now,run,window.start,window.end])?;
        tx.execute("UPDATE run SET status='complete' WHERE run_id=? AND NOT EXISTS (SELECT 1 FROM slice WHERE run_id=? AND status<>'done')", [run, run])?;
        Ok(())
    }

    pub fn commit(&mut self, window: Window, events: &[Event], now: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        Self::write_slice(&tx, self.run, window, events, now)?;
        tx.commit()
    }

    pub fn pause(&mut self) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE slice SET status='pending' WHERE status='active'",
            [],
        )?;
        tx.execute(
            "UPDATE run SET status='paused' WHERE run_id=? AND status<>'complete'",
            [self.run],
        )?;
        tx.commit()
    }

    pub fn resume(&mut self) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE slice SET status='pending',attempts=0,consecutive_503=0,retry_at_ms=0 WHERE status='failed'", [])?;
        tx.execute(
            "UPDATE run SET status='running' WHERE run_id=? AND status<>'complete'",
            [self.run],
        )?;
        tx.commit()
    }

    pub fn progress(&self) -> Result<Progress> {
        self.conn.query_row("SELECT COUNT(*),COUNT(*) FILTER (WHERE status='done'),COUNT(*) FILTER (WHERE status='failed'),COALESCE(SUM(row_count),0)::BIGINT,(SELECT MAX(committed_ms) FROM slice),(SELECT status FROM run WHERE run_id=$1),(SELECT error FROM slice WHERE run_id=$1 AND error IS NOT NULL ORDER BY (status='failed') DESC,retry_at_ms DESC,start_ms LIMIT 1),(SELECT not_before_ms FROM run WHERE run_id=$1),COALESCE(MAX(attempts) FILTER (WHERE status<>'done'),0)::BIGINT FROM slice WHERE run_id=$1", [self.run], |r| Ok(Progress { total:r.get(0)?, done:r.get(1)?, failed:r.get(2)?, rows:r.get(3)?, last_commit:r.get(4)?, status:r.get(5)?, error:r.get(6)?, retry_at:r.get(7)?, attempts:r.get(8)? }))
    }

    #[cfg(test)]
    pub fn revision_count(&self) -> i64 {
        self.conn
            .query_row("SELECT COUNT(*) FROM revision", [], |r| r.get(0))
            .unwrap()
    }

    /// Knowledge cuts, newest first: the end of each complete run that added revisions.
    pub fn cuts(&self) -> Result<Vec<i64>> {
        let mut stmt = self.conn.prepare("SELECT MAX(committed_ms) AS k FROM slice JOIN run USING (run_id) WHERE run.status='complete' GROUP BY run_id HAVING BOOL_OR(committed_ms IN (SELECT local_recorded_ms FROM revision)) ORDER BY k DESC")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        rows.collect()
    }

    /// Writes the revisions known at `cut` into a new directory that appears only when complete.
    pub fn export(&mut self, dir: &Path, cut: Option<i64>, now: i64) -> Result<(), String> {
        let temp = dir.with_extension("tmp");
        std::fs::create_dir_all(&temp).map_err(|err| err.to_string())?;
        let result = self
            .write_parquet(&temp, cut.unwrap_or(now), now)
            .map_err(|err| err.to_string())
            .and_then(|()| std::fs::rename(&temp, dir).map_err(|err| err.to_string()));
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&temp);
        }
        result
    }

    fn write_parquet(&mut self, dir: &Path, cut: i64, now: i64) -> Result<()> {
        // COPY takes no bound path, so quote it as a SQL string.
        let file = |name| dir.join(name).to_string_lossy().replace('\'', "''");
        let tx = self.conn.transaction()?;
        tx.execute_batch(&format!(
            "COPY (SELECT * FROM revision WHERE local_recorded_ms<={cut} ORDER BY seq_id) TO '{}' (FORMAT parquet);
             COPY (SELECT source,filters,{cut}::BIGINT AS cut_ms,{now}::BIGINT AS exported_ms,(SELECT COUNT(*) FROM revision WHERE local_recorded_ms<={cut}) AS revisions,'Geçmiş katalog kaydıdır; deprem tahmini yapmaz.' AS note FROM run WHERE run_id={}) TO '{}' (FORMAT parquet);",
            file("revision.parquet"),
            self.run,
            file("kesit.parquet"),
        ))?;
        tx.commit()
    }

    /// Latest source version of each event among revisions recorded locally up to `cut`.
    /// `raw_json` stays empty: it is not shown and would take most of the memory.
    pub fn events(&self, cut: Option<i64>) -> Result<Vec<Event>> {
        let mut stmt = self.conn.prepare("SELECT ext_id,lon,lat,depth_km,mag,origin_time_ms,source_updated_ms,mag_type,status,'' FROM (SELECT *,ROW_NUMBER() OVER (PARTITION BY source,ext_id ORDER BY COALESCE(source_updated_ms,local_recorded_ms) DESC,seq_id DESC) AS rn FROM revision WHERE local_recorded_ms<=?) WHERE rn=1 ORDER BY origin_time_ms,ext_id")?;
        let rows = stmt.query_map([cut.unwrap_or(i64::MAX)], event)?;
        rows.collect()
    }

    /// Every stored revision of one event up to `cut`, oldest first, with its local record time.
    pub fn history(&self, id: &str, cut: Option<i64>) -> Result<Vec<(i64, Event)>> {
        let mut stmt = self.conn.prepare("SELECT ext_id,lon,lat,depth_km,mag,origin_time_ms,source_updated_ms,mag_type,status,raw_json,local_recorded_ms FROM revision WHERE ext_id=? AND local_recorded_ms<=? ORDER BY seq_id")?;
        let rows = stmt.query_map(params![id, cut.unwrap_or(i64::MAX)], |r| {
            Ok((r.get(10)?, event(r)?))
        })?;
        rows.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    const FIRST: Window = Window { start: 0, end: 9 };
    const SECOND: Window = Window { start: 10, end: 19 };
    fn events(id: &str, time: i64) -> Vec<Event> {
        let feature = serde_json::json!({"type":"FeatureCollection","features":[{"id":id,"properties":{"type":"earthquake","time":time,"updated":time+1,"mag":4.0,"magType":"mb","status":"synthetic"},"geometry":{"type":"Point","coordinates":[37.0,38.0,10.0]}}]});
        crate::ingest::parse_batch(feature.to_string().as_bytes())
            .unwrap()
            .events
    }
    fn initialize(path: &Path) -> Store {
        let mut store = Store::open(path).unwrap();
        store.initialize(19, &[FIRST, SECOND]).unwrap();
        store
    }
    fn revisions(store: &Store) -> Vec<(i64, String, String, i64)> {
        let mut stmt = store
            .conn
            .prepare(
                "SELECT seq_id,ext_id,raw_json,local_recorded_ms FROM revision ORDER BY seq_id",
            )
            .unwrap();
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap();
        rows.collect::<Result<Vec<_>>>().unwrap()
    }

    #[test]
    fn crash_writer_child() {
        let Some(path) = std::env::var_os("DEPREM_M2_CRASH_DB") else {
            return;
        };
        let path = std::path::PathBuf::from(path);
        let mut store = initialize(&path);
        store.activate(FIRST).unwrap();
        store
            .commit(FIRST, &events("synthetic-committed", 1), 100)
            .unwrap();
        store.activate(SECOND).unwrap();
        let tx = store.conn.transaction().unwrap();
        Store::write_slice(&tx, 1, SECOND, &events("synthetic-uncommitted", 10), 200).unwrap();
        // The parent kills this process while both revisions and done flag are uncommitted.
        fs::write(path.with_extension("ready"), b"transaction open").unwrap();
        loop {
            thread::sleep(Duration::from_secs(1));
        }
    }

    #[test]
    fn killed_write_recovers_only_committed_and_resumes_identically_offline() {
        let dir = std::env::temp_dir().join(format!("deprem-m2-crash-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("interrupted.duckdb");
        let clean_path = dir.join("uninterrupted.duckdb");
        let marker = path.with_extension("ready");
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "store::tests::crash_writer_child", "--nocapture"])
            .env("DEPREM_M2_CRASH_DB", &path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while !marker.exists() && start.elapsed() < Duration::from_secs(30) {
            if child.try_wait().unwrap().is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let ready = marker.exists();
        let _ = child.kill();
        child.wait().unwrap();
        assert!(ready, "child never reached the uncommitted write");
        let mut resumed = initialize(&path);
        assert_eq!(
            resumed
                .events(None)
                .unwrap()
                .iter()
                .map(|e| e.id.as_str())
                .collect::<Vec<_>>(),
            vec!["synthetic-committed"]
        );
        assert_eq!(resumed.progress().unwrap().done, 1);
        assert_eq!(resumed.next().unwrap().unwrap().window, SECOND);
        resumed.activate(SECOND).unwrap();
        resumed
            .commit(SECOND, &events("synthetic-uncommitted", 10), 200)
            .unwrap();
        let mut clean = initialize(&clean_path);
        clean.activate(FIRST).unwrap();
        clean
            .commit(FIRST, &events("synthetic-committed", 1), 100)
            .unwrap();
        clean.activate(SECOND).unwrap();
        clean
            .commit(SECOND, &events("synthetic-uncommitted", 10), 200)
            .unwrap();
        assert_eq!(revisions(&resumed), revisions(&clean));
        assert_eq!(resumed.progress().unwrap().status, "complete");
        drop(resumed);
        drop(clean);
        let reopened = initialize(&path);
        assert_eq!(reopened.events(None).unwrap().len(), 2);
        assert!(reopened.next().unwrap().is_none());
        drop(reopened);
        for file in [path, clean_path, marker] {
            fs::remove_file(file).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn parquet_copy_reads_back_the_same_revisions_up_to_the_cut() {
        // The quote checks path escaping.
        let dir =
            std::env::temp_dir().join(format!("hiposantr-m3-d'export-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut store = initialize(&dir.join("catalog.duckdb"));
        for (window, id, time, now) in [
            (FIRST, "synthetic-1", 1, 100),
            (SECOND, "synthetic-2", 10, 200),
        ] {
            store.activate(window).unwrap();
            store.commit(window, &events(id, time), now).unwrap();
        }
        for (name, cut, expected) in [("all", None, 2), ("cut", Some(100), 1)] {
            let out = dir.join(name);
            store.export(&out, cut, 300).unwrap();
            assert!(!out.with_extension("tmp").exists());
            let file = |f| out.join(f).to_string_lossy().replace('\'', "''");
            let k = cut.unwrap_or(300);
            let (rows, differences, info): (i64, i64, bool) = store.conn.query_row(&format!(
                "WITH p AS (SELECT * FROM read_parquet('{0}')), r AS (SELECT * FROM revision WHERE local_recorded_ms<={k})
                 SELECT (SELECT COUNT(*) FROM p),
                        (SELECT COUNT(*) FROM ((FROM p EXCEPT ALL FROM r) UNION ALL (FROM r EXCEPT ALL FROM p))),
                        (SELECT cut_ms={k} AND revisions={expected} FROM read_parquet('{1}'))",
                file("revision.parquet"), file("kesit.parquet")
            ), [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
            assert_eq!((rows, differences, info), (expected, 0, true));
        }
        // A failed export leaves neither a partial copy nor its temporary directory.
        assert!(store.export(&dir.join("all"), None, 300).is_err());
        assert!(!dir.join("all.tmp").exists());
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }
}

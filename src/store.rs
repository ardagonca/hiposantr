use crate::ingest::Event;
use duckdb::{params, Connection, Result, Transaction};
use std::{collections::HashMap, path::Path};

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

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        conn.execute(
            "UPDATE slice SET status='pending' WHERE status='active'",
            [],
        )?;
        Ok(Self { conn })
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
            Self::insert_slice(&tx, *window, 0, 0, None)?;
        }
        tx.commit()
    }

    fn insert_slice(
        tx: &Transaction<'_>,
        window: Window,
        attempts: u32,
        retry_at: i64,
        error: Option<&str>,
    ) -> Result<()> {
        tx.execute("INSERT INTO slice (run_id,start_ms,end_ms,status,attempts,retry_at_ms,error) VALUES (1,?,?,'pending',?,?,?)", params![window.start, window.end, attempts, retry_at, error])?;
        Ok(())
    }

    pub fn next(&self) -> Result<Option<Slice>> {
        let mut stmt = self.conn.prepare("SELECT start_ms,end_ms,attempts,consecutive_503,GREATEST(retry_at_ms,(SELECT not_before_ms FROM run)) AS due FROM slice WHERE status='pending' ORDER BY due,start_ms LIMIT 1")?;
        let mut rows = stmt.query([])?;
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
                })
            })
            .transpose()
    }

    pub fn activate(&self, window: Window) -> Result<()> {
        self.conn.execute(
            "UPDATE slice SET status='active' WHERE start_ms=? AND end_ms=?",
            params![window.start, window.end],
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
            "DELETE FROM slice WHERE start_ms=? AND end_ms=?",
            params![slice.window.start, slice.window.end],
        )?;
        for child in children {
            Self::insert_slice(&tx, child, attempts, retry_at, error)?;
        }
        tx.execute(
            "UPDATE run SET not_before_ms=GREATEST(not_before_ms,?)",
            [retry_at],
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
        tx.execute("UPDATE slice SET status='pending',attempts=?,consecutive_503=?,retry_at_ms=?,error=? WHERE start_ms=? AND end_ms=?", params![attempts,consecutive_503,retry_at,error,slice.window.start,slice.window.end])?;
        tx.execute(
            "UPDATE run SET not_before_ms=GREATEST(not_before_ms,?)",
            [retry_at],
        )?;
        tx.commit()
    }

    pub fn fail(&mut self, slice: &Slice, attempts: u32, retry_at: i64, error: &str) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE slice SET status='failed',attempts=?,error=? WHERE start_ms=? AND end_ms=?",
            params![attempts, error, slice.window.start, slice.window.end],
        )?;
        tx.execute(
            "UPDATE run SET status='paused',not_before_ms=GREATEST(not_before_ms,?)",
            [retry_at],
        )?;
        tx.commit()
    }

    fn write_slice(tx: &Transaction<'_>, window: Window, events: &[Event], now: i64) -> Result<()> {
        tx.query_row(
            "SELECT start_ms FROM slice WHERE status='active' AND start_ms=? AND end_ms=?",
            params![window.start, window.end],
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
        tx.execute("UPDATE slice SET status='done',row_count=?,committed_ms=?,error=NULL WHERE start_ms=? AND end_ms=?", params![events.len() as i64,now,window.start,window.end])?;
        tx.execute("UPDATE run SET status='complete' WHERE NOT EXISTS (SELECT 1 FROM slice WHERE status<>'done')", [])?;
        Ok(())
    }

    pub fn commit(&mut self, window: Window, events: &[Event], now: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        Self::write_slice(&tx, window, events, now)?;
        tx.commit()
    }

    pub fn pause(&mut self) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE slice SET status='pending' WHERE status='active'",
            [],
        )?;
        tx.execute(
            "UPDATE run SET status='paused' WHERE status<>'complete'",
            [],
        )?;
        tx.commit()
    }

    pub fn resume(&mut self) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE slice SET status='pending',attempts=0,consecutive_503=0,retry_at_ms=0 WHERE status='failed'", [])?;
        tx.execute(
            "UPDATE run SET status='running' WHERE status<>'complete'",
            [],
        )?;
        tx.commit()
    }

    pub fn progress(&self) -> Result<Progress> {
        self.conn.query_row("SELECT COUNT(*),COUNT(*) FILTER (WHERE status='done'),COUNT(*) FILTER (WHERE status='failed'),COALESCE(SUM(row_count),0)::BIGINT,MAX(committed_ms),(SELECT status FROM run),(SELECT error FROM slice WHERE error IS NOT NULL ORDER BY (status='failed') DESC,retry_at_ms DESC,start_ms LIMIT 1),(SELECT not_before_ms FROM run),COALESCE(MAX(attempts) FILTER (WHERE status<>'done'),0)::BIGINT FROM slice", [], |r| Ok(Progress { total:r.get(0)?, done:r.get(1)?, failed:r.get(2)?, rows:r.get(3)?, last_commit:r.get(4)?, status:r.get(5)?, error:r.get(6)?, retry_at:r.get(7)?, attempts:r.get(8)? }))
    }

    #[cfg(test)]
    pub fn revision_count(&self) -> i64 {
        self.conn
            .query_row("SELECT COUNT(*) FROM revision", [], |r| r.get(0))
            .unwrap()
    }

    pub fn events(&self) -> Result<Vec<Event>> {
        let mut stmt = self.conn.prepare("SELECT ext_id,lon,lat,depth_km,mag,origin_time_ms,source_updated_ms,mag_type,status,raw_json FROM (SELECT *,ROW_NUMBER() OVER (PARTITION BY source,ext_id ORDER BY COALESCE(source_updated_ms,local_recorded_ms) DESC,seq_id DESC) AS rn FROM revision) WHERE rn=1 ORDER BY mag DESC NULLS LAST,ext_id")?;
        let rows = stmt.query_map([], |r| {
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
        Store::write_slice(&tx, SECOND, &events("synthetic-uncommitted", 10), 200).unwrap();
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
                .events()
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
        assert_eq!(reopened.events().unwrap().len(), 2);
        assert!(reopened.next().unwrap().is_none());
        drop(reopened);
        for file in [path, clean_path, marker] {
            fs::remove_file(file).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
}

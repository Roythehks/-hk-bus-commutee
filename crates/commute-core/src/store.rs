use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use chrono::{DateTime, FixedOffset, TimeZone, Utc};
use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{CommuteError, Result};
use crate::guide::parse_bay_code;
use crate::model::{
    CommuteProfile, CrossingType, Direction, Operator, RideTimes, RouteStopRecord, SegmentStats,
    StopRecord, TransferOverride,
};
use crate::provider::kmb::KmbProvider;
use crate::provider::BusProvider;
use crate::timeutil::{adjacent_buckets, hk_offset, time_bucket_15};

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS stops (
    operator TEXT NOT NULL,
    stop_id TEXT NOT NULL,
    name_tc TEXT NOT NULL,
    name_en TEXT NOT NULL,
    lat REAL NOT NULL,
    lon REAL NOT NULL,
    bay_code TEXT,
    PRIMARY KEY (operator, stop_id)
);

CREATE TABLE IF NOT EXISTS route_stops (
    operator TEXT NOT NULL,
    route TEXT NOT NULL,
    direction TEXT NOT NULL,
    service_type TEXT NOT NULL,
    seq INTEGER NOT NULL,
    stop_id TEXT NOT NULL,
    PRIMARY KEY (operator, route, direction, service_type, seq)
);
CREATE INDEX IF NOT EXISTS idx_route_stops_stop_id ON route_stops(stop_id);

CREATE TABLE IF NOT EXISTS routes (
    operator TEXT NOT NULL,
    route TEXT NOT NULL,
    direction TEXT NOT NULL,
    service_type TEXT NOT NULL,
    orig_tc TEXT NOT NULL,
    dest_tc TEXT NOT NULL,
    PRIMARY KEY (operator, route, direction, service_type)
);

CREATE TABLE IF NOT EXISTS sync_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS profiles (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    json_payload TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS segment_stats (
    operator TEXT NOT NULL,
    route TEXT NOT NULL,
    board_stop_id TEXT NOT NULL,
    alight_stop_id TEXT NOT NULL,
    time_bucket TEXT NOT NULL,
    typical_mins REAL NOT NULL,
    p85_mins REAL NOT NULL,
    sample_count INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (operator, route, board_stop_id, alight_stop_id, time_bucket)
);

CREATE TABLE IF NOT EXISTS transfer_overrides (
    from_stop_id TEXT NOT NULL,
    to_stop_id TEXT NOT NULL,
    crossing_type TEXT NOT NULL,
    walk_mins INTEGER NOT NULL,
    headline_override TEXT,
    landmark_note TEXT NOT NULL,
    PRIMARY KEY (from_stop_id, to_stop_id)
);
"#;

pub struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        if let Some(parent) = path.as_ref().parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| CommuteError::Store(format!("create db dir: {e}")))?;
            }
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| CommuteError::Store("sqlite mutex poisoned".into()))
    }

    pub fn needs_static_sync(&self, now: DateTime<FixedOffset>) -> Result<bool> {
        let conn = self.conn()?;
        let last: Option<String> = conn
            .query_row(
                "SELECT value FROM sync_meta WHERE key = 'kmb_static_synced_at'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        let Some(last) = last else {
            return Ok(true);
        };
        let last = DateTime::parse_from_rfc3339(&last)
            .map_err(|e| CommuteError::Store(format!("bad sync timestamp: {e}")))?;
        let today_cut = today_0500(now);
        let boundary = if now >= today_cut {
            today_cut
        } else {
            today_cut - chrono::Duration::days(1)
        };
        Ok(last < boundary)
    }

    pub async fn sync_kmb_static(&self, provider: &KmbProvider, force: bool) -> Result<bool> {
        let now = Utc::now().with_timezone(&hk_offset());
        if !force && !self.needs_static_sync(now)? {
            return Ok(false);
        }
        let routes = provider.fetch_routes().await?;
        let stops = provider.fetch_stops().await?;
        let route_stops = provider.fetch_route_stops().await?;

        let conn = self.conn()?;
        let tx = conn.unchecked_transaction()?;
        tx.execute("DELETE FROM stops WHERE operator = 'KMB'", [])?;
        tx.execute("DELETE FROM route_stops WHERE operator = 'KMB'", [])?;
        tx.execute("DELETE FROM routes WHERE operator = 'KMB'", [])?;

        {
            let mut stmt = tx.prepare(
                "INSERT INTO stops(operator, stop_id, name_tc, name_en, lat, lon, bay_code)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for stop in &stops {
                stmt.execute(params![
                    stop.operator.as_str(),
                    stop.stop_id,
                    stop.name_tc,
                    stop.name_en,
                    stop.lat,
                    stop.lon,
                    stop.bay_code,
                ])?;
            }
        }
        {
            let mut stmt = tx.prepare(
                "INSERT INTO route_stops(operator, route, direction, service_type, seq, stop_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for row in &route_stops {
                stmt.execute(params![
                    row.operator.as_str(),
                    row.route,
                    row.direction.as_bound(),
                    row.service_type,
                    row.seq,
                    row.stop_id,
                ])?;
            }
        }
        {
            let mut stmt = tx.prepare(
                "INSERT INTO routes(operator, route, direction, service_type, orig_tc, dest_tc)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for row in &routes {
                stmt.execute(params![
                    "KMB",
                    row.route,
                    row.direction.as_bound(),
                    row.service_type,
                    row.orig_tc,
                    row.dest_tc,
                ])?;
            }
        }
        tx.execute(
            "INSERT INTO sync_meta(key, value) VALUES('kmb_static_synced_at', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![now.to_rfc3339()],
        )?;
        tx.execute(
            "INSERT INTO sync_meta(key, value) VALUES('kmb_stop_count', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![stops.len().to_string()],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn stop_count(&self) -> Result<i64> {
        let conn = self.conn()?;
        Ok(conn.query_row("SELECT COUNT(*) FROM stops", [], |row| row.get(0))?)
    }

    pub fn route_stop_count(&self) -> Result<i64> {
        let conn = self.conn()?;
        Ok(conn.query_row("SELECT COUNT(*) FROM route_stops", [], |row| row.get(0))?)
    }

    pub fn get_stop(&self, operator: Operator, stop_id: &str) -> Result<Option<StopRecord>> {
        let conn = self.conn()?;
        conn.query_row(
            "SELECT operator, stop_id, name_tc, name_en, lat, lon, bay_code
             FROM stops WHERE operator = ?1 AND stop_id = ?2",
            params![operator.as_str(), stop_id],
            map_stop,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn search_routes(&self, query: &str, limit: u32) -> Result<Vec<crate::model::RouteSummary>> {
        let conn = self.conn()?;
        let trimmed = query.trim();
        let prefix = format!("{trimmed}%");
        let contains = format!("%{trimmed}%");
        let mut stmt = conn.prepare(
            "SELECT operator, route, direction, service_type, orig_tc, dest_tc
             FROM routes
             WHERE route LIKE ?1 OR route LIKE ?2 OR orig_tc LIKE ?2 OR dest_tc LIKE ?2
             ORDER BY CASE WHEN route LIKE ?1 THEN 0 ELSE 1 END, route, direction, service_type
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![prefix, contains, limit.max(1)], |row| {
            let operator: String = row.get(0)?;
            let direction: String = row.get(2)?;
            Ok(crate::model::RouteSummary {
                operator: Operator::parse(&operator).unwrap_or(Operator::Kmb),
                route: row.get(1)?,
                direction: Direction::parse(&direction).unwrap_or(Direction::Outbound),
                service_type: row.get(3)?,
                origin_tc: row.get(4)?,
                dest_tc: row.get(5)?,
            })
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn get_route_stops_with_proximity(
        &self,
        operator: Operator,
        route: &str,
        direction: Direction,
        service_type: &str,
        ref_lat: Option<f64>,
        ref_lon: Option<f64>,
    ) -> Result<Vec<crate::model::StopWithDistance>> {
        let rows = self.route_stops(operator, route, direction, service_type)?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let stop = self
                .get_stop(operator, &row.stop_id)?
                .ok_or_else(|| CommuteError::Data(format!("missing stop {}", row.stop_id)))?;
            let distance_meters = match (ref_lat, ref_lon) {
                (Some(lat), Some(lon)) => {
                    Some(crate::geo::haversine_m(lat, lon, stop.lat, stop.lon).round() as u32)
                }
                _ => None,
            };
            out.push(crate::model::StopWithDistance {
                seq: row.seq,
                stop_id: stop.stop_id,
                name_tc: stop.name_tc,
                bay_code: stop.bay_code,
                lat: stop.lat,
                lon: stop.lon,
                distance_meters,
            });
        }
        Ok(out)
    }

    pub fn list_profile_summaries(&self) -> Result<Vec<crate::model::CommuteProfileSummary>> {
        let mut out = Vec::new();
        for (id, _, _) in self.list_profiles()? {
            let profile = self.load_profile(&id)?;
            out.push(crate::model::CommuteProfileSummary {
                id: profile.id,
                name: profile.name,
                origin_label: profile.origin.label,
                destination_label: profile.destination.label,
                deadline_hhmm: profile.deadline_hhmm,
                plan_count: profile.pinned_plans.len() as u32,
            });
        }
        Ok(out)
    }

    pub fn list_loaded_profiles(&self) -> Result<Vec<CommuteProfile>> {
        let mut out = Vec::new();
        for (id, _, _) in self.list_profiles()? {
            out.push(self.load_profile(&id)?);
        }
        Ok(out)
    }

    pub fn lookup_stops_by_name(&self, query: &str) -> Result<Vec<StopRecord>> {
        let conn = self.conn()?;
        let like = format!("%{query}%");
        let mut stmt = conn.prepare(
            "SELECT operator, stop_id, name_tc, name_en, lat, lon, bay_code
             FROM stops WHERE name_tc LIKE ?1 OR name_en LIKE ?1 OR stop_id = ?2
             ORDER BY name_tc LIMIT 50",
        )?;
        let rows = stmt.query_map(params![like, query], map_stop)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn all_stops(&self, operator: Operator) -> Result<Vec<StopRecord>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT operator, stop_id, name_tc, name_en, lat, lon, bay_code
             FROM stops WHERE operator = ?1",
        )?;
        let rows = stmt.query_map(params![operator.as_str()], map_stop)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn route_stops(
        &self,
        operator: Operator,
        route: &str,
        direction: Direction,
        service_type: &str,
    ) -> Result<Vec<RouteStopRecord>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT operator, route, direction, service_type, seq, stop_id
             FROM route_stops
             WHERE operator = ?1 AND route = ?2 AND direction = ?3 AND service_type = ?4
             ORDER BY seq",
        )?;
        let rows = stmt.query_map(
            params![
                operator.as_str(),
                route,
                direction.as_bound(),
                service_type
            ],
            map_route_stop,
        )?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn all_route_stops(&self, operator: Operator) -> Result<Vec<RouteStopRecord>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT operator, route, direction, service_type, seq, stop_id
             FROM route_stops WHERE operator = ?1",
        )?;
        let rows = stmt.query_map(params![operator.as_str()], map_route_stop)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn routes_serving_stop(&self, stop_id: &str) -> Result<Vec<RouteStopRecord>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT operator, route, direction, service_type, seq, stop_id
             FROM route_stops WHERE stop_id = ?1",
        )?;
        let rows = stmt.query_map(params![stop_id], map_route_stop)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn prev_stop(
        &self,
        operator: Operator,
        route: &str,
        direction: Direction,
        service_type: &str,
        stop_id: &str,
    ) -> Result<Option<StopRecord>> {
        let seq: Option<u32> = {
            let conn = self.conn()?;
            conn.query_row(
                "SELECT seq FROM route_stops
                 WHERE operator=?1 AND route=?2 AND direction=?3 AND service_type=?4 AND stop_id=?5
                 ORDER BY seq LIMIT 1",
                params![
                    operator.as_str(),
                    route,
                    direction.as_bound(),
                    service_type,
                    stop_id
                ],
                |row| row.get(0),
            )
            .optional()?
        };
        let Some(seq) = seq else {
            return Ok(None);
        };
        if seq <= 1 {
            return Ok(None);
        }
        let prev_id: Option<String> = {
            let conn = self.conn()?;
            conn.query_row(
                "SELECT stop_id FROM route_stops
                 WHERE operator=?1 AND route=?2 AND direction=?3 AND service_type=?4 AND seq=?5",
                params![
                    operator.as_str(),
                    route,
                    direction.as_bound(),
                    service_type,
                    seq - 1
                ],
                |row| row.get(0),
            )
            .optional()?
        };
        match prev_id {
            Some(id) => self.get_stop(operator, &id),
            None => Ok(None),
        }
    }

    pub fn first_stop_of_route(
        &self,
        route: &str,
        direction: Direction,
        service_type: &str,
    ) -> Result<Option<StopRecord>> {
        let stops = self.route_stops(Operator::Kmb, route, direction, service_type)?;
        match stops.first() {
            Some(row) => self.get_stop(Operator::Kmb, &row.stop_id),
            None => Ok(None),
        }
    }

    pub fn save_profile(&self, profile: &CommuteProfile) -> Result<()> {
        let conn = self.conn()?;
        let payload = serde_json::to_string(profile)?;
        let now = Utc::now().with_timezone(&hk_offset()).to_rfc3339();
        conn.execute(
            "INSERT INTO profiles(id, name, json_payload, updated_at) VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, json_payload=excluded.json_payload, updated_at=excluded.updated_at",
            params![profile.id, profile.name, payload, now],
        )?;
        Ok(())
    }

    pub fn load_profile(&self, id: &str) -> Result<CommuteProfile> {
        let conn = self.conn()?;
        let payload: String = conn
            .query_row(
                "SELECT json_payload FROM profiles WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| CommuteError::Profile(format!("profile {id} not found")))?;
        Ok(serde_json::from_str(&payload)?)
    }

    pub fn list_profiles(&self) -> Result<Vec<(String, String, String)>> {
        let conn = self.conn()?;
        let mut stmt =
            conn.prepare("SELECT id, name, updated_at FROM profiles ORDER BY id")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn delete_profile(&self, id: &str) -> Result<()> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM profiles WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn upsert_transfer_override(&self, item: &TransferOverride) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO transfer_overrides(from_stop_id, to_stop_id, crossing_type, walk_mins, headline_override, landmark_note)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(from_stop_id, to_stop_id) DO UPDATE SET
               crossing_type=excluded.crossing_type,
               walk_mins=excluded.walk_mins,
               headline_override=excluded.headline_override,
               landmark_note=excluded.landmark_note",
            params![
                item.from_stop_id,
                item.to_stop_id,
                item.crossing_type.as_str(),
                item.walk_mins,
                item.headline_override,
                item.landmark_note,
            ],
        )?;
        Ok(())
    }

    pub fn get_transfer_override(
        &self,
        from_stop_id: &str,
        to_stop_id: &str,
    ) -> Result<Option<TransferOverride>> {
        let conn = self.conn()?;
        conn.query_row(
            "SELECT from_stop_id, to_stop_id, crossing_type, walk_mins, headline_override, landmark_note
             FROM transfer_overrides WHERE from_stop_id=?1 AND to_stop_id=?2",
            params![from_stop_id, to_stop_id],
            |row| {
                let crossing: String = row.get(2)?;
                Ok(TransferOverride {
                    from_stop_id: row.get(0)?,
                    to_stop_id: row.get(1)?,
                    crossing_type: CrossingType::parse(&crossing),
                    walk_mins: row.get::<_, i64>(3)? as u16,
                    headline_override: row.get(4)?,
                    landmark_note: row.get(5)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn lookup_ride_times(
        &self,
        operator: Operator,
        route: &str,
        board_stop_id: &str,
        alight_stop_id: &str,
        depart_at: DateTime<FixedOffset>,
        fallback_typical: u16,
        fallback_p85: u16,
    ) -> Result<RideTimes> {
        let bucket = time_bucket_15(depart_at);
        if let Some(stats) = self.get_segment_stats(
            operator,
            route,
            board_stop_id,
            alight_stop_id,
            &bucket,
        )? {
            return Ok(RideTimes {
                typical: stats.typical_mins.round().max(1.0) as u16,
                p85: stats.p85_mins.round().max(1.0) as u16,
            });
        }
        for adj in adjacent_buckets(&bucket) {
            if let Some(stats) =
                self.get_segment_stats(operator, route, board_stop_id, alight_stop_id, &adj)?
            {
                return Ok(RideTimes {
                    typical: stats.typical_mins.round().max(1.0) as u16,
                    p85: stats.p85_mins.round().max(1.0) as u16,
                });
            }
        }
        Ok(RideTimes {
            typical: fallback_typical,
            p85: fallback_p85,
        })
    }

    fn get_segment_stats(
        &self,
        operator: Operator,
        route: &str,
        board_stop_id: &str,
        alight_stop_id: &str,
        bucket: &str,
    ) -> Result<Option<SegmentStats>> {
        let conn = self.conn()?;
        conn.query_row(
            "SELECT typical_mins, p85_mins, sample_count FROM segment_stats
             WHERE operator=?1 AND route=?2 AND board_stop_id=?3 AND alight_stop_id=?4 AND time_bucket=?5",
            params![
                operator.as_str(),
                route,
                board_stop_id,
                alight_stop_id,
                bucket
            ],
            |row| {
                Ok(SegmentStats {
                    typical_mins: row.get(0)?,
                    p85_mins: row.get(1)?,
                    sample_count: row.get(2)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn record_actual_ride(
        &self,
        operator: Operator,
        route: &str,
        board_stop_id: &str,
        alight_stop_id: &str,
        actual_mins: u16,
        at: DateTime<FixedOffset>,
        fallback_typical: u16,
        fallback_p85: u16,
    ) -> Result<SegmentStats> {
        let bucket = time_bucket_15(at);
        let existing = self.get_segment_stats(
            operator,
            route,
            board_stop_id,
            alight_stop_id,
            &bucket,
        )?;
        let (typical_old, p85_old, count) = match existing {
            Some(s) => (s.typical_mins, s.p85_mins, s.sample_count),
            None => (f64::from(fallback_typical), f64::from(fallback_p85), 0),
        };
        let actual = f64::from(actual_mins);
        let typical_new = 0.25 * actual + 0.75 * typical_old;
        let p85_new = if actual > typical_old {
            0.25 * actual.max(p85_old) + 0.75 * p85_old
        } else {
            0.10 * actual.max(typical_new) + 0.90 * p85_old
        };
        let stats = SegmentStats {
            typical_mins: typical_new,
            p85_mins: p85_new.max(typical_new),
            sample_count: count + 1,
        };
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO segment_stats(operator, route, board_stop_id, alight_stop_id, time_bucket, typical_mins, p85_mins, sample_count)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(operator, route, board_stop_id, alight_stop_id, time_bucket) DO UPDATE SET
               typical_mins=excluded.typical_mins,
               p85_mins=excluded.p85_mins,
               sample_count=excluded.sample_count",
            params![
                operator.as_str(),
                route,
                board_stop_id,
                alight_stop_id,
                bucket,
                stats.typical_mins,
                stats.p85_mins,
                stats.sample_count,
            ],
        )?;
        Ok(stats)
    }

    pub fn load_graph(&self) -> Result<StaticGraph> {
        let stops = self.all_stops(Operator::Kmb)?;
        let route_stops = self.all_route_stops(Operator::Kmb)?;
        Ok(StaticGraph::new(stops, route_stops))
    }
}

fn today_0500(now: DateTime<FixedOffset>) -> DateTime<FixedOffset> {
    now.date_naive()
        .and_hms_opt(5, 0, 0)
        .and_then(|naive| now.timezone().from_local_datetime(&naive).single())
        .unwrap_or(now)
}

fn map_stop(row: &rusqlite::Row<'_>) -> rusqlite::Result<StopRecord> {
    let operator: String = row.get(0)?;
    let name_tc: String = row.get(2)?;
    let bay: Option<String> = row.get(6)?;
    Ok(StopRecord {
        operator: Operator::parse(&operator).unwrap_or(Operator::Kmb),
        stop_id: row.get(1)?,
        bay_code: bay.or_else(|| parse_bay_code(&name_tc)),
        name_tc,
        name_en: row.get(3)?,
        lat: row.get(4)?,
        lon: row.get(5)?,
    })
}

fn map_route_stop(row: &rusqlite::Row<'_>) -> rusqlite::Result<RouteStopRecord> {
    let operator: String = row.get(0)?;
    let direction: String = row.get(2)?;
    Ok(RouteStopRecord {
        operator: Operator::parse(&operator).unwrap_or(Operator::Kmb),
        route: row.get(1)?,
        direction: Direction::parse(&direction).unwrap_or(Direction::Outbound),
        service_type: row.get(3)?,
        seq: row.get(4)?,
        stop_id: row.get(5)?,
    })
}

/// In-memory static graph used by the pure engine / router / guide.
#[derive(Debug, Clone)]
pub struct StaticGraph {
    pub stops: HashMap<String, StopRecord>,
    pub route_stops: Vec<RouteStopRecord>,
    route_index: HashMap<(String, Direction, String), Vec<RouteStopRecord>>,
    stop_routes: HashMap<String, Vec<RouteStopRecord>>,
}

impl StaticGraph {
    pub fn new(stops: Vec<StopRecord>, route_stops: Vec<RouteStopRecord>) -> Self {
        let mut stop_map = HashMap::new();
        for stop in stops {
            stop_map.insert(stop.stop_id.clone(), stop);
        }
        let mut route_index: HashMap<(String, Direction, String), Vec<RouteStopRecord>> =
            HashMap::new();
        let mut stop_routes: HashMap<String, Vec<RouteStopRecord>> = HashMap::new();
        for row in &route_stops {
            route_index
                .entry((row.route.clone(), row.direction, row.service_type.clone()))
                .or_default()
                .push(row.clone());
            stop_routes
                .entry(row.stop_id.clone())
                .or_default()
                .push(row.clone());
        }
        for seq in route_index.values_mut() {
            seq.sort_by_key(|r| r.seq);
        }
        Self {
            stops: stop_map,
            route_stops,
            route_index,
            stop_routes,
        }
    }

    pub fn stop(&self, stop_id: &str) -> Option<&StopRecord> {
        self.stops.get(stop_id)
    }

    pub fn route_sequences(
        &self,
    ) -> impl Iterator<Item = (&str, Direction, &str, &[RouteStopRecord])> {
        self.route_index.iter().map(|((route, direction, service_type), seq)| {
            (route.as_str(), *direction, service_type.as_str(), seq.as_slice())
        })
    }

    pub fn sequence(
        &self,
        route: &str,
        direction: Direction,
        service_type: &str,
    ) -> &[RouteStopRecord] {
        self.route_index
            .get(&(route.to_string(), direction, service_type.to_string()))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn prev_stop(
        &self,
        route: &str,
        direction: Direction,
        service_type: &str,
        stop_id: &str,
    ) -> Option<&StopRecord> {
        let seq = self.sequence(route, direction, service_type);
        let idx = seq.iter().position(|r| r.stop_id == stop_id)?;
        if idx == 0 {
            return None;
        }
        self.stop(&seq[idx - 1].stop_id)
    }

    pub fn routes_at(&self, stop_id: &str) -> &[RouteStopRecord] {
        self.stop_routes
            .get(stop_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
}

pub trait GraphView {
    fn stop(&self, stop_id: &str) -> Option<StopRecord>;
    fn prev_stop(
        &self,
        route: &str,
        direction: Direction,
        service_type: &str,
        stop_id: &str,
    ) -> Option<StopRecord>;
    fn transfer_override(&self, from: &str, to: &str) -> Option<TransferOverride>;
    fn ride_times(
        &self,
        option: &crate::model::BusOption,
        depart_at: DateTime<FixedOffset>,
    ) -> RideTimes;
}

pub struct StoreGraph<'a> {
    pub store: &'a Store,
    pub graph: StaticGraph,
}

impl GraphView for StaticGraph {
    fn stop(&self, stop_id: &str) -> Option<StopRecord> {
        self.stops.get(stop_id).cloned()
    }

    fn prev_stop(
        &self,
        route: &str,
        direction: Direction,
        service_type: &str,
        stop_id: &str,
    ) -> Option<StopRecord> {
        StaticGraph::prev_stop(self, route, direction, service_type, stop_id).cloned()
    }

    fn transfer_override(&self, _from: &str, _to: &str) -> Option<TransferOverride> {
        None
    }

    fn ride_times(
        &self,
        option: &crate::model::BusOption,
        _depart_at: DateTime<FixedOffset>,
    ) -> RideTimes {
        RideTimes {
            typical: option.ride_mins_typical,
            p85: option.ride_mins_p85,
        }
    }
}

#[cfg(test)]
impl Store {
    pub fn insert_stop(&self, stop: &StopRecord) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO stops(operator, stop_id, name_tc, name_en, lat, lon, bay_code)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                stop.operator.as_str(),
                stop.stop_id,
                stop.name_tc,
                stop.name_en,
                stop.lat,
                stop.lon,
                stop.bay_code
            ],
        )?;
        Ok(())
    }

    pub fn insert_route(
        &self,
        route: &str,
        direction: Direction,
        service_type: &str,
        orig_tc: &str,
        dest_tc: &str,
    ) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO routes(operator, route, direction, service_type, orig_tc, dest_tc)
             VALUES ('KMB', ?1, ?2, ?3, ?4, ?5)",
            params![route, direction.as_bound(), service_type, orig_tc, dest_tc],
        )?;
        Ok(())
    }

    pub fn insert_route_stop(&self, row: &RouteStopRecord) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO route_stops(operator, route, direction, service_type, seq, stop_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                row.operator.as_str(),
                row.route,
                row.direction.as_bound(),
                row.service_type,
                row.seq,
                row.stop_id
            ],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod store_tests {
    use super::*;
    use crate::model::{PlaceAnchor, StopRecord};

    fn stop(id: &str, name: &str, lat: f64, lon: f64) -> StopRecord {
        StopRecord {
            operator: Operator::Kmb,
            stop_id: id.into(),
            name_tc: name.into(),
            name_en: name.into(),
            lat,
            lon,
            bay_code: Some("A1".into()),
        }
    }

    #[test]
    fn search_routes_and_stop_distances() {
        let store = Store::open_in_memory().unwrap();
        store
            .insert_route("11A", Direction::Outbound, "1", "北區", "尖沙咀")
            .unwrap();
        store
            .insert_route("11B", Direction::Outbound, "1", "北區", "奧運站")
            .unwrap();
        store
            .insert_route("11D", Direction::Outbound, "1", "北區東", "深水埗")
            .unwrap();
        store
            .insert_route("11P", Direction::Outbound, "1", "北區", "九龍站")
            .unwrap();
        store
            .insert_route("12X", Direction::Outbound, "1", "洪水橋", "佐敦")
            .unwrap();
        store.insert_stop(&stop("S1", "北區站", 22.4497, 114.1694)).unwrap();
        store.insert_stop(&stop("S2", "園景", 22.4460, 114.1700)).unwrap();
        store
            .insert_route_stop(&RouteStopRecord {
                operator: Operator::Kmb,
                route: "11B".into(),
                direction: Direction::Outbound,
                service_type: "1".into(),
                seq: 1,
                stop_id: "S1".into(),
            })
            .unwrap();
        store
            .insert_route_stop(&RouteStopRecord {
                operator: Operator::Kmb,
                route: "11B".into(),
                direction: Direction::Outbound,
                service_type: "1".into(),
                seq: 2,
                stop_id: "S2".into(),
            })
            .unwrap();

        let found = store.search_routes("11", 10).unwrap();
        let routes: Vec<_> = found.iter().map(|row| row.route.as_str()).collect();
        assert!(routes.contains(&"11A"));
        assert!(routes.contains(&"11B"));
        assert!(routes.contains(&"11D"));
        assert!(routes.contains(&"11P"));
        assert!(!routes.contains(&"12X"));

        let stops = store
            .get_route_stops_with_proximity(
                Operator::Kmb,
                "11B",
                Direction::Outbound,
                "1",
                Some(22.4497),
                Some(114.1694),
            )
            .unwrap();
        assert_eq!(stops.len(), 2);
        assert_eq!(stops[0].seq, 1);
        assert_eq!(stops[1].seq, 2);
        assert_eq!(stops[0].distance_meters, Some(0));
        assert!(stops[1].distance_meters.unwrap() > 200);
    }

    #[test]
    fn save_list_and_delete_profile() {
        let store = Store::open_in_memory().unwrap();
        let profile = CommuteProfile {
            id: "home".into(),
            name: "屋企返工".into(),
            origin: PlaceAnchor {
                id: "o".into(),
                label: "屋企".into(),
                lat: 22.5,
                lon: 114.1,
            },
            destination: PlaceAnchor {
                id: "d".into(),
                label: "公司".into(),
                lat: 22.3,
                lon: 114.2,
            },
            deadline_hhmm: Some("09:00".into()),
            safety_buffer_mins: 5,
            pinned_plans: vec![],
            allow_auto_discover: true,
        };
        store.save_profile(&profile).unwrap();
        let listed = store.list_profile_summaries().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].origin_label, "屋企");
        store.delete_profile("home").unwrap();
        assert!(store.list_profiles().unwrap().is_empty());
    }
}

impl GraphView for StoreGraph<'_> {
    fn stop(&self, stop_id: &str) -> Option<StopRecord> {
        self.graph.stop(stop_id).cloned()
    }

    fn prev_stop(
        &self,
        route: &str,
        direction: Direction,
        service_type: &str,
        stop_id: &str,
    ) -> Option<StopRecord> {
        self.graph
            .prev_stop(route, direction, service_type, stop_id)
            .cloned()
    }

    fn transfer_override(&self, from: &str, to: &str) -> Option<TransferOverride> {
        self.store.get_transfer_override(from, to).ok().flatten()
    }

    fn ride_times(
        &self,
        option: &crate::model::BusOption,
        depart_at: DateTime<FixedOffset>,
    ) -> RideTimes {
        self.store
            .lookup_ride_times(
                option.operator,
                &option.route,
                &option.board_stop_id,
                &option.alight_stop_id,
                depart_at,
                option.ride_mins_typical,
                option.ride_mins_p85,
            )
            .unwrap_or(RideTimes {
                typical: option.ride_mins_typical,
                p85: option.ride_mins_p85,
            })
    }
}

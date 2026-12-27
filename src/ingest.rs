use serde::Deserialize;
pub const USGS: &str = "https://earthquake.usgs.gov/fdsnws/event/1/";

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub id: String,
    pub longitude: f64,
    pub latitude: f64,
    pub depth_km: Option<f64>,
    pub magnitude: Option<f64>,
    pub origin_time_ms: i64,
    pub source_updated_ms: Option<i64>,
    pub mag_type: Option<String>,
    pub status: Option<String>,
    pub raw_json: String,
}

pub struct Batch {
    pub raw_count: usize,
    pub events: Vec<Event>,
}

#[derive(Deserialize)]
struct Collection {
    #[serde(rename = "type")]
    kind: String,
    features: Vec<serde_json::Value>,
    metadata: Option<Metadata>,
}

#[derive(Deserialize)]
struct Metadata {
    // USGS omits count when the request has a limit.
    count: Option<usize>,
}

#[derive(Deserialize)]
struct Feature {
    id: String,
    properties: Properties,
    geometry: Geometry,
}

#[derive(Deserialize)]
struct Properties {
    #[serde(rename = "type")]
    kind: String,
    mag: Option<f64>,
    time: i64,
    updated: Option<i64>,
    #[serde(rename = "magType")]
    mag_type: Option<String>,
    status: Option<String>,
}

#[derive(Deserialize)]
struct Geometry {
    #[serde(rename = "type")]
    kind: String,
    coordinates: Vec<Option<f64>>,
}

pub fn parse_batch(reader: impl std::io::Read) -> Result<Batch, String> {
    let collection: Collection = serde_json::from_reader(reader).map_err(|err| err.to_string())?;
    if collection.kind != "FeatureCollection" {
        return Err(t!(
            "GeoJSON FeatureCollection bekleniyordu",
            "Expected a GeoJSON FeatureCollection"
        ));
    }
    let raw_count = collection.features.len();
    if collection
        .metadata
        .and_then(|metadata| metadata.count)
        .is_some_and(|count| count != raw_count)
    {
        return Err(t!(
            "USGS metadata.count ile kayıt sayısı uyuşmuyor",
            "USGS metadata.count does not match the number of records"
        ));
    }
    let mut events = Vec::new();
    for raw in collection.features {
        let feature: Feature =
            serde_json::from_value(raw.clone()).map_err(|err| err.to_string())?;
        if feature.properties.kind != "earthquake" {
            continue;
        }
        let (longitude, latitude, depth_km) = match feature.geometry.coordinates.as_slice() {
            [Some(lon), Some(lat), depth] => (*lon, *lat, *depth),
            [Some(lon), Some(lat)] => (*lon, *lat, None),
            _ => {
                return Err(t!(
                    "Geçersiz USGS koordinatları: {}",
                    "Invalid USGS coordinates: {}",
                    feature.id
                ))
            }
        };
        if feature.geometry.kind != "Point"
            || feature.id.is_empty()
            || !(-180.0..=180.0).contains(&longitude)
            || !(-90.0..=90.0).contains(&latitude)
        {
            return Err(t!(
                "Geçersiz USGS kaydı: {}",
                "Invalid USGS record: {}",
                feature.id
            ));
        }
        events.push(Event {
            id: feature.id,
            longitude,
            latitude,
            depth_km,
            magnitude: feature.properties.mag,
            origin_time_ms: feature.properties.time,
            source_updated_ms: feature.properties.updated,
            mag_type: feature.properties.mag_type,
            status: feature.properties.status,
            raw_json: raw.to_string(),
        });
    }
    Ok(Batch { raw_count, events })
}

#[cfg(test)]
fn parse(reader: impl std::io::Read) -> Result<Vec<Event>, String> {
    Ok(parse_batch(reader)?.events)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turkey_two_events_match_raw_records() {
        let events =
            parse(&include_bytes!("../tests/fixtures/turkey_2023_02_06_08.geojson")[..]).unwrap();
        assert_eq!(events.len(), 316);
        for (id, longitude, latitude, depth, magnitude) in [
            ("us6000jllz", 37.0143, 37.2256, 10.0, 7.8),
            ("us6000jlqa", 37.1962, 38.0106, 7.432, 7.5),
        ] {
            let event = events.iter().find(|event| event.id == id).unwrap();
            assert_eq!(
                (
                    event.longitude,
                    event.latitude,
                    event.depth_km,
                    event.magnitude
                ),
                (longitude, latitude, Some(depth), Some(magnitude))
            );
        }
    }

    #[test]
    fn null_magnitude_is_preserved() {
        let events =
            parse(&include_bytes!("../tests/fixtures/turkey_1999_08_17_19.geojson")[..]).unwrap();
        assert_eq!(events.len(), 74);
        assert_eq!(
            events
                .iter()
                .find(|event| event.id == "usp0009daw")
                .unwrap()
                .magnitude,
            None
        );
    }

    #[test]
    fn filters_non_earthquakes_and_preserves_negative_depths() {
        let events = parse(&include_bytes!("../tests/fixtures/edge_cases.geojson")[..]).unwrap();
        assert_eq!(events.len(), 289);
        assert_eq!(
            events
                .iter()
                .filter(|event| event.depth_km.is_some_and(|depth| depth < 0.0))
                .count(),
            8
        );
        assert_eq!(
            events
                .iter()
                .find(|event| event.id == "uu80071026")
                .unwrap()
                .depth_km,
            Some(-3.4)
        );
        for id in ["uw62012141", "ok2024kxev", "ci40612903"] {
            assert!(!events.iter().any(|event| event.id == id));
        }
    }

    #[test]
    fn empty_and_world_results() {
        assert!(
            parse(&include_bytes!("../tests/fixtures/empty.geojson")[..])
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            parse(&include_bytes!("../tests/fixtures/world_1960_m6.geojson")[..])
                .unwrap()
                .len(),
            136
        );
    }
}

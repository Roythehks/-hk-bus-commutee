const EARTH_RADIUS_M: f64 = 6_371_000.0;

/// Haversine distance in metres.
pub fn haversine_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let phi1 = lat1.to_radians();
    let phi2 = lat2.to_radians();
    let d_phi = (lat2 - lat1).to_radians();
    let d_lambda = (lon2 - lon1).to_radians();
    let a = (d_phi / 2.0).sin().powi(2)
        + phi1.cos() * phi2.cos() * (d_lambda / 2.0).sin().powi(2);
    let c = 2.0 * a.sqrt().atan2((1.0 - a).sqrt());
    EARTH_RADIUS_M * c
}

/// Initial bearing from point 1 to point 2, degrees clockwise from true north, [0, 360).
pub fn bearing_deg(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let phi1 = lat1.to_radians();
    let phi2 = lat2.to_radians();
    let d_lambda = (lon2 - lon1).to_radians();
    let y = d_lambda.sin() * phi2.cos();
    let x = phi1.cos() * phi2.sin() - phi1.sin() * phi2.cos() * d_lambda.cos();
    let theta = y.atan2(x).to_degrees();
    (theta + 360.0) % 360.0
}

/// Signed clockwise difference `target - heading` in (-180, 180].
/// Negative = left of heading, positive = right of heading.
pub fn signed_delta_deg(heading_deg: f64, target_deg: f64) -> f64 {
    let mut delta = (target_deg - heading_deg + 540.0) % 360.0 - 180.0;
    if delta <= -180.0 {
        delta += 360.0;
    }
    delta
}

/// Lateral (cross-track) distance in metres of `target` relative to the heading ray from `origin`.
pub fn lateral_distance_m(
    origin_lat: f64,
    origin_lon: f64,
    heading_deg: f64,
    target_lat: f64,
    target_lon: f64,
) -> f64 {
    let distance = haversine_m(origin_lat, origin_lon, target_lat, target_lon);
    let target_bearing = bearing_deg(origin_lat, origin_lon, target_lat, target_lon);
    let delta = signed_delta_deg(heading_deg, target_bearing);
    (distance * delta.to_radians().sin()).abs()
}

/// Rough bounding box padding in degrees for a radius in metres.
pub fn bbox_delta_deg(lat: f64, radius_m: f64) -> (f64, f64) {
    let d_lat = radius_m / 111_000.0;
    let cos_lat = lat.to_radians().cos().abs().max(0.2);
    let d_lon = radius_m / (111_000.0 * cos_lat);
    (d_lat, d_lon)
}

pub fn walk_mins_from_meters(distance_m: f64) -> u16 {
    // ~80 m/min urban walking, minimum 1 minute when any movement is required.
    if distance_m <= 15.0 {
        0
    } else {
        ((distance_m / 80.0).ceil() as u16).max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn haversine_same_point_is_zero() {
        assert!(haversine_m(22.3, 114.1, 22.3, 114.1) < 0.01);
    }

    #[test]
    fn bearing_north_is_near_zero() {
        let b = bearing_deg(22.30, 114.17, 22.31, 114.17);
        assert!(b < 1.0 || b > 359.0, "bearing={b}");
    }

    #[test]
    fn signed_delta_left_is_negative() {
        // heading north, target west → left → negative
        let delta = signed_delta_deg(0.0, 270.0);
        assert!(delta < 0.0, "delta={delta}");
    }
}

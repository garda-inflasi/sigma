//! Distance to the market, with the formula of the server. A preview only: the server decides.

const EARTH_RADIUS_METERS: f64 = 6_371_000.0;

/// Haversine distance between two `(latitude, longitude)` points in degrees.
pub fn distance_meters(from: (f64, f64), to: (f64, f64)) -> f64 {
    let (latitude_1, latitude_2) = (from.0.to_radians(), to.0.to_radians());
    let half_latitude = (latitude_2 - latitude_1) / 2.0;
    let half_longitude = (to.1 - from.1).to_radians() / 2.0;
    let h = half_latitude.sin().powi(2) + latitude_1.cos() * latitude_2.cos() * half_longitude.sin().powi(2);
    2.0 * EARTH_RADIUS_METERS * h.sqrt().min(1.0).asin()
}

/// Compares the distance before it is rounded, like the server.
pub fn is_within_radius(distance_meters: f64, radius_meters: i32) -> bool {
    distance_meters <= f64::from(radius_meters)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn every_test_point_of_the_contract_is_judged_like_the_server() {
        let contract: Value =
            serde_json::from_str(include_str!("../../../../../../openapi/mobile.json")).unwrap();
        let description = contract["paths"]["/v1/lapangan/acuan"]["get"]["description"]
            .as_str()
            .unwrap();
        let point = |cell: &str| {
            let mut numbers = cell.split(',').map(|number| number.trim().parse::<f64>());
            Some((numbers.next()?.ok()?, numbers.next()?.ok()?))
        };
        let mut count = 0;
        for line in description.lines() {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            let [_, from, to, meters, verdict, _] = cells[..] else {
                continue;
            };
            let (Some(from), Some(to)) = (point(from), point(to)) else {
                continue;
            };
            let distance = distance_meters(from, to);
            assert_eq!(distance.round(), meters.parse::<f64>().unwrap(), "{line}");
            assert_eq!(is_within_radius(distance, 400), verdict == "di dalam", "{line}");
            count += 1;
        }
        assert_eq!(count, 6);
    }
}

//! The radar of the National Weather Service, which needs no key and covers the United States.

use super::area::Area;
use super::frames::{Moment, Part, Radar, picture};
use crate::modules::fetch;
use std::f64::consts::PI;
use ureq::Agent;

const HOST: &str = "opengeo.ncep.noaa.gov";

/// The maps there are, with their west, south, east and north. The first that has a place is the one for it.
const REGIONS: [(&str, [f64; 4]); 5] = [
    ("conus", [-130.0, 20.0, -60.0, 55.0]),
    ("alaska", [-176.0, 50.0, -126.0, 72.0]),
    ("hawaii", [-164.0, 15.0, -151.0, 26.0]),
    ("carib", [-90.0, 10.0, -60.0, 25.0]),
    ("guam", [140.0, 9.0, 150.0, 18.0]),
];

/// The radar sees squares of a kilometer. With more pixels, those would show.
const PIXELS_PER_KM: f64 = 1.0;

/// Half of the way around the equator, in the meters of this projection.
const HALF: f64 = 6_378_137.0 * PI;

pub struct Source {
    agent: Agent,
    link: String,
    /// The part of the link that says what to draw.
    map: String,
    area: Area,
}

impl Source {
    pub fn new(latitude: f64, longitude: f64, across: f64, area: Area) -> Result<Self, String> {
        let has = |[west, south, east, north]: [f64; 4]| {
            (west..=east).contains(&longitude) && (south..=north).contains(&latitude)
        };
        let region = REGIONS.iter().find(|(_, edges)| has(*edges));
        let (region, _) = region.ok_or(
            "the radar of weather.gov only covers the United States. \
             Set source to \"rainviewer\" for other places",
        )?;
        let layer = format!("{region}_bref_qcd");
        let w = (across * PIXELS_PER_KM).min(1280.0);
        let h = w * area.height() / area.width();
        let x = |x: f64| (x * 2.0 - 1.0) * HALF;
        let y = |y: f64| (1.0 - y * 2.0) * HALF;
        let edges = [x(area.left), y(area.bottom), x(area.right), y(area.top)];
        let [west, south, east, north] = edges;
        Ok(Self {
            agent: fetch::agent(),
            link: format!("https://{HOST}/geoserver/{region}/{layer}/ows"),
            map: format!(
                "layers={layer}&styles=&crs=EPSG:3857&format=image/png&transparent=true\
                 &bbox={west:.0},{south:.0},{east:.0},{north:.0}&width={w:.0}&height={h:.0}"
            ),
            area,
        })
    }
}

impl Radar for Source {
    fn moments(&self) -> Result<Vec<Moment>, String> {
        let link = format!(
            "{}?service=WMS&version=1.3.0&request=GetCapabilities",
            self.link
        );
        let text = fetch::text(&self.agent, &link)
            .map_err(|e| format!("cannot get the radar from {HOST}: {e}"))?;
        moments(&text).ok_or(format!(
            "{HOST} doesn't say when its radar pictures are from"
        ))
    }

    fn parts(&self, moment: &Moment) -> Result<Vec<Part>, String> {
        let link = format!(
            "{}?service=WMS&version=1.3.0&request=GetMap&{}&time={}",
            self.link, self.map, moment.name
        );
        Ok(vec![Part {
            area: self.area,
            picture: picture(&self.agent, &link, HOST)?,
        }])
    }
}

/// Finds the list of times in the description of the map.
fn moments(text: &str) -> Option<Vec<Moment>> {
    let (_, rest) = text.split_once("<Dimension name=\"time\"")?;
    let (_, rest) = rest.split_once('>')?;
    let (times, _) = rest.split_once("</Dimension>")?;
    let moments = times.split(',').map(|time| {
        let name = time.trim().to_owned();
        let at = name.parse().ok()?;
        Some(Moment { at, name })
    });
    let moments: Vec<_> = moments.collect::<Option<_>>()?;
    (!moments.is_empty()).then_some(moments)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_times_are_in_the_description() {
        let list = "2026-12-24T09:42:00.000Z, 2026-12-24T09:43:58.000Z";
        let text = format!("<a/><Dimension name=\"time\" default=\"x\">{list}</Dimension><b/>");
        let found = moments(&text).unwrap();
        assert_eq!(found[1].name, "2026-12-24T09:43:58.000Z");
        assert_eq!(found[1].at, "2026-12-24T09:43:58Z".parse().unwrap());
        for bad in [
            "",
            "<Dimension name=\"time\">",
            "<Dimension name=\"time\">x</Dimension>",
        ] {
            assert!(moments(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn each_place_has_its_map() {
        let link = |latitude: f64, longitude: f64| {
            let area = Area::around(latitude, longitude, 300.0, 2.0);
            Source::new(latitude, longitude, 300.0, area).map(|s| (s.link, s.map))
        };
        for (latitude, longitude, region) in [
            (38.8895, -77.0353, "conus"),
            (25.76, -80.19, "conus"),
            (61.2, -149.9, "alaska"),
            (21.3, -157.86, "hawaii"),
            (18.47, -66.1, "carib"),
            (13.47, 144.75, "guam"),
        ] {
            let (link, _) = link(latitude, longitude).unwrap();
            assert!(
                link.ends_with(&format!("/{region}/{region}_bref_qcd/ows")),
                "{link}"
            );
        }
        let (_, map) = link(38.8895, -77.0353).unwrap();
        assert!(
            map.ends_with("&bbox=-8768244,4609499,-8382817,4802212&width=300&height=150"),
            "{map}"
        );
        let error = link(48.8584, 2.2945).unwrap_err();
        assert!(
            error.contains("rainviewer") && !error.contains("48"),
            "{error}"
        );
    }
}

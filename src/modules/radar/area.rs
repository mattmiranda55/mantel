//! A part of the map, in the flat projection that maps on the web use.

use std::f64::consts::PI;

/// Around the equator, in kilometers.
const AROUND: f64 = 40_075.0;

/// A rectangle on a map of the world that is 1 wide and 1 high, with the north at the top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// Where a place is on that map.
pub fn flat(latitude: f64, longitude: f64) -> [f64; 2] {
    // The poles are at no place on it.
    let latitude = latitude.clamp(-85.05, 85.05).to_radians();
    let up = (PI / 4.0 + latitude / 2.0).tan().ln() / PI;
    [longitude / 360.0 + 0.5, (1.0 - up) / 2.0]
}

impl Area {
    /// `across` kilometers wide with a place in the middle. `shape` is the width for a height of 1.
    pub fn around(latitude: f64, longitude: f64, across: f64, shape: f64) -> Self {
        let [x, y] = flat(latitude, longitude);
        let w = across / (AROUND * latitude.to_radians().cos()) / 2.0;
        let h = w / shape;
        Self {
            left: x - w,
            top: y - h,
            right: x + w,
            bottom: y + h,
        }
    }

    pub fn width(&self) -> f64 {
        self.right - self.left
    }

    pub fn height(&self) -> f64 {
        self.bottom - self.top
    }

    /// Where a point of the map is, from 0 to 1 on both sides of this part.
    pub fn place(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        [
            (x - self.left) / self.width(),
            (y - self.top) / self.height(),
        ]
    }

    /// The same part and some more on each side, as a share of it.
    pub fn wider(&self, by: f64) -> Self {
        let (w, h) = (self.width() * by, self.height() * by);
        Self {
            left: self.left - w,
            top: self.top - h,
            right: self.right + w,
            bottom: self.bottom + h,
        }
    }

    pub fn touches(&self, other: &Self) -> bool {
        self.left < other.right
            && other.left < self.right
            && self.top < other.bottom
            && other.top < self.bottom
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_where_maps_have_them() {
        assert_eq!(flat(0.0, 0.0), [0.5, 0.5]);
        // The Eiffel Tower is in this tile of the web's maps.
        let [x, y] = flat(48.8584, 2.2945);
        assert_eq!([x, y].map(|part| (part * 128.0) as u32), [64, 44]);

        // A degree of latitude is 111 kilometers, and this is as far to the north as to the south.
        let area = Area::around(48.8584, 2.2945, 222.6, 1.0);
        let [_, north] = area.place(flat(49.8584, 2.2945));
        let [middle, south] = area.place(flat(47.8584, 2.2945));
        assert!((middle - 0.5).abs() < 1e-9, "{middle}");
        assert!(
            north.abs() < 0.02 && (south - 1.0).abs() < 0.02,
            "{north} {south}"
        );
        let wide = Area::around(48.8584, 2.2945, 222.6, 2.0);
        assert!((wide.width() / wide.height() - 2.0).abs() < 1e-9);
    }
}

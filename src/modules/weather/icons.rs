//! The weather pictures, drawn from the SVG files in `icons/`.

use super::forecast::Sky;
use rune::{Image, ImageCache, Pixels, SurfaceFit, Waker};
use std::cell::RefCell;
use std::collections::HashMap;

pub struct Icons {
    cache: ImageCache,
    /// By file and by width in pixels.
    drawn: RefCell<HashMap<(&'static str, u32), Image>>,
}

macro_rules! svg {
    ($name:literal) => {
        include_str!(concat!("icons/", $name, ".svg"))
    };
}

fn file(sky: Sky, daytime: bool) -> &'static str {
    match (sky, daytime) {
        (Sky::Clear, true) => svg!("clear-day"),
        (Sky::Clear, false) => svg!("clear-night"),
        (Sky::PartlyCloudy, true) => svg!("partly-cloudy-day"),
        (Sky::PartlyCloudy, false) => svg!("partly-cloudy-night"),
        (Sky::Cloudy, _) => svg!("cloudy"),
        (Sky::Rain, _) => svg!("rain"),
        (Sky::Storm, _) => svg!("storm"),
        (Sky::Snow, _) => svg!("snow"),
        (Sky::Fog, _) => svg!("fog"),
        (Sky::Wind, _) => svg!("wind"),
    }
}

impl Icons {
    pub fn new(waker: &Waker) -> Self {
        Self {
            cache: ImageCache::new(waker.clone()),
            drawn: RefCell::default(),
        }
    }

    /// The picture for a sky, `side` points wide and high.
    pub fn get(&self, sky: Sky, daytime: bool, side: f32, scale: f32) -> Pixels {
        let file = file(sky, daytime);
        let width = (side * scale).round() as u32;
        self.drawn
            .borrow_mut()
            .entry((file, width))
            .or_insert_with(|| {
                let svg = file.as_bytes();
                self.cache
                    .load_resized(svg, [side, side], scale, SurfaceFit::Fit)
            })
            .pixels()
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn every_picture_draws() {
        let cache = ImageCache::new(Arc::new(|| {}));
        for sky in [
            Sky::Clear,
            Sky::PartlyCloudy,
            Sky::Cloudy,
            Sky::Rain,
            Sky::Storm,
            Sky::Snow,
            Sky::Fog,
            Sky::Wind,
        ] {
            for daytime in [true, false] {
                let image = cache.load(file(sky, daytime).as_bytes());
                let drawn = image.wait();
                assert!(drawn.is_ok(), "{sky:?}: {drawn:?}");
            }
        }
    }
}

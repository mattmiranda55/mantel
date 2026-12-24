//! A picture of the moon.

use rune::{El, Image, ImageCache, SurfaceFit, Waker, el};
use std::cell::RefCell;

pub struct Moon {
    svg: String,
    cache: ImageCache,
    /// For a width in pixels.
    drawn: RefCell<Option<(u32, Image)>>,
}

/// Draws the moon at an angle from the sun, as `sun::moon` gives it. South of the equator it is the
/// other way around.
fn svg(angle: f64, south: bool) -> String {
    let wanes = angle > 180.0;
    let from_new = if wanes { 360.0 - angle } else { angle };
    // The edge between light and dark is half an ellipse.
    let width = 47.0 * from_new.to_radians().cos().abs();
    let bends_left = u8::from(from_new > 90.0);
    // This is how it waxes in the north, lit from the right.
    let turn = if wanes == south {
        ""
    } else {
        r#" transform="matrix(-1 0 0 1 100 0)""#
    };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><circle cx="50" cy="50" r="47" fill="#33363f"/><path fill="#e6e9f5" d="M50 3A47 47 0 0 1 50 97A{width:.2} 47 0 0 {bends_left} 50 3Z"{turn}/></svg>"##
    )
}

impl Moon {
    pub fn new(angle: f64, south: bool, waker: &Waker) -> Self {
        Self {
            svg: svg(angle, south),
            cache: ImageCache::new(waker.clone()),
            drawn: RefCell::default(),
        }
    }

    /// The picture, `side` points wide and high.
    pub fn view(&self, side: f32, scale: f32) -> El {
        let width = (side * scale).round() as u32;
        let mut drawn = self.drawn.borrow_mut();
        if drawn.as_ref().is_none_or(|(old, _)| *old != width) {
            let svg = self.svg.as_bytes();
            let image = self
                .cache
                .load_resized(svg, [side, side], scale, SurfaceFit::Fit);
            *drawn = Some((width, image));
        }
        let (_, image) = drawn.as_ref().expect("it was just set");
        el().size(side, side).pixels(image.pixels())
    }
}

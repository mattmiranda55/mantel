//! An SVG picture that a module writes itself.

use rune::{El, Image, ImageCache, SurfaceFit, Waker, el};
use std::cell::RefCell;

pub struct Drawing {
    svg: String,
    cache: ImageCache,
    /// For a width in pixels.
    drawn: RefCell<Option<(u32, Image)>>,
}

impl Drawing {
    pub fn new(svg: String, waker: &Waker) -> Self {
        Self {
            svg,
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

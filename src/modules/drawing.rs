//! A picture that a module has in memory, such as an SVG that it writes itself.

use rune::{El, Image, ImageCache, SurfaceFit, Waker, el};
use std::cell::RefCell;
use std::sync::Arc;

pub struct Drawing {
    pub file: Arc<[u8]>,
    cache: ImageCache,
    /// For a width and height in pixels.
    drawn: RefCell<Option<([u32; 2], Image)>>,
}

impl Drawing {
    pub fn new(file: impl Into<Arc<[u8]>>, waker: &Waker) -> Self {
        Self {
            file: file.into(),
            cache: ImageCache::new(waker.clone()),
            drawn: RefCell::default(),
        }
    }

    /// The picture, that wide and high in points. What doesn't fit is cut off.
    pub fn view(&self, size: [f32; 2], scale: f32) -> El {
        let pixels = size.map(|side| (side * scale).round() as u32);
        let mut drawn = self.drawn.borrow_mut();
        if drawn.as_ref().is_none_or(|(old, _)| *old != pixels) {
            let image = self
                .cache
                .load_resized(self.file.clone(), size, scale, SurfaceFit::Fill);
            *drawn = Some((pixels, image));
        }
        let (_, image) = drawn.as_ref().expect("it was just set");
        el().size(size[0], size[1]).pixels(image.pixels())
    }

    /// Whether the file turned out not to be a picture.
    pub fn is_broken(&self) -> bool {
        let drawn = self.drawn.borrow();
        drawn.as_ref().is_some_and(|(_, i)| i.error().is_some())
    }
}

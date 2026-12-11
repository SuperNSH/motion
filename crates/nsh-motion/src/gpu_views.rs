//! GPU views of a composition: the renderers the app's UI sets register, drawn on the engine thread by
//! `nsh_render::GpuViews`. Each sub-frame applies the scene's renderer changes and draws the views that are due; the
//! frames they show are read back into the display list before the list is hashed.

use std::sync::Arc;

use nsh_render::{GpuViews, SkiaTextEngine, ViewsDevice};
use nsh_scene::{
    DisplayItem, DisplayList, GPU_VIEW_PREFIX, Scene,
    display::{ImageItem, Pixels, Size},
};

/// The key of a view's transparent picture when it has no frame: one key for all of them.
const NO_FRAME_KEY: &str = "gpu:none";

use crate::{Error, driver::Driver};

/// The GPU views of a render.
pub(crate) struct GpuFrames {
    views: GpuViews,
}

impl GpuFrames {
    /// No renderers yet: each engine makes its own, on the device the views share.
    pub(crate) fn new(device: Arc<ViewsDevice>) -> Self {
        Self { views: GpuViews::with_device(device) }
    }

    /// Applies the scene's renderer changes and draws the views due at composition time `time` (seconds), then reports
    /// the events they emitted to the engine, in view order: the app sees them before the next sub-frame. Every
    /// sub-frame runs this, painted or not, because a renderer may keep state from one frame to the next.
    pub(crate) fn step(&mut self, driver: &Driver<SkiaTextEngine>, scene: &mut Scene, time: f64) -> Result<(), Error> {
        for change in scene.take_gpu_changes() {
            self.views.apply(change, time);
        }
        for (id, size, scale) in scene.gpu_views() {
            for event in self.views.draw(id, size, scale, time).map_err(Error::Render)? {
                driver.report_gpu_event(id, event.name, event.data);
            }
        }
        Ok(())
    }

    /// Replaces the GPU view pictures of `list`, in the transition pictures nested in it too, with the frames their
    /// views show. A view with no frame (none drawn, or gone) shows a transparent pixel.
    pub(crate) fn resolve(&mut self, list: &mut DisplayList) -> Result<(), Error> {
        let mut failure = None;
        list.visit_mut(&mut |item| {
            if let DisplayItem::Image(image) = item
                && failure.is_none()
                && let Err(error) = self.resolve_image(image)
            {
                failure = Some(error);
            }
        });
        if let Some(error) = failure {
            return Err(error);
        }
        Ok(())
    }

    fn resolve_image(&mut self, image: &mut ImageItem) -> Result<(), Error> {
        let Some(rest) = image.key.strip_prefix(GPU_VIEW_PREFIX) else {
            return Ok(());
        };
        let id: u32 =
            rest.parse().map_err(|_| Error::invalid(format!("a GPU view picture names no view: {rest:?}")))?;
        let (key, pixels) = match self.views.frame(id).map_err(Error::Render)? {
            Some(shown) => shown,
            None => (
                Arc::from(NO_FRAME_KEY),
                Arc::new(Pixels { width: 1, height: 1, rgba: Arc::new(vec![0; 4]).into(), premultiplied: true }),
            ),
        };
        image.natural_size = Some(Size::new(pixels.width as f32, pixels.height as f32));
        image.key = key;
        image.pixels = Some(pixels);
        Ok(())
    }
}

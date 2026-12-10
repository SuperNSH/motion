//! GPU views of a composition: the renderers the app's UI sets register, drawn on the engine thread by
//! `nsh_render::GpuViews`. Each sub-frame applies the scene's renderer changes and draws the views that are due; the
//! frames they show are read back into the display list before the list is hashed.

use nsh_render::{GpuViews, RenderError, SkiaTextEngine};
use nsh_scene::{DisplayItem, DisplayList, GPU_VIEW_PREFIX, Scene, display::Size};

use crate::{Error, driver::Driver};

/// The GPU views of a render.
pub(crate) struct GpuFrames {
    views: GpuViews,
}

impl GpuFrames {
    pub(crate) fn new() -> Self {
        Self { views: GpuViews::new() }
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

    /// Replaces the GPU view pictures of `list` with the frames their views show. Other items are left as they are.
    pub(crate) fn resolve(&mut self, list: &mut DisplayList) -> Result<(), Error> {
        for item in list.items_mut() {
            let DisplayItem::Image(image) = item else {
                continue;
            };
            let Some(rest) = image.key.strip_prefix(GPU_VIEW_PREFIX) else {
                continue;
            };
            let id: u32 =
                rest.parse().map_err(|_| Error::invalid(format!("a GPU view picture names no view: {rest:?}")))?;
            let Some((key, pixels)) = self.views.frame(id).map_err(Error::Render)? else {
                return Err(Error::Render(RenderError::GpuView {
                    id,
                    message: "the view has no frame to show".to_owned(),
                }));
            };
            image.natural_size = Some(Size::new(pixels.width as f32, pixels.height as f32));
            image.key = key;
            image.pixels = Some(pixels);
        }
        Ok(())
    }
}

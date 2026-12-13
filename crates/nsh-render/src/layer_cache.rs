use nsh_scene::{DisplayItem, display::LayerFilter};
use skia_safe::Image;

const MAX_ENTRIES: usize = 32;
const MAX_BYTES: usize = 64 << 20;
pub(crate) const MAX_SIDE: i32 = 2048;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Placement {
    pub(crate) scale: (u32, u32),
    pub(crate) phase: (u32, u32),
    pub(crate) font_version: u32,
    pub(crate) pixel_ratio: u32,
}

#[derive(Clone)]
pub(crate) struct Cached {
    pub(crate) image: Image,
    pub(crate) origin: (f32, f32),
    pub(crate) skipped: usize,
}

struct Entry {
    placement: Placement,
    filters: Vec<LayerFilter>,
    items: Vec<DisplayItem>,
    cached: Cached,
    used: u64,
}

impl Entry {
    fn bytes(&self) -> usize {
        self.cached.image.width().max(0) as usize * self.cached.image.height().max(0) as usize * 4
    }
}

#[derive(Default)]
pub(crate) struct LayerCache {
    entries: Vec<Entry>,
    bytes: usize,
    tick: u64,
    pub(crate) hits: usize,
    pub(crate) misses: usize,
}

impl LayerCache {
    pub(crate) fn get(
        &mut self,
        placement: Placement,
        filters: &[LayerFilter],
        items: &[DisplayItem],
        same: impl Fn(&DisplayItem, &DisplayItem) -> bool,
    ) -> Option<&Cached> {
        self.tick += 1;
        let tick = self.tick;
        let entry = self.entries.iter_mut().find(|entry| {
            entry.placement == placement
                && entry.filters == filters
                && entry.items.len() == items.len()
                && entry.items.iter().zip(items).all(|(a, b)| same(a, b))
        })?;
        entry.used = tick;
        self.hits += 1;
        Some(&entry.cached)
    }

    pub(crate) fn insert(
        &mut self,
        placement: Placement,
        filters: &[LayerFilter],
        items: &[DisplayItem],
        cached: Cached,
    ) -> &Cached {
        self.misses += 1;
        self.tick += 1;
        let entry = Entry { placement, filters: filters.to_vec(), items: items.to_vec(), cached, used: self.tick };
        let bytes = entry.bytes();
        while self.entries.len() >= MAX_ENTRIES || self.bytes + bytes > MAX_BYTES {
            let Some(oldest) =
                self.entries.iter().enumerate().min_by_key(|(_, entry)| entry.used).map(|(index, _)| index)
            else {
                break;
            };
            self.bytes -= self.entries.swap_remove(oldest).bytes();
        }
        self.bytes += bytes;
        self.entries.push(entry);
        &self.entries.last().expect("the entry just pushed").cached
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use nsh_scene::{DisplayItem, display::LayerFilter};
    use skia_safe::surfaces::raster_n32_premul;

    use super::*;

    fn cached(side: i32) -> Cached {
        let image = raster_n32_premul((side, side)).expect("a raster surface").image_snapshot();
        Cached { image, origin: (0.0, 0.0), skipped: 0 }
    }

    fn placement(index: u32) -> Placement {
        Placement {
            scale: (1.0f32.to_bits(), 1.0f32.to_bits()),
            phase: (index, 0),
            font_version: 0,
            pixel_ratio: 1.0f32.to_bits(),
        }
    }

    #[test]
    fn the_layer_cache_keeps_at_most_its_entry_and_byte_limits_and_drops_the_oldest_first() {
        let filters = [LayerFilter::Blur { sigma: 8.0 }];
        let items = [DisplayItem::Save];
        let mut cache = LayerCache::default();
        for index in 0..(MAX_ENTRIES as u32 + 8) {
            cache.insert(placement(index), &filters, &items, cached(4));
            assert!(cache.get(placement(0), &filters, &items, |_, _| true).is_some(), "a hit keeps entry 0");
        }
        assert_eq!(cache.len(), MAX_ENTRIES);
        assert!(cache.get(placement(1), &filters, &items, |_, _| true).is_none(), "entry 1 went first");
        for index in 100..108 {
            cache.insert(placement(index), &filters, &items, cached(MAX_SIDE));
        }
        assert!(cache.bytes <= MAX_BYTES, "{} bytes held", cache.bytes);
    }
}

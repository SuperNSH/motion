use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use skia_safe::Image;

use crate::canvas::SvgImage;

const DEFAULT_BYTE_LIMIT: usize = 512 << 20;
const MASK_SHARE: usize = 4;

#[derive(Clone, Hash, PartialEq, Eq)]
pub(crate) enum Key {
    Image(Arc<str>),
    Mask(u64),
}

#[derive(Clone)]
pub(crate) enum Asset {
    Raster(Image),
    Svg(Arc<SvgImage>),
}

impl Asset {
    fn bytes(&self) -> usize {
        match self {
            Asset::Raster(image) => image.width().max(0) as usize * image.height().max(0) as usize * 4,
            Asset::Svg(svg) => svg.encoded,
        }
    }
}

type Made = Result<Asset, String>;
type Cell = Arc<Mutex<Option<Made>>>;

#[derive(Clone)]
pub struct ImageStore {
    inner: Arc<Mutex<Store>>,
}

impl ImageStore {
    pub fn new(byte_limit: usize) -> Self {
        let store =
            Store { images: Lru::new(byte_limit), masks: Lru::new(byte_limit / MASK_SHARE), pending: HashMap::new() };
        Self { inner: Arc::new(Mutex::new(store)) }
    }

    pub(crate) fn get_or_make(&self, key: Key, make: impl FnOnce() -> Made) -> Made {
        let mut store = self.lock();
        if let Some(asset) = store.lru(&key).get(&key) {
            return Ok(asset);
        }
        if let Some(cell) = store.pending.get(&key).cloned() {
            drop(store);
            return settled(&cell);
        }
        let cell: Cell = Arc::new(Mutex::new(None));
        let mut slot = cell.lock().unwrap_or_else(PoisonError::into_inner);
        store.pending.insert(key.clone(), Arc::clone(&cell));
        drop(store);
        let made = make();
        *slot = Some(made.clone());
        drop(slot);
        let mut store = self.lock();
        store.pending.remove(&key);
        if let Ok(asset) = &made {
            store.lru(&key).insert(key, asset.clone());
        }
        made
    }

    fn lock(&self) -> MutexGuard<'_, Store> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn settled(cell: &Cell) -> Made {
    let slot = cell.lock().unwrap_or_else(PoisonError::into_inner);
    slot.clone().unwrap_or_else(|| Err("the image was not made".to_string()))
}

impl Default for ImageStore {
    fn default() -> Self {
        Self::new(DEFAULT_BYTE_LIMIT)
    }
}

struct Store {
    images: Lru,
    masks: Lru,
    pending: HashMap<Key, Cell>,
}

impl Store {
    fn lru(&mut self, key: &Key) -> &mut Lru {
        match key {
            Key::Image(_) => &mut self.images,
            Key::Mask(_) => &mut self.masks,
        }
    }
}

struct Lru {
    limit: usize,
    bytes: usize,
    clock: u64,
    entries: HashMap<Key, Entry>,
    order: BTreeMap<u64, Key>,
}

struct Entry {
    asset: Asset,
    bytes: usize,
    used: u64,
}

impl Lru {
    fn new(limit: usize) -> Self {
        Self { limit, bytes: 0, clock: 0, entries: HashMap::new(), order: BTreeMap::new() }
    }

    fn get(&mut self, key: &Key) -> Option<Asset> {
        let entry = self.entries.get_mut(key)?;
        self.clock += 1;
        self.order.remove(&entry.used);
        entry.used = self.clock;
        self.order.insert(self.clock, key.clone());
        Some(entry.asset.clone())
    }

    fn insert(&mut self, key: Key, asset: Asset) {
        let bytes = asset.bytes();
        if bytes > self.limit {
            return;
        }
        while self.bytes + bytes > self.limit {
            let Some((_, oldest)) = self.order.pop_first() else { break };
            if let Some(entry) = self.entries.remove(&oldest) {
                self.bytes -= entry.bytes;
            }
        }
        self.clock += 1;
        self.bytes += bytes;
        self.order.insert(self.clock, key.clone());
        self.entries.insert(key, Entry { asset, bytes, used: self.clock });
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc, Barrier,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
        time::Duration,
    };

    use skia_safe::{Image, surfaces::raster_n32_premul};

    use super::{Asset, ImageStore, Key};

    fn square(side: i32) -> Image {
        let mut surface = raster_n32_premul((side, side)).expect("a surface");
        surface.image_snapshot()
    }

    fn key(name: &str) -> Key {
        Key::Image(Arc::from(name))
    }

    fn made_by(store: &ImageStore, key: Key, side: i32) -> bool {
        let mut made = false;
        let asset = store.get_or_make(key, || {
            made = true;
            Ok(Asset::Raster(square(side)))
        });
        assert!(asset.is_ok());
        made
    }

    #[test]
    fn a_key_is_made_once_and_then_shared() {
        let store = ImageStore::new(1 << 20);
        assert!(made_by(&store, key("a"), 4));
        assert!(!made_by(&store, key("a"), 4));
    }

    #[test]
    fn concurrent_callers_share_one_make() {
        let store = ImageStore::new(1 << 20);
        let makes = AtomicUsize::new(0);
        let barrier = Barrier::new(8);
        thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    barrier.wait();
                    let asset = store.get_or_make(key("shared"), || {
                        makes.fetch_add(1, Ordering::SeqCst);
                        thread::sleep(Duration::from_millis(100));
                        Ok(Asset::Raster(square(4)))
                    });
                    assert!(asset.is_ok());
                });
            }
        });
        assert_eq!(makes.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn concurrent_callers_share_one_failure_and_the_next_call_makes_again() {
        let store = ImageStore::new(1 << 20);
        let makes = AtomicUsize::new(0);
        let barrier = Barrier::new(4);
        thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    barrier.wait();
                    let failed = store.get_or_make(key("bad"), || {
                        makes.fetch_add(1, Ordering::SeqCst);
                        thread::sleep(Duration::from_millis(100));
                        Err("bad bytes".to_string())
                    });
                    assert_eq!(failed.err().as_deref(), Some("bad bytes"));
                });
            }
        });
        assert_eq!(makes.load(Ordering::SeqCst), 1);
        assert!(made_by(&store, key("bad"), 4));
    }

    #[test]
    fn the_least_recently_used_image_goes_first_past_the_byte_limit() {
        let store = ImageStore::new(3 * 10 * 10 * 4);
        for name in ["a", "b", "c"] {
            made_by(&store, key(name), 10);
        }
        assert!(!made_by(&store, key("a"), 10));
        assert!(made_by(&store, key("d"), 10));
        assert!(!made_by(&store, key("a"), 10));
        assert!(!made_by(&store, key("c"), 10));
        assert!(!made_by(&store, key("d"), 10));
        assert!(made_by(&store, key("b"), 10));
    }

    #[test]
    fn an_image_larger_than_the_limit_is_not_kept() {
        let store = ImageStore::new(100);
        assert!(made_by(&store, key("big"), 10));
        assert!(made_by(&store, key("big"), 10));
    }

    #[test]
    fn masks_evict_among_themselves_and_leave_images_alone() {
        let store = ImageStore::new(1 << 20);
        made_by(&store, key("photo"), 10);
        for mask in 0..5 {
            made_by(&store, Key::Mask(mask), 200);
        }
        assert!(!made_by(&store, key("photo"), 10));
    }

    #[test]
    fn a_failed_make_is_reported_to_every_caller_and_not_kept() {
        let store = ImageStore::new(1 << 20);
        let failed = store.get_or_make(key("bad"), || Err("bad bytes".to_string()));
        assert_eq!(failed.err().as_deref(), Some("bad bytes"));
        assert!(made_by(&store, key("bad"), 4));
    }
}

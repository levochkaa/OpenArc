//! What a ready filter list keeps in memory: a phone holds four of them for as long as it browses.

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::Path;
use std::sync::atomic::{AtomicIsize, Ordering};

use openarc_core::content_blocking::CoreFilterEngine;

struct Counting;

static HELD: AtomicIsize = AtomicIsize::new(0);

// SAFETY: every call goes to the system's allocator as it came.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        HELD.fetch_add(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        HELD.fetch_sub(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

#[test]
fn a_list_takes_a_few_times_its_text() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Sources/Browser/Resources");
    for name in ["easylist", "easyprivacy", "easylist-cookie", "ruadlist"] {
        let text = std::fs::read_to_string(folder.join(format!("filter-list-{name}.txt"))).expect("the list");
        let size = text.len() as isize;
        let before = HELD.load(Ordering::Relaxed) - size;
        let engine = CoreFilterEngine::from_text(text);
        let held = HELD.load(Ordering::Relaxed) - before;
        assert!(held < size * 8, "{name}: {held} bytes for {size} of text");
        drop(engine);
    }
}

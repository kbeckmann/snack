//! Large buffers straight from macOS, which get back to it when freed. Its
//! `malloc` keeps them for the program: a few photos left 500 MB behind.
use std::alloc::{GlobalAlloc, Layout, System};

/// Smaller ones are not worth a system call.
const LARGE: usize = 2 << 20;

pub struct Allocator;

fn large(layout: &Layout) -> bool { layout.size() >= LARGE && layout.align() <= 4096 }

// SAFETY: a layout alone decides who allocates, so the same one frees. Mapped
// memory is aligned to pages, zeroed, and not shared.
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !large(&layout) { return unsafe { System.alloc(layout) }; }
        let memory = unsafe { libc::mmap(std::ptr::null_mut(), layout.size(), libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) };
        if memory == libc::MAP_FAILED { std::ptr::null_mut() } else { memory.cast() }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if large(&layout) { unsafe { self.alloc(layout) } } else { unsafe { System.alloc_zeroed(layout) } }
    }

    unsafe fn dealloc(&self, memory: *mut u8, layout: Layout) {
        if large(&layout) { unsafe { libc::munmap(memory.cast(), layout.size()); } } else { unsafe { System.dealloc(memory, layout) } }
    }

    unsafe fn realloc(&self, memory: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: the caller guarantees that the new size is valid.
        let new = unsafe { Layout::from_size_align_unchecked(size, layout.align()) };
        if !large(&layout) && !large(&new) { return unsafe { System.realloc(memory, layout, size) }; }
        let moved = unsafe { self.alloc(new) };
        if !moved.is_null() {
            unsafe {
                std::ptr::copy_nonoverlapping(memory, moved, layout.size().min(size));
                self.dealloc(memory, layout);
            }
        }
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contents_survive_growing_and_shrinking_across_the_limit() {
        let mut bytes: Vec<u8> = Vec::with_capacity(1000);
        for index in 0..3 * LARGE { bytes.push((index % 251) as u8); }
        bytes.truncate(5000);
        bytes.shrink_to_fit();
        bytes.reserve_exact(2 * LARGE);
        assert!(bytes.len() == 5000 && bytes.iter().enumerate().all(|(index, byte)| *byte == (index % 251) as u8));
        assert!(vec![0u8; LARGE + 1].iter().all(|byte| *byte == 0));
    }
}

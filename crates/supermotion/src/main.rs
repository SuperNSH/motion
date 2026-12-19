use std::process::ExitCode;

#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    supermotion::cli::run(supermotion::Extensions::default())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_binary_allocates_from_mimalloc() {
        let held = vec![7u8; 4096];
        // SAFETY: the pointer is a live allocation of this process.
        assert!(unsafe { libmimalloc_sys::mi_is_in_heap_region(held.as_ptr().cast()) });
    }
}

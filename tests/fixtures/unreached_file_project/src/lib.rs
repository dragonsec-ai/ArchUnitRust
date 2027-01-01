pub mod storage;

// A module declared by a macro has a file that no `mod` declaration reaches.
macro_rules! declare_stray {
    () => {
        pub mod stray;
    };
}

declare_stray!();

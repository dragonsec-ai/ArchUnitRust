#[macro_use]
mod macros;

pub mod db;

cfg_net! {
    pub mod net;
}

cfg_if! {
    if #[cfg(unix)] {
        mod unix;
        pub use unix::Platform;
    } else {
        mod other;
        pub use other::Platform;
    }
}

cfg_feature! {
    #![cfg(feature = "client")]
    pub mod client;
}

cfg_net! {
    cfg_net! {
        pub mod nested;
    }
}

cfg_net! {
    pub mod inline {
        pub mod leaf;
    }
}

cfg_atomic! {
    #[path = "atomic/native.rs"]
    mod atomic;
}

cfg_not_atomic! {
    #[path = "atomic/mutex.rs"]
    mod atomic;
}

cfg_loom! {
    mod loom_only;
}

#[cfg(unix)]
#[path = "sys/unix.rs"]
mod sys;
#[cfg(windows)]
#[path = "sys/windows.rs"]
mod sys;

#[cfg_attr(unix, path = "poll/epoll.rs")]
#[cfg_attr(windows, path = "poll/iocp.rs")]
mod poll;

mod r#match;

declare_generated!();

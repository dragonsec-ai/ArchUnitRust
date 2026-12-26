macro_rules! cfg_net {
    ($($item:item)*) => {
        $( #[cfg(feature = "net")] $item )*
    };
}

macro_rules! cfg_atomic {
    ($($item:item)*) => {
        $( #[cfg(target_has_atomic = "64")] $item )*
    };
}

macro_rules! cfg_not_atomic {
    ($($item:item)*) => {
        $( #[cfg(not(target_has_atomic = "64"))] $item )*
    };
}

macro_rules! cfg_loom {
    ($($item:item)*) => {
        $( #[cfg(loom)] $item )*
    };
}

macro_rules! cfg_feature {
    (#![$meta:meta] $($item:item)*) => {
        $( #[$meta] $item )*
    };
}

macro_rules! cfg_if {
    (if #[cfg($meta:meta)] { $($then:item)* } else { $($otherwise:item)* }) => {
        $( #[cfg($meta)] $then )*
        $( #[cfg(not($meta))] $otherwise )*
    };
}

macro_rules! declare_generated {
    () => {
        pub mod generated;
    };
}

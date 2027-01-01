pub mod clean_local_infra;
pub mod clean_mentions;
pub mod orders;
pub mod user_repository;
pub mod v1_direct;
pub mod v2_qualified;
pub mod v3_facade;
pub mod v14_relative;
pub mod v17_alias;

cfg_if::cfg_if! {
    if #[cfg(unix)] {
        pub mod v4_cfg_if;
    } else {
        pub mod v4_cfg_if_other;
    }
}

#[cfg(windows)]
pub mod v4b_windows;

#[macro_export]
macro_rules! audit {
    ($event:expr) => {
        $crate::audit::record($event)
    };
}

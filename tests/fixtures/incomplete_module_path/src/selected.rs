pub fn value() -> u32 {
    crate::broken::hidden::value() + crate::known::value()
}

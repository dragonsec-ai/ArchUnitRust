pub fn handle() {
    crate::api::store();
    let _ = std::mem::size_of::<usize>();
}

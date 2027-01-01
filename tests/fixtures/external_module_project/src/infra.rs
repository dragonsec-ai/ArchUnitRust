pub fn store(path: &str) -> std::io::Result<()> {
    std::fs::write(path, b"")
}

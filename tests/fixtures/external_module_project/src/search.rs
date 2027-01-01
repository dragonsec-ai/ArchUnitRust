use memchr::memchr;

pub fn first_newline(haystack: &[u8]) -> Option<usize> {
    memchr(b'\n', haystack)
}

pub fn find(haystack: &[u8]) -> Option<usize> {
    memchr::memmem::find(haystack, b"needle")
}

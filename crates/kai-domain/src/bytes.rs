//! Human byte sizes, one way everywhere (images, volumes, prune savings).

/// `0 B`, `512 B`, `12.0 KB`, `142.0 MB`, `2.25 GB`, `1.10 TB`: binary
/// multiples (1 KB = 1024 B), as `docker system df` reports them.
pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.1} KB", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1} MB", b / (KB * KB))
    } else if b < KB * KB * KB * KB {
        format!("{:.2} GB", b / (KB * KB * KB))
    } else {
        format!("{:.2} TB", b / (KB * KB * KB * KB))
    }
}

#[cfg(test)]
mod tests {
    use super::format_size;

    #[test]
    fn sizes_use_the_largest_unit_below_1024() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1023), "1023 B");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(142 * 1024 * 1024), "142.0 MB");
        assert_eq!(format_size(1024 * 1024 * 1024 - 1), "1024.0 MB");
        assert_eq!(format_size(1024 * 1024 * 1024), "1.00 GB");
        assert_eq!(format_size(2_416_000_000), "2.25 GB");
        assert_eq!(format_size(1u64 << 40), "1.00 TB");
    }
}

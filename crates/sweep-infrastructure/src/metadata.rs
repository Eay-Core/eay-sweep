//! Lightweight content metadata for smarter organizing (photo capture dates).

use std::path::Path;

/// When a photo was taken (`YYYY-MM-DD`), read from its EXIF `DateTimeOriginal`.
/// `None` for non-photos or photos without EXIF; only reads the file's header.
pub fn photo_taken(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(
        ext.as_str(),
        "jpg" | "jpeg" | "heic" | "heif" | "tif" | "tiff" | "png" | "webp"
    ) {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let exif = exif::Reader::new()
        .read_from_container(&mut std::io::BufReader::new(file))
        .ok()?;
    let field = exif
        .get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)
        .or_else(|| exif.get_field(exif::Tag::DateTime, exif::In::PRIMARY))?;
    let exif::Value::Ascii(ref v) = field.value else {
        return None;
    };
    let dt = exif::DateTime::from_ascii(v.first()?).ok()?;
    Some(format!("{:04}-{:02}-{:02}", dt.year, dt.month, dt.day))
}

/// `YYYY-MM-DD` of a unix timestamp (UTC).
pub fn ymd(unix: i64) -> String {
    chrono::DateTime::from_timestamp(unix, 0)
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Smallest JPEG with an EXIF APP1 holding only DateTime (0x0132) in IFD0.
    fn jpeg_with_date(date: &[u8; 20]) -> Vec<u8> {
        let mut tiff = b"MM\0\x2a\0\0\0\x08".to_vec(); // big-endian, IFD0 at 8
        tiff.extend([0, 1]); // one entry
        tiff.extend([0x01, 0x32, 0, 2, 0, 0, 0, 20, 0, 0, 0, 26]); // tag, ASCII, count 20, offset 26
        tiff.extend([0, 0, 0, 0]); // no next IFD
        tiff.extend(date);
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend(&tiff);
        let len = (app1.len() + 2) as u16;
        let mut jpg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        jpg.extend(len.to_be_bytes());
        jpg.extend(app1);
        jpg.extend([0xFF, 0xD9]);
        jpg
    }

    #[test]
    fn reads_capture_date_and_ignores_other_files() {
        let dir = std::env::temp_dir().join(format!("sweep-meta-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (jpg, txt) = (dir.join("p.jpg"), dir.join("p.txt"));
        std::fs::write(&jpg, jpeg_with_date(b"2021:07:04 10:20:30\0")).unwrap();
        std::fs::write(&txt, b"hi").unwrap();
        let (a, b) = (photo_taken(&jpg), photo_taken(&txt));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(a.as_deref(), Some("2021-07-04"));
        assert_eq!(b, None);
        assert_eq!(ymd(0), "1970-01-01");
    }
}

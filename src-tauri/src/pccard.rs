//! Saves the PC card the page has drawn. The image arrives from the renderer,
//! so only a bounded PNG is accepted and the file name is chosen here.

use std::path::Path;

const MAX_BYTES: usize = 8 * 1024 * 1024;
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

pub fn save(png: &[u8]) -> Result<String, String> {
    save_in(&crate::safety::app_data_dir().join("cards"), png)
}

fn save_in(dir: &Path, png: &[u8]) -> Result<String, String> {
    if png.len() > MAX_BYTES || !png.starts_with(PNG_SIGNATURE) {
        return Err("Invalid image".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let name = chrono::Local::now().format("pc-card-%Y%m%d-%H%M%S%3f.png");
    let path = dir.join(name.to_string());
    crate::safety::write_user_file(&path, png)?;
    Ok(path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_bounded_png_data_is_written() {
        let dir = std::env::temp_dir().join(format!("adho-card-{}", rand::random::<u64>()));
        assert!(save_in(&dir, b"MZ not an image").is_err());
        let mut large = PNG_SIGNATURE.to_vec();
        large.resize(MAX_BYTES + 1, 0);
        assert!(save_in(&dir, &large).is_err());
        assert!(!dir.exists());

        let png = [PNG_SIGNATURE, b"data"].concat();
        let path = save_in(&dir, &png).unwrap();
        assert!(path.ends_with(".png"));
        assert_eq!(std::fs::read(&path).unwrap(), png);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

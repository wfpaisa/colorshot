//! Guarda capturas PNG en la carpeta elegida.
use std::path::{Path, PathBuf};
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("Pictures directory is unavailable")]
    NoPictures,
    #[error("Configuration directory is unavailable")]
    NoConfig,
    #[error(transparent)]
    Serialize(#[from] ron::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Image(#[from] image::ImageError),
}
/// Carpeta de las capturas temporales con que se pasan la imagen las ventanas (miniatura,
/// editor, pin): está en el directorio de la sesión, en memoria, y se vacía al reiniciar.
pub fn temp_dir() -> PathBuf {
    dirs::runtime_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("colorshot-images")
}

pub fn is_temp(path: &Path) -> bool {
    path.parent() == Some(temp_dir().as_path())
}

/// Cuántas capturas temporales hay y cuánto ocupan.
pub fn temp_usage() -> (usize, u64) {
    let Ok(entries) = std::fs::read_dir(temp_dir()) else {
        return (0, 0);
    };
    entries
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .fold((0, 0), |(n, bytes), m| (n + 1, bytes + m.len()))
}

/// Borra las capturas temporales con más de `age` de antigüedad (las que dejó un cierre
/// forzado); con `Duration::ZERO`, todas.
pub fn purge_temp(age: std::time::Duration) {
    let Ok(entries) = std::fs::read_dir(temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|elapsed| elapsed >= age);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// La imagen más reciente entre `dirs` (la carpeta de capturas y `last_dir`), para
/// «Editar último».
pub fn latest(dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .flatten()
        .filter(|e| {
            let ext = e.path().extension().map(|x| x.to_ascii_lowercase());
            ext.is_some_and(|x| ["png", "jpg", "jpeg", "webp"].contains(&x.to_str().unwrap_or("")))
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max_by_key(|(time, _)| *time)
        .map(|(_, path)| path)
}

/// Carpeta con la copia de la última captura (área, ventana o pantalla), aparte de las
/// temporales: esas se borran al cargarlas y aquí «Editar último» siempre la encuentra.
pub fn last_dir() -> PathBuf {
    dirs::runtime_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("colorshot-last")
}

/// Sustituye la copia de la última captura; se escribe aparte y se renombra para que
/// «Editar último» nunca lea un PNG a medias.
pub fn remember_last(png: &[u8]) -> Result<(), SaveError> {
    let dir = last_dir();
    std::fs::create_dir_all(&dir)?;
    let partial = dir.join(".last.png.part");
    std::fs::write(&partial, png)?;
    std::fs::rename(partial, dir.join("last.png"))?;
    Ok(())
}

pub fn default_dir() -> Result<PathBuf, SaveError> {
    Ok(dirs::picture_dir()
        .ok_or(SaveError::NoPictures)?
        .join("Screenshots"))
}
pub fn save_png(image: &image::RgbaImage, dir: impl AsRef<Path>) -> Result<PathBuf, SaveError> {
    let bytes = encode_png(image, image::codecs::png::CompressionType::Default)?;
    save_bytes(&bytes, "png", dir)
}
/// Guarda según el formato elegido; Auto usa JPEG solo si el PNG pesa más de 1 MB y el
/// JPEG ocupa menos de la mitad (capturas con fotos).
pub fn save_with(
    image: &image::RgbaImage,
    dir: impl AsRef<Path>,
    format: crate::settings::Format,
) -> Result<PathBuf, SaveError> {
    let (bytes, ext) = encode(image, format)?;
    save_bytes(&bytes, ext, dir)
}

/// Codifica una sola vez: el mismo PNG sirve para el archivo y para el portapapeles.
pub fn encode(
    image: &image::RgbaImage,
    format: crate::settings::Format,
) -> Result<(Vec<u8>, &'static str), SaveError> {
    let png = encode_png(image, image::codecs::png::CompressionType::Default)?;
    let mut jpeg = Vec::new();
    if format == crate::settings::Format::Auto && png.len() > 1_000_000 {
        let mut rgb = Vec::with_capacity((image.width() * image.height() * 3) as usize);
        for px in image.as_raw().chunks_exact(4) {
            rgb.extend_from_slice(&px[..3]);
        }
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90).encode(
            &rgb,
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgb8,
        )?;
    }
    Ok(if !jpeg.is_empty() && jpeg.len() * 2 < png.len() {
        (jpeg, "jpg")
    } else {
        (png, "png")
    })
}

/// PNG rápido (poca compresión) para pasar la imagen a otro proceso sin esperar.
pub fn encode_fast(image: &image::RgbaImage) -> Result<Vec<u8>, SaveError> {
    encode_png(image, image::codecs::png::CompressionType::Fast)
}

/// PNG para guardar en temporales: rápido de escribir y de leer, sin importar el tamaño.
pub fn save_png_fast(
    image: &image::RgbaImage,
    dir: impl AsRef<Path>,
) -> Result<PathBuf, SaveError> {
    save_bytes(&encode_fast(image)?, "png", dir)
}

// Con compresión rápida, el filtro adaptativo divide el tamaño por tres. Con la normal, sin
// filtro las capturas (texto, colores planos) pesan menos y se codifican en la mitad de tiempo.
fn encode_png(
    image: &image::RgbaImage,
    compression: image::codecs::png::CompressionType,
) -> Result<Vec<u8>, SaveError> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    let filter = match compression {
        CompressionType::Fast => FilterType::Adaptive,
        _ => FilterType::NoFilter,
    };
    let mut out = Vec::new();
    image::ImageEncoder::write_image(
        PngEncoder::new_with_quality(&mut out, compression, filter),
        image.as_raw(),
        image.width(),
        image.height(),
        image::ExtendedColorType::Rgba8,
    )?;
    Ok(out)
}

pub fn save_bytes(bytes: &[u8], ext: &str, dir: impl AsRef<Path>) -> Result<PathBuf, SaveError> {
    use std::io::Write as _;
    let dir = dir.as_ref();
    std::fs::create_dir_all(dir)?;
    let stem = chrono::Local::now().format("SCR-%Y%m%d-%H%M%S").to_string();
    for suffix in 0u32.. {
        let name = if suffix == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{suffix}.{ext}")
        };
        let path = dir.join(name);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                file.write_all(bytes)?;
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    unreachable!()
}
/// Escribe en un archivo temporal del mismo directorio y lo renombra encima de `path`,
/// para que ningún otro proceso lea el archivo a medias.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), SaveError> {
    use std::io::Write as _;
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let pid = std::process::id();
    for _ in 0..64 {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp = dir.join(format!(".{name}.{pid}.{n}.tmp"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
        {
            Ok(mut file) => {
                if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
                    let _ = std::fs::remove_file(&temp);
                    return Err(error.into());
                }
                drop(file);
                if let Err(error) = std::fs::rename(&temp, path) {
                    let _ = std::fs::remove_file(&temp);
                    return Err(error.into());
                }
                return Ok(());
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not create temporary file",
    )
    .into())
}

/// Conserva la zona física y el tamaño de referencia para «Repeat Area Capture».
pub fn save_last_area(rect: crate::capture::Rect, full: (u32, u32)) -> Result<(), SaveError> {
    let dir = dirs::config_dir()
        .ok_or(SaveError::NoConfig)?
        .join("colorshot");
    write_atomic(
        &dir.join("last-area.ron"),
        ron::to_string(&(rect, full))?.as_bytes(),
    )
}

/// Última zona confirmada y su tamaño de referencia (compatible con archivos previos sin tamaño).
pub fn load_last_area() -> Option<(crate::capture::Rect, Option<(u32, u32)>)> {
    let path = dirs::config_dir()?.join("colorshot").join("last-area.ron");
    let text = std::fs::read_to_string(path).ok()?;
    if let Ok((rect, full)) = ron::from_str::<(crate::capture::Rect, (u32, u32))>(&text) {
        Some((rect, Some(full)))
    } else {
        ron::from_str::<crate::capture::Rect>(&text)
            .ok()
            .map(|rect| (rect, None))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn png_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let image = image::RgbaImage::from_pixel(3, 2, image::Rgba([1, 2, 3, 255]));
        let path = super::save_png(&image, dir.path().join("nested")).unwrap();
        assert!(
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("SCR-")
        );
        assert_eq!(image::open(path).unwrap().into_rgba8(), image);
    }

    #[test]
    fn save_bytes_never_overwrites_in_same_second() {
        let dir = tempfile::tempdir().unwrap();
        let first = super::save_bytes(b"one", "png", dir.path()).unwrap();
        let second = super::save_bytes(b"two", "png", dir.path()).unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read(first).unwrap(), b"one");
        assert_eq!(std::fs::read(second).unwrap(), b"two");
    }

    #[test]
    fn latest_picks_the_newest_image() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("a.png");
        let new = dir.path().join("b.jpg");
        std::fs::write(&old, b"").unwrap();
        std::fs::write(dir.path().join("c.txt"), b"").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&new, b"").unwrap();
        let dirs = [dir.path().to_path_buf(), dir.path().join("missing")];
        assert_eq!(super::latest(&dirs), Some(new));
    }
}

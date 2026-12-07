//! Project photos: converts picked photos into JPEGs of a bounded size, writes thumbnails and loads photos for the
//! viewer, on background threads.

use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbImage};
use slint::{Rgb8Pixel, SharedPixelBuffer};

/// Longest edge of a stored photo in pixels.
pub const MAX_EDGE: u32 = 2048;
/// Shortest edge of a thumbnail in pixels.
const THUMB_EDGE: u32 = 320;
const QUALITY: u8 = 85;
const THUMB_QUALITY: u8 = 80;

/// Converts the picked image `src` into the JPEG `photo` (turned upright, at most `MAX_EDGE` pixels, without
/// metadata) and writes its thumbnail. A JPEG that already fits and has no metadata is moved as it is.
pub fn import(src: &Path, photo: &Path, thumb: &Path) -> Result<(), String> {
    let mut reader = ImageReader::open(src)
        .and_then(ImageReader::with_guessed_format)
        .map_err(|e| e.to_string())?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(20_000);
    limits.max_image_height = Some(20_000);
    reader.limits(limits);
    let format = reader.format();
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let (width, height) = decoder.dimensions();
    let exif = decoder.exif_metadata().map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().map_err(|e| e.to_string())?;
    if format == Some(ImageFormat::Jpeg) && exif.is_none() && width.max(height) <= MAX_EDGE {
        if fs::rename(src, photo).is_err() {
            fs::copy(src, photo).map_err(|e| e.to_string())?;
        }
    } else {
        let mut image = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
        image.apply_orientation(orientation);
        if image.width().max(image.height()) > MAX_EDGE {
            image = image.resize(MAX_EDGE, MAX_EDGE, FilterType::Triangle);
        }
        write_jpeg(&opaque(&image), photo, QUALITY)?;
    }
    write_thumb(photo, thumb)
}

/// Writes a thumbnail of `photo` whose shortest edge is `THUMB_EDGE` pixels (or the photo's, if smaller).
pub fn write_thumb(photo: &Path, thumb: &Path) -> Result<(), String> {
    let image = image::open(photo).map_err(|e| e.to_string())?;
    let (width, height) = (image.width(), image.height());
    let short = width.min(height).max(1);
    let image = if short > THUMB_EDGE {
        let scale = |edge: u32| (u64::from(edge) * u64::from(THUMB_EDGE) / u64::from(short)) as u32;
        image.thumbnail(scale(width).max(1), scale(height).max(1))
    } else {
        image
    };
    write_jpeg(&opaque(&image), thumb, THUMB_QUALITY)
}

/// The image without transparency, on white.
fn opaque(image: &DynamicImage) -> RgbImage {
    if !image.color().has_alpha() {
        return image.to_rgb8();
    }
    let rgba = image.to_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let blend =
            |c: u8| ((u32::from(c) * u32::from(a) + 255 * (255 - u32::from(a))) / 255) as u8;
        image::Rgb([blend(r), blend(g), blend(b)])
    })
}

/// Writes through a temporary file, so a crash never leaves a broken photo.
fn write_jpeg(image: &RgbImage, path: &Path, quality: u8) -> Result<(), String> {
    let tmp = path.with_extension("jpg.tmp");
    let written = fs::File::create(&tmp)
        .map_err(|e| e.to_string())
        .and_then(|file| {
            let mut out = BufWriter::new(file);
            JpegEncoder::new_with_quality(&mut out, quality)
                .encode_image(image)
                .map_err(|e| e.to_string())?;
            out.into_inner()
                .map_err(|e| e.to_string())?
                .sync_all()
                .map_err(|e| e.to_string())
        })
        .and_then(|()| fs::rename(&tmp, path).map_err(|e| e.to_string()));
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// Writes missing thumbnails on a background thread, one after another.
pub struct Thumbs {
    sender: mpsc::Sender<(PathBuf, PathBuf)>,
}

impl Thumbs {
    /// `on_done` runs on the thumbnail thread after each thumbnail was written.
    pub fn new(on_done: impl Fn() + Send + 'static) -> Self {
        let (sender, receiver) = mpsc::channel::<(PathBuf, PathBuf)>();
        std::thread::Builder::new()
            .name("photo-thumb".into())
            .spawn(move || {
                while let Ok((photo, thumb)) = receiver.recv() {
                    match crate::pdf::guard(|| write_thumb(&photo, &thumb)) {
                        Ok(()) => on_done(),
                        Err(e) => {
                            eprintln!(
                                "flausch: cannot create a thumbnail for {}: {e}",
                                photo.display()
                            );
                        }
                    }
                }
            })
            .expect("cannot start the photo thumbnail thread");
        Self { sender }
    }

    pub fn request(&self, photo: PathBuf, thumb: PathBuf) {
        let _ = self.sender.send((photo, thumb));
    }
}

pub struct Request {
    pub serial: u64,
    pub path: PathBuf,
}

pub struct Loaded {
    pub serial: u64,
    pub result: Result<SharedPixelBuffer<Rgb8Pixel>, String>,
}

/// Decodes photos for the viewer on a background thread; only the newest pending request is loaded.
pub struct Loader {
    sender: mpsc::Sender<Request>,
}

impl Loader {
    /// `on_done` runs on the loader thread.
    pub fn new(on_done: impl Fn(Loaded) + Send + 'static) -> Self {
        let (sender, receiver) = mpsc::channel::<Request>();
        std::thread::Builder::new()
            .name("photo-load".into())
            .spawn(move || {
                while let Ok(mut request) = receiver.recv() {
                    while let Ok(newer) = receiver.try_recv() {
                        request = newer;
                    }
                    let result = crate::pdf::guard(|| {
                        image::open(&request.path)
                            .map(|image| {
                                let image = image.to_rgb8();
                                SharedPixelBuffer::clone_from_slice(
                                    image.as_raw(),
                                    image.width(),
                                    image.height(),
                                )
                            })
                            .map_err(|e| e.to_string())
                    });
                    on_done(Loaded {
                        serial: request.serial,
                        result,
                    });
                }
            })
            .expect("cannot start the photo loader thread");
        Self { sender }
    }

    pub fn request(&self, request: Request) {
        let _ = self.sender.send(request);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageEncoder, Rgba, RgbaImage};

    struct Paths {
        _dir: tempfile::TempDir,
        src: PathBuf,
        photo: PathBuf,
        thumb: PathBuf,
    }

    fn paths() -> Paths {
        let dir = tempfile::tempdir().unwrap();
        Paths {
            src: dir.path().join("import.tmp"),
            photo: dir.path().join("1-a.jpg"),
            thumb: dir.path().join("thumb.jpg"),
            _dir: dir,
        }
    }

    fn size(path: &Path) -> (u32, u32) {
        image::image_dimensions(path).unwrap()
    }

    #[test]
    fn large_images_are_scaled_down() {
        let p = paths();
        RgbaImage::from_pixel(3000, 1000, Rgba([200, 100, 150, 255]))
            .save_with_format(&p.src, ImageFormat::Png)
            .unwrap();
        import(&p.src, &p.photo, &p.thumb).unwrap();
        assert_eq!(size(&p.photo), (2048, 683));
        assert_eq!(size(&p.thumb).1, 320);
        assert_eq!(
            image::ImageReader::open(&p.photo)
                .unwrap()
                .with_guessed_format()
                .unwrap()
                .format(),
            Some(ImageFormat::Jpeg)
        );
    }

    #[test]
    fn exif_orientation_is_applied() {
        let p = paths();
        // A minimal big-endian TIFF block with one entry: orientation (0x0112) = 6, turned 90° clockwise.
        let exif = vec![
            b'M', b'M', 0, 42, 0, 0, 0, 8, 0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0,
            0, 0, 0,
        ];
        let image = RgbImage::from_pixel(400, 200, image::Rgb([10, 20, 30]));
        let mut encoder = JpegEncoder::new(fs::File::create(&p.src).unwrap());
        encoder.set_exif_metadata(exif).unwrap();
        encoder
            .write_image(image.as_raw(), 400, 200, image::ExtendedColorType::Rgb8)
            .unwrap();
        import(&p.src, &p.photo, &p.thumb).unwrap();
        assert_eq!(size(&p.photo), (200, 400));
    }

    #[test]
    fn a_small_plain_jpeg_is_kept_as_it_is() {
        let p = paths();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/photo.jpg");
        fs::copy(&fixture, &p.src).unwrap();
        import(&p.src, &p.photo, &p.thumb).unwrap();
        assert_eq!(fs::read(&p.photo).unwrap(), fs::read(&fixture).unwrap());
        assert_eq!(size(&p.thumb), size(&fixture));
    }

    #[test]
    fn transparency_turns_white() {
        let p = paths();
        RgbaImage::from_pixel(10, 10, Rgba([0, 0, 0, 0]))
            .save_with_format(&p.src, ImageFormat::Png)
            .unwrap();
        import(&p.src, &p.photo, &p.thumb).unwrap();
        let pixel = image::open(&p.photo).unwrap().to_rgb8().get_pixel(5, 5).0;
        assert!(pixel.iter().all(|&c| c > 245), "{pixel:?}");
    }

    #[test]
    fn other_files_are_refused_without_leftovers() {
        let p = paths();
        fs::write(&p.src, b"not an image").unwrap();
        assert!(import(&p.src, &p.photo, &p.thumb).is_err());
        assert!(!p.photo.exists());
        assert!(!p.thumb.exists());
        assert_eq!(fs::read_dir(p.photo.parent().unwrap()).unwrap().count(), 1);
    }
}

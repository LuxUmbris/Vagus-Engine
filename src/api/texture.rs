//! Copyright © 2026 Vagus Engine Contributors
//! The authors of this file (the "Software") are not reliable
//! for any damages caused by the Software.
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
//! NEITHER EXPRESS OR IMPLIED. EVERY COPY OF THE SOFTWARE MUST
//! CONTAIN THIS TEXT. ANY MODIFICATIONS OF ANY KIND OF THE
//! SOFTWARE MUST BE EXPLICITLY STATED.
//!
//! For further information, see:
//! github.com/LuxUmbris/Vagus-Engine/LICENSE.
//!
//! Authors: Vincent Noll

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    io::{BufReader, Cursor, Read},
    ops::Deref,
    path::Path,
    sync::{Arc, OnceLock},
};

pub use nucleus::TextureFilter;

/// An owned, tightly packed RGBA8 texture image.
#[derive(Clone, Debug)]
pub struct Texture {
    width: u32,
    height: u32,
    rgba8: Arc<Vec<u8>>,
    content_hash: u64,
    fully_opaque: bool,
}

impl PartialEq for Texture {
    fn eq(&self, other: &Self) -> bool {
        self.width == other.width && self.height == other.height && self.rgba8 == other.rgba8
    }
}

impl Eq for Texture {}

impl Hash for Texture {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.width.hash(state);
        self.height.hash(state);
        self.content_hash.hash(state);
    }
}

impl Texture {
    /// Loads a PNG or JPEG image and converts it to tightly packed RGBA8 pixels.
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        if path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| {
            ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg")
        }) {
            return Self::from_jpeg(path);
        }
        if !path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
        {
            return Err(format!("unsupported texture format: {}", path.display()));
        }

        let file = std::fs::File::open(path)
            .map_err(|error| format!("could not open texture {}: {error}", path.display()))?;
        let mut decoder = png::Decoder::new(BufReader::new(file));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder
            .read_info()
            .map_err(|error| format!("could not decode texture {}: {error}", path.display()))?;
        let buffer_size = reader
            .output_buffer_size()
            .ok_or_else(|| format!("texture dimensions overflow: {}", path.display()))?;
        let mut decoded = Vec::new();
        decoded
            .try_reserve_exact(buffer_size)
            .map_err(|error| format!("could not allocate texture {}: {error}", path.display()))?;
        decoded.resize(buffer_size, 0);
        let info = reader
            .next_frame(&mut decoded)
            .map_err(|error| format!("could not decode texture {}: {error}", path.display()))?;
        let decoded = &decoded[..info.buffer_size()];
        let pixel_count = usize::try_from(info.width)
            .ok()
            .and_then(|width| usize::try_from(info.height).ok()?.checked_mul(width))
            .ok_or_else(|| format!("texture dimensions overflow: {}", path.display()))?;
        let output_len = pixel_count
            .checked_mul(4)
            .ok_or_else(|| format!("texture dimensions overflow: {}", path.display()))?;
        let mut rgba8 = Vec::new();
        rgba8
            .try_reserve_exact(output_len)
            .map_err(|error| format!("could not allocate texture {}: {error}", path.display()))?;

        match info.color_type {
            png::ColorType::Rgba => rgba8.extend_from_slice(decoded),
            png::ColorType::Rgb => {
                for pixel in decoded.chunks_exact(3) {
                    rgba8.extend_from_slice(&[pixel[0], pixel[1], pixel[2], u8::MAX]);
                }
            }
            png::ColorType::Grayscale => {
                for &gray in decoded {
                    rgba8.extend_from_slice(&[gray, gray, gray, u8::MAX]);
                }
            }
            png::ColorType::GrayscaleAlpha => {
                for pixel in decoded.chunks_exact(2) {
                    rgba8.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
                }
            }
            png::ColorType::Indexed => {
                return Err(format!(
                    "indexed PNG was not expanded while decoding texture {}",
                    path.display()
                ));
            }
        }
        if rgba8.len() != output_len {
            return Err(format!(
                "decoded texture {} has {} bytes; expected {output_len}",
                path.display(),
                rgba8.len()
            ));
        }
        Self::from_rgba8(info.width, info.height, &rgba8)
            .map_err(|error| format!("invalid texture {}: {error}", path.display()))
    }

    fn from_jpeg(path: &Path) -> Result<Self, String> {
        const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;
        let file = std::fs::File::open(path)
            .map_err(|error| format!("could not open texture {}: {error}", path.display()))?;
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)
            .map_err(|error| format!("could not read texture {}: {error}", path.display()))?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(format!("JPEG texture exceeds 32 MiB: {}", path.display()));
        }
        let mut reader = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Jpeg);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        reader.limits(limits);
        let image = reader.decode()
            .map_err(|error| format!("could not decode texture {}: {error}", path.display()))?
            .into_rgba8();
        Self::from_rgba8(image.width(), image.height(), image.as_raw())
            .map_err(|error| format!("invalid texture {}: {error}", path.display()))
    }

    pub fn from_rgba8(width: u32, height: u32, pixels: &[u8]) -> Result<Self, String> {
        nucleus::validate_rgba8_texture_data(width, height, pixels)?;
        let fully_opaque = pixels.chunks_exact(4).all(|pixel| pixel[3] == u8::MAX);
        let mut rgba8 = Vec::new();
        rgba8
            .try_reserve_exact(pixels.len())
            .map_err(|error| format!("could not allocate texture pixels: {error}"))?;
        rgba8.extend_from_slice(pixels);
        let mut hasher = DefaultHasher::new();
        width.hash(&mut hasher);
        height.hash(&mut hasher);
        rgba8.hash(&mut hasher);
        Ok(Self {
            width,
            height,
            rgba8: Arc::new(rgba8),
            content_hash: hasher.finish(),
            fully_opaque,
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn rgba8(&self) -> &[u8] {
        self.rgba8.as_slice()
    }

    /// Returns whether every texel has an alpha value of 255.
    pub fn is_fully_opaque(&self) -> bool {
        self.fully_opaque
    }
}

/// A lazily loaded PNG texture that can be referenced from generated static resources.
pub struct TextureAsset {
    path: &'static str,
    loaded: OnceLock<Result<Texture, String>>,
}

impl TextureAsset {
    pub const fn new(path: &'static str) -> Self {
        Self {
            path,
            loaded: OnceLock::new(),
        }
    }

    pub fn path(&self) -> &'static str {
        self.path
    }

    pub fn get(&self) -> Result<&Texture, String> {
        self.loaded
            .get_or_init(|| Texture::from_file(self.path))
            .as_ref()
            .map_err(Clone::clone)
    }
}

impl Deref for TextureAsset {
    type Target = Texture;

    fn deref(&self) -> &Self::Target {
        self.get().unwrap_or_else(|error| panic!("{error}"))
    }
}

/// Creates GPU-resident textures using a Vulkan graphics device.
#[derive(Clone)]
pub struct TextureDevice {
    inner: nucleus::TextureDevice,
}

/// A Vulkan RGBA8 image with an image view and sampler, owned by the device.
#[derive(Clone)]
pub struct GpuTexture {
    inner: nucleus::GpuTexture,
}

impl TextureDevice {
    pub(crate) fn from_backend(inner: nucleus::TextureDevice) -> Self {
        Self { inner }
    }

    /// Creates a standalone Vulkan device for texture uploads.
    /// Use `Renderer::texture_device` to share the presentation device.
    pub fn new_standalone() -> Result<Self, String> {
        Ok(Self {
            inner: nucleus::TextureDevice::new_standalone()?,
        })
    }

    pub fn upload(&self, texture: &Texture) -> Result<GpuTexture, String> {
        self.upload_with_filter(texture, TextureFilter::Linear)
    }

    /// Uploads a texture with the same sampling filter for minification and magnification.
    pub fn upload_with_filter(&self, texture: &Texture, filter: TextureFilter) -> Result<GpuTexture, String> {
        Ok(GpuTexture {
            inner: self.inner.create_rgba8_texture_with_filter(
                texture.width,
                texture.height,
                texture.rgba8.as_slice(),
                filter,
            )?,
        })
    }
}

impl GpuTexture {
    /// Returns the filter selected at upload time.
    pub fn filter(&self) -> TextureFilter {
        self.inner.filter()
    }

    pub fn width(&self) -> u32 {
        self.inner.width()
    }

    pub fn height(&self) -> u32 {
        self.inner.height()
    }

    pub(crate) fn backend_clone(&self) -> nucleus::GpuTexture {
        self.inner.clone()
    }
}

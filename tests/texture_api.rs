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

use vagus::texture::{Texture, TextureDevice};

#[test]
fn rgba8_texture_validates_and_preserves_pixels() {
    let pixels = [255, 0, 0, 255, 0, 255, 0, 128];
    let texture = Texture::from_rgba8(2, 1, &pixels).expect("valid 2x1 RGBA texture");

    assert_eq!(texture.width(), 2);
    assert_eq!(texture.height(), 1);
    assert_eq!(texture.rgba8(), &pixels);
}

#[test]
fn texture_opacity_metadata_matches_every_alpha_channel() {
    let opaque = Texture::from_rgba8(2, 1, &[1, 2, 3, 255, 4, 5, 6, 255]).unwrap();
    let transparent = Texture::from_rgba8(2, 1, &[1, 2, 3, 255, 4, 5, 6, 254]).unwrap();
    let invisible = Texture::from_rgba8(1, 1, &[1, 2, 3, 0]).unwrap();

    assert!(opaque.is_fully_opaque());
    assert!(!transparent.is_fully_opaque());
    assert!(!invisible.is_fully_opaque());
    assert!(opaque.clone().is_fully_opaque());
}

#[test]
fn cloning_texture_shares_immutable_pixel_storage() {
    let texture = Texture::from_rgba8(2, 1, &[1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
    let clone = texture.clone();

    assert!(std::ptr::eq(
        texture.rgba8().as_ptr(),
        clone.rgba8().as_ptr()
    ));
    assert_eq!(texture, clone);
}

#[test]
fn equal_texture_contents_share_hash_map_cache_entries() {
    let first = Texture::from_rgba8(1, 1, &[10, 20, 30, 40]).unwrap();
    let second = Texture::from_rgba8(1, 1, &[10, 20, 30, 40]).unwrap();
    let mut cache = std::collections::HashMap::new();

    cache.insert(first, ());
    cache.insert(second, ());

    assert_eq!(cache.len(), 1);
}

#[test]
fn rgba8_texture_rejects_invalid_dimensions_and_payload_lengths() {
    assert!(Texture::from_rgba8(0, 1, &[]).is_err());
    assert!(Texture::from_rgba8(1, 1, &[0, 0, 0]).is_err());
    assert!(Texture::from_rgba8(u32::MAX, u32::MAX, &[]).is_err());
}

#[test]
fn texture_device_uploads_a_validated_rgba8_image_when_vulkan_is_available() {
    let device = match TextureDevice::new_standalone() {
        Ok(device) => device,
        Err(error) => {
            eprintln!("skipping Vulkan texture upload: {error}");
            return;
        }
    };
    let pixels = [12, 34, 56, 255, 78, 90, 123, 255];
    let texture = Texture::from_rgba8(2, 1, &pixels).unwrap();
    let gpu_texture = device.upload(&texture).expect("upload Vulkan texture");

    drop(device);
    assert_eq!(gpu_texture.width(), 2);
    assert_eq!(gpu_texture.height(), 1);
}

#[test]
fn texture_upload_selects_nearest_without_changing_the_linear_default() {
    use vagus::texture::TextureFilter;

    let device = match TextureDevice::new_standalone() {
        Ok(device) => device,
        Err(error) => {
            eprintln!("SKIPPED_NEAREST_UPLOAD: {error}");
            return;
        }
    };
    let texture = Texture::from_rgba8(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
    let linear = device.upload(&texture).unwrap();
    let nearest = device.upload_with_filter(&texture, TextureFilter::Nearest).unwrap();
    assert_eq!(linear.filter(), TextureFilter::Linear);
    assert_eq!(nearest.filter(), TextureFilter::Nearest);
    assert_eq!((nearest.width(), nearest.height()), (2, 1));
    eprintln!("NEAREST_VULKAN_UPLOAD_OK");
}

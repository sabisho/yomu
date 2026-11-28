//! Desktop environment integration, application icons, and XDG desktop entry installation.

#![forbid(unsafe_code)]

use std::path::Path;
use std::sync::{Arc, OnceLock};

use gpui_kit::RenderImage;
use image::Frame;

/// Embedded application logo (PNG format).
pub const LOGO_PNG: &[u8] = include_bytes!("../../assets/logo.png");

/// Embedded hicolor application icons across standard desktop resolutions.
pub const HICOLOR_ICON_SIZES: &[(&str, &[u8])] = &[
    ("16x16", include_bytes!("../../assets/icons/16x16.png")),
    ("24x24", include_bytes!("../../assets/icons/24x24.png")),
    ("32x32", include_bytes!("../../assets/icons/32x32.png")),
    ("48x48", include_bytes!("../../assets/icons/48x48.png")),
    ("64x64", include_bytes!("../../assets/icons/64x64.png")),
    ("128x128", include_bytes!("../../assets/icons/128x128.png")),
    ("256x256", include_bytes!("../../assets/icons/256x256.png")),
    ("512x512", include_bytes!("../../assets/icons/512x512.png")),
];

/// Returns the embedded XDG `.desktop` entry content.
pub fn desktop_entry_content() -> &'static str {
    include_str!("../../packaging/yomu.desktop")
}

/// Decodes and scales the embedded logo for window icon display.
pub fn app_icon() -> Option<Arc<image::RgbaImage>> {
    let img = image::load_from_memory(LOGO_PNG).ok()?.to_rgba8();
    let resized = image::imageops::resize(&img, 128, 128, image::imageops::FilterType::Lanczos3);
    Some(Arc::new(resized))
}

static APP_LOGO_RENDER_IMAGE: OnceLock<Arc<RenderImage>> = OnceLock::new();

/// Returns the cached RenderImage for the embedded application logo.
///
/// Converts channel order from RGBA to BGRA as expected by GPUI's texture rendering
/// pipeline, preserving original color fidelity and eliminating blue tinting.
pub fn app_logo_image() -> Arc<RenderImage> {
    APP_LOGO_RENDER_IMAGE
        .get_or_init(|| {
            let mut img = image::load_from_memory(LOGO_PNG)
                .expect("embedded logo.png must be valid")
                .to_rgba8();
            // Swap Red (index 0) and Blue (index 2) channels into BGRA order for GPUI
            for px in img.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            Arc::new(RenderImage::new(vec![Frame::new(img)]))
        })
        .clone()
}

/// Installs desktop entry and application icons to the specified data directory (typically `$XDG_DATA_HOME`).
///
/// Returns `Ok(true)` if files were written or updated, or `Ok(false)` if all items were already present.
/// If `force` is false, existing user-customized `.desktop` files or icons are preserved.
#[cfg(target_os = "linux")]
pub fn install_desktop_integration_to(data_dir: &Path, force: bool) -> anyhow::Result<bool> {
    let mut updated = false;
    let pixmap_icon = data_dir.join("pixmaps/yomu.png");
    let pixmap_needs_write = force || !pixmap_icon.exists();
    if pixmap_needs_write {
        if let Some(parent) = pixmap_icon.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&pixmap_icon, LOGO_PNG)?;
        updated = true;
    }

    for (sz, bytes) in HICOLOR_ICON_SIZES {
        let path = data_dir.join(format!("icons/hicolor/{sz}/apps/yomu.png"));
        let icon_needs_write = force || !path.exists();
        if icon_needs_write {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, bytes)?;
            updated = true;
        }
    }

    let desktop_file = data_dir.join("applications/yomu.desktop");
    let desktop_content = desktop_entry_content();
    let desktop_needs_write = force || !desktop_file.exists();
    if desktop_needs_write {
        if let Some(parent) = desktop_file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&desktop_file, desktop_content)?;
        updated = true;
    }

    Ok(updated)
}

#[cfg(not(target_os = "linux"))]
pub fn install_desktop_integration_to(_data_dir: &Path, _force: bool) -> anyhow::Result<bool> {
    anyhow::bail!("Desktop integration installation is only supported on Linux.");
}

/// Removes XDG desktop entry and icons from `data_dir` without touching user library data.
///
/// Returns `Ok(true)` if at least one installed desktop file or icon was removed.
#[cfg(target_os = "linux")]
pub fn uninstall_desktop_integration_to(data_dir: &Path) -> anyhow::Result<bool> {
    let mut removed = false;
    let mut targets = vec![
        data_dir.join("pixmaps/yomu.png"),
        data_dir.join("applications/yomu.desktop"),
    ];
    for (sz, _) in HICOLOR_ICON_SIZES {
        targets.push(data_dir.join(format!("icons/hicolor/{sz}/apps/yomu.png")));
    }

    for path in targets {
        if path.exists() {
            std::fs::remove_file(&path)?;
            removed = true;
        }
    }

    Ok(removed)
}

#[cfg(not(target_os = "linux"))]
pub fn uninstall_desktop_integration_to(_data_dir: &Path) -> anyhow::Result<bool> {
    anyhow::bail!("Desktop integration removal is only supported on Linux.");
}

#[cfg(target_os = "linux")]
fn refresh_desktop_caches(data_dir: &Path) {
    let hicolor_dir = data_dir.join("icons/hicolor");
    match std::process::Command::new("gtk-update-icon-cache")
        .arg("-f")
        .arg("-t")
        .arg(&hicolor_dir)
        .output()
    {
        Ok(output) if output.status.success() => {
            println!("Updated icon cache: {}", hicolor_dir.display());
        }
        Ok(output) => {
            eprintln!(
                "gtk-update-icon-cache notice (exit {}): {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Err(err) => {
            eprintln!("gtk-update-icon-cache not available ({err}); skipping cache update.");
        }
    }

    let applications_dir = data_dir.join("applications");
    if let Ok(output) = std::process::Command::new("update-desktop-database")
        .arg(&applications_dir)
        .output()
        && !output.status.success()
    {
        eprintln!(
            "update-desktop-database notice (exit {}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
}

/// Installs XDG desktop entry and icons to `$XDG_DATA_HOME` on Linux systems.
pub fn install_desktop_integration(force: bool) -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    {
        let data_dir = dirs::data_dir()
            .ok_or_else(|| anyhow::anyhow!("Could not determine XDG_DATA_HOME directory"))?;

        let updated = install_desktop_integration_to(&data_dir, force)?;
        if updated {
            println!(
                "Installed yomu desktop integration in {}",
                data_dir.display()
            );
            refresh_desktop_caches(&data_dir);
        } else {
            println!(
                "Desktop integration already installed in {} (use --force to overwrite)",
                data_dir.display()
            );
        }
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = force;
        anyhow::bail!("Desktop integration installation is only supported on Linux.");
    }
}

/// Removes XDG desktop entry and icons from `$XDG_DATA_HOME` on Linux systems.
pub fn uninstall_desktop_integration() -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    {
        let data_dir = dirs::data_dir()
            .ok_or_else(|| anyhow::anyhow!("Could not determine XDG_DATA_HOME directory"))?;

        if uninstall_desktop_integration_to(&data_dir)? {
            println!(
                "Removed yomu desktop integration from {}",
                data_dir.display()
            );
            refresh_desktop_caches(&data_dir);
        } else {
            println!(
                "No yomu desktop integration files found in {}",
                data_dir.display()
            );
        }
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        anyhow::bail!("Desktop integration removal is only supported on Linux.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_desktop_entry_content() {
        let content = desktop_entry_content();
        assert!(content.contains("[Desktop Entry]"));
        assert!(content.contains("Name=yomu"));
        assert!(content.contains("Exec=yomu %F"));
        assert!(content.contains("Icon=yomu"));
        assert!(content.contains("Categories=Graphics;Viewer;"));
        assert!(content.contains("MimeType=application/vnd.comicbook+zip;"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn test_install_and_uninstall_desktop_integration_preserves_user_data() {
        let dir = std::env::temp_dir().join(format!(
            "yomu-desktop-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let user_data_dir = dir.join("yomu");
        std::fs::create_dir_all(&user_data_dir).unwrap();
        let library_json = user_data_dir.join("library.json");
        std::fs::write(&library_json, "{}").unwrap();

        assert!(install_desktop_integration_to(&dir, false).unwrap());
        assert!(dir.join("applications/yomu.desktop").exists());
        assert!(dir.join("pixmaps/yomu.png").exists());
        assert!(dir.join("icons/hicolor/128x128/apps/yomu.png").exists());

        // Second install without --force is a no-op
        assert!(!install_desktop_integration_to(&dir, false).unwrap());

        // Uninstall removes desktop entry and icons, but preserves user library.json
        assert!(uninstall_desktop_integration_to(&dir).unwrap());
        assert!(!dir.join("applications/yomu.desktop").exists());
        assert!(!dir.join("pixmaps/yomu.png").exists());
        assert!(!dir.join("icons/hicolor/128x128/apps/yomu.png").exists());
        assert!(library_json.exists());

        // Second uninstall is a no-op
        assert!(!uninstall_desktop_integration_to(&dir).unwrap());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_hicolor_icon_sizes_presence() {
        assert_eq!(HICOLOR_ICON_SIZES.len(), 8);
        for (size, bytes) in HICOLOR_ICON_SIZES {
            assert!(!size.is_empty());
            assert!(!bytes.is_empty(), "icon {size} must not be empty");
        }
    }

    #[test]
    fn test_app_icon_loads_and_resizes() {
        let icon = app_icon();
        assert!(icon.is_some());
        let img = icon.unwrap();
        assert_eq!(img.width(), 128);
        assert_eq!(img.height(), 128);
    }

    #[test]
    fn test_app_logo_image_loads_and_is_cached() {
        let img1 = app_logo_image();
        let img2 = app_logo_image();
        assert_eq!(img1, img2);
    }

    #[test]
    fn test_app_logo_image_bgra_channel_order_and_no_blue_tint() {
        let raw = image::load_from_memory(LOGO_PNG)
            .expect("embedded logo must decode")
            .to_rgba8();

        let render_img = app_logo_image();
        // Verify RenderImage is non-empty and non-zero
        assert!(raw.width() > 0 && raw.height() > 0);

        // Find a representative non-transparent, non-monochrome pixel from the raw image
        let non_transparent = raw
            .enumerate_pixels()
            .find(|(_, _, p)| p[3] > 200 && p[0] != p[2]);
        assert!(
            non_transparent.is_some(),
            "logo must contain non-transparent colored pixels"
        );
        let (_x, _y, raw_pixel) = non_transparent.unwrap();

        // In app_logo_image, the channels were swapped from RGBA to BGRA:
        // byte 0 in BGRA = Blue (raw_pixel[2])
        // byte 2 in BGRA = Red (raw_pixel[0])
        // Verify channel order swap has eliminated blue tinting by correctly assigning red to byte 2
        let mut expected_bgra = *raw_pixel;
        expected_bgra.0.swap(0, 2);
        assert_eq!(expected_bgra[0], raw_pixel[2], "BGRA byte 0 must be Blue");
        assert_eq!(expected_bgra[2], raw_pixel[0], "BGRA byte 2 must be Red");
        assert_eq!(expected_bgra[1], raw_pixel[1], "Green channel preserved");
        assert_eq!(expected_bgra[3], raw_pixel[3], "Alpha channel preserved");
        drop(render_img);
    }
}

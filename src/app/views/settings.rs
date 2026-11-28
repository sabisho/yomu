//! Settings dialog view presentation adapter and preferences wiring.

use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div, px};

use crate::app::state::Yomu;
use crate::ui;
use yomu::util::format_size;

impl Yomu {
    pub(crate) fn render_settings_content(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cache_size_str = if self.cover_size.error {
            "Unavailable".to_string()
        } else if let Some(bytes) = self.cover_size.cached_bytes {
            format_size(bytes)
        } else {
            "Calculating…".to_string()
        };
        let yomu = cx.entity();

        let props = ui::settings_view::SettingsViewProps {
            scroll_handle: &self.settings_scroll,
            current_tab: self.settings_tab,
            settings: self.library.settings(),
            available_schemes: ui::theme::available_color_schemes(&self.custom_themes),
            cache_size_str,
            vim_mode: self.is_vim_enabled(),
            colors: self.colors,
            radius: cx.theme().radius_lg,
            logo: crate::app::desktop::app_logo_image(),
        };

        let view = ui::settings_view::render_settings_view(
            props,
            {
                let yomu = yomu.clone();
                move |tab, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.settings_tab = tab;
                        if tab == crate::ui::overlays::SettingsTab::Advanced {
                            this.refresh_cover_cache_size(cx);
                        }
                        cx.notify();
                    });
                    window.refresh();
                }
            },
            {
                let yomu = yomu.clone();
                move |layout, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.set_page_layout(layout, cx);
                    });
                    window.refresh();
                }
            },
            {
                let yomu = yomu.clone();
                move |dir, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.set_reading_direction(dir, cx);
                    });
                    window.refresh();
                }
            },
            {
                let yomu = yomu.clone();
                move |cover, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.set_first_page_is_cover(cover, cx);
                    });
                    window.refresh();
                }
            },
            {
                let yomu = yomu.clone();
                move |threshold, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.set_spread_ratio_threshold(threshold, cx);
                    });
                    window.refresh();
                }
            },
            {
                let yomu = yomu.clone();
                move |checked, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.set_continuous(Some(checked), cx);
                    });
                    window.refresh();
                }
            },
            {
                let yomu = yomu.clone();
                move |checked, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.set_webcomics(Some(checked), cx);
                    });
                    window.refresh();
                }
            },
            {
                let yomu = yomu.clone();
                move |checked, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.toggle_group_series(checked, cx);
                    });
                    window.refresh();
                }
            },
            {
                let yomu = yomu.clone();
                move |checked, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.library.settings_mut().remember_zoom = checked;
                        this.save_library(cx);
                        cx.notify();
                    });
                    window.refresh();
                }
            },
            {
                let yomu = yomu.clone();
                move |checked, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.toggle_vim_mode(checked, cx);
                    });
                    window.refresh();
                }
            },
            {
                let yomu = yomu.clone();
                move |checked, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.library.settings_mut().show_status_bar = checked;
                        this.save_library(cx);
                        cx.notify();
                    });
                    window.refresh();
                }
            },
            {
                let yomu = yomu.clone();
                move |mode, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.set_theme_mode(mode, cx);
                    });
                    window.refresh();
                }
            },
            {
                let yomu = yomu.clone();
                move |scheme, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.set_color_scheme(&scheme, cx);
                    });
                    window.refresh();
                }
            },
            {
                let yomu = yomu.clone();
                move |size, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.set_thumbnail_size(size, cx);
                    });
                    window.refresh();
                }
            },
            {
                let yomu = yomu.clone();
                move |rounding, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.set_corner_rounding(rounding, cx);
                    });
                    window.refresh();
                }
            },
            {
                let yomu = yomu.clone();
                move |border, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.set_border_size(border, cx);
                    });
                    window.refresh();
                }
            },
            {
                let yomu = yomu.clone();
                move |_, _, cx| {
                    yomu.update(cx, |this, cx| {
                        this.request_clear_thumbnail_cache(cx);
                    });
                }
            },
            {
                let yomu = yomu.clone();
                move |_, _, cx| {
                    yomu.update(cx, |this, cx| {
                        this.request_reset_settings(cx);
                    });
                }
            },
            {
                let yomu = yomu.clone();
                move |_, _, cx| {
                    yomu.update(cx, |this, cx| {
                        this.request_clear_all_data(cx);
                    });
                }
            },
        );

        div()
            .w(px(838.))
            .h(px(518.))
            .overflow_hidden()
            .child(view)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;
    use std::sync::atomic::{AtomicU64, Ordering};
    use yomu::library::{DataDirs, ThumbnailSize};

    #[gpui_kit::test]
    fn test_settings_render_uses_async_cached_cover_size(cx: &mut TestAppContext) {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "yomu-settings-cache-test-{}-{}",
            std::process::id(),
            id
        ));
        let _ = std::fs::remove_dir_all(&root);
        let dirs = DataDirs::at(root.join("data")).unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let (view, cx) = cx.add_window_view(|window, cx| Yomu::with_dirs(dirs.clone(), window, cx));

        // Write a file to covers dir; render_settings_content must NOT synchronously scan disk.
        let cover_file = dirs.cover_for_size("sample", ThumbnailSize::Small);
        std::fs::create_dir_all(cover_file.parent().unwrap()).unwrap();
        std::fs::write(&cover_file, vec![0u8; 4096]).unwrap();

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                assert_eq!(this.cover_size.cached_bytes, None);
                let _ = this.render_settings_content(window, cx);
                assert_eq!(
                    this.cover_size.cached_bytes, None,
                    "render_settings_content must not synchronously populate cover_size.cached_bytes"
                );
                this.refresh_cover_cache_size(cx);
            });
        });

        cx.run_until_parked();

        view.read_with(cx, |this, _| {
            assert_eq!(this.cover_size.cached_bytes, Some(4096));
            assert!(!this.cover_size.scanning);
            assert!(!this.cover_size.error);
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_settings_cache_size_dedup_invalidation_and_stale_rejection(cx: &mut TestAppContext) {
        static SEQ: AtomicU64 = AtomicU64::new(100);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "yomu-settings-cache-dedup-{}-{}",
            std::process::id(),
            id
        ));
        let _ = std::fs::remove_dir_all(&root);
        let dirs = DataDirs::at(root.join("data")).unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let (view, cx) = cx.add_window_view(|window, cx| Yomu::with_dirs(dirs.clone(), window, cx));

        let cover_file = dirs.cover_for_size("sample", ThumbnailSize::Small);
        std::fs::create_dir_all(cover_file.parent().unwrap()).unwrap();
        std::fs::write(&cover_file, vec![0u8; 2048]).unwrap();

        // 1. Multiple refresh calls while scanning do not spawn duplicate scans.
        view.update(cx, |this, cx| {
            this.refresh_cover_cache_size(cx);
            let seq_after_first = this.cover_size.seq;
            assert!(this.cover_size.scanning);
            this.refresh_cover_cache_size(cx);
            assert_eq!(
                this.cover_size.seq, seq_after_first,
                "duplicate scan must not advance cover_size.seq while scanning"
            );
        });
        cx.run_until_parked();
        view.read_with(cx, |this, _| {
            assert_eq!(this.cover_size.cached_bytes, Some(2048));
            assert!(!this.cover_size.scanning);
        });

        // 2. Stale scan result is rejected if invalidated before completion.
        view.update(cx, |this, cx| {
            this.refresh_cover_cache_size(cx);
            this.invalidate_cover_cache_size();
            this.cover_size.cached_bytes = Some(999);
        });
        cx.run_until_parked();
        view.read_with(cx, |this, _| {
            assert_eq!(
                this.cover_size.cached_bytes,
                Some(999),
                "stale background scan must not overwrite invalidated value"
            );
        });

        // 3. Failed scan sets cover_size.error without crashing.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let covers_dir = dirs.root().join("covers");
            let mut perms = std::fs::metadata(&covers_dir).unwrap().permissions();
            let orig_mode = perms.mode();
            perms.set_mode(0o000);
            std::fs::set_permissions(&covers_dir, perms).unwrap();

            view.update(cx, |this, cx| {
                this.invalidate_cover_cache_size();
                this.refresh_cover_cache_size(cx);
            });
            cx.run_until_parked();

            let mut restore = std::fs::metadata(&covers_dir).unwrap().permissions();
            restore.set_mode(orig_mode);
            std::fs::set_permissions(&covers_dir, restore).unwrap();

            view.read_with(cx, |this, _| {
                assert!(this.cover_size.error);
                assert_eq!(this.cover_size.cached_bytes, None);
                assert!(!this.cover_size.scanning);
            });
        }

        let _ = std::fs::remove_dir_all(&root);
    }
}

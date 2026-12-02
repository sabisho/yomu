//! yomu: a minimal, GPU-accelerated, Wayland-native manga reader.

#![forbid(unsafe_code)]

#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[global_allocator]
static GLOBAL_ALLOCATOR: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

#[cfg(test)]
use std::time::Duration;
use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Instant};

use gpui_kit::component::IndexPath;
use gpui_kit::component::Theme as KitTheme;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::select::{SearchableVec, SelectEvent, SelectState};
use gpui_kit::{
    App, Bounds, Context, Entity, ExternalPaths, KeyBinding, KeyDownEvent, MouseButton,
    MouseDownEvent, ScrollEvent, SharedString, TitlebarOptions, Window, WindowBackgroundAppearance,
    WindowBounds, WindowDecorations, WindowOptions, actions, application, div, point, prelude::*,
    px, size,
};
#[cfg(test)]
use gpui_kit::{MouseMoveEvent, Pixels, Point, RenderImage, ScrollDelta, TouchPhase};
use yomu::library;
#[cfg(test)]
use yomu::{
    layout::{self, Arrive, FitMode, PageLayout, ReadingDirection},
    library::ThumbnailSize,
    motion,
};

pub use yomu::util::now_secs;

actions!(
    yomu,
    [
        ToggleFullscreen,
        ToggleSidebar,
        ImportFiles,
        ImportFolder,
        OpenSettings,
        Quit
    ]
);

mod app;
mod ui;

pub use app::{
    DRAG_THRESHOLD, EDGE_EPS, HUD_SECS, ImportEvent, LINE_STEP, NavDestination, ReaderScrollHandle,
    Side, WHEEL_LINE, Yomu,
};

#[cfg(test)]
use ui::overlays::Overlay;
#[cfg(test)]
use ui::reader::{Reader, WheelParams, viewport_of};
#[cfg(test)]
use yomu::library::directory_groups;

pub(crate) struct SettingsModal {
    yomu: Entity<Yomu>,
    focus_handle: gpui_kit::FocusHandle,
    scheme_select: Entity<SelectState<SearchableVec<SharedString>>>,
}

impl SettingsModal {
    pub(crate) fn new(
        yomu: Entity<Yomu>,
        schemes: Vec<SharedString>,
        active_scheme: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&yomu, |_, _, cx| cx.notify()).detach();
        let selected = schemes
            .iter()
            .position(|s| s.as_ref() == active_scheme)
            .map(|row| IndexPath::default().row(row));
        let scheme_select = cx.new(|cx| {
            SelectState::new(SearchableVec::new(schemes), selected, window, cx).searchable(true)
        });
        cx.subscribe(
            &scheme_select,
            |this, _, event: &SelectEvent<SearchableVec<SharedString>>, cx| {
                if let SelectEvent::Confirm(Some(scheme)) = event {
                    this.yomu.update(cx, |yomu, cx| {
                        yomu.set_color_scheme(scheme.as_ref(), cx);
                    });
                }
            },
        )
        .detach();
        Self {
            yomu,
            focus_handle: cx.focus_handle(),
            scheme_select,
        }
    }
}

impl Render for SettingsModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let yomu_scroll = self.yomu.clone();
        let yomu_down = self.yomu.clone();
        let yomu_key = self.yomu.clone();
        let modal_focus = self.focus_handle.clone();
        let (_, dialog_h) = Yomu::settings_dialog_size(window.viewport_size());
        let modal_h = (dialog_h - px(2.)).max(px(278.));
        div()
            .id("settings-modal-root")
            .track_focus(&self.focus_handle)
            .w_full()
            .h(modal_h)
            .overflow_hidden()
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if let Some(token) = Yomu::key_token_from_event(event)
                    && !matches!(token.as_str(), "tab" | "S-tab" | "C-q")
                {
                    cx.stop_propagation();
                    let tab_before = yomu_key.read(cx).settings_tab;
                    yomu_key.update(cx, |this, cx| {
                        this.on_overlay_key(&token, window, cx);
                    });
                    if yomu_key.read(cx).settings_tab != tab_before {
                        window.focus(&modal_focus, cx);
                    }
                }
            })
            .on_scroll(move |event: &ScrollEvent, _, cx| {
                yomu_scroll.update(cx, |this, cx| {
                    this.handle_ui_scroll(event, false, cx);
                });
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                yomu_down.update(cx, |this, _| {
                    this.library_scroll_controller.cancel_inertia();
                });
            })
            .child(self.yomu.read(cx).render_settings_content_with_controls(
                &self.scheme_select,
                self.yomu.clone(),
                window,
                cx,
            ))
    }
}

impl Render for Yomu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(msg) = self.pending_startup_toast.take()
            && matches!(window.root::<gpui_kit::component::Root>(), Some(Some(_)))
        {
            window.push_notification(Notification::info(msg), cx);
        }
        if let Some(target_y) = self.reader_scroll_sync.take()
            && let Some(reader) = self.reader.as_mut()
        {
            reader.scroll_target.1 = target_y;
            reader.off.1 = target_y;
        }

        if !self.garbage.is_empty() {
            for image in self.garbage.drain(..) {
                let _ = window.drop_image(image);
            }
        }
        // Animations are driven by the time between frames, never by a frame count, and only
        // ask for another frame while something is actually moving.
        let now = Instant::now();
        let dt = self.frame_delta(now);
        let reader_animating = self.sync_reader(window, cx, dt);
        let (scroll_animating, collections_animating, view_swipe_animating) =
            if self.reader.is_none() {
                let s = if self.library_scroll_controller.is_animating()
                    || self.library_scroll_controller.is_awaiting_release()
                {
                    let scroll_handle = self.current_scroll_handle();
                    if self.library_scroll_controller.is_awaiting_release() {
                        self.library_scroll_controller.check_stillness_timeout(now);
                    }
                    self.library_scroll_controller.step(dt, &scroll_handle)
                } else {
                    false
                };
                let c = if self.collections_scroll_controller.is_animating()
                    || self.collections_scroll_controller.is_awaiting_release()
                {
                    let collections_handle = self.collections_scroll.base_handle().clone();
                    if self.collections_scroll_controller.is_awaiting_release() {
                        self.collections_scroll_controller
                            .check_stillness_timeout(now);
                    }
                    self.collections_scroll_controller
                        .step(dt, &collections_handle)
                } else {
                    false
                };
                let v = self.view_back_swipe.step_settle(dt);
                (s, c, v)
            } else {
                (false, false, false)
            };
        let animating =
            reader_animating || scroll_animating || collections_animating || view_swipe_animating;
        if animating {
            self.last_frame = Some(now);
            window.request_animation_frame();
        } else {
            self.last_frame = None;
            self.dt_smoothed = None;
        }
        // Textures that a finished slide just let go of are not drawn this frame, so free them
        // now rather than waiting for a frame that an idle window might never draw.
        if !self.garbage.is_empty() {
            for image in self.garbage.drain(..) {
                let _ = window.drop_image(image);
            }
        }
        self.sync_appearance(window, cx);

        let reading = self.reader.is_some();
        let content = match self.reader.as_ref() {
            Some(reader) => self.render_reader(reader, cx),
            None => self.render_two_pane_shell(window, cx),
        };

        let root_bg = self.colors.background;

        let shutdown_barrier = if self.is_quitting {
            Some(
                div()
                    .id("shutdown-barrier")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .cursor(gpui_kit::CursorStyle::Arrow)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .on_scroll(|_, _, cx| cx.stop_propagation()),
            )
        } else {
            None
        };

        div()
            .key_context(if reading { "Reader" } else { "Library" })
            .track_focus(&self.focus_handle)
            .size_full()
            .overflow_hidden()
            .bg(root_bg)
            .text_color(self.colors.foreground)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.on_key(event, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    if !this.is_quitting
                        && (this.search_active || this.is_search_focused(window, cx))
                    {
                        this.deactivate_search(window, cx);
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &ToggleFullscreen, window, _| {
                if !this.is_quitting && this.overlay.is_none() {
                    window.toggle_fullscreen();
                }
            }))
            .on_action(cx.listener(|this, _: &ImportFiles, _, cx| {
                if !this.is_quitting {
                    this.import_dialog(false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ImportFolder, _, cx| {
                if !this.is_quitting {
                    this.import_dialog(true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                if !this.is_quitting {
                    this.open_settings_window(window, cx);
                }
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if !this.is_quitting && this.overlay.is_none() {
                    this.import_paths(paths.paths().to_vec(), cx);
                }
            }))
            .child(content)
            .children(shutdown_barrier)
    }
}

pub use app::desktop::{
    app_icon, desktop_entry_content, install_desktop_integration, install_desktop_integration_to,
};

#[derive(Debug, Default, PartialEq, Eq)]
struct CliOptions {
    show_help: bool,
    show_version: bool,
    install_desktop: bool,
    uninstall_desktop: bool,
    force: bool,
    vim_override: bool,
    open_paths: Vec<PathBuf>,
}

fn parse_cli_args<I>(args: I) -> CliOptions
where
    I: IntoIterator<Item = String>,
{
    let mut opts = CliOptions::default();
    let mut literal_paths = false;
    for arg in args.into_iter().skip(1) {
        if !literal_paths {
            match arg.as_str() {
                "-h" | "--help" => {
                    opts.show_help = true;
                    continue;
                }
                "-V" | "--version" => {
                    opts.show_version = true;
                    continue;
                }
                "--install-desktop" | "--install-icons" => {
                    opts.install_desktop = true;
                    continue;
                }
                "--uninstall-desktop" => {
                    opts.uninstall_desktop = true;
                    continue;
                }
                "--force" => {
                    opts.force = true;
                    continue;
                }
                "--vim" | "--vim-mode" => {
                    opts.vim_override = true;
                    continue;
                }
                "--" => {
                    literal_paths = true;
                    continue;
                }
                _ => {}
            }
        }
        opts.open_paths.push(PathBuf::from(arg));
    }
    opts
}

fn print_cli_help() {
    println!(
        "yomu {version}\n\
         {desc}\n\n\
         USAGE:\n\
         \tyomu [OPTIONS] [PATHS...]\n\n\
         ARGS:\n\
         \t[PATHS...]            Comic archives (.cbz, .cbr, .zip, .rar) or folders to import\n\n\
         OPTIONS:\n\
         \t-h, --help            Print help information\n\
         \t-V, --version         Print version information\n\
         \t    --vim             Enable Vim navigation mode for this session\n\
         \t    --install-desktop Install XDG .desktop entry and icons to $XDG_DATA_HOME\n\
         \t    --uninstall-desktop\n\
         \t                      Remove XDG .desktop entry and icons from $XDG_DATA_HOME\n\
         \t    --force           Overwrite existing desktop integration files on install",
        version = env!("CARGO_PKG_VERSION"),
        desc = env!("CARGO_PKG_DESCRIPTION"),
    );
}

fn main() {
    let cli = parse_cli_args(std::env::args());

    if cli.show_help {
        print_cli_help();
        return;
    }

    if cli.show_version {
        println!("yomu {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    if cli.install_desktop {
        if let Err(err) = app::desktop::install_desktop_integration(cli.force) {
            eprintln!("yomu: desktop installation failed: {err:#}");
            std::process::exit(1);
        }
        return;
    }

    if cli.uninstall_desktop {
        if let Err(err) = app::desktop::uninstall_desktop_integration() {
            eprintln!("yomu: desktop uninstallation failed: {err:#}");
            std::process::exit(1);
        }
        return;
    }

    let vim_cli_override = cli.vim_override;
    let initial_paths: Vec<PathBuf> = cli
        .open_paths
        .into_iter()
        .filter(|path| path.exists())
        .collect();

    // Eagerly initialize the memory budget on application startup before window creation
    // and before entering the GPUI render loop.
    let _ = yomu::pagecache::system_memory_budget();

    application()
        // GPUI Kit icons are SVG asset paths. Without registering this source,
        // custom-rendered toolbar and context-menu icons resolve to empty images.
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(false);
            KitTheme::set_scrollbar_mode(gpui_kit::component::scroll::ScrollbarMode::Scrolling, cx);
            let mut bindings = vec![
                KeyBinding::new("ctrl-o", ImportFiles, Some("Library")),
                KeyBinding::new("ctrl-shift-o", ImportFolder, Some("Library")),
                KeyBinding::new("f11", ToggleFullscreen, None),
                KeyBinding::new("ctrl-b", ToggleSidebar, None),
                KeyBinding::new("ctrl-,", OpenSettings, None),
                KeyBinding::new("ctrl-q", Quit, None),
            ];
            if cfg!(target_os = "macos") {
                bindings.extend([
                    KeyBinding::new("cmd-o", ImportFiles, Some("Library")),
                    KeyBinding::new("cmd-shift-o", ImportFolder, Some("Library")),
                    KeyBinding::new("cmd-b", ToggleSidebar, None),
                    KeyBinding::new("cmd-,", OpenSettings, None),
                    KeyBinding::new("cmd-q", Quit, None),
                ]);
            }
            cx.bind_keys(bindings);

            let yomu_view: Rc<RefCell<Option<gpui_kit::WeakEntity<Yomu>>>> =
                Rc::new(RefCell::new(None));
            let yomu_for_sidebar = yomu_view.clone();
            cx.on_action(move |_: &ToggleSidebar, cx: &mut App| {
                if let Some(view) = yomu_for_sidebar
                    .borrow()
                    .as_ref()
                    .and_then(|weak| weak.upgrade())
                {
                    view.update(cx, |this, cx| {
                        if !this.is_quitting && this.overlay.is_none() {
                            this.toggle_sidebar(cx);
                        }
                    });
                }
            });
            let yomu_for_quit = yomu_view.clone();
            cx.on_action(move |_: &Quit, cx: &mut App| {
                if let Some(view) = yomu_for_quit
                    .borrow()
                    .as_ref()
                    .and_then(|weak| weak.upgrade())
                {
                    view.update(cx, |this, cx| this.request_quit(cx));
                } else {
                    cx.quit();
                }
            });
            let yomu_for_closed = yomu_view.clone();
            cx.on_window_closed(move |cx, _window_id| {
                if cx.windows().is_empty() {
                    *yomu_for_closed.borrow_mut() = None;
                    cx.quit();
                }
            })
            .detach();

            let bounds = Bounds::centered(None, size(px(1180.), px(780.)), cx);
            let yomu_view_setter = yomu_view.clone();
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_background: WindowBackgroundAppearance::Opaque,
                    titlebar: Some(TitlebarOptions {
                        title: Some("yomu".into()),
                        appears_transparent: cfg!(target_os = "macos"),
                        traffic_light_position: if cfg!(target_os = "macos") {
                            Some(point(px(16.), px(18.)))
                        } else {
                            None
                        },
                    }),
                    // Compositors match window rules (Niri, Hyprland, Sway…) on the app id.
                    app_id: Some("yomu".into()),
                    window_min_size: Some(size(px(480.), px(360.))),
                    window_decorations: Some(WindowDecorations::Server),
                    icon: app_icon(),
                    ..Default::default()
                },
                move |window, cx| {
                    let view = cx.new(|cx| Yomu::new(window, cx));
                    *yomu_view_setter.borrow_mut() = Some(view.downgrade());
                    let paths = initial_paths.clone();
                    view.update(cx, |this, cx| {
                        this.vim_cli_override = vim_cli_override;
                        if !paths.is_empty() {
                            this.import_paths(paths, cx);
                        }
                    });
                    let focus = view.read(cx).focus_handle.clone();
                    window.focus(&focus, cx);
                    window.on_window_should_close(cx, {
                        let view = view.clone();
                        move |_window, cx| {
                            let is_quitting = view.read(cx).is_quitting;
                            if !is_quitting {
                                view.update(cx, |this, cx| this.request_quit(cx));
                            }
                            false
                        }
                    });
                    cx.new(|cx| gpui_kit::component::Root::new(view, window, cx))
                },
            )
            .expect("failed to open the window");

            cx.activate(true);
        });
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    #[test]
    fn test_parse_cli_args_flags_and_paths() {
        let opts = parse_cli_args([
            "yomu".into(),
            "--vim".into(),
            "/tmp/a.cbz".into(),
            "--".into(),
            "--weird-name.cbz".into(),
        ]);
        assert!(opts.vim_override);
        assert!(!opts.show_help);
        assert!(!opts.show_version);
        assert_eq!(
            opts.open_paths,
            vec![
                PathBuf::from("/tmp/a.cbz"),
                PathBuf::from("--weird-name.cbz")
            ]
        );
    }

    #[test]
    fn test_parse_cli_args_desktop_commands() {
        let install = parse_cli_args(["yomu".into(), "--install-desktop".into(), "--force".into()]);
        assert!(install.install_desktop);
        assert!(install.force);

        let uninstall = parse_cli_args(["yomu".into(), "--uninstall-desktop".into()]);
        assert!(uninstall.uninstall_desktop);

        let version = parse_cli_args(["yomu".into(), "-V".into()]);
        assert!(version.show_version);

        let help = parse_cli_args(["yomu".into(), "-h".into()]);
        assert!(help.show_help);
    }
}

#[cfg(test)]
mod tests;

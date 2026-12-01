//! Application orchestration, state management, and view routing.

pub mod actions;
pub mod desktop;
pub mod import;
pub mod keybindings;
pub mod persistence;
pub mod reader_controller;
pub mod reader_state;
pub mod state;
pub mod theme_controller;
pub mod views;

pub use state::{
    DRAG_THRESHOLD, EDGE_EPS, HUD_SECS, ImportEvent, LINE_STEP, NavDestination, ReaderScrollHandle,
    Side, WHEEL_LINE, Yomu,
};

#[cfg(test)]
pub(crate) mod test_support {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use yomu::library::DataDirs;

    pub(crate) struct TestDir(pub PathBuf);

    impl std::ops::Deref for TestDir {
        type Target = std::path::Path;
        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }

    impl AsRef<std::path::Path> for TestDir {
        fn as_ref(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub(crate) fn test_dirs(tag: &str) -> (TestDir, DataDirs) {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("yomu-app-test-{tag}-{}-{}", std::process::id(), id));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let dirs = DataDirs::at(root.join("data")).unwrap();
        (TestDir(root), dirs)
    }
}

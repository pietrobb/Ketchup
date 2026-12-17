//! The iPhone side of `ketchup-viewer --benchmark` (V9o), as on Android: a
//! development install puts `benchmark.ketchup-view` in the app's
//! Library/Caches; the next start measures it on the window's Metal device,
//! writes `benchmark.txt` beside it with the peak memory added, and removes
//! the request so later starts are normal. scripts/macos/benchmark-viewer-ios.sh
//! drives it on the simulator. Caches is private, so the package neither shows
//! in the Files app nor is opened as a brought document. Only a build with the
//! `benchmark` feature (build-viewer-ios.sh --benchmark) takes the request: the
//! Viewer customers install ignores the file.

use std::path::{Path, PathBuf};

/// The package a development install asked to be measured, if any; never in
/// a build without the `benchmark` feature.
pub fn request(caches: &Path) -> Option<PathBuf> {
    Some(caches.join("benchmark.ketchup-view"))
        .filter(|path| cfg!(feature = "benchmark") && path.is_file())
}

/// Where the report of `request` is written.
pub fn report_path(request: &Path) -> PathBuf {
    request.with_file_name("benchmark.txt")
}

/// The Viewer report with the peak memory line Android and Windows add.
pub fn report_with_peak(report: &str, peak: Option<u64>) -> String {
    let peak = peak.map_or_else(
        || "peak memory: unknown".to_owned(),
        |bytes| format!("peak memory: {} MB", bytes / (1024 * 1024)),
    );
    format!("{report}{peak}\n")
}

/// Peak resident set of the Viewer in bytes (`ru_maxrss`, which Darwin
/// counts in bytes), as Android's `VmHWM`.
#[cfg(target_os = "ios")]
#[allow(unsafe_code)] // getrusage writes only into the rusage it is given.
pub fn peak_memory_bytes() -> std::io::Result<u64> {
    // SAFETY: an all-zero rusage is valid, and RUSAGE_SELF with a pointer to
    // it is all getrusage needs.
    let (status, usage) = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        (libc::getrusage(libc::RUSAGE_SELF, &mut usage), usage)
    };
    if status != 0 {
        return Err(std::io::Error::last_os_error());
    }
    u64::try_from(usage.ru_maxrss).map_err(std::io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "benchmark")]
    #[test]
    fn only_a_package_put_in_caches_is_a_request() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(request(dir.path()), None);
        std::fs::write(dir.path().join("model.ketchup-view"), b"x").unwrap();
        assert_eq!(request(dir.path()), None, "another package is not measured");
        let put = dir.path().join("benchmark.ketchup-view");
        std::fs::write(&put, b"x").unwrap();
        assert_eq!(request(dir.path()), Some(put));
    }

    #[cfg(not(feature = "benchmark"))]
    #[test]
    fn a_build_without_the_benchmark_feature_measures_no_package() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("benchmark.ketchup-view"), b"x").unwrap();
        assert_eq!(request(dir.path()), None);
    }

    #[test]
    fn the_report_is_written_beside_the_request() {
        let put = Path::new("Caches").join("benchmark.ketchup-view");
        assert_eq!(report_path(&put), Path::new("Caches").join("benchmark.txt"));
    }

    #[test]
    fn the_report_ends_with_the_peak_memory_like_on_android() {
        let report = report_with_peak("open: 2.0 ms\n", Some(200 * 1024 * 1024));
        assert_eq!(report, "open: 2.0 ms\npeak memory: 200 MB\n");
        assert!(report_with_peak("", None).contains("unknown"));
    }
}

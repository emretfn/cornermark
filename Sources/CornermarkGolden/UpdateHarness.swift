import Foundation
@testable import CornermarkShell

/// The Swift updater, run against a fake release (Rust port M3, `rust/scripts/check-swift-update.sh`): proves that the last
/// Swift release installs the first Rust release. It runs the shipped `UpdateInstaller` unchanged: the feed (from
/// `CORNERMARK_UPDATE_FEED`, a debug build only), the "newer and has a DMG" rule of `UpdateController`, `stage` (download,
/// `hdiutil`, `ditto`, the designated-requirement and version checks) and the same `swap`. Only the relaunch is left out, so
/// the new app is not opened. The running requirement is this process's own, so the script signs this binary with the
/// release identifier and the test certificate.
public enum UpdateHarness {
    /// Updates the app at `bundle` from the feed. Prints the outcome; returns the exit status.
    public static func run(bundle: URL) -> Int32 {
        let done = DispatchSemaphore(value: 0)
        var status: Int32 = 1
        Task {
            do {
                let installer = UpdateInstaller(bundleURL: bundle)
                guard let current = installer.currentVersion else { throw UpdateError.versionMismatch }
                guard let release = try await installer.latestRelease(), release.version > current, release.dmgURL != nil else {
                    print("no newer release with a DMG for \(current)")
                    status = 3
                    done.signal()
                    return
                }
                let staged = try await installer.stage(release)
                try UpdateInstaller.swap(staged.app, with: bundle)
                installer.discard(staged)
                print("installed \(release.version) over \(current)")
                status = 0
            } catch {
                print("failed: \(error)")
                if let error = error as? UpdateError { print(error.message) }
                status = 2
            }
            done.signal()
        }
        done.wait()
        return status
    }
}

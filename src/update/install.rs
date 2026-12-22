//! Which kind of copy this is, and whether it can be replaced by a newer one.
//!
//! Only a copy that came in a form Tangle knows how to swap is updated by
//! Tangle. Everything else is left to whoever put it there.

use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// How this copy got here, with the thing an update would replace.
#[derive(Clone, PartialEq, Debug)]
pub enum Install {
    /// The AppImage file.
    AppImage(PathBuf),
    /// The `.app` bundle.
    Mac(PathBuf),
    /// The folder the Windows installer filled.
    Windows(PathBuf),
    /// Built, unpacked or packaged some other way: updated by hand.
    ByHand,
}

/// Why a copy of a known kind still cannot be replaced, which the person using
/// it can do something about.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stuck {
    ReadOnly,
    /// A Mac app that has not been moved off its disk image or out of Downloads.
    NotInApplications,
}

/// What tells the kinds apart, apart from the files around the program, so that
/// every kind can be tried on any system.
pub struct Surroundings {
    pub exe: PathBuf,
    pub appimage: Option<PathBuf>,
    pub appdir: Option<PathBuf>,
}

impl Surroundings {
    /// Those of the running program.
    pub fn now() -> Self {
        // An empty variable is no path, and every path would count as inside it.
        let var = |name| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
        Surroundings {
            // Unknown leaves nothing to recognise, so it comes out as `ByHand`.
            exe: std::env::current_exe().unwrap_or_default(),
            appimage: var("APPIMAGE"),
            appdir: var("APPDIR"),
        }
    }
}

/// Which kind of copy is running in these surroundings.
pub fn which(s: &Surroundings) -> Install {
    // A program started from inside some other AppImage inherits its
    // variables, so they only count for a program that is inside `APPDIR`.
    if let (Some(appimage), Some(appdir)) = (&s.appimage, &s.appdir)
        && is_inside(&s.exe, appdir)
    {
        return Install::AppImage(appimage.clone());
    }
    if let Some(app) = bundle(&s.exe) {
        return Install::Mac(app.to_path_buf());
    }
    match s.exe.parent() {
        Some(folder) if has_uninstaller(folder) => Install::Windows(folder.to_path_buf()),
        _ => Install::ByHand,
    }
}

impl Install {
    /// The one name of this copy, whichever link it was started through. Empty
    /// for one that is updated by hand.
    pub fn program(&self) -> PathBuf {
        match self {
            Install::AppImage(path) | Install::Mac(path) | Install::Windows(path) => real(path),
            Install::ByHand => PathBuf::new(),
        }
    }
}

/// Where a path leads, or the path itself when nothing is there.
pub fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// What keeps this copy from being replaced, if anything does. A copy updated
/// by hand is never replaced, so nothing is in the way of it.
pub fn stuck(install: &Install) -> Option<Stuck> {
    // An AppImage and a bundle are swapped by renaming, which takes writing to
    // the folder that holds them. The installer writes into the program's own.
    let folder = match install {
        // That of the file itself: started through a link, the link stays.
        Install::AppImage(file) => &real(file).parent()?.to_path_buf(),
        Install::Mac(app) => {
            let app = real(app);
            return mac_stuck(&app, can_write(app.parent()?));
        }
        Install::Windows(folder) => folder,
        Install::ByHand => return None,
    };
    (!can_write(folder)).then_some(Stuck::ReadOnly)
}

/// `stuck` for a Mac app, given whether the folder that holds it can be written.
fn mac_stuck(app: &Path, writable: bool) -> Option<Stuck> {
    // macOS runs a download that has not been moved from a place of its own,
    // where replacing it would not replace what was downloaded.
    let translocated = app.to_string_lossy().contains("/AppTranslocation/");
    // A disk image can't be written, unlike an external drive, which is as good
    // a place for the app as any.
    let disk_image = app.starts_with("/Volumes/") && !writable;
    if translocated || disk_image {
        // Read-only too, maybe, but moving the app is what helps, so that is
        // what gets said.
        Some(Stuck::NotInApplications)
    } else {
        (!writable).then_some(Stuck::ReadOnly)
    }
}

/// Symlinks are followed where the paths exist, so that two names for one
/// folder agree.
fn is_inside(exe: &Path, folder: &Path) -> bool {
    match (exe.canonicalize(), folder.canonicalize()) {
        (Ok(exe), Ok(folder)) => exe.starts_with(folder),
        _ => exe.starts_with(folder),
    }
}

/// The `X.app` of `X.app/Contents/MacOS/<exe>`.
fn bundle(exe: &Path) -> Option<&Path> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    let shaped = macos.file_name() == Some(OsStr::new("MacOS"))
        && contents.file_name() == Some(OsStr::new("Contents"))
        && app.extension() == Some(OsStr::new("app"));
    shaped.then_some(app)
}

/// The Windows installer leaves its uninstaller beside the program, numbered:
/// `unins000.exe`, `unins001.exe`.
fn has_uninstaller(folder: &Path) -> bool {
    let Ok(entries) = fs::read_dir(folder) else { return false };
    entries.flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let number = name.strip_prefix("unins").and_then(|rest| rest.strip_suffix(".exe"));
        number.is_some_and(|number| number.len() == 3 && number.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// Found out by writing, since permission bits don't tell the truth on every
/// system.
fn can_write(folder: &Path) -> bool {
    let probe = folder.join(".tangle-write-test");
    match fs::File::create_new(&probe) {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(&probe);
            true
        }
        // Left over from a copy that was stopped between the two steps.
        Err(e) if e.kind() == ErrorKind::AlreadyExists => fs::remove_file(&probe).is_ok(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// An empty folder of this test's own, gone again when the test is done.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let path = std::env::temp_dir().join(format!("tangle-install-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Folder(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn inside_an_appimage(exe: PathBuf, appdir: PathBuf) -> Surroundings {
        Surroundings { exe, appimage: Some("/home/me/Tangle.AppImage".into()), appdir: Some(appdir) }
    }

    fn on_its_own(exe: PathBuf) -> Surroundings {
        Surroundings { exe, appimage: None, appdir: None }
    }

    #[test]
    fn an_appimage_runs_from_inside_its_folder() {
        let folder = Folder::new("appimage");
        let appdir = folder.0.join("mount");
        fs::create_dir_all(appdir.join("usr/bin")).unwrap();
        let exe = appdir.join("usr/bin/tangle-browser");
        fs::write(&exe, "").unwrap();
        let appimage = Install::AppImage("/home/me/Tangle.AppImage".into());

        assert_eq!(which(&inside_an_appimage(exe.clone(), appdir.clone())), appimage);
        assert_eq!(which(&inside_an_appimage(exe.clone(), appdir.join(""))), appimage);
        #[cfg(unix)]
        {
            let link = folder.0.join("link");
            std::os::unix::fs::symlink(&appdir, &link).unwrap();
            assert_eq!(which(&inside_an_appimage(exe, link)), appimage);
        }
        // Nothing on disk to resolve: the paths are compared as they are.
        let gone = inside_an_appimage("/tmp/.mount_x/usr/bin/t".into(), "/tmp/.mount_x/".into());
        assert_eq!(which(&gone), appimage);
    }

    #[test]
    fn another_appimages_variables_do_not_count() {
        let s = inside_an_appimage("/usr/bin/tangle-browser".into(), "/tmp/.mount_other".into());
        assert_eq!(which(&s), Install::ByHand);
        // A folder whose name only starts the same is not the same folder.
        let s = inside_an_appimage("/tmp/.mount_other2/tangle-browser".into(), "/tmp/.mount_other".into());
        assert_eq!(which(&s), Install::ByHand);
        // One variable without the other says nothing.
        let exe = PathBuf::from("/tmp/.mount_other/tangle-browser");
        let s = Surroundings { appdir: None, ..inside_an_appimage(exe.clone(), "/tmp/.mount_other".into()) };
        assert_eq!(which(&s), Install::ByHand);
        let s = Surroundings { appimage: None, ..inside_an_appimage(exe, "/tmp/.mount_other".into()) };
        assert_eq!(which(&s), Install::ByHand);
    }

    #[test]
    fn a_mac_app() {
        let s = on_its_own("/Applications/Tangle Browser.app/Contents/MacOS/Tangle Browser".into());
        assert_eq!(which(&s), Install::Mac("/Applications/Tangle Browser.app".into()));
    }

    #[test]
    fn a_windows_install_has_an_uninstaller() {
        for (i, name) in ["unins000.exe", "Unins001.EXE"].into_iter().enumerate() {
            let folder = Folder::new(&format!("windows-{i}"));
            let exe = folder.0.join("tangle-browser.exe");
            fs::write(&exe, "").unwrap();
            // Other programs start like it too, UninsHs among them.
            for other in ["unins000.dat", "UninsHs.exe", "unins.exe", "unins00.exe", "unins0000.exe", "uninstall.exe"] {
                fs::write(folder.0.join(other), "").unwrap();
            }
            assert_eq!(which(&on_its_own(exe.clone())), Install::ByHand);
            fs::write(folder.0.join(name), "").unwrap();
            assert_eq!(which(&on_its_own(exe)), Install::Windows(folder.0.clone()));
        }
    }

    /// The bits that close a folder are Unix ones.
    #[cfg(unix)]
    #[test]
    fn a_folder_that_cannot_be_written_is_stuck() {
        use std::os::unix::fs::PermissionsExt;

        let folder = Folder::new("read-only");
        let installs = [
            Install::AppImage(folder.0.join("Tangle.AppImage")),
            Install::Mac(folder.0.join("Tangle Browser.app")),
            Install::Windows(folder.0.clone()),
        ];
        let probe = folder.0.join(".tangle-write-test");
        for install in &installs {
            assert_eq!(stuck(install), None, "{install:?}");
            assert!(!probe.exists(), "{install:?}");
        }
        // One left behind by a copy that was killed halfway does not count against it.
        fs::write(&probe, "").unwrap();
        assert_eq!(stuck(&installs[2]), None);
        assert!(!probe.exists());

        let mode = |mode| fs::set_permissions(&folder.0, fs::Permissions::from_mode(mode)).unwrap();
        mode(0o555);
        if fs::write(folder.0.join("as-root"), "").is_ok() {
            mode(0o755);
            eprintln!("skipped: running as root, which writes to a folder whatever its permissions");
            return;
        }
        let stuck: Vec<_> = installs.iter().map(stuck).collect();
        mode(0o755);
        assert_eq!(stuck, [Some(Stuck::ReadOnly); 3]);
    }

    #[test]
    fn a_mac_app_run_from_the_disk_image_is_stuck() {
        for app in [
            "/Volumes/A disk nobody has/Tangle Browser.app",
            "/private/var/folders/x/T/AppTranslocation/1234/d/Tangle Browser.app",
        ] {
            assert_eq!(stuck(&Install::Mac(app.into())), Some(Stuck::NotInApplications), "{app}");
        }
    }

    /// No test can put a folder under `/Volumes`, so whether it can be written
    /// is handed in.
    #[test]
    fn a_mac_app_on_an_external_drive_is_not_stuck() {
        let external = Path::new("/Volumes/Work/Tangle Browser.app");
        assert_eq!(mac_stuck(external, true), None);
        assert_eq!(mac_stuck(external, false), Some(Stuck::NotInApplications));
        let translocated = Path::new("/private/var/folders/x/T/AppTranslocation/1234/d/Tangle Browser.app");
        for writable in [true, false] {
            assert_eq!(mac_stuck(translocated, writable), Some(Stuck::NotInApplications));
        }
        let applications = Path::new("/Applications/Tangle Browser.app");
        assert_eq!(mac_stuck(applications, true), None);
        assert_eq!(mac_stuck(applications, false), Some(Stuck::ReadOnly));
    }

    /// A link in a folder of one's own to a program that only an administrator
    /// can replace, and the other way round. The program is what is replaced.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_link_does_not_hide_where_the_file_is() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let folder = Folder::new("link");
        let (open, closed) = (folder.0.join("open"), folder.0.join("closed"));
        for (place, other) in [(&open, &closed), (&closed, &open)] {
            fs::create_dir_all(place).unwrap();
            fs::create_dir_all(other).unwrap();
            fs::write(place.join("Tangle.AppImage"), "").unwrap();
            symlink(place.join("Tangle.AppImage"), other.join("link")).unwrap();
        }
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o555)).unwrap();
        let from_open = stuck(&Install::AppImage(open.join("link")));
        let from_closed = stuck(&Install::AppImage(closed.join("link")));
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!((from_open, from_closed), (Some(Stuck::ReadOnly), None));
    }
}

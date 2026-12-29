//! The bundled Claude Code (subscription) provider.
//!
//! Two files ship inside the binary: an extension and the bridge it starts
//! with `node`. The bridge uses an installed Pi, its `pi-claude-code` package
//! and the official `claude` CLI, so rpi keeps no credentials and no protocol
//! of its own. When the `claude_code_provider` setting is on, rpi writes its
//! own copy to a folder under the global dir and loads it through the normal
//! extension path, with the normal policy. The user's `extensions/` files are
//! never touched.

use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// The provider id the extension registers.
pub const PROVIDER_ID: &str = "claude-code";

const EXTENSION_NAME: &str = "claude-code.ts";
const BRIDGE_NAME: &str = "bridge.mjs";
const EXTENSION_SOURCE: &str = include_str!("claude_code/claude-code.ts");
const BRIDGE_SOURCE: &str = include_str!("claude_code/bridge.mjs");

/// Where the bridge looks inside the Pi folder (same paths as `bridge.mjs`).
const PI_PACKAGE: &str = "git/github.com/earendil-works/pi-claude-code/src/stream.ts";
const PI_MODEL_CACHE: &str = "models-store.json";
const PI_VERSION_FILE: &str = "install/current-version";

/// Short content hash: a new rpi with new files gets a new folder.
fn bundle_id() -> String {
    let mut hash = Sha256::new();
    hash.update(EXTENSION_SOURCE.as_bytes());
    hash.update([0]);
    hash.update(BRIDGE_SOURCE.as_bytes());
    crate::package_manager::hex_encode(&hash.finalize())[..16].to_string()
}

/// The folder of this build's copy.
pub fn bundle_dir(global_dir: &Path) -> PathBuf {
    global_dir
        .join("bundled")
        .join(PROVIDER_ID)
        .join(bundle_id())
}

/// Write the bundled files (atomically, private) and return the extension
/// path. Files that already hold the right bytes are left alone.
pub fn materialize(global_dir: &Path) -> std::io::Result<PathBuf> {
    let dir = bundle_dir(global_dir);
    create_private_dir(&dir)?;
    write_private(&dir.join(BRIDGE_NAME), BRIDGE_SOURCE)?;
    let extension = dir.join(EXTENSION_NAME);
    write_private(&extension, EXTENSION_SOURCE)?;
    Ok(extension)
}

fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(dir)
    }
}

fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    if std::fs::read(path).is_ok_and(|bytes| bytes == text.as_bytes()) {
        return Ok(());
    }
    let dir = path
        .parent()
        .ok_or_else(|| std::io::Error::other("no folder"))?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(text.as_bytes())?;
    temp.as_file().sync_all()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temp.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    temp.persist(path).map_err(|err| err.error)?;
    Ok(())
}

/// Whether this source registers the `claude-code` provider.
fn registers_provider(source: &str) -> bool {
    source.contains("registerProvider")
        && ["\"", "'", "`"]
            .iter()
            .any(|quote| source.contains(&format!("{quote}{PROVIDER_ID}{quote}")))
}

/// Whether one of the user's own extensions already registers the provider.
/// The user's copy wins: the bundled one is not loaded beside it.
pub fn user_extension_provides(paths: &[PathBuf]) -> bool {
    paths.iter().any(|path| {
        let file = if path.is_dir() {
            ["index.ts", "index.js", "index.mjs"]
                .iter()
                .map(|name| path.join(name))
                .find(|candidate| candidate.is_file())
        } else {
            Some(path.clone())
        };
        file.and_then(|file| std::fs::read_to_string(file).ok())
            .is_some_and(|source| registers_provider(&source))
    })
}

/// The list without any bundled copy (of this or an older build).
pub fn without_bundle(paths: Vec<PathBuf>, global_dir: &Path) -> Vec<PathBuf> {
    let root = global_dir.join("bundled").join(PROVIDER_ID);
    paths
        .into_iter()
        .filter(|path| !path.starts_with(&root))
        .collect()
}

/// The extension paths to load: the user's list, plus the bundled provider
/// when it is on and the user has none of their own. A failure to write the
/// copy returns the warning to show; nothing else changes.
pub fn with_bundle(
    mut paths: Vec<PathBuf>,
    enabled: bool,
    global_dir: &Path,
) -> (Vec<PathBuf>, Option<String>) {
    if !enabled || user_extension_provides(&paths) {
        return (paths, None);
    }
    match materialize(global_dir) {
        Ok(extension) => {
            if !paths.contains(&extension) {
                paths.push(extension);
            }
            (paths, None)
        }
        Err(err) => (
            paths,
            Some(format!(
                "The Claude Code provider could not be prepared: {err}"
            )),
        ),
    }
}

/// The list for a run: `with_bundle`, except that `--no-extensions` loads no
/// bundle and a native-rust extension (which cannot share a session with a JS
/// one) makes it skip the bundle with a warning, not fail startup.
pub fn with_bundle_for_run(
    paths: Vec<PathBuf>,
    enabled: bool,
    no_extensions: bool,
    global_dir: &Path,
) -> (Vec<PathBuf>, Option<String>) {
    if !enabled || no_extensions || user_extension_provides(&paths) {
        return (paths, None);
    }
    let native = paths.iter().any(|path| {
        matches!(
            crate::extensions::resolve_extension_load_spec(path),
            Ok(crate::extensions::ExtensionLoadSpec::NativeRust(_))
        )
    });
    if native {
        return (
            paths,
            Some(String::from(
                "The Claude Code provider is skipped: a native extension is loaded, and native and JS extensions cannot share a session.",
            )),
        );
    }
    with_bundle(paths, true, global_dir)
}

/// One thing the bridge needs and cannot find.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Missing {
    Node,
    PiFolder(PathBuf),
    ModelCache(PathBuf),
    PiInstall(PathBuf),
    Package(PathBuf),
}

impl Missing {
    /// What is missing and how to fix it (the bridge's own wording).
    pub fn text(&self) -> String {
        match self {
            Self::Node => String::from("`node` is not on PATH. Install Node.js."),
            Self::PiFolder(path) => format!(
                "Pi agent folder not found at {}. Install Pi and the pi-claude-code package, or set PI_CLAUDE_PI_DIR.",
                path.display()
            ),
            Self::ModelCache(path) => format!(
                "Pi model cache not found at {}. Run Pi once and refresh Claude Code discovery.",
                path.display()
            ),
            Self::PiInstall(path) => format!(
                "Pi install version file not found at {}. Install Pi.",
                path.display()
            ),
            Self::Package(path) => format!(
                "pi-claude-code package not found at {}. Install it in Pi: pi install git:github.com/earendil-works/pi-claude-code.",
                path.display()
            ),
        }
    }
}

/// What a cheap look at this machine found. No network, no credentials,
/// no model run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detection {
    /// The `claude` CLI is on PATH.
    pub claude: bool,
    /// Parts the bridge needs that are not there.
    pub missing: Vec<Missing>,
}

impl Detection {
    /// Worth offering: `claude` is installed.
    pub fn found(&self) -> bool {
        self.claude
    }

    /// Everything is there.
    pub fn ready(&self) -> bool {
        self.claude && self.missing.is_empty()
    }

    /// The text that names every missing part, or `None` when ready.
    pub fn problem(&self) -> Option<String> {
        let mut parts = Vec::new();
        if !self.claude {
            parts.push(String::from(
                "`claude` is not on PATH. Install Claude Code and log in.",
            ));
        }
        parts.extend(self.missing.iter().map(Missing::text));
        (!parts.is_empty()).then(|| parts.join(" "))
    }
}

fn on_path(name: &str, path_var: Option<&OsStr>) -> bool {
    let Some(path_var) = path_var else {
        return false;
    };
    std::env::split_paths(path_var).any(|dir| {
        let file = dir.join(name);
        let Ok(meta) = std::fs::metadata(&file) else {
            return false;
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            meta.is_file() && meta.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        {
            meta.is_file()
        }
    })
}

/// The Pi folder the bridge reads: `PI_CLAUDE_PI_DIR`, else `.pi/agent`
/// under the home folder.
pub fn pi_dir(override_dir: Option<&OsStr>, home: Option<&Path>) -> PathBuf {
    override_dir.map_or_else(
        || home.unwrap_or_else(|| Path::new(".")).join(".pi/agent"),
        PathBuf::from,
    )
}

/// Look for `claude`, `node` and the Pi parts, given the environment.
pub fn detect(path_var: Option<&OsStr>, pi_dir: &Path) -> Detection {
    let mut missing = Vec::new();
    if !on_path("node", path_var) {
        missing.push(Missing::Node);
    }
    if !pi_dir.is_dir() {
        missing.push(Missing::PiFolder(pi_dir.to_path_buf()));
    } else {
        let cache = pi_dir.join(PI_MODEL_CACHE);
        if !cache.is_file() {
            missing.push(Missing::ModelCache(cache));
        }
        let version = pi_dir.join(PI_VERSION_FILE);
        if !version.is_file() {
            missing.push(Missing::PiInstall(version));
        }
        let package = pi_dir.join(PI_PACKAGE);
        if !package.is_file() {
            missing.push(Missing::Package(package));
        }
    }
    Detection {
        claude: on_path("claude", path_var),
        missing,
    }
}

/// `detect` on the real environment.
pub fn detect_from_env() -> Detection {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let dir = pi_dir(
        std::env::var_os("PI_CLAUDE_PI_DIR").as_deref(),
        home.as_deref(),
    );
    detect(std::env::var_os("PATH").as_deref(), &dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    const USER_EXTENSION: &str = r#"const provider = "claude-code";
export default async function (pi) { pi.registerProvider(provider, {}); }"#;

    #[test]
    fn only_a_source_that_registers_the_provider_counts_as_the_users_own() {
        assert!(registers_provider(USER_EXTENSION));
        assert!(registers_provider("pi.registerProvider('claude-code', {})"));
        assert!(!registers_provider("// mentions \"claude-code\" only"));
        assert!(!registers_provider("pi.registerProvider(\"other\", {})"));
    }

    #[test]
    fn a_user_file_or_folder_with_the_provider_is_found_and_others_are_not() {
        let temp = tempfile::tempdir().expect("tempdir");
        let file = temp.path().join("mine.ts");
        std::fs::write(&file, USER_EXTENSION).expect("file");
        let folder = temp.path().join("pack");
        std::fs::create_dir(&folder).expect("dir");
        std::fs::write(folder.join("index.ts"), USER_EXTENSION).expect("index");
        let other = temp.path().join("other.ts");
        std::fs::write(&other, "pi.registerProvider(\"x\", {})").expect("other");
        assert!(user_extension_provides(&[other.clone(), file]));
        assert!(user_extension_provides(&[folder]));
        assert!(!user_extension_provides(&[
            other,
            temp.path().join("missing.ts")
        ]));
    }

    #[test]
    fn the_copy_has_both_files_side_by_side_and_the_extension_finds_its_bridge() {
        let temp = tempfile::tempdir().expect("tempdir");
        let extension = materialize(temp.path()).expect("write copy");
        let dir = extension.parent().expect("folder");
        assert_eq!(
            std::fs::read_to_string(&extension).unwrap(),
            EXTENSION_SOURCE
        );
        assert_eq!(
            std::fs::read_to_string(dir.join(BRIDGE_NAME)).unwrap(),
            BRIDGE_SOURCE
        );
        assert!(dir.starts_with(temp.path().join("bundled")));
        assert!(EXTENSION_SOURCE.contains("import.meta.url"));
        assert!(!EXTENSION_SOURCE.contains("vendor/rpi-claude"));
        assert!(
            registers_provider(EXTENSION_SOURCE),
            "the copy is the provider"
        );
        assert!(
            !temp.path().join("extensions").exists(),
            "the user's extensions folder is never touched"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_copy_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().expect("tempdir");
        let extension = materialize(temp.path()).expect("write copy");
        let dir = extension.parent().expect("folder");
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(dir), 0o700);
        assert_eq!(mode(&extension), 0o600);
        assert_eq!(mode(&dir.join(BRIDGE_NAME)), 0o600);
    }

    #[test]
    fn writing_again_keeps_the_files_and_repairs_a_changed_one() {
        let temp = tempfile::tempdir().expect("tempdir");
        let extension = materialize(temp.path()).expect("first");
        std::fs::write(&extension, "tampered").expect("tamper");
        assert_eq!(materialize(temp.path()).expect("second"), extension);
        assert_eq!(
            std::fs::read_to_string(&extension).unwrap(),
            EXTENSION_SOURCE
        );
    }

    #[test]
    fn the_bundle_joins_the_list_only_when_on_and_the_user_has_no_provider() {
        let temp = tempfile::tempdir().expect("tempdir");
        let global = temp.path().join("global");
        let mine = temp.path().join("claude-code.ts");
        std::fs::write(&mine, USER_EXTENSION).expect("mine");
        let plain = temp.path().join("plain.ts");
        std::fs::write(&plain, "export default function () {}").expect("plain");

        let (paths, warning) = with_bundle(vec![plain.clone()], false, &global);
        assert_eq!(
            (paths, warning, global.exists()),
            (vec![plain.clone()], None, false)
        );

        let (paths, warning) = with_bundle(vec![mine.clone()], true, &global);
        assert_eq!((paths, warning, global.exists()), (vec![mine], None, false));

        let (paths, warning) = with_bundle(vec![plain.clone()], true, &global);
        assert!(warning.is_none());
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[0], plain);
        assert!(paths[1].starts_with(&global) && paths[1].is_file());
        let (again, _) = with_bundle(paths.clone(), true, &global);
        assert_eq!(again, paths, "nothing is listed twice");
    }

    #[test]
    fn the_bundled_copy_can_be_taken_out_of_a_list_and_nothing_is_deleted() {
        let temp = tempfile::tempdir().expect("tempdir");
        let global = temp.path().join("global");
        let mine = temp.path().join("mine.ts");
        let (with, _) = with_bundle(vec![mine.clone()], true, &global);
        assert_eq!(with.len(), 2);
        let bundled = with[1].clone();
        assert_eq!(without_bundle(with, &global), vec![mine]);
        assert!(bundled.is_file(), "turning it off deletes nothing");
    }

    #[test]
    fn a_run_adds_the_bundle_so_the_selection_retry_sees_an_extension() {
        let temp = tempfile::tempdir().expect("tempdir");
        let global = temp.path().join("global");
        let (paths, warning) = with_bundle_for_run(Vec::new(), true, false, &global);
        assert!(warning.is_none());
        assert_eq!(paths.len(), 1, "an empty user list now has one extension");
        assert!(paths[0].is_file());
        // what main.rs feeds `should_retry_selection_after_extensions`
        let mut loader = crate::resources::ResourceLoader::empty(false);
        assert!(loader.extensions().is_empty());
        for path in &paths {
            loader.add_extension(path.clone());
        }
        loader.add_extension(paths[0].clone());
        assert_eq!(loader.extensions(), paths.as_slice(), "added once");
    }

    #[test]
    fn no_extensions_loads_no_bundle_and_writes_nothing() {
        let temp = tempfile::tempdir().expect("tempdir");
        let global = temp.path().join("global");
        let (paths, warning) = with_bundle_for_run(Vec::new(), true, true, &global);
        assert!(paths.is_empty() && warning.is_none());
        assert!(!global.exists());
    }

    #[test]
    fn a_native_extension_skips_the_bundle_with_a_warning() {
        let temp = tempfile::tempdir().expect("tempdir");
        let global = temp.path().join("global");
        let native = temp.path().join("sample.native.json");
        std::fs::write(&native, "{}").expect("native");
        let (paths, warning) = with_bundle_for_run(vec![native.clone()], true, false, &global);
        assert_eq!(paths, vec![native]);
        assert!(warning.expect("warning").contains("native"));
        assert!(!global.exists());
    }

    #[test]
    fn the_users_own_extension_and_the_off_setting_add_no_bundle() {
        let temp = tempfile::tempdir().expect("tempdir");
        let global = temp.path().join("global");
        let mine = temp.path().join("claude-code.ts");
        std::fs::write(&mine, USER_EXTENSION).expect("mine");
        let (paths, warning) = with_bundle_for_run(vec![mine.clone()], true, false, &global);
        assert_eq!((paths, warning), (vec![mine.clone()], None));
        let (paths, warning) = with_bundle_for_run(vec![mine.clone()], false, false, &global);
        assert_eq!((paths, warning), (vec![mine], None));
        assert!(!global.exists());
    }

    #[test]
    fn a_failed_write_warns_and_changes_no_path() {
        let temp = tempfile::tempdir().expect("tempdir");
        let blocker = temp.path().join("blocker");
        std::fs::write(&blocker, "x").expect("file");
        let (paths, warning) = with_bundle(Vec::new(), true, &blocker);
        assert!(paths.is_empty());
        assert!(warning.expect("warning").contains("could not be prepared"));
    }

    fn fake_machine(
        root: &Path,
        claude: bool,
        node: bool,
        pi: &[&str],
    ) -> (std::ffi::OsString, PathBuf) {
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).expect("bin");
        let make = |name: &str| {
            let file = bin.join(name);
            std::fs::write(&file, "#!/bin/sh\n").expect("tool");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))
                    .expect("mode");
            }
        };
        if claude {
            make("claude");
        }
        if node {
            make("node");
        }
        let pi_dir = root.join("pi");
        std::fs::create_dir_all(&pi_dir).expect("pi dir");
        for part in pi {
            let file = pi_dir.join(part);
            std::fs::create_dir_all(file.parent().unwrap()).expect("part dir");
            std::fs::write(file, "x").expect("part");
        }
        (bin.into_os_string(), pi_dir)
    }

    const ALL_PI: [&str; 3] = [PI_MODEL_CACHE, PI_VERSION_FILE, PI_PACKAGE];

    #[test]
    fn a_complete_machine_is_ready() {
        let temp = tempfile::tempdir().expect("tempdir");
        let (path, pi) = fake_machine(temp.path(), true, true, &ALL_PI);
        let found = detect(Some(&path), &pi);
        assert!(found.found() && found.ready());
        assert_eq!(found.problem(), None);
    }

    #[test]
    fn no_claude_means_not_found() {
        let temp = tempfile::tempdir().expect("tempdir");
        let (path, pi) = fake_machine(temp.path(), false, true, &ALL_PI);
        let found = detect(Some(&path), &pi);
        assert!(!found.found() && !found.ready());
        assert!(found.problem().unwrap().contains("`claude` is not on PATH"));
        assert!(!detect(None, &pi).found());
    }

    #[test]
    fn claude_without_the_rest_names_each_missing_part_and_its_fix() {
        let temp = tempfile::tempdir().expect("tempdir");
        let (path, pi) = fake_machine(temp.path(), true, false, &[PI_VERSION_FILE]);
        let found = detect(Some(&path), &pi);
        assert!(found.found() && !found.ready());
        let problem = found.problem().expect("problem");
        assert!(problem.contains("Install Node.js"), "{problem}");
        assert!(
            problem.contains("refresh Claude Code discovery"),
            "{problem}"
        );
        assert!(
            problem.contains("pi install git:github.com/earendil-works/pi-claude-code"),
            "{problem}"
        );
        assert!(
            !problem.contains("Install Pi."),
            "version file is there: {problem}"
        );

        let (path, _) = fake_machine(temp.path(), true, true, &[]);
        let gone = temp.path().join("no-pi");
        let found = detect(Some(&path), &gone);
        assert_eq!(found.missing, vec![Missing::PiFolder(gone)]);
        assert!(found.problem().unwrap().contains("PI_CLAUDE_PI_DIR"));
    }

    #[test]
    fn the_pi_folder_follows_the_override_then_home() {
        assert_eq!(
            pi_dir(Some(OsStr::new("/x/pi")), Some(Path::new("/h"))),
            PathBuf::from("/x/pi")
        );
        assert_eq!(
            pi_dir(None, Some(Path::new("/h"))),
            PathBuf::from("/h/.pi/agent")
        );
    }
}

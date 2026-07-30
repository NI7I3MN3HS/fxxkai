use crate::capability::{
    ArgumentSpec, CapabilityError, CapabilitySource, CommandSpec, Completeness, Effect, Evidence,
    ExecutableFingerprint, OptionSpec, SourceFingerprint, ToolManifest, MANIFEST_SCHEMA_VERSION,
};
use crate::json::{self, JsonValue};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const CACHE_DIRECTORY_NAME: &str = "capabilities-v1";
pub const CACHE_OWNER_MARKER: &str = ".fxxkai-capabilities-owner";
pub const CACHE_OWNER_CONTENT: &str = "fxxkai capabilities cache\nschema=1\n";
const MAX_CACHE_FILE_BYTES: usize = 2 * 1024 * 1024;
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug)]
pub struct CacheStore {
    root: PathBuf,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CacheDiagnostics {
    pub root: PathBuf,
    pub exists: bool,
    pub valid_manifests: usize,
    pub invalid_manifests: usize,
    pub temporary_entries: usize,
}

impl CacheStore {
    pub fn open(root: PathBuf) -> Result<Self, CacheError> {
        validate_root_path(&root)?;
        refuse_owned_parent_symlink(&root)?;
        let root_created = match fs::symlink_metadata(&root) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(CacheError::Symlink(root))
            }
            Ok(metadata) if !metadata.is_dir() => {
                return Err(CacheError::Unsafe(root, "cache root is not a directory"))
            }
            Ok(metadata) => {
                require_private_directory(&root, &metadata)?;
                false
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                fs::create_dir_all(&root).map_err(|error| CacheError::Io(root.clone(), error))?;
                set_directory_permissions(&root)?;
                true
            }
            Err(error) => return Err(CacheError::Io(root, error)),
        };
        let store = Self { root };
        refuse_owned_parent_symlink(&store.root)?;
        let metadata = fs::symlink_metadata(&store.root)
            .map_err(|error| CacheError::Io(store.root.clone(), error))?;
        if metadata.file_type().is_symlink() {
            return Err(CacheError::Symlink(store.root.clone()));
        }
        if !metadata.is_dir() {
            return Err(CacheError::Unsafe(
                store.root.clone(),
                "cache root is not a directory",
            ));
        }
        require_private_directory(&store.root, &metadata)?;
        store.initialize_marker(root_created)?;
        store.ensure_owned_root()?;
        Ok(store)
    }

    pub fn open_default() -> Result<Self, CacheError> {
        Self::open(cache_root()?)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn entry_path_for(
        &self,
        executable: &ExecutableFingerprint,
        locale: &str,
        dependencies: &[SourceFingerprint],
    ) -> PathBuf {
        self.root.join(format!(
            "manifest-{:016x}.json",
            cache_key(executable, locale, dependencies)
        ))
    }

    pub fn load(
        &self,
        executable: &ExecutableFingerprint,
        locale: &str,
        dependencies: &[SourceFingerprint],
    ) -> Result<Option<ToolManifest>, CacheError> {
        self.ensure_owned_root()?;
        let path = self.entry_path_for(executable, locale, dependencies);
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(CacheError::Symlink(path))
            }
            Ok(metadata) if !metadata.is_file() => {
                return Err(CacheError::Unsafe(path, "entry is not a regular file"))
            }
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(CacheError::Io(path, error)),
        };
        require_private_file(&path, &metadata)?;
        if metadata.len() > MAX_CACHE_FILE_BYTES as u64 {
            return Ok(None);
        }
        let bytes = fs::read(&path).map_err(|error| CacheError::Io(path.clone(), error))?;
        let Ok(text) = std::str::from_utf8(&bytes) else {
            return Ok(None);
        };
        let Ok(manifest) = decode_manifest(text) else {
            return Ok(None);
        };
        if manifest.validate().is_err()
            || &manifest.executable != executable
            || manifest.locale != locale
            || manifest.dependencies != dependencies
        {
            return Ok(None);
        }
        Ok(Some(manifest))
    }

    pub fn write(&self, manifest: &ToolManifest) -> Result<PathBuf, CacheError> {
        manifest.validate().map_err(CacheError::Capability)?;
        self.ensure_owned_root()?;
        let final_path = self.entry_path_for(
            &manifest.executable,
            &manifest.locale,
            &manifest.dependencies,
        );
        match fs::symlink_metadata(&final_path) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(CacheError::Symlink(final_path))
            }
            Ok(metadata) if !metadata.is_file() => {
                return Err(CacheError::Unsafe(
                    final_path,
                    "entry target is not a regular file",
                ))
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(CacheError::Io(final_path, error)),
        }
        let content = encode_manifest(manifest);
        if content.len() > MAX_CACHE_FILE_BYTES {
            return Err(CacheError::Malformed(
                "encoded manifest exceeds the cache file limit".to_owned(),
            ));
        }
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let file_name = final_path
            .file_name()
            .and_then(|name| name.to_str())
            .expect("cache entry name is fixed ASCII");
        let temporary = self.root.join(format!(
            ".{file_name}.tmp-{}-{nonce}-{sequence}",
            std::process::id()
        ));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let result = (|| {
            let mut file = options
                .open(&temporary)
                .map_err(|error| CacheError::Io(temporary.clone(), error))?;
            file.write_all(content.as_bytes())
                .and_then(|_| file.sync_all())
                .map_err(|error| CacheError::Io(temporary.clone(), error))?;
            fs::rename(&temporary, &final_path)
                .map_err(|error| CacheError::Io(final_path.clone(), error))?;
            set_file_permissions(&final_path)?;
            Ok(final_path.clone())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }

    fn initialize_marker(&self, root_created: bool) -> Result<(), CacheError> {
        let marker = self.root.join(CACHE_OWNER_MARKER);
        match fs::symlink_metadata(&marker) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(CacheError::Symlink(marker))
            }
            Ok(metadata) if !metadata.is_file() => {
                return Err(CacheError::Unsafe(marker, "owner marker is not a file"))
            }
            Ok(_) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(CacheError::Io(marker, error)),
        }
        let entries = fs::read_dir(&self.root)
            .map_err(|error| CacheError::Io(self.root.clone(), error))?
            .count();
        if !root_created && entries != 0 {
            return Err(CacheError::InvalidMarker(self.root.clone()));
        }
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&marker)
            .map_err(|error| CacheError::Io(marker.clone(), error))?;
        file.write_all(CACHE_OWNER_CONTENT.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|error| CacheError::Io(marker.clone(), error))?;
        set_file_permissions(&marker)
    }

    fn ensure_owned_root(&self) -> Result<(), CacheError> {
        refuse_owned_parent_symlink(&self.root)?;
        let metadata = fs::symlink_metadata(&self.root)
            .map_err(|error| CacheError::Io(self.root.clone(), error))?;
        if metadata.file_type().is_symlink() {
            return Err(CacheError::Symlink(self.root.clone()));
        }
        if !metadata.is_dir() {
            return Err(CacheError::Unsafe(
                self.root.clone(),
                "cache root is not a directory",
            ));
        }
        require_private_directory(&self.root, &metadata)?;
        let marker = self.root.join(CACHE_OWNER_MARKER);
        let marker_metadata =
            fs::symlink_metadata(&marker).map_err(|error| CacheError::Io(marker.clone(), error))?;
        if marker_metadata.file_type().is_symlink() {
            return Err(CacheError::Symlink(marker));
        }
        if !marker_metadata.is_file() {
            return Err(CacheError::InvalidMarker(marker));
        }
        require_private_file(&marker, &marker_metadata)?;
        let content = fs::read(&marker).map_err(|error| CacheError::Io(marker.clone(), error))?;
        if content != CACHE_OWNER_CONTENT.as_bytes() {
            return Err(CacheError::InvalidMarker(marker));
        }
        for entry in
            fs::read_dir(&self.root).map_err(|error| CacheError::Io(self.root.clone(), error))?
        {
            let entry = entry.map_err(|error| CacheError::Io(self.root.clone(), error))?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                return Err(CacheError::UnknownEntry(entry.path()));
            };
            if name == CACHE_OWNER_MARKER {
                continue;
            }
            if !valid_entry_name(name) && !valid_temporary_name(name) {
                return Err(CacheError::UnknownEntry(entry.path()));
            }
            let metadata = match fs::symlink_metadata(entry.path()) {
                Ok(metadata) => metadata,
                Err(error)
                    if error.kind() == io::ErrorKind::NotFound && valid_temporary_name(name) =>
                {
                    continue;
                }
                Err(error) => return Err(CacheError::Io(entry.path(), error)),
            };
            if metadata.file_type().is_symlink() {
                return Err(CacheError::Symlink(entry.path()));
            }
            if !metadata.is_file() {
                return Err(CacheError::Unsafe(
                    entry.path(),
                    "cache entry is not a regular file",
                ));
            }
            require_private_file(&entry.path(), &metadata)?;
        }
        Ok(())
    }
}

pub fn diagnose(root: &Path) -> Result<CacheDiagnostics, CacheError> {
    validate_root_path(root)?;
    refuse_owned_parent_symlink(root)?;
    match fs::symlink_metadata(root) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(CacheDiagnostics {
                root: root.to_path_buf(),
                exists: false,
                valid_manifests: 0,
                invalid_manifests: 0,
                temporary_entries: 0,
            });
        }
        Err(error) => return Err(CacheError::Io(root.to_path_buf(), error)),
        Ok(_) => {}
    }
    let store = CacheStore {
        root: root.to_path_buf(),
    };
    store.ensure_owned_root()?;
    let mut diagnostics = CacheDiagnostics {
        root: root.to_path_buf(),
        exists: true,
        valid_manifests: 0,
        invalid_manifests: 0,
        temporary_entries: 0,
    };
    for entry in fs::read_dir(root).map_err(|error| CacheError::Io(root.to_path_buf(), error))? {
        let entry = entry.map_err(|error| CacheError::Io(root.to_path_buf(), error))?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            return Err(CacheError::UnknownEntry(entry.path()));
        };
        if name == CACHE_OWNER_MARKER {
            continue;
        }
        if valid_temporary_name(&name) {
            diagnostics.temporary_entries += 1;
            continue;
        }
        let valid = fs::read(entry.path())
            .ok()
            .filter(|bytes| bytes.len() <= MAX_CACHE_FILE_BYTES)
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .and_then(|text| decode_manifest(&text).ok())
            .is_some_and(|manifest| manifest.validate().is_ok());
        if valid {
            diagnostics.valid_manifests += 1;
        } else {
            diagnostics.invalid_manifests += 1;
        }
    }
    Ok(diagnostics)
}

pub fn cache_root() -> Result<PathBuf, CacheError> {
    let environment = env::vars_os().collect::<BTreeMap<OsString, OsString>>();
    cache_root_from(&environment)
}

pub fn redacted_root(path: &Path) -> String {
    if let Some(xdg_root) = env::var_os("XDG_CACHE_HOME").filter(|value| !value.is_empty()) {
        if let Ok(relative) = path.strip_prefix(PathBuf::from(xdg_root)) {
            return format!("$XDG_CACHE_HOME/{}", relative.display());
        }
    }
    crate::context::redact_home(path)
}

pub fn cache_root_from(environment: &BTreeMap<OsString, OsString>) -> Result<PathBuf, CacheError> {
    if let Some(root) = environment
        .get(&OsString::from("XDG_CACHE_HOME"))
        .filter(|value| !value.is_empty())
    {
        return Ok(PathBuf::from(root)
            .join("fxxkai")
            .join(CACHE_DIRECTORY_NAME));
    }
    let home = environment
        .get(&OsString::from("HOME"))
        .filter(|value| !value.is_empty())
        .ok_or(CacheError::MissingHome)?;
    Ok(PathBuf::from(home)
        .join(".cache")
        .join("fxxkai")
        .join(CACHE_DIRECTORY_NAME))
}

fn validate_root_path(path: &Path) -> Result<(), CacheError> {
    if !path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::CurDir | Component::ParentDir | Component::Prefix(_)
            )
        })
        || path.file_name().and_then(|name| name.to_str()) != Some(CACHE_DIRECTORY_NAME)
        || path
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            != Some("fxxkai")
    {
        return Err(CacheError::Unsafe(
            path.to_path_buf(),
            "cache root does not match the owned layout",
        ));
    }
    Ok(())
}

fn refuse_owned_parent_symlink(root: &Path) -> Result<(), CacheError> {
    let parent = root
        .parent()
        .ok_or_else(|| CacheError::Unsafe(root.to_path_buf(), "cache root has no parent"))?;
    match fs::symlink_metadata(parent) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Err(CacheError::Symlink(parent.to_path_buf()))
        }
        Ok(metadata) if !metadata.is_dir() => Err(CacheError::Unsafe(
            parent.to_path_buf(),
            "cache application root is not a directory",
        )),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(CacheError::Io(parent.to_path_buf(), error)),
    }
}

fn valid_entry_name(name: &str) -> bool {
    name.strip_prefix("manifest-")
        .and_then(|name| name.strip_suffix(".json"))
        .is_some_and(|digest| {
            digest.len() == 16
                && digest.chars().all(|character| {
                    character.is_ascii_hexdigit() && !character.is_ascii_uppercase()
                })
        })
}

fn valid_temporary_name(name: &str) -> bool {
    let Some(remainder) = name.strip_prefix(".manifest-") else {
        return false;
    };
    let Some((digest, suffix)) = remainder.split_once(".json.tmp-") else {
        return false;
    };
    digest.len() == 16
        && digest
            .chars()
            .all(|character| character.is_ascii_hexdigit() && !character.is_ascii_uppercase())
        && !suffix.is_empty()
        && suffix
            .chars()
            .all(|character| character.is_ascii_digit() || character == '-')
}

pub fn is_owned_cache_entry_name(name: &str) -> bool {
    name == CACHE_OWNER_MARKER || valid_entry_name(name) || valid_temporary_name(name)
}

fn cache_key(
    executable: &ExecutableFingerprint,
    locale: &str,
    dependencies: &[SourceFingerprint],
) -> u64 {
    let mut digest = 0xcbf29ce484222325_u64;
    fn add(digest: &mut u64, bytes: &[u8]) {
        for byte in bytes {
            *digest ^= u64::from(*byte);
            *digest = digest.wrapping_mul(0x100000001b3);
        }
        *digest ^= 0xff;
        *digest = digest.wrapping_mul(0x100000001b3);
    }
    add(&mut digest, executable.stable_identity().as_bytes());
    add(&mut digest, locale.as_bytes());
    for dependency in dependencies {
        add(&mut digest, dependency.source.as_str().as_bytes());
        add(&mut digest, dependency.identity.as_bytes());
    }
    digest
}

#[cfg(unix)]
fn set_directory_permissions(path: &Path) -> Result<(), CacheError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
        .map_err(|error| CacheError::Io(path.to_path_buf(), error))
}

#[cfg(not(unix))]
fn set_directory_permissions(_path: &Path) -> Result<(), CacheError> {
    Ok(())
}

#[cfg(unix)]
fn set_file_permissions(path: &Path) -> Result<(), CacheError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        .map_err(|error| CacheError::Io(path.to_path_buf(), error))
}

#[cfg(not(unix))]
fn set_file_permissions(_path: &Path) -> Result<(), CacheError> {
    Ok(())
}

#[cfg(unix)]
fn require_private_directory(path: &Path, metadata: &fs::Metadata) -> Result<(), CacheError> {
    use std::os::unix::fs::PermissionsExt;
    if metadata.permissions().mode() & 0o077 != 0 {
        Err(CacheError::Unsafe(
            path.to_path_buf(),
            "cache directory permissions are not owner-only",
        ))
    } else {
        Ok(())
    }
}

#[cfg(not(unix))]
fn require_private_directory(_path: &Path, _metadata: &fs::Metadata) -> Result<(), CacheError> {
    Ok(())
}

#[cfg(unix)]
fn require_private_file(path: &Path, metadata: &fs::Metadata) -> Result<(), CacheError> {
    use std::os::unix::fs::PermissionsExt;
    if metadata.permissions().mode() & 0o077 != 0 {
        Err(CacheError::Unsafe(
            path.to_path_buf(),
            "cache file permissions are not owner-only",
        ))
    } else {
        Ok(())
    }
}

#[cfg(not(unix))]
fn require_private_file(_path: &Path, _metadata: &fs::Metadata) -> Result<(), CacheError> {
    Ok(())
}

fn encode_manifest(manifest: &ToolManifest) -> String {
    format!(
        "{{\"schema_version\":{},\"producer_version\":{},\"executable\":{},\"locale\":{},\"root\":{},\"dependencies\":{},\"completeness\":{}}}",
        manifest.schema_version,
        json::quote(&manifest.producer_version),
        encode_executable(&manifest.executable),
        json::quote(&manifest.locale),
        encode_command(&manifest.root),
        encode_dependencies(&manifest.dependencies),
        json::quote(manifest.completeness.as_str()),
    )
}

fn encode_executable(executable: &ExecutableFingerprint) -> String {
    #[cfg(unix)]
    {
        format!(
            "{{\"canonical_path\":{},\"length\":{},\"modified_nanos\":{},\"device\":{},\"inode\":{}}}",
            json::quote(&executable.canonical_path.to_string_lossy()),
            executable.length,
            executable.modified_nanos,
            executable.device,
            executable.inode,
        )
    }
    #[cfg(not(unix))]
    {
        format!(
            "{{\"canonical_path\":{},\"length\":{},\"modified_nanos\":{}}}",
            json::quote(&executable.canonical_path.to_string_lossy()),
            executable.length,
            executable.modified_nanos,
        )
    }
}

fn encode_dependencies(dependencies: &[SourceFingerprint]) -> String {
    format!(
        "[{}]",
        dependencies
            .iter()
            .map(|dependency| format!(
                "{{\"source\":{},\"identity\":{}}}",
                json::quote(dependency.source.as_str()),
                json::quote(&dependency.identity)
            ))
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn encode_evidence(evidence: &Evidence) -> String {
    format!(
        "{{\"source\":{},\"confidence\":{},\"observed_unix_seconds\":{}}}",
        json::quote(evidence.source.as_str()),
        evidence.confidence,
        evidence.observed_unix_seconds
    )
}

fn encode_command(command: &CommandSpec) -> String {
    format!(
        "{{\"name\":{},\"aliases\":{},\"description\":{},\"subcommands\":[{}],\"options\":[{}],\"positionals\":[{}],\"effect\":{},\"evidence\":{},\"completeness\":{}}}",
        json::quote(&command.name),
        encode_strings(&command.aliases),
        encode_optional_string(command.description.as_deref()),
        command
            .subcommands
            .iter()
            .map(encode_command)
            .collect::<Vec<_>>()
            .join(","),
        command
            .options
            .iter()
            .map(encode_option)
            .collect::<Vec<_>>()
            .join(","),
        command
            .positionals
            .iter()
            .map(encode_argument)
            .collect::<Vec<_>>()
            .join(","),
        json::quote(command.effect.as_str()),
        encode_evidence(&command.evidence),
        json::quote(command.completeness.as_str()),
    )
}

fn encode_option(option: &OptionSpec) -> String {
    format!(
        "{{\"name\":{},\"aliases\":{},\"description\":{},\"takes_value\":{},\"value_required\":{},\"value_choices\":{},\"global\":{},\"effect\":{},\"evidence\":{}}}",
        json::quote(&option.name),
        encode_strings(&option.aliases),
        encode_optional_string(option.description.as_deref()),
        option.takes_value,
        option.value_required,
        encode_strings(&option.value_choices),
        option.global,
        json::quote(option.effect.as_str()),
        encode_evidence(&option.evidence),
    )
}

fn encode_argument(argument: &ArgumentSpec) -> String {
    format!(
        "{{\"name\":{},\"required\":{},\"variadic\":{},\"choices\":{},\"effect\":{},\"evidence\":{}}}",
        json::quote(&argument.name),
        argument.required,
        argument.variadic,
        encode_strings(&argument.choices),
        json::quote(argument.effect.as_str()),
        encode_evidence(&argument.evidence),
    )
}

fn encode_strings(values: &[String]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(|value| json::quote(value))
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn encode_optional_string(value: Option<&str>) -> String {
    value.map(json::quote).unwrap_or_else(|| "null".to_owned())
}

fn decode_manifest(input: &str) -> Result<ToolManifest, CacheError> {
    let value = json::parse(input).map_err(|error| CacheError::Malformed(error.to_string()))?;
    let object = strict_object(
        &value,
        &[
            "schema_version",
            "producer_version",
            "executable",
            "locale",
            "root",
            "dependencies",
            "completeness",
        ],
    )?;
    let schema_version = decode_u32(required(object, "schema_version")?)?;
    if schema_version != MANIFEST_SCHEMA_VERSION {
        return Err(CacheError::Malformed(
            "incompatible cache schema".to_owned(),
        ));
    }
    let dependencies = decode_array(required(object, "dependencies")?)?
        .iter()
        .map(decode_dependency)
        .collect::<Result<Vec<_>, _>>()?;
    let manifest = ToolManifest {
        schema_version,
        producer_version: decode_string(required(object, "producer_version")?)?,
        executable: decode_executable(required(object, "executable")?)?,
        locale: decode_string(required(object, "locale")?)?,
        root: decode_command(required(object, "root")?, 0)?,
        dependencies,
        completeness: decode_completeness(required(object, "completeness")?)?,
    };
    manifest.validate().map_err(CacheError::Capability)?;
    Ok(manifest)
}

fn decode_executable(value: &JsonValue) -> Result<ExecutableFingerprint, CacheError> {
    #[cfg(unix)]
    let fields = [
        "canonical_path",
        "length",
        "modified_nanos",
        "device",
        "inode",
    ];
    #[cfg(not(unix))]
    let fields = ["canonical_path", "length", "modified_nanos"];
    let object = strict_object(value, &fields)?;
    Ok(ExecutableFingerprint {
        canonical_path: PathBuf::from(decode_string(required(object, "canonical_path")?)?),
        length: decode_u64(required(object, "length")?)?,
        modified_nanos: decode_u128(required(object, "modified_nanos")?)?,
        #[cfg(unix)]
        device: decode_u64(required(object, "device")?)?,
        #[cfg(unix)]
        inode: decode_u64(required(object, "inode")?)?,
    })
}

fn decode_dependency(value: &JsonValue) -> Result<SourceFingerprint, CacheError> {
    let object = strict_object(value, &["source", "identity"])?;
    Ok(SourceFingerprint {
        source: decode_source(required(object, "source")?)?,
        identity: decode_string(required(object, "identity")?)?,
    })
}

fn decode_evidence(value: &JsonValue) -> Result<Evidence, CacheError> {
    let object = strict_object(value, &["source", "confidence", "observed_unix_seconds"])?;
    let confidence = decode_u16(required(object, "confidence")?)?;
    if confidence > 1_000 {
        return Err(CacheError::Malformed(
            "evidence confidence exceeds 1000".to_owned(),
        ));
    }
    Ok(Evidence {
        source: decode_source(required(object, "source")?)?,
        confidence,
        observed_unix_seconds: decode_u64(required(object, "observed_unix_seconds")?)?,
    })
}

fn decode_command(value: &JsonValue, depth: usize) -> Result<CommandSpec, CacheError> {
    if depth > crate::capability::MAX_MANIFEST_DEPTH {
        return Err(CacheError::Malformed(
            "cached command tree is too deep".to_owned(),
        ));
    }
    let object = strict_object(
        value,
        &[
            "name",
            "aliases",
            "description",
            "subcommands",
            "options",
            "positionals",
            "effect",
            "evidence",
            "completeness",
        ],
    )?;
    Ok(CommandSpec {
        name: decode_string(required(object, "name")?)?,
        aliases: decode_strings(required(object, "aliases")?)?,
        description: decode_optional_string(required(object, "description")?)?,
        subcommands: decode_array(required(object, "subcommands")?)?
            .iter()
            .map(|value| decode_command(value, depth + 1))
            .collect::<Result<Vec<_>, _>>()?,
        options: decode_array(required(object, "options")?)?
            .iter()
            .map(decode_option)
            .collect::<Result<Vec<_>, _>>()?,
        positionals: decode_array(required(object, "positionals")?)?
            .iter()
            .map(decode_argument)
            .collect::<Result<Vec<_>, _>>()?,
        effect: decode_effect(required(object, "effect")?)?,
        evidence: decode_evidence(required(object, "evidence")?)?,
        completeness: decode_completeness(required(object, "completeness")?)?,
    })
}

fn decode_option(value: &JsonValue) -> Result<OptionSpec, CacheError> {
    let object = strict_object(
        value,
        &[
            "name",
            "aliases",
            "description",
            "takes_value",
            "value_required",
            "value_choices",
            "global",
            "effect",
            "evidence",
        ],
    )?;
    Ok(OptionSpec {
        name: decode_string(required(object, "name")?)?,
        aliases: decode_strings(required(object, "aliases")?)?,
        description: decode_optional_string(required(object, "description")?)?,
        takes_value: decode_bool(required(object, "takes_value")?)?,
        value_required: decode_bool(required(object, "value_required")?)?,
        value_choices: decode_strings(required(object, "value_choices")?)?,
        global: decode_bool(required(object, "global")?)?,
        effect: decode_effect(required(object, "effect")?)?,
        evidence: decode_evidence(required(object, "evidence")?)?,
    })
}

fn decode_argument(value: &JsonValue) -> Result<ArgumentSpec, CacheError> {
    let object = strict_object(
        value,
        &[
            "name", "required", "variadic", "choices", "effect", "evidence",
        ],
    )?;
    Ok(ArgumentSpec {
        name: decode_string(required(object, "name")?)?,
        required: decode_bool(required(object, "required")?)?,
        variadic: decode_bool(required(object, "variadic")?)?,
        choices: decode_strings(required(object, "choices")?)?,
        effect: decode_effect(required(object, "effect")?)?,
        evidence: decode_evidence(required(object, "evidence")?)?,
    })
}

fn strict_object<'a>(
    value: &'a JsonValue,
    fields: &[&str],
) -> Result<&'a BTreeMap<String, JsonValue>, CacheError> {
    let object = value
        .as_object()
        .ok_or_else(|| CacheError::Malformed("expected JSON object".to_owned()))?;
    let allowed = fields.iter().copied().collect::<BTreeSet<_>>();
    if object.len() != allowed.len() || object.keys().any(|field| !allowed.contains(field.as_str()))
    {
        return Err(CacheError::Malformed(
            "cache object has missing or unknown fields".to_owned(),
        ));
    }
    Ok(object)
}

fn required<'a>(
    object: &'a BTreeMap<String, JsonValue>,
    field: &str,
) -> Result<&'a JsonValue, CacheError> {
    object
        .get(field)
        .ok_or_else(|| CacheError::Malformed(format!("missing field '{field}'")))
}

fn decode_array(value: &JsonValue) -> Result<&[JsonValue], CacheError> {
    value
        .as_array()
        .ok_or_else(|| CacheError::Malformed("expected JSON array".to_owned()))
}

fn decode_string(value: &JsonValue) -> Result<String, CacheError> {
    value
        .as_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| CacheError::Malformed("expected JSON string".to_owned()))
}

fn decode_optional_string(value: &JsonValue) -> Result<Option<String>, CacheError> {
    match value {
        JsonValue::Null => Ok(None),
        JsonValue::String(value) => Ok(Some(value.clone())),
        _ => Err(CacheError::Malformed("expected string or null".to_owned())),
    }
}

fn decode_strings(value: &JsonValue) -> Result<Vec<String>, CacheError> {
    decode_array(value)?
        .iter()
        .map(decode_string)
        .collect::<Result<Vec<_>, _>>()
}

fn decode_bool(value: &JsonValue) -> Result<bool, CacheError> {
    match value {
        JsonValue::Bool(value) => Ok(*value),
        _ => Err(CacheError::Malformed("expected boolean".to_owned())),
    }
}

fn decode_u16(value: &JsonValue) -> Result<u16, CacheError> {
    decode_number(value)?
        .parse()
        .map_err(|_| CacheError::Malformed("expected u16".to_owned()))
}

fn decode_u32(value: &JsonValue) -> Result<u32, CacheError> {
    decode_number(value)?
        .parse()
        .map_err(|_| CacheError::Malformed("expected u32".to_owned()))
}

fn decode_u64(value: &JsonValue) -> Result<u64, CacheError> {
    decode_number(value)?
        .parse()
        .map_err(|_| CacheError::Malformed("expected u64".to_owned()))
}

fn decode_u128(value: &JsonValue) -> Result<u128, CacheError> {
    decode_number(value)?
        .parse()
        .map_err(|_| CacheError::Malformed("expected u128".to_owned()))
}

fn decode_number(value: &JsonValue) -> Result<&str, CacheError> {
    match value {
        JsonValue::Number(value) => Ok(value),
        _ => Err(CacheError::Malformed("expected JSON number".to_owned())),
    }
}

fn decode_source(value: &JsonValue) -> Result<CapabilitySource, CacheError> {
    CapabilitySource::parse(&decode_string(value)?)
        .ok_or_else(|| CacheError::Malformed("unknown capability source".to_owned()))
}

fn decode_effect(value: &JsonValue) -> Result<Effect, CacheError> {
    Effect::parse(&decode_string(value)?)
        .ok_or_else(|| CacheError::Malformed("unknown effect".to_owned()))
}

fn decode_completeness(value: &JsonValue) -> Result<Completeness, CacheError> {
    Completeness::parse(&decode_string(value)?)
        .ok_or_else(|| CacheError::Malformed("unknown completeness".to_owned()))
}

#[derive(Debug)]
pub enum CacheError {
    MissingHome,
    Unsafe(PathBuf, &'static str),
    Symlink(PathBuf),
    InvalidMarker(PathBuf),
    UnknownEntry(PathBuf),
    Malformed(String),
    Capability(CapabilityError),
    Io(PathBuf, io::Error),
}

impl fmt::Display for CacheError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingHome => {
                formatter.write_str("cannot locate cache: set XDG_CACHE_HOME or HOME")
            }
            Self::Unsafe(path, detail) => write!(formatter, "{}: {detail}", path.display()),
            Self::Symlink(path) => {
                write!(
                    formatter,
                    "{} is a symlink; refusing cache access",
                    path.display()
                )
            }
            Self::InvalidMarker(path) => {
                write!(
                    formatter,
                    "{} has an invalid cache owner marker",
                    path.display()
                )
            }
            Self::UnknownEntry(path) => {
                write!(formatter, "{} is not an owned cache entry", path.display())
            }
            Self::Malformed(detail) => write!(formatter, "malformed capability cache: {detail}"),
            Self::Capability(error) => write!(formatter, "invalid capability manifest: {error}"),
            Self::Io(path, error) => write!(formatter, "{}: {error}", path.display()),
        }
    }
}

impl std::error::Error for CacheError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capability::{CapabilitySource, CommandSpec, Evidence};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temporary_root(name: &str) -> PathBuf {
        env::temp_dir()
            .join(format!(
                "fxxkai-cache-test-{}-{}-{name}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ))
            .join("fxxkai")
            .join(CACHE_DIRECTORY_NAME)
    }

    fn fingerprint(seed: u64) -> ExecutableFingerprint {
        ExecutableFingerprint {
            canonical_path: PathBuf::from(format!("/bin/example-{seed}")),
            length: seed,
            modified_nanos: u128::from(seed) + 1,
            #[cfg(unix)]
            device: seed + 2,
            #[cfg(unix)]
            inode: seed + 3,
        }
    }

    fn manifest(seed: u64, locale: &str) -> ToolManifest {
        let evidence = Evidence {
            source: CapabilitySource::Usage,
            confidence: 990,
            observed_unix_seconds: 10,
        };
        let mut root = CommandSpec::empty("example", evidence);
        root.completeness = Completeness::Complete;
        ToolManifest::new(fingerprint(seed), locale, root)
    }

    #[test]
    fn xdg_resolution_precedes_home() {
        let environment = BTreeMap::from([
            (
                OsString::from("XDG_CACHE_HOME"),
                OsString::from("/tmp/custom-cache"),
            ),
            (OsString::from("HOME"), OsString::from("/tmp/home")),
        ]);
        assert_eq!(
            cache_root_from(&environment).unwrap(),
            PathBuf::from("/tmp/custom-cache/fxxkai/capabilities-v1")
        );
    }

    #[test]
    fn diagnostics_are_read_only_and_count_valid_and_invalid_entries() {
        let root = temporary_root("diagnostics");
        let absent = diagnose(&root).unwrap();
        assert!(!absent.exists);

        let store = CacheStore::open(root.clone()).unwrap();
        store.write(&manifest(7, "C")).unwrap();
        let malformed = root.join("manifest-0000000000000000.json");
        fs::write(&malformed, b"not json").unwrap();
        set_file_permissions(&malformed).unwrap();

        let diagnostics = diagnose(&root).unwrap();
        assert!(diagnostics.exists);
        assert_eq!(diagnostics.valid_manifests, 1);
        assert_eq!(diagnostics.invalid_manifests, 1);
        assert_eq!(diagnostics.temporary_entries, 0);
        fs::remove_dir_all(root.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn strict_round_trip_and_identity_invalidation() {
        let root = temporary_root("roundtrip");
        let store = CacheStore::open(root.clone()).unwrap();
        let mut manifest = manifest(1, "C");
        manifest.dependencies.push(SourceFingerprint {
            source: CapabilitySource::Usage,
            identity: "usage-v2".to_owned(),
        });
        store.write(&manifest).unwrap();
        assert_eq!(
            store
                .load(&manifest.executable, "C", &manifest.dependencies)
                .unwrap(),
            Some(manifest.clone())
        );
        assert!(store
            .load(&fingerprint(2), "C", &manifest.dependencies)
            .unwrap()
            .is_none());
        assert!(store
            .load(&manifest.executable, "zh-CN", &manifest.dependencies)
            .unwrap()
            .is_none());
        assert!(store
            .load(
                &manifest.executable,
                "C",
                &[SourceFingerprint {
                    source: CapabilitySource::Help,
                    identity: "help-v1".to_owned(),
                }],
            )
            .unwrap()
            .is_none());
        fs::remove_dir_all(root.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn malformed_unknown_and_collision_confusion_are_cache_misses() {
        let root = temporary_root("malformed");
        let store = CacheStore::open(root.clone()).unwrap();
        let cached_manifest = manifest(7, "C");
        let path = store.write(&cached_manifest).unwrap();
        fs::write(&path, b"{\"unknown\":true}").unwrap();
        set_file_permissions(&path).unwrap();
        assert!(store
            .load(&cached_manifest.executable, "C", &[])
            .unwrap()
            .is_none());

        fs::write(&path, b"{\"schema_version\":1,\"schema_version\":1}").unwrap();
        set_file_permissions(&path).unwrap();
        assert!(store
            .load(&cached_manifest.executable, "C", &[])
            .unwrap()
            .is_none());

        let different = manifest(8, "C");
        fs::write(&path, encode_manifest(&different)).unwrap();
        set_file_permissions(&path).unwrap();
        assert!(store
            .load(&cached_manifest.executable, "C", &[])
            .unwrap()
            .is_none());
        fs::remove_dir_all(root.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn permissions_symlinks_markers_and_unknown_entries_fail_closed() {
        use std::os::unix::fs::{symlink, PermissionsExt};

        let root = temporary_root("unsafe");
        let store = CacheStore::open(root.clone()).unwrap();
        let unknown = root.join("notes.txt");
        fs::write(&unknown, "not owned").unwrap();
        assert!(matches!(
            store.load(&fingerprint(1), "C", &[]),
            Err(CacheError::UnknownEntry(_))
        ));
        fs::remove_file(&unknown).unwrap();

        let marker = root.join(CACHE_OWNER_MARKER);
        fs::write(&marker, "wrong").unwrap();
        assert!(matches!(
            store.load(&fingerprint(1), "C", &[]),
            Err(CacheError::InvalidMarker(_))
        ));
        fs::write(&marker, CACHE_OWNER_CONTENT).unwrap();
        fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(
            store.load(&fingerprint(1), "C", &[]),
            Err(CacheError::Unsafe(_, _))
        ));
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();

        let target = root.parent().unwrap().join("symlink-target");
        fs::write(&target, "data").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
        let symlink_path = root.join("manifest-0000000000000000.json");
        symlink(&target, &symlink_path).unwrap();
        assert!(matches!(
            store.load(&fingerprint(1), "C", &[]),
            Err(CacheError::Symlink(_))
        ));
        fs::remove_dir_all(root.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_owned_cache_parent_is_refused() {
        use std::os::unix::fs::symlink;

        let root = temporary_root("parent-symlink");
        let base = root.parent().unwrap().parent().unwrap();
        fs::create_dir_all(base).unwrap();
        let real = base.join("real-fxxkai");
        fs::create_dir_all(&real).unwrap();
        symlink(&real, base.join("fxxkai")).unwrap();
        assert!(matches!(
            CacheStore::open(root.clone()),
            Err(CacheError::Symlink(_))
        ));
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn unsafe_existing_root_is_rejected_before_owner_marker_creation() {
        use std::os::unix::fs::{symlink, PermissionsExt};

        let root = temporary_root("root-preflight");
        fs::create_dir_all(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(
            CacheStore::open(root.clone()),
            Err(CacheError::Unsafe(_, _))
        ));
        assert!(!root.join(CACHE_OWNER_MARKER).exists());

        fs::remove_dir(&root).unwrap();
        let external = root.parent().unwrap().join("external-cache-target");
        fs::create_dir(&external).unwrap();
        symlink(&external, &root).unwrap();
        assert!(matches!(
            CacheStore::open(root.clone()),
            Err(CacheError::Symlink(_))
        ));
        assert!(!external.join(CACHE_OWNER_MARKER).exists());

        fs::remove_dir_all(root.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn concurrent_atomic_writers_leave_one_valid_manifest() {
        let root = temporary_root("concurrent");
        let store = CacheStore::open(root.clone()).unwrap();
        let manifest = manifest(42, "C");
        let handles = (0..4)
            .map(|_| {
                let store = store.clone();
                let manifest = manifest.clone();
                std::thread::spawn(move || store.write(&manifest).unwrap())
            })
            .collect::<Vec<_>>();
        for handle in handles {
            handle.join().unwrap();
        }
        assert_eq!(
            store.load(&manifest.executable, "C", &[]).unwrap().unwrap(),
            manifest
        );
        fs::remove_dir_all(root.parent().unwrap().parent().unwrap()).unwrap();
    }
}

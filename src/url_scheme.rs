//! `obsidian://` and `rustidian://` links: parse them and resolve them to a
//! vault folder or a note inside a vault.
//!
//! Supported form: `<scheme>://open?vault=<name>&file=<relative path>` and
//! `<scheme>://open?path=<absolute path>`. A `#heading` fragment (or the
//! `heading` parameter, or a `#` inside `file`) names the heading to jump to.

use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Obsidian,
    Rustidian,
}

impl Scheme {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Obsidian => "obsidian",
            Self::Rustidian => "rustidian",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppUri {
    pub scheme: Scheme,
    pub action: String,
    pub vault: Option<String>,
    pub file: Option<String>,
    pub path: Option<String>,
    pub fragment: Option<String>,
}

/// Whether `input` is an `obsidian://` or `rustidian://` link.
pub fn is_app_uri(input: &str) -> bool {
    input.trim().split_once("://").is_some_and(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("obsidian") || scheme.eq_ignore_ascii_case("rustidian")
    })
}

/// Parse a link into its scheme, action and parameters.
pub fn parse(input: &str) -> Result<AppUri, String> {
    let trimmed = input.trim();
    let (scheme, rest) = trimmed
        .split_once("://")
        .ok_or_else(|| format!("Not an Obsidian or Rustidian link: {input}"))?;
    let scheme = match scheme.to_ascii_lowercase().as_str() {
        "obsidian" => Scheme::Obsidian,
        "rustidian" => Scheme::Rustidian,
        other => return Err(format!("Unsupported link scheme: {other}")),
    };
    let (before_fragment, raw_fragment) = match rest.split_once('#') {
        Some((before, fragment)) => (before, Some(fragment)),
        None => (rest, None),
    };
    let (head, query) = match before_fragment.split_once('?') {
        Some((head, query)) => (head, Some(query)),
        None => (before_fragment, None),
    };
    let action = head.trim_matches('/').to_ascii_lowercase();
    let action = if action.is_empty() {
        "open".to_owned()
    } else {
        action
    };
    if action != "open" {
        return Err(format!(
            "Unsupported {}:// action: {action} (only open is supported)",
            scheme.as_str()
        ));
    }
    let mut vault = None;
    let mut file = None;
    let mut path = None;
    let mut heading = None;
    if let Some(query) = query {
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let key = decode_component(key);
            let value = decode_component(value);
            if value.is_empty() {
                continue;
            }
            match key.to_ascii_lowercase().as_str() {
                "vault" => vault = Some(value),
                "file" => file = Some(value),
                "path" => path = Some(value),
                "heading" => heading = Some(value),
                _ => {}
            }
        }
    }
    let mut fragment = heading.or_else(|| {
        raw_fragment
            .filter(|fragment| !fragment.is_empty())
            .map(decode_component)
    });
    if let Some(current) = fragment.as_mut() {
        *current = current.trim_start_matches('#').to_owned();
        if current.is_empty() {
            fragment = None;
        }
    }
    // A `#` inside a decoded value also names a heading:
    // `obsidian://open?vault=V&file=Note%23Heading`.
    for value in [&mut file, &mut path] {
        if let Some(text) = value.as_ref()
            && let Some((head, tail)) = text.split_once('#')
        {
            let head = head.to_owned();
            let tail = tail.to_owned();
            *value = (!head.is_empty()).then_some(head);
            if fragment.is_none() && !tail.is_empty() {
                fragment = Some(tail);
            }
        }
    }
    if vault.is_none() && file.is_none() && path.is_none() {
        return Err("The link names no vault, file or path.".into());
    }
    Ok(AppUri {
        scheme,
        action,
        vault,
        file,
        path,
        fragment,
    })
}

fn decode_component(value: &str) -> String {
    let plus_decoded = value.replace('+', " ");
    percent_encoding::percent_decode_str(&plus_decoded)
        .decode_utf8_lossy()
        .into_owned()
}

/// What a link resolves to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved {
    Vault {
        root: PathBuf,
    },
    Note {
        root: PathBuf,
        path: PathBuf,
        fragment: Option<String>,
    },
}

/// What the caller knows when resolving a link.
pub struct ResolveContext<'a> {
    /// The vault the link was clicked in, or the last opened vault.
    pub current_vault: Option<&'a Path>,
    /// The configured default vault.
    pub default_vault: Option<&'a Path>,
    /// The vaults in the vault catalog.
    pub registered: &'a [PathBuf],
}

/// Parse and resolve a link.
pub fn resolve_str(input: &str, context: &ResolveContext<'_>) -> Result<Resolved, String> {
    resolve(&parse(input)?, context)
}

/// Resolve a parsed link to a vault folder or a note.
pub fn resolve(uri: &AppUri, context: &ResolveContext<'_>) -> Result<Resolved, String> {
    let roots = candidate_roots(context);
    if let Some(path) = &uri.path {
        return resolve_path(path, &roots, context, uri.fragment.clone());
    }
    let root = match &uri.vault {
        Some(vault) => resolve_vault(vault, &roots)?,
        None => context
            .current_vault
            .or(context.default_vault)
            .map(canonical_or_owned)
            .ok_or("The link names no vault; pass vault= or open a vault first.")?,
    };
    let Some(file) = &uri.file else {
        return Ok(Resolved::Vault { root });
    };
    let relative = relative_note_path(file)?;
    let mut path = root.join(&relative);
    if !path.is_file() && !file.ends_with(".md") {
        path.as_mut_os_string().push(".md");
    }
    if !path.is_file() {
        return Err(format!("Note not found: {}", relative.display()));
    }
    let path = path
        .canonicalize()
        .map_err(|error| format!("Cannot open {file}: {error}"))?;
    if crate::html_import::is_html(&path) {
        return Err("A note link cannot launch a browser.".into());
    }
    if !path.starts_with(&root) {
        return Err(format!("The note path must stay inside the vault: {file}"));
    }
    Ok(Resolved::Note {
        root,
        path,
        fragment: uri.fragment.clone(),
    })
}

fn resolve_path(
    path: &str,
    roots: &[PathBuf],
    context: &ResolveContext<'_>,
    fragment: Option<String>,
) -> Result<Resolved, String> {
    let raw = PathBuf::from(path);
    let canonical = |target: &Path| {
        target
            .canonicalize()
            .map_err(|error| format!("Cannot open {path}: {error}"))
    };
    let absolute = if raw.is_absolute() {
        canonical(&raw)?
    } else {
        let base = context
            .current_vault
            .or(context.default_vault)
            .ok_or("The link names no vault; pass vault= or open a vault first.")?;
        let root = canonical(base)?;
        let target = canonical(&root.join(raw))?;
        if !target.starts_with(&root) {
            return Err(format!("The note path must stay inside the vault: {path}"));
        }
        target
    };
    if absolute.is_dir() {
        return Ok(Resolved::Vault { root: absolute });
    }
    if crate::html_import::is_html(&absolute) {
        return Err("A note link cannot launch a browser.".into());
    }
    if !absolute.is_file() {
        return Err(format!("Not a regular file: {path}"));
    }
    let root = roots
        .iter()
        .filter(|root| absolute.starts_with(root))
        .max_by_key(|root| root.components().count())
        .cloned()
        .or_else(|| absolute.parent().map(canonical_or_owned))
        .unwrap_or_else(|| absolute.clone());
    Ok(Resolved::Note {
        root,
        path: absolute,
        fragment,
    })
}

fn candidate_roots(context: &ResolveContext<'_>) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for root in context
        .registered
        .iter()
        .map(PathBuf::as_path)
        .chain(context.current_vault)
        .chain(context.default_vault)
    {
        let root = canonical_or_owned(root);
        if root.is_dir() && !roots.contains(&root) {
            roots.push(root);
        }
    }
    roots
}

fn resolve_vault(vault: &str, roots: &[PathBuf]) -> Result<PathBuf, String> {
    let direct = Path::new(vault);
    if direct.is_absolute() && direct.is_dir() {
        return Ok(canonical_or_owned(direct));
    }
    let by_name = |case_insensitive: bool| {
        roots.iter().find(|root| {
            root.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    if case_insensitive {
                        name.eq_ignore_ascii_case(vault)
                    } else {
                        name == vault
                    }
                })
        })
    };
    by_name(false)
        .or_else(|| by_name(true))
        .cloned()
        .ok_or_else(|| format!("Unknown vault: {vault}"))
}

/// A note path inside a vault: relative, no `..`, and with `.md` when the
/// link omitted the extension.
fn relative_note_path(file: &str) -> Result<PathBuf, String> {
    let trimmed = file.trim_start_matches('/');
    let mut relative = PathBuf::new();
    for component in Path::new(trimmed).components() {
        match component {
            Component::Normal(part) => relative.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("The note path must stay inside the vault: {file}"));
            }
        }
    }
    if relative.as_os_str().is_empty() {
        return Err("The link names an empty note path.".into());
    }
    Ok(relative)
}

fn canonical_or_owned(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault_fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("My Vault");
        std::fs::create_dir_all(root.join("Folder")).unwrap();
        std::fs::write(root.join("Note.md"), "# Note\n").unwrap();
        std::fs::write(root.join("Folder/Nested Note.md"), "# Nested\n").unwrap();
        dir
    }

    fn context<'a>(vault: &'a Path, roots: &'a [PathBuf]) -> ResolveContext<'a> {
        ResolveContext {
            current_vault: Some(vault),
            default_vault: Some(vault),
            registered: roots,
        }
    }

    #[test]
    fn recognises_both_schemes() {
        assert!(is_app_uri("obsidian://open?vault=V&file=Note"));
        assert!(is_app_uri("RUSTIDIAN://open?vault=V"));
        assert!(!is_app_uri("https://example.com"));
        assert!(!is_app_uri("Note.md"));
    }

    #[test]
    fn parses_vault_and_file() {
        let uri = parse("obsidian://open?vault=My%20Vault&file=Folder%2FNested%20Note").unwrap();
        assert_eq!(uri.scheme, Scheme::Obsidian);
        assert_eq!(uri.action, "open");
        assert_eq!(uri.vault.as_deref(), Some("My Vault"));
        assert_eq!(uri.file.as_deref(), Some("Folder/Nested Note"));
        assert_eq!(uri.fragment, None);
    }

    #[test]
    fn parses_fragment_and_heading() {
        let uri = parse("rustidian://open?vault=V&file=Note#Section").unwrap();
        assert_eq!(uri.fragment.as_deref(), Some("Section"));
        let encoded = parse("obsidian://open?vault=V&file=Note%23Section").unwrap();
        assert_eq!(encoded.file.as_deref(), Some("Note"));
        assert_eq!(encoded.fragment.as_deref(), Some("Section"));
        let heading = parse("obsidian://open?vault=V&file=Note&heading=Section").unwrap();
        assert_eq!(heading.fragment.as_deref(), Some("Section"));
    }

    #[test]
    fn rejects_other_actions() {
        assert!(parse("obsidian://new?vault=V&file=Note").is_err());
    }

    #[test]
    fn resolves_vault_and_file_without_extension() {
        let dir = vault_fixture();
        let root = dir.path().join("My Vault");
        let roots = vec![root.clone()];
        let ctx = context(&root, &roots);
        let resolved = resolve_str("obsidian://open?vault=My%20Vault&file=Note", &ctx).unwrap();
        assert_eq!(
            resolved,
            Resolved::Note {
                root: root.canonicalize().unwrap(),
                path: root.join("Note.md").canonicalize().unwrap(),
                fragment: None,
            }
        );
        let nested = resolve_str(
            "rustidian://open?vault=my%20vault&file=Folder%2FNested%20Note.md#Nested",
            &ctx,
        )
        .unwrap();
        assert_eq!(
            nested,
            Resolved::Note {
                root: root.canonicalize().unwrap(),
                path: root.join("Folder/Nested Note.md").canonicalize().unwrap(),
                fragment: Some("Nested".into()),
            }
        );
    }

    #[test]
    fn dotted_note_names_keep_the_full_basename_and_prefer_an_exact_match() {
        let dir = vault_fixture();
        let root = dir.path().join("My Vault");
        let ctx = context(&root, &[]);
        let exact = root.join("Folder/Release 1.2");
        let note = root.join("Folder/Release 1.2.md");
        let uri = "rustidian://open?file=Folder%2FRelease%201.2#Changes";
        std::fs::write(root.join("Folder/Release 1.md"), "different note").unwrap();
        assert!(resolve_str(uri, &ctx).is_err());
        for path in [note, exact] {
            std::fs::write(&path, "## Changes").unwrap();
            assert_eq!(
                resolve_str(uri, &ctx).unwrap(),
                Resolved::Note {
                    root: root.canonicalize().unwrap(),
                    path: path.canonicalize().unwrap(),
                    fragment: Some("Changes".into()),
                }
            );
        }
    }

    #[test]
    fn resolves_vault_only_to_folder() {
        let dir = vault_fixture();
        let root = dir.path().join("My Vault");
        let roots = vec![root.clone()];
        let ctx = context(&root, &roots);
        let resolved = resolve_str("rustidian://open?vault=My%20Vault", &ctx).unwrap();
        assert_eq!(
            resolved,
            Resolved::Vault {
                root: root.canonicalize().unwrap()
            }
        );
    }

    #[test]
    fn resolves_absolute_path() {
        let dir = vault_fixture();
        let root = dir.path().join("My Vault");
        let note = root.join("Folder/Nested Note.md");
        let roots = vec![root.clone()];
        let ctx = context(&root, &roots);
        let uri = format!(
            "obsidian://open?path={}",
            percent_encoding::utf8_percent_encode(
                note.to_str().unwrap(),
                percent_encoding::NON_ALPHANUMERIC
            )
        );
        let resolved = resolve_str(&uri, &ctx).unwrap();
        assert_eq!(
            resolved,
            Resolved::Note {
                root: root.canonicalize().unwrap(),
                path: note.canonicalize().unwrap(),
                fragment: None,
            }
        );
        let with_fragment = format!("{uri}#Nested");
        let resolved = resolve_str(&with_fragment, &ctx).unwrap();
        assert_eq!(
            resolved,
            Resolved::Note {
                root: root.canonicalize().unwrap(),
                path: note.canonicalize().unwrap(),
                fragment: Some("Nested".into()),
            }
        );
    }

    #[test]
    fn file_without_vault_uses_current_vault() {
        let dir = vault_fixture();
        let root = dir.path().join("My Vault");
        let roots = vec![root.clone()];
        let ctx = context(&root, &roots);
        let resolved = resolve_str("obsidian://open?file=Note", &ctx).unwrap();
        assert!(matches!(resolved, Resolved::Note { .. }));
    }

    #[cfg(unix)]
    #[test]
    fn relative_links_cannot_escape_through_symlinks_or_open_devices() {
        let dir = vault_fixture();
        let root = dir.path().join("My Vault");
        let roots = vec![root.clone()];
        let ctx = context(&root, &roots);
        let outside = dir.path().join("Outside.md");
        std::fs::write(&outside, "private").unwrap();
        std::os::unix::fs::symlink(&outside, root.join("Alias.md")).unwrap();
        for query in [
            "file=Alias",
            "path=Alias.md",
            "path=../Outside.md",
            "path=/dev/null",
        ] {
            assert!(resolve_str(&format!("rustidian://open?{query}"), &ctx).is_err());
        }
        assert!(resolve_str("rustidian://open?path=Note.md", &ctx).is_ok());
    }

    #[test]
    fn note_links_do_not_open_local_pages_in_the_browser() {
        let dir = vault_fixture();
        let root = dir.path().join("My Vault");
        let roots = vec![root.clone()];
        let ctx = context(&root, &roots);
        std::fs::write(root.join("Page.HTML"), "page").unwrap();
        assert!(resolve_str("rustidian://open?file=Page.HTML", &ctx).is_err());
        assert!(resolve_str("obsidian://open?path=Page.HTML", &ctx).is_err());
    }

    #[test]
    fn rejects_unknown_vault_missing_note_and_traversal() {
        let dir = vault_fixture();
        let root = dir.path().join("My Vault");
        let roots = vec![root.clone()];
        let ctx = context(&root, &roots);
        assert!(resolve_str("obsidian://open?vault=Other&file=Note", &ctx).is_err());
        assert!(resolve_str("obsidian://open?vault=My%20Vault&file=Missing", &ctx).is_err());
        assert!(resolve_str("obsidian://open?vault=My%20Vault&file=../escape", &ctx).is_err());
    }
}

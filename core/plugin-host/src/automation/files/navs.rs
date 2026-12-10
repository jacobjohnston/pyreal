//! The routes folder as RynthAi's nav picker lists it (`NavFileList.cs`), and the VirindiTank
//! routes left in other folders, where the picker can't see them (`StrayNavs.cs`).
//!
//! The list is the routes at the top of the folder first, then those in its subfolders as
//! `Folder/Hunt.nav`, three folders deep at most, each part sorted by name. The `Deleted` folder,
//! hidden and dot folders and folder links are passed over, and so are VirindiTank's
//! `--<character>_<server>.nav` state files in a subfolder, which a copied VirindiTank folder has
//! hundreds of. A stray route is a VirindiTank route at the top of a folder worth a look that the
//! routes folder has no file of that name for. Copying them in never writes over a route and
//! leaves the originals where they were.

use std::path::{Path, PathBuf};

use pyreal_client_runtime::platform::files;

/// How deep subfolders are looked into (`Nav/a/b/c/x.nav` is the deepest).
pub const MAX_DEPTH: usize = 3;

/// The most routes listed, so a whole Decal folder copied in can't flood the list.
pub const MAX_ENTRIES: usize = 2000;

/// Whether `name` is a `.nav` file's name.
fn is_nav(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("nav"))
}

/// VirindiTank's own `--<character>_<server>.nav`: the route a character last had
/// (`NavFileList.IsVTankStateFile`).
#[must_use]
pub fn is_state_file(name: &str) -> bool {
    name.starts_with("--")
}

/// A subfolder whose routes are listed (`NavFileList.ListsFolder`): not `Deleted`, not hidden,
/// a system folder or a dot folder, and not a link to another folder.
fn lists_folder(dir: &Path) -> bool {
    let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if name.is_empty() || name.starts_with('.') || name.eq_ignore_ascii_case(super::named::DELETED)
    {
        return false;
    }
    let Ok(meta) = std::fs::symlink_metadata(dir) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const HIDDEN: u32 = 0x2;
        const SYSTEM: u32 = 0x4;
        const REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & (HIDDEN | SYSTEM | REPARSE_POINT) != 0 {
            return false;
        }
    }
    true
}

/// The files and folders in `dir`, each sorted by name, any case.
fn entries(dir: &Path) -> (Vec<String>, Vec<PathBuf>) {
    let (mut navs, mut dirs) = (Vec::new(), Vec::new());
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.filter_map(Result::ok) {
            let Ok(name) = e.file_name().into_string() else {
                continue;
            };
            match e.file_type() {
                Ok(t) if t.is_dir() => dirs.push(e.path()),
                Ok(t) if t.is_file() && is_nav(&name) => navs.push(name),
                _ => {}
            }
        }
    }
    navs.sort_by_key(|n| n.to_lowercase());
    dirs.sort_by_key(|d| d.to_string_lossy().to_lowercase());
    (navs, dirs)
}

/// The routes in `dir` by file name, as the nav picker lists them (`NavFileList.List`): the
/// top of the folder, then each subfolder's as `Folder/Name.nav`.
#[must_use]
pub fn list(dir: &Path) -> Vec<String> {
    let (mut top, dirs) = entries(dir);
    let mut sub = Vec::new();
    for d in dirs {
        add_subfolder(dir, &d, 1, &mut sub);
    }
    sub.sort_by_key(|n| n.to_lowercase());
    top.extend(sub);
    top.truncate(MAX_ENTRIES);
    top
}

/// `NavFileList.AddSubfolders`: the routes in `dir` and below it, named from `root`.
fn add_subfolder(root: &Path, dir: &Path, depth: usize, into: &mut Vec<String>) {
    if depth > MAX_DEPTH || into.len() >= MAX_ENTRIES || !lists_folder(dir) {
        return;
    }
    let (navs, dirs) = entries(dir);
    let rel = dir
        .strip_prefix(root)
        .unwrap_or(dir)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/");
    for n in navs.into_iter().filter(|n| !is_state_file(n)) {
        into.push(format!("{rel}/{n}"));
        if into.len() >= MAX_ENTRIES {
            return;
        }
    }
    for d in dirs {
        add_subfolder(root, &d, depth + 1, into);
    }
}

/// What a typed route name names in a list from [`list`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// This route.
    One(String),
    /// Two subfolders or more have a route of that name: the player says which.
    Many(Vec<String>),
    None,
}

/// The route of `names` that `/ra nav load <typed>` means (`NavFileList.Find`): the entry
/// itself, any case, with `\` or `/`, with or without `.nav`; else, for a name with no folder,
/// the only subfolder entry with that file name.
#[must_use]
pub fn find(names: &[String], typed: &str) -> Found {
    let want = typed
        .trim()
        .trim_matches('"')
        .trim()
        .replace('\\', "/")
        .trim_matches('/')
        .to_lowercase();
    if want.is_empty() {
        return Found::None;
    }
    let want = want.strip_suffix(".nav").unwrap_or(&want).to_owned();
    let stem = |n: &str| {
        let l = n.to_lowercase();
        l.strip_suffix(".nav").unwrap_or(&l).to_owned()
    };
    if let Some(n) = names.iter().find(|n| stem(n) == want) {
        return Found::One(n.clone());
    }
    if want.contains('/') {
        return Found::None;
    }
    let same: Vec<String> = names
        .iter()
        .filter(|n| n.rsplit_once('/').is_some_and(|(_, f)| stem(f) == want))
        .cloned()
        .collect();
    match same.len() {
        0 => Found::None,
        1 => Found::One(same[0].clone()),
        _ => Found::Many(same),
    }
}

/// A VirindiTank route outside the routes folder (`StrayNav`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stray {
    pub path: PathBuf,
    pub folder: PathBuf,
    /// Its file name without `.nav`.
    pub name: String,
}

/// What copying the stray routes did (`StrayCopyResult`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Copied {
    pub copied: usize,
    pub already_there: usize,
    pub failed: usize,
    pub first_error: String,
}

/// The folders a player moving VirindiTank routes over may have put them in, for the routes
/// folder `routes` of the suite `f`: the suite folder, the server's folder, a `Nav` folder at the
/// top of the suite, the settings folder, and RynthNav's map data folder (as
/// `StrayNavs.CandidateFolders` finds it: the `RYNTHNAV_NAVDATA` variable, else its default).
/// Never the routes folder. Each folder once.
#[must_use]
pub fn candidate_folders(f: &super::layout::Files, nav_data_env: Option<&str>) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = Vec::new();
    let mut add = |d: Option<PathBuf>| {
        if let Some(d) = d.filter(|d| d.is_absolute()) {
            if !list.iter().any(|h| same_dir(h, &d)) {
                list.push(d);
            }
        }
    };
    add(nav_data_env
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from));
    // RynthNav's own default; the tests leave the machine's folders alone.
    if !cfg!(test) {
        add(Some(PathBuf::from(r"C:\Games\RynthCore\NavData")));
    }
    add(Some(f.root.clone()));
    add(Some(f.server_dir()));
    add(Some(f.root.join("Nav")));
    add(f.settings_dir().map(Path::to_path_buf));
    list
}

fn same_dir(a: &Path, b: &Path) -> bool {
    a.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches(['\\', '/']))
}

fn inside(dir: &Path, parent: &Path) -> bool {
    let d = dir.to_string_lossy().replace('\\', "/").to_lowercase();
    let p = parent.to_string_lossy().replace('\\', "/").to_lowercase();
    let p = p.trim_end_matches('/');
    d.trim_end_matches('/') == p || d.starts_with(&format!("{p}/"))
}

/// Whether the file's first line is a VirindiTank route's header (`StrayNavs.IsVTankNav`).
fn is_vtank_nav(path: &Path) -> bool {
    files::read(path).is_ok_and(|b| {
        let text = String::from_utf8_lossy(&b[..b.len().min(256)]).to_lowercase();
        text.lines()
            .next()
            .is_some_and(|l| l.contains("utank2 nav"))
    })
}

/// The VirindiTank routes at the top of each of `folders` that `routes` has no file of that name
/// for (`StrayNavs.Find`). State files are left out, and a folder inside `routes` is passed over.
#[must_use]
pub fn strays(folders: &[PathBuf], routes: &Path) -> Vec<Stray> {
    let mut found = Vec::new();
    for folder in folders {
        if inside(folder, routes) {
            continue;
        }
        let (navs, _) = entries(folder);
        for n in navs {
            if is_state_file(&n) {
                continue;
            }
            let path = folder.join(&n);
            if !is_vtank_nav(&path) {
                continue;
            }
            let name = n[..n.len() - 4].to_owned();
            if files::exists(&routes.join(format!("{name}.nav"))) {
                continue;
            }
            found.push(Stray {
                path,
                folder: folder.clone(),
                name,
            });
        }
    }
    found
}

/// `strays` copied into the top of `routes` (`StrayNavs.CopyInto`). A name the routes folder
/// already has is left alone and counted; the originals stay where they were.
#[must_use]
pub fn copy_into(strays: &[Stray], routes: &Path) -> Copied {
    let mut r = Copied::default();
    let mut taken: Vec<String> = Vec::new();
    for s in strays {
        let target = routes.join(format!("{}.nav", s.name));
        let key = s.name.to_lowercase();
        if taken.contains(&key) || files::exists(&target) {
            r.already_there += 1;
            continue;
        }
        taken.push(key);
        let done = files::read(&s.path)
            .map_err(|e| format!("{}: {e}", s.path.display()))
            .and_then(|b| super::layout::write_file(&target, &b));
        match done {
            Ok(()) => r.copied += 1,
            Err(e) => {
                r.failed += 1;
                if r.first_error.is_empty() {
                    r.first_error = e;
                }
            }
        }
    }
    r
}

/// The line that says where the stray routes are and where they go (`StrayNavs.Notice`), or
/// empty when there are none: the folder with the most of them, and how many other folders.
#[must_use]
pub fn notice(strays: &[Stray], routes: &Path) -> String {
    if strays.is_empty() {
        return String::new();
    }
    let mut by_folder: Vec<(PathBuf, usize)> = Vec::new();
    for s in strays {
        match by_folder.iter_mut().find(|(f, _)| same_dir(f, &s.folder)) {
            Some(e) => e.1 += 1,
            None => by_folder.push((s.folder.clone(), 1)),
        }
    }
    let (top, top_count) = by_folder
        .iter()
        .fold((PathBuf::new(), 0), |(bf, bn), (f, n)| {
            if *n > bn {
                (f.clone(), *n)
            } else {
                (bf, bn)
            }
        });
    let what = if strays.len() == 1 {
        "1 .nav route is".to_owned()
    } else {
        format!("{} .nav routes are", strays.len())
    };
    let others = by_folder.len() - 1;
    let place = match others {
        0 => format!("in {}", top.display()),
        1 => format!("in {} ({top_count}) and 1 other folder", top.display()),
        n => format!("in {} ({top_count}) and {n} other folders", top.display()),
    };
    let nav_data = top
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("NavData"));
    format!(
        "{what} {place}{}, so the route list doesn't show {}. Routes go in {} (subfolders are fine). /ra nav import copies them there.",
        if nav_data {
            " (the map data folder)"
        } else {
            ""
        },
        if strays.len() == 1 { "it" } else { "them" },
        routes.display()
    )
}

/// The line after a copy (`StrayNavs.CopyReply`), for `/ra nav import`.
#[must_use]
pub fn copy_reply(r: &Copied, routes: &Path) -> String {
    if r.copied == 0 && r.already_there == 0 && r.failed == 0 {
        return format!(
            "No .nav routes outside the routes folder to copy. The route list shows {} and its subfolders.",
            routes.display()
        );
    }
    let mut parts = Vec::new();
    if r.copied > 0 {
        parts.push(format!(
            "Copied {} into {}. {} in the route list now, and the originals are still where they were",
            if r.copied == 1 {
                "1 route".to_owned()
            } else {
                format!("{} routes", r.copied)
            },
            routes.display(),
            if r.copied == 1 { "It is" } else { "They are" }
        ));
    }
    if r.already_there > 0 {
        parts.push(format!(
            "{} left alone because the routes folder has a route of that name",
            r.already_there
        ));
    }
    if r.failed > 0 {
        parts.push(format!(
            "{} could not be copied: {}",
            r.failed, r.first_error
        ));
    }
    parts.join(". ") + "."
}

#[cfg(test)]
mod tests {
    use super::{copy_into, find, is_state_file, list, strays, Found, MAX_DEPTH};

    fn scratch(what: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("pyreal-navs-{what}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("scratch");
        d
    }

    fn nav(path: &std::path::Path) {
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
        std::fs::write(path, "uTank2 NAV 1.2\r\n1\r\n0\r\n").expect("writes");
    }

    #[test]
    fn the_list_has_the_top_first_then_subfolders_without_state_files_or_deleted() {
        // NavFolderTests: the top of the folder, then "Folder/Name", sorted; not Deleted, dot
        // folders, state files in a subfolder, or what lies deeper than three folders.
        let root = scratch("list");
        nav(&root.join("Zeta.nav"));
        nav(&root.join("alpha.nav"));
        nav(&root.join("--Top_State.nav"));
        nav(&root.join("VirindiTank").join("Hive Loop.nav"));
        nav(&root.join("VirindiTank").join("--Mira_Thistledown.nav"));
        nav(&root.join("Deleted").join("Old.nav"));
        nav(&root.join(".git").join("Hidden.nav"));
        nav(&root.join("a").join("b").join("c").join("Deep.nav"));
        nav(&root
            .join("a")
            .join("b")
            .join("c")
            .join("d")
            .join("Deeper.nav"));
        std::fs::write(root.join("notes.txt"), "x").expect("writes");
        let names = list(&root);
        assert_eq!(
            names,
            [
                "--Top_State.nav",
                "alpha.nav",
                "Zeta.nav",
                "a/b/c/Deep.nav",
                "VirindiTank/Hive Loop.nav"
            ]
        );
        assert_eq!(MAX_DEPTH, 3);
        assert!(list(&root.join("missing")).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_typed_name_finds_its_route_in_a_subfolder_unless_two_have_it() {
        let names: Vec<String> = [
            "Hunt.nav",
            "VirindiTank/Hive Loop.nav",
            "A/Same.nav",
            "B/Same.nav",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        let one = |s: &str| Found::One(s.to_owned());
        assert_eq!(
            find(&names, "VirindiTank\\Hive Loop"),
            one("VirindiTank/Hive Loop.nav")
        );
        assert_eq!(
            find(&names, "virinditank/hive loop"),
            one("VirindiTank/Hive Loop.nav")
        );
        assert_eq!(find(&names, "Hive Loop"), one("VirindiTank/Hive Loop.nav"));
        assert_eq!(
            find(&names, "same"),
            Found::Many(vec!["A/Same.nav".into(), "B/Same.nav".into()])
        );
        assert_eq!(find(&names, "Hunt"), one("Hunt.nav"));
        assert_eq!(find(&names, "hunt.nav"), one("Hunt.nav"));
        assert_eq!(find(&names, "Nope"), Found::None);
        assert_eq!(find(&names, "Other\\Hive Loop"), Found::None);
        assert!(is_state_file("--Mira_Thistledown.nav"));
    }

    #[test]
    fn stray_routes_are_found_and_copied_in_without_writing_over_one() {
        let root = scratch("strays");
        let routes = root.join("Nav");
        let other = root.join("NavData");
        nav(&other.join("Hunt.nav"));
        nav(&other.join("Kept.nav"));
        nav(&other.join("--State.nav"));
        std::fs::write(other.join("Fake.nav"), "not a route").expect("writes");
        nav(&routes.join("Kept.nav"));
        let found = strays(&[other.clone(), routes.clone()], &routes);
        let names: Vec<&str> = found.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Hunt"]);
        let notice = super::notice(&found, &routes);
        assert!(notice.starts_with("1 .nav route is in "), "{notice}");
        assert!(notice.contains("(the map data folder)"), "{notice}");
        let r = copy_into(&found, &routes);
        assert_eq!((r.copied, r.already_there, r.failed), (1, 0, 0));
        assert!(routes.join("Hunt.nav").exists() && other.join("Hunt.nav").exists());
        let again = copy_into(&found, &routes);
        assert_eq!(again.already_there, 1);
        assert!(super::copy_reply(&again, &routes).contains("left alone"));
        assert!(strays(&[other], &routes).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}

//! the list of all apps: under headings, with the folders of the Start menu among them
use std::collections::BTreeMap;

/// one place in the list, with the ids of the apps
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    App(String),
    Folder(String, Vec<String>),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub heading: String,
    pub entries: Vec<Entry>,
}

/// The shell can include the shortcut extension in the display name.
pub fn shortcut_name(name: &str) -> &str {
    name.rsplit_once('.').filter(|(stem, ext)| !stem.is_empty() && ext.eq_ignore_ascii_case("lnk")).map_or(name, |(stem, _)| stem)
}

/// apps (id, name and folder) that are sorted by such a key, each under the heading of its name
pub fn grouped<K: Ord>(apps: &[(&str, &str, &str)], key: impl Fn(&str) -> K, heading: impl Fn(&str) -> String) -> Vec<Group> {
    let mut folders = BTreeMap::<&str, Vec<String>>::new();
    for (id, _, folder) in apps.iter().filter(|a| !a.2.is_empty()) {
        folders.entry(folder).or_default().push(id.to_string());
    }
    // One app alone needs no folder around it
    folders.retain(|_, inside| inside.len() > 1);
    let mut all: Vec<_> = apps.iter().filter(|a| !folders.contains_key(a.2)).map(|a| (a.1, Entry::App(a.0.into()))).collect();
    all.extend(folders.into_iter().map(|(name, inside)| (name, Entry::Folder(name.into(), inside))));
    all.sort_by_cached_key(|e| key(e.0));
    let mut groups = Vec::<Group>::new();
    for (name, entry) in all {
        let heading = heading(name);
        match groups.iter_mut().find(|g| g.heading == heading) {
            Some(g) => g.entries.push(entry),
            None => groups.push(Group { heading, entries: vec![entry] }),
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    /// (every app has its name as its id)
    fn list(apps: &[(&str, &str)]) -> Vec<String> {
        let apps: Vec<_> = apps.iter().map(|a| (a.0, a.0, a.1)).collect();
        let first = |n: &str| n.chars().next().map_or(String::new(), |c| if c.is_numeric() { '#' } else { c.to_ascii_uppercase() }.into());
        let entry = |e: &Entry| match e {
            Entry::App(id) => id.clone(),
            Entry::Folder(name, inside) => format!("{name} ({})", inside.join(", ")),
        };
        grouped(&apps, str::to_lowercase, first).iter().map(|g| format!("{}: {}", g.heading, g.entries.iter().map(entry).collect::<Vec<_>>().join(", "))).collect()
    }

    #[test]
    fn only_the_last_shortcut_suffix_is_hidden() {
        for (name, shown) in [("foobar2000.lnk", "foobar2000"), ("程式.2.LNK", "程式.2"), ("A.lnk.bak", "A.lnk.bak"), (".lnk", ".lnk"), ("Notepad", "Notepad")] {
            assert_eq!(shortcut_name(name), shown);
        }
    }
    #[test]
    fn apps_stand_under_their_letters() {
        assert_eq!(list(&[("3D Viewer", ""), ("7zip", ""), ("Calculator", ""), ("camera", ""), ("Mail", "")]), ["#: 3D Viewer, 7zip", "C: Calculator, camera", "M: Mail"]);
        assert!(list(&[]).is_empty());
    }
    #[test]
    fn a_folder_stands_under_the_letter_of_its_own_name() {
        let apps = [("Calculator", ""), ("Event Viewer", "Windows Tools"), ("Notes", ""), ("Services", "Windows Tools"), ("Weather", ""), ("Word", ""), ("Zoo", "")];
        assert_eq!(list(&apps), ["C: Calculator", "N: Notes", "W: Weather, Windows Tools (Event Viewer, Services), Word", "Z: Zoo"]);
    }
    #[test]
    fn an_app_alone_in_its_folder_stands_for_itself() {
        assert_eq!(list(&[("Editor", "Some Company"), ("Notes", ""), ("Player", "Another Company")]), ["E: Editor", "N: Notes", "P: Player"]);
    }
    #[test]
    fn a_folder_has_a_place_of_its_own_beside_an_app_of_the_same_name() {
        assert_eq!(list(&[("a", "Zebra"), ("b", "Zebra"), ("Zebra", ""), ("zoo", "")]), ["Z: Zebra, Zebra (a, b), zoo"]);
    }
    #[test]
    fn no_heading_comes_twice() {
        // As with writings that Windows has no heading for, which come at several places
        let heading = |n: &str| if n.is_ascii() { n.into() } else { String::new() };
        let names = ["é", "f", "ø"].map(|n| (n, n, ""));
        let groups = grouped(&names, |n| names.iter().position(|a| a.0 == n), heading);
        assert_eq!(groups.iter().map(|g| (g.heading.as_str(), g.entries.len())).collect::<Vec<_>>(), [("", 2), ("f", 1)]);
    }
}

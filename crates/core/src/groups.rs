//! apps that the Start menu of Windows keeps in folders
use std::collections::BTreeMap;

/// one place in the list, with the numbers of the apps
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry<'a> {
    App(usize),
    Folder(&'a str, Vec<usize>),
}

/// apps (name and folder) that are sorted by such a key, with their folders among them
pub fn grouped<'a, K: Ord>(apps: &[(&'a str, &'a str)], key: impl Fn(&str) -> K) -> Vec<Entry<'a>> {
    let mut folders = BTreeMap::<&str, Vec<usize>>::new();
    for (i, (_, folder)) in apps.iter().enumerate().filter(|(_, a)| !a.1.is_empty()) {
        folders.entry(folder).or_default().push(i);
    }
    // One app alone needs no folder around it
    folders.retain(|_, inside| inside.len() > 1);
    let mut all: Vec<_> = apps.iter().enumerate().filter(|(_, a)| !folders.contains_key(a.1)).map(|(i, a)| (a.0, Entry::App(i))).collect();
    for (f, inside) in folders {
        let own = key(f);
        let at = all.partition_point(|(name, _)| key(name) <= own);
        all.insert(at, (f, Entry::Folder(f, inside)));
    }
    all.into_iter().map(|e| e.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn grouped<'a>(apps: &[(&'a str, &'a str)]) -> Vec<Entry<'a>> {
        super::grouped(apps, str::to_lowercase)
    }

    #[test]
    fn folders_stand_among_the_apps_by_their_names() {
        let apps = [("Calculator", ""), ("Event Viewer", "Windows Tools"), ("Notes", ""), ("Services", "Windows Tools"), ("Zoo", "")];
        assert_eq!(grouped(&apps), [Entry::App(0), Entry::App(2), Entry::Folder("Windows Tools", vec![1, 3]), Entry::App(4)]);
    }
    #[test]
    fn an_app_alone_in_its_folder_stands_for_itself() {
        let apps = [("Editor", "Some Company"), ("Notes", ""), ("Player", "Another Company")];
        assert_eq!(grouped(&apps), [Entry::App(0), Entry::App(1), Entry::App(2)]);
    }
    #[test]
    fn folders_are_sorted_like_the_apps() {
        let apps = [("a", "Zebra"), ("b", "Zebra"), ("c", ""), ("d", "east"), ("e", "east"), ("east", ""), ("f", "")];
        assert_eq!(grouped(&apps), [Entry::App(2), Entry::App(5), Entry::Folder("east", vec![3, 4]), Entry::App(6), Entry::Folder("Zebra", vec![0, 1])]);
    }
    #[test]
    fn without_folders_nothing_changes() {
        assert_eq!(grouped(&[("One", ""), ("Two", "")]), [Entry::App(0), Entry::App(1)]);
        assert!(grouped(&[]).is_empty());
    }
}

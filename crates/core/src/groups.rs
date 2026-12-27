//! apps that the Start menu of Windows keeps in folders
use crate::search::key;
use std::collections::BTreeMap;

/// one place in the list, with the numbers of the apps
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry<'a> {
    App(usize),
    Folder(&'a str, Vec<usize>),
}

/// apps (name and folder, in the order of the names) with their folders among them
pub fn grouped<'a>(apps: &[(&'a str, &'a str)]) -> Vec<Entry<'a>> {
    let mut folders = BTreeMap::<&str, Vec<usize>>::new();
    for (i, (_, folder)) in apps.iter().enumerate().filter(|(_, a)| !a.1.is_empty()) {
        folders.entry(folder).or_default().push(i);
    }
    // One app alone needs no folder around it
    folders.retain(|_, inside| inside.len() > 1);
    let mut all: Vec<_> = apps.iter().enumerate().filter(|(_, a)| !folders.contains_key(a.1)).map(|(i, a)| (key(a.0), Entry::App(i))).collect();
    all.extend(folders.into_iter().map(|(f, inside)| (key(f), Entry::Folder(f, inside))));
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all.into_iter().map(|e| e.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn case_and_accents_do_not_count() {
        let apps = [("a first", "édition"), ("b second", "édition"), ("Dune", ""), ("east", "")];
        assert_eq!(grouped(&apps), [Entry::App(2), Entry::App(3), Entry::Folder("édition", vec![0, 1])]);
    }
    #[test]
    fn without_folders_nothing_changes() {
        assert_eq!(grouped(&[("One", ""), ("Two", "")]), [Entry::App(0), Entry::App(1)]);
        assert!(grouped(&[]).is_empty());
    }
}

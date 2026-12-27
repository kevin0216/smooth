//! Finding files through the index Windows already keeps. Nothing is indexed here.
use smooth_core::search::{patterns, typos};
use windows::core::*;
use windows::Storage::Search::*;
use windows::Storage::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub name: String,
    pub path: String,
    pub folder: bool,
}

/// Files and folders under the user's profile whose name contains every word of `query`.
pub fn search(query: &str, max: usize) -> Result<Vec<Hit>> {
    let Some((home, names)) = home().zip(names(query)) else { return Ok(vec![]) };
    find(&home, &names, max)
}
/// The same everywhere else, for those who let Windows index more than their own folders. A disk it does not index has
/// nothing to say, and says so at once.
pub fn elsewhere(query: &str, max: usize) -> Vec<Hit> {
    let Some((home, names)) = home().zip(names(query)) else { return vec![] };
    let filter = format!("{names} AND NOT System.ItemPathDisplay:~<\"{home}\\\"");
    let mut out = vec![];
    for disk in crate::stats::fixed() {
        if out.len() < max {
            out.extend(find(&format!("{disk}:\\"), &filter, max - out.len()).unwrap_or_default());
        }
    }
    out
}

/// Files and folders under the user's profile that may be meant if something was mistyped or left out.
pub fn similar(query: &str, max: usize) -> Vec<Hit> {
    let words = words(query);
    let one = |w: &String| {
        let mut like: Vec<String> = patterns(w).iter().map(|p| format!("System.FileName:~\"{p}\"")).collect();
        // An abbreviation begins like the name, otherwise there are too many
        if words.len() == 1 && w.chars().count() > 2 {
            like.push(format!("System.FileName:~\"{}\"", w.chars().map(|c| format!("{c}*")).collect::<String>()));
        }
        like.push(format!("System.FileName:~=\"{w}\""));
        format!("({})", like.join(" OR "))
    };
    // More of them are a question for the web
    let (Some(home), 1..=3) = (home(), words.len()) else { return vec![] };
    let filter = words.iter().map(one).collect::<Vec<_>>().join(" AND ");
    let (mut v, query) = (find(&home, &filter, 5 * max).unwrap_or_default(), words.join(" "));
    v.retain(|h| typos(&query, &h.name).is_some());
    v.sort_by_key(|h| typos(&query, &h.name));
    v.truncate(max);
    v
}

/// What programs keep for themselves, and shortcuts to apps, which are found as apps.
const OF_NO_USE: [&str; 2] = [r"\AppData\", r"\Start Menu\"];

fn home() -> Option<String> {
    std::env::var("USERPROFILE").ok().filter(|h| !h.is_empty())
}
/// The question to the index: every word somewhere in the name.
fn names(query: &str) -> Option<String> {
    let words = words(query);
    (!words.is_empty()).then(|| words.iter().map(|w| format!("System.FileName:~=\"{w}\"")).collect::<Vec<_>>().join(" AND "))
}
fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(|w| w.replace(['"', '*', '?', '(', ')', ':'], "")).filter(|w| !w.is_empty()).collect()
}
fn find(dir: &str, filter: &str, max: usize) -> Result<Vec<Hit>> {
    let o = QueryOptions::new()?;
    o.SetFolderDepth(FolderDepth::Deep)?;
    o.SetIndexerOption(IndexerOption::OnlyUseIndexer)?;
    o.SetUserSearchFilter(&HSTRING::from(filter))?;
    let sort = o.SortOrder()?;
    sort.Clear()?;
    sort.Append(&SortEntry { PropertyName: h!("System.DateModified").clone(), AscendingOrder: false })?;
    let dir = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir))?.join()?;
    let items = dir.CreateItemQueryWithOptions(&o)?.GetItemsAsync(0, max as u32)?.join()?;
    Ok(items
        .into_iter()
        .filter_map(|i| Some(Hit { name: i.Name().ok()?.to_string(), path: i.Path().ok()?.to_string(), folder: i.IsOfType(StorageItemTypes::Folder).unwrap_or(false) }))
        .filter(|h| !h.path.is_empty() && !OF_NO_USE.iter().any(|p| h.path.contains(p)))
        .collect())
}

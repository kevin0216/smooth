//! how Windows sorts names, and the headings it has for them
use crate::apps::App;
use smooth_core::config::Order;
use smooth_core::groups::{grouped, Group};
use smooth_core::search::chinese;
use windows::core::*;
use windows::Globalization::Collation::CharacterGroupings;
use windows::Win32::Foundation::LPARAM;
use windows::Win32::Globalization::{LCMapStringEx, LCMAP_SORTKEY, NORM_IGNORECASE, NORM_IGNOREKANATYPE, NORM_IGNOREWIDTH, NORM_LINGUISTIC_CASING, SORT_DIGITSASNUMBERS};

/// sort apps, and give the list as Windows shows it, with or without their folders (`hidden`: ids of those it leaves out)
pub fn arrange(apps: &mut [App], order: Order, folders: bool, hidden: &[String]) -> Vec<Group> {
    let (key, headings) = (|n: &str| sort_key(n, order), Headings::new(order));
    apps.sort_by_cached_key(|a| key(&a.name));
    let shown = apps.iter().filter(|a| !hidden.contains(&a.id));
    let shown: Vec<_> = shown.map(|a| (a.id.as_str(), a.name.as_str(), if folders { a.folder.as_str() } else { "" })).collect();
    grouped(&shown, key, |n| headings.of(n))
}

/// what names are sorted by: as in the region of the user, but those in Chinese characters come last and in this order
/// (Windows has Korean names among them)
fn sort_key(name: &str, order: Order) -> (bool, Vec<u8>) {
    let last = name.starts_with(chinese);
    let by = match order {
        Order::Strokes if last => w!("zh-TW"),
        Order::Pinyin if last => w!("zh-CN"),
        Order::Zhuyin if last => w!("zh-TW_pronun"),
        Order::Japanese if last => w!("ja-JP"),
        _ => PCWSTR::null(),
    };
    let how = LCMAP_SORTKEY | (NORM_IGNORECASE | NORM_LINGUISTIC_CASING | NORM_IGNOREWIDTH | NORM_IGNOREKANATYPE | SORT_DIGITSASNUMBERS).0;
    let wide: Vec<u16> = name.encode_utf16().collect();
    let map = |to: Option<&mut [u16]>| unsafe { LCMapStringEx(by, how, &wide, to, None, None, LPARAM(0)) }.max(0) as usize;
    // The length is that of the key in bytes, so half of the characters stay empty
    let mut key = vec![0; map(None)];
    let n = map(Some(&mut key));
    (last, key.iter().flat_map(|c| c.to_le_bytes()).take(n).collect())
}

/// the signs of Zhuyin, each with the first character under it (Windows has this table too, but does not hand it out)
const ZHUYIN: &str = "ㄅ八ㄆ夿ㄇ㕰ㄈ伐ㄉ耷ㄊ他ㄋ䢷ㄌ㕇ㄍ旮ㄎ咖ㄏ𨉣ㄐ几ㄑ七ㄒ㲸ㄓ㞢ㄔ㰞ㄕ尸ㄖ入ㄗ仔ㄘ𡰾ㄙ厶ㄚ吖ㄛ喔ㄜ㚳ㄞ哀ㄠ凹ㄡ欧ㄢ安ㄣ㤙ㄤ𩨺ㄥ鞥ㄦ而ㄧ一ㄨ𣱴ㄩ㝼";

/// the headings of Windows for such a list
struct Headings {
    letters: Option<CharacterGroupings>,
    korean: Option<CharacterGroupings>,
    chinese: Option<CharacterGroupings>,
    zhuyin: Vec<(char, (bool, Vec<u8>))>,
}
impl Headings {
    fn new(order: Order) -> Headings {
        let chinese = match order {
            Order::Windows | Order::Zhuyin => CharacterGroupings::new(),
            Order::Strokes => CharacterGroupings::Create(h!("zh-TW")),
            Order::Pinyin => CharacterGroupings::Create(h!("zh-CN")),
            Order::Japanese => CharacterGroupings::Create(h!("ja-JP")),
        };
        let signs: Vec<char> = if order == Order::Zhuyin { ZHUYIN.chars().collect() } else { vec![] };
        Headings {
            letters: CharacterGroupings::new().ok(),
            korean: CharacterGroupings::Create(h!("ko-KR")).ok(),
            chinese: chinese.ok(),
            zhuyin: signs.chunks(2).map(|c| (c[0], sort_key(&c[1].to_string(), order))).collect(),
        }
    }
    fn of(&self, name: &str) -> String {
        let by = match name.chars().next() {
            Some(c) if chinese(c) && !self.zhuyin.is_empty() => {
                let key = sort_key(name, Order::Zhuyin);
                let n = self.zhuyin.partition_point(|z| z.1 <= key);
                return self.zhuyin[..n].last().map_or(String::new(), |z| z.0.into());
            }
            Some(c) if chinese(c) => &self.chinese,
            Some('ㄱ'..='ㆎ' | '가'..='힣') => &self.korean,
            _ => &self.letters,
        };
        by.as_ref().and_then(|w| w.Lookup(&HSTRING::from(name)).ok()).map_or(String::new(), |h| h.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sorted<'a>(names: &[&'a str], order: Order) -> Vec<&'a str> {
        let mut v = names.to_vec();
        v.sort_by_cached_key(|n| sort_key(n, order));
        v
    }
    fn headings(names: &[&str], order: Order) -> String {
        let h = Headings::new(order);
        names.iter().map(|n| h.of(n)).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn letters_come_first_and_go_by_the_alphabet() {
        let names = ["設定", "zoo", "カメラ", "Édition", "10 apps", "Dune", "east", "2 apps", "かな", ""];
        for order in Order::ALL {
            assert_eq!(sorted(&names, *order), ["", "2 apps", "10 apps", "Dune", "east", "Édition", "zoo", "かな", "カメラ", "設定"], "{order:?}");
        }
    }
    #[test]
    fn chinese_characters_go_by_strokes_or_sound() {
        let names = ["中", "安", "人", "包", "一", "大"];
        assert_eq!(sorted(&names, Order::Strokes).concat(), "一人大中包安");
        assert_eq!(sorted(&names, Order::Pinyin).concat(), "安包大人一中");
        assert_eq!(sorted(&names, Order::Zhuyin).concat(), "包大中人安一");
        assert_eq!(sorted(&names, Order::Japanese).concat(), "安一人大中包");
    }
    #[test]
    fn korean_names_are_not_among_chinese_characters() {
        let names = ["一", "사진", "龍", "가방", "丁", "날씨"];
        for order in Order::ALL {
            assert_eq!(sorted(&names, *order)[..3], ["가방", "날씨", "사진"], "{order:?}");
            assert_eq!(headings(&["가방", "날씨", "사진"], *order), "ㄱ ㄴ ㅅ", "{order:?}");
        }
    }
    #[test]
    fn the_first_character_decides_about_the_heading() {
        for order in Order::ALL {
            assert_eq!(headings(&["3D Viewer", "mail", "Édition", "Ｚｏｏ", "Visual Studio 工具", "すべての画面", "ペイント"], *order), "# M E Z V す へ", "{order:?}");
        }
    }
    #[test]
    fn the_headings_go_with_the_order() {
        let names = ["一", "中文", "安裝"];
        assert_eq!(headings(&names, Order::Strokes), "1筆 4筆 6筆");
        assert_eq!(headings(&names, Order::Pinyin), "拼音Y 拼音Z 拼音A");
        assert_eq!(headings(&names, Order::Zhuyin), "ㄧ ㄓ ㄢ");
        assert_eq!(headings(&names, Order::Japanese), "漢字 漢字 漢字");
    }
    #[test]
    fn every_sign_of_zhuyin_is_the_heading_of_its_first_character() {
        let (h, signs) = (Headings::new(Order::Zhuyin), ZHUYIN.chars().collect::<Vec<_>>());
        assert_eq!(signs.len(), 70);
        assert!(h.zhuyin.is_sorted_by_key(|z| &z.1));
        for c in signs.chunks(2) {
            assert_eq!(h.of(&c[1].to_string()), c[0].to_string());
        }
    }
    #[test]
    fn folders_stand_in_the_list_only_where_they_are_wanted() {
        let app = |name: &str, folder: &str| App { id: name.into(), name: name.into(), folder: folder.into(), ..Default::default() };
        let mut apps = [app("Services", "Windows Tools"), app("記事本", ""), app("Event Viewer", "Windows Tools"), app("Word", "")];
        let count = |v: Vec<Group>| v.iter().map(|g| format!("{} {}", g.heading, g.entries.len())).collect::<Vec<_>>().join(", ");
        assert_eq!(count(arrange(&mut apps, Order::Strokes, true, &[])), "W 2, 10筆 1");
        assert_eq!(count(arrange(&mut apps, Order::Strokes, false, &[])), "E 1, S 1, W 1, 10筆 1");
        assert_eq!(count(arrange(&mut apps, Order::Strokes, true, &["Services".into()])), "E 1, W 1, 10筆 1", "the other one is alone in its folder now");
        assert_eq!(apps.map(|a| a.name), ["Event Viewer", "Services", "Word", "記事本"]);
    }
}

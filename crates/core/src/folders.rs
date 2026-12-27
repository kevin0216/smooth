//! folders beside the power button of Start
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Folder {
    Settings,
    Explorer,
    Documents,
    Downloads,
    Music,
    Pictures,
    Videos,
    Network,
    Personal,
}

impl Folder {
    /// in the order of Windows' settings
    pub const ALL: [Folder; 9] = [Folder::Settings, Folder::Explorer, Folder::Documents, Folder::Downloads, Folder::Music, Folder::Pictures, Folder::Videos, Folder::Network, Folder::Personal];

    /// what Windows' own Start knows it by
    fn id(self) -> u128 {
        match self {
            Folder::Settings => 0x52730886_51aa_4243_9f7b_2776584659d4,
            Folder::Explorer => 0x148a24bc_d60c_4289_a080_6ed9bba24882,
            Folder::Documents => 0x2d34d5ce_fa5a_4543_82f2_22e6eaf7773c,
            Folder::Downloads => 0xe367b32f_89de_4355_bfce_61f37b18a937,
            Folder::Music => 0xb00b0620_7f51_4c32_aa1e_34cc547f7315,
            Folder::Pictures => 0x383f07a0_e80a_4c80_b05a_86db845dbc4d,
            Folder::Videos => 0x42b3a5c5_7d86_42f4_80a4_93faca7a88b5,
            Folder::Network => 0xfe758144_080d_42ae_8bda_34ed97b66394,
            Folder::Personal => 0x74bdb04a_f94a_4f68_8bd6_4398071da8bc,
        }
    }

    /// address that opens it
    pub fn address(self) -> &'static str {
        match self {
            Folder::Settings => "ms-settings:",
            Folder::Explorer => "explorer.exe",
            Folder::Documents => "shell:Personal",
            Folder::Downloads => "shell:Downloads",
            Folder::Music => "shell:My Music",
            Folder::Pictures => "shell:My Pictures",
            Folder::Videos => "shell:My Video",
            Folder::Network => "shell:NetworkPlacesFolder",
            Folder::Personal => "shell:UsersFilesFolder",
        }
    }
}

/// those Windows shows in its own Start (`list`: one id after the other, as in the registry)
pub fn listed(list: &[u8]) -> Vec<Folder> {
    let ids: Vec<u128> = list.as_chunks::<16>().0.iter().map(id).collect();
    Folder::ALL.into_iter().filter(|f| ids.contains(&f.id())).collect()
}

/// the first three parts of an id are little-endian
fn id(b: &[u8; 16]) -> u128 {
    let mut b = *b;
    b[..4].reverse();
    b[4..6].reverse();
    b[6..8].reverse();
    u128::from_be_bytes(b)
}

/// those Start shows, from the power button outwards: the own choice, or else that of Windows
pub fn shown(own: Option<&[Folder]>, windows: &[Folder]) -> Vec<Folder> {
    // The settings were there before anybody could choose
    let chosen = |f: &Folder| own.map_or(*f == Folder::Settings || windows.contains(f), |v| v.contains(f));
    // As in Windows, where all but the first two can be read from left to right
    let (near, far) = Folder::ALL.split_at(2);
    near.iter().chain(far.iter().rev()).copied().filter(chosen).collect()
}

#[cfg(test)]
mod tests {
    use super::Folder::*;
    use super::*;

    const WINDOWS: [u8; 48] = [
        0x86, 0x08, 0x73, 0x52, 0xaa, 0x51, 0x43, 0x42, 0x9f, 0x7b, 0x27, 0x76, 0x58, 0x46, 0x59, 0xd4, 0xbc, 0x24, 0x8a, 0x14, 0x0c, 0xd6, 0x89, 0x42, 0xa0, 0x80, 0x6e, 0xd9, 0xbb, 0xa2, 0x48, 0x82,
        0x4a, 0xb0, 0xbd, 0x74, 0x4a, 0xf9, 0x68, 0x4f, 0x8b, 0xd6, 0x43, 0x98, 0x07, 0x1d, 0xa8, 0xbc,
    ];

    #[test]
    fn the_list_of_windows_can_be_read() {
        assert_eq!(listed(&WINDOWS), [Settings, Explorer, Personal]);
        assert_eq!(listed(&WINDOWS[16..40]), [Explorer], "one that is cut off counts for nothing");
        assert_eq!(listed(&[7; 32]), [], "folders nobody knows yet");
        assert_eq!(listed(&[]), []);
    }

    #[test]
    fn every_folder_has_an_id_and_an_address_of_its_own() {
        for (i, a) in Folder::ALL.iter().enumerate() {
            for b in &Folder::ALL[..i] {
                assert_ne!(a.id(), b.id(), "{a:?} and {b:?}");
                assert_ne!(a.address(), b.address(), "{a:?} and {b:?}");
            }
        }
    }

    #[test]
    fn windows_decides_until_there_is_an_own_choice() {
        assert_eq!(shown(None, &[]), [Settings], "nobody loses the settings");
        assert_eq!(shown(None, &[Explorer, Music]), [Settings, Explorer, Music]);
        assert_eq!(shown(Some(&[Music]), &[Explorer]), [Music]);
        assert_eq!(shown(Some(&[]), &[Explorer]), []);
    }

    #[test]
    fn folders_line_up_as_in_windows() {
        assert_eq!(shown(Some(&Folder::ALL), &[]), [Settings, Explorer, Personal, Network, Videos, Pictures, Music, Downloads, Documents]);
    }
}

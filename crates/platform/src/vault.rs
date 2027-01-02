//! What was copied is sealed on the disk, with the key Windows keeps for this user.
//! What other programs keep in the Credential Manager of Windows is only read, and only under names one knows.
use crate::util::{self, data_dir};
use std::io::{Error, ErrorKind, Result};
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Security::Credentials::*;

/// In front of everything sealed. Whatever comes without it is read as it is.
const MARK: &[u8] = b"Smooth sealed 1\n";

/// Not in a folder somebody chose: that may be on a stick, and another computer does not have the key.
pub fn seal(plain: Vec<u8>) -> Vec<u8> {
    let sealed = std::env::var_os("SMOOTH_HOME").is_none().then(|| util::seal(&plain).ok()).flatten();
    sealed.map_or(plain, |s| [MARK, &s].concat())
}
/// An error if it was sealed by another user, or on another computer.
pub fn unseal(b: Vec<u8>) -> Result<Vec<u8>> {
    match b.strip_prefix(MARK) {
        Some(s) => util::unseal(s).map_err(|_| Error::from(ErrorKind::InvalidData)),
        None => Ok(b),
    }
}

pub fn read(path: impl AsRef<Path>) -> Result<Vec<u8>> {
    unseal(std::fs::read(path)?)
}
/// Is this one of the pictures that were copied?
pub fn ours(path: &str) -> bool {
    Path::new(path).starts_with(data_dir().join("stash"))
}
/// Before another program gets to see a file. One of ours becomes an ordinary picture then, and stays one:
/// nobody knows how long the other program comes back to it.
pub fn lend(path: &str) {
    if ours(path) {
        open_up(Path::new(path));
    }
}
fn open_up(path: &Path) {
    if let Some(plain) = std::fs::read(path).ok().filter(|b| b.starts_with(MARK)).and_then(|b| unseal(b).ok()) {
        let _ = smooth_core::store::write_atomic(path, &plain);
    }
}

/// names and secrets of those whose name begins like that
pub fn kept(begin: &str) -> Vec<(String, Vec<u8>)> {
    let (mut n, mut all) = (0, std::ptr::null_mut());
    unsafe {
        if CredEnumerateW(&HSTRING::from(format!("{begin}*")), None, &mut n, &mut all).is_err() {
            return vec![];
        }
        let read = |c: &*mut CREDENTIALW| {
            let c = &**c;
            if c.Type != CRED_TYPE_GENERIC {
                return None;
            }
            let secret = if c.CredentialBlob.is_null() { &[] } else { std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize) };
            Some((c.TargetName.to_string().ok()?, secret.to_vec()))
        };
        let out = std::slice::from_raw_parts(all, n as usize).iter().filter_map(read).collect();
        CredFree(all as _);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::PWSTR;
    #[test]
    fn only_what_is_sealed_is_opened() {
        let sealed = seal(b"a secret".to_vec());
        assert!(sealed.starts_with(MARK) && !sealed.windows(6).any(|w| w == b"secret"));
        assert_eq!(unseal(sealed.clone()).unwrap(), b"a secret");
        assert_eq!(unseal(b"[]".to_vec()).unwrap(), b"[]");
        assert!(unseal(sealed[..sealed.len() - 4].to_vec()).is_err());
        let file = std::env::temp_dir().join(format!("smooth-vault-{}", std::process::id()));
        std::fs::write(&file, &sealed).unwrap();
        assert_eq!(read(&file).unwrap(), b"a secret");
        open_up(&file);
        assert_eq!(std::fs::read(&file).unwrap(), b"a secret");
        let _ = std::fs::remove_file(file);
    }
    #[test]
    #[ignore = "keeps two of its own there for a moment"]
    fn only_what_begins_like_that_is_read() {
        let name = |end: &str| format!("Smooth test {} {end}", std::process::id());
        let put = |end: &str, secret: &[u8]| unsafe {
            let (mut name, mut user, mut secret) = (name(end).encode_utf16().chain([0]).collect::<Vec<_>>(), [b'a' as u16, 0], secret.to_vec());
            let c = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: PWSTR(name.as_mut_ptr()),
                UserName: PWSTR(user.as_mut_ptr()),
                CredentialBlobSize: secret.len() as u32,
                CredentialBlob: secret.as_mut_ptr(),
                Persist: CRED_PERSIST_SESSION,
                ..Default::default()
            };
            CredWriteW(&c, 0).unwrap();
        };
        put("a/ada", b"one");
        put("b", b"");
        let (a, b, none) = (kept(&name("a/")), kept(&name("b")), kept(&name("c")));
        for end in ["a/ada", "b"] {
            unsafe { CredDeleteW(&HSTRING::from(name(end)), CRED_TYPE_GENERIC, None).unwrap() };
        }
        assert_eq!((a, b, none), (vec![(name("a/ada"), b"one".to_vec())], vec![(name("b"), vec![])], vec![]));
        assert!(kept(&name("")).is_empty());
    }
}

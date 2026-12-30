//! What programs keep in the Credential Manager of Windows. It is only read, and only under names one knows.
use windows::core::*;
use windows::Win32::Security::Credentials::*;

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

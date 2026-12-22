//! `update.json`, the list of what is in a release, and the signature that says
//! it came from someone holding a release key.
//!
//! The file is fetched from the internet and ends in a program being run, so
//! nothing in it is looked at until the signature holds.

use minisign_verify::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::str::FromStr;

/// Three numbers, so that 2.10.0 comes after 2.9.9.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// The version of this copy.
    pub fn running() -> Version {
        env!("CARGO_PKG_VERSION").parse().expect("the package version is three numbers")
    }
}

impl FromStr for Version {
    type Err = ();

    /// Exactly three numbers: a tag's `v` or a release candidate's suffix is
    /// not something to guess an order for.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // `u32` on its own would take "+2".
        let number = |part: &str| match part.bytes().all(|b| b.is_ascii_digit()) {
            true => part.parse::<u32>().map_err(|_| ()),
            false => Err(()),
        };
        match s.split('.').collect::<Vec<_>>()[..] {
            [major, minor, patch] => Ok(Version(number(major)?, number(minor)?, number(patch)?)),
            _ => Err(()),
        }
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// The newer version as it applies to this system. It is kept between launches,
/// which is why it can be saved.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    /// The file to download, a name with no folders in it.
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

/// A list as it came, with its signature, kept for as long as its file waits to be
/// installed: what is true of the file is read from here again right before.
#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
pub struct Signed {
    pub list: String,
    pub signature: String,
}

impl Signed {
    /// What it says for this system, if one of `keys` signed it.
    pub fn read(&self, keys: &[&str]) -> Result<Release, Refusal> {
        read(self.list.as_bytes(), &self.signature, keys, system())
    }

    /// Whether there is one at all.
    pub fn is_kept(&self) -> bool {
        *self != Signed::default()
    }
}

/// Why a release is not taken.
#[derive(PartialEq, Debug)]
pub enum Refusal {
    /// Not signed by any key this copy trusts.
    Signature,
    /// Signed, but not a list that can be acted on.
    Unreadable,
    /// Nothing in it for this system.
    NotForThisSystem,
}

/// `update.json` as it is written: a file for every system. An entry is only
/// looked at by the system it is for, so that a later release can say something
/// new about another one without every old copy refusing the whole list.
#[derive(Deserialize)]
struct Manifest {
    version: String,
    files: BTreeMap<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct File {
    name: String,
    size: u64,
    sha256: String,
}

impl File {
    /// The name is joined to a folder later, so it must not be able to lead out
    /// of it (`C:x` does on Windows).
    fn makes_sense(&self) -> bool {
        let plain = !matches!(self.name.as_str(), "" | "." | "..") && !self.name.contains(['/', '\\', ':']);
        let digest = self.sha256.len() == 64 && self.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        plain && digest && self.size > 0
    }
}

/// Reads `update.json` for `system`, if `signature` (the text of its `.minisig`
/// file) was made over these exact bytes by one of `keys`.
pub fn read(json: &[u8], signature: &str, keys: &[&str], system: &str) -> Result<Release, Refusal> {
    let signature = Signature::decode(signature).map_err(|_| Refusal::Signature)?;
    let signed = keys
        .iter()
        .filter_map(|key| PublicKey::from_base64(key).ok())
        // `false`: no legacy signatures, `minisign` has made prehashed ones for years.
        .any(|key| key.verify(json, &signature, false).is_ok());
    if !signed {
        return Err(Refusal::Signature);
    }

    let mut manifest: Manifest = serde_json::from_slice(json).map_err(|_| Refusal::Unreadable)?;
    if manifest.version.parse::<Version>().is_err() {
        return Err(Refusal::Unreadable);
    }
    let file = manifest.files.remove(system).ok_or(Refusal::NotForThisSystem)?;
    let file: File = serde_json::from_value(file).ok().filter(File::makes_sense).ok_or(Refusal::Unreadable)?;
    Ok(Release { version: manifest.version, name: file.name, size: file.size, sha256: file.sha256 })
}

/// The public keys a release may be signed with, fixed when this copy was built:
/// `TANGLE_UPDATE_KEYS` if it was set then, otherwise the ones in the repo.
/// One key to a line.
pub fn keys() -> Vec<&'static str> {
    keys_in(option_env!("TANGLE_UPDATE_KEYS").unwrap_or(include_str!("../../packaging/update-keys.txt")))
}

/// Without the comments, or a file with nothing else in it would look like keys.
fn keys_in(text: &str) -> Vec<&str> {
    let is_key = |line: &&str| !(line.is_empty() || line.starts_with('#') || line.starts_with("untrusted comment:"));
    text.lines().map(str::trim).filter(is_key).collect()
}

/// What `update.json` calls the system this copy runs on, empty where no
/// release is made for it.
pub fn system() -> &'static str {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "linux-x86_64"
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "macos-arm64"
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "windows-x64"
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use minisign::{KeyAlgorithm, KeyPair};

    const SYSTEMS: [(&str, &str); 3] = [
        ("linux-x86_64", "tangle-browser-linux-x86_64.AppImage"),
        ("macos-arm64", "tangle-browser-macos-arm64.dmg"),
        ("windows-x64", "tangle-browser-windows-x64-setup.exe"),
    ];

    fn digest() -> String {
        "0123456789abcdef".repeat(4)
    }

    fn file(name: &str, size: u64, sha256: &str) -> String {
        let name = serde_json::to_string(name).unwrap();
        format!(r#"{{"name":{name},"size":{size},"sha256":"{sha256}"}}"#)
    }

    fn update_json(files: &[(&str, String)]) -> Vec<u8> {
        let files: Vec<String> = files.iter().map(|(system, f)| format!(r#""{system}":{f}"#)).collect();
        format!(r#"{{"version":"2.2.0","files":{{{}}}}}"#, files.join(",")).into_bytes()
    }

    fn whole_release() -> Vec<u8> {
        update_json(&SYSTEMS.map(|(system, name)| (system, file(name, 159951352, &digest()))))
    }

    /// A key pair of the kind `minisign -G` makes, without a passphrase.
    fn pair() -> KeyPair {
        KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap()
    }

    fn sign(pair: &KeyPair, json: &[u8]) -> String {
        minisign::sign(Some(&pair.pk), &pair.sk, std::io::Cursor::new(json), None, None).unwrap().into_string()
    }

    /// Signs with a fresh key and reads for Linux with that key trusted.
    fn read_signed(json: &[u8]) -> Result<Release, Refusal> {
        let key = pair();
        read(json, &sign(&key, json), &[&key.pk.to_base64()], "linux-x86_64")
    }

    #[test]
    fn a_signed_release_is_read() {
        let (first, second) = (pair(), pair());
        let keys = [first.pk.to_base64(), second.pk.to_base64()];
        let keys = [keys[0].as_str(), keys[1].as_str()];
        let json = whole_release();
        for key in [&first, &second] {
            for (system, name) in SYSTEMS {
                let release = Release { version: "2.2.0".into(), name: name.into(), size: 159951352, sha256: digest() };
                assert_eq!(read(&json, &sign(key, &json), &keys, system), Ok(release));
            }
        }
    }

    #[test]
    fn a_changed_file_is_refused() {
        let key = pair();
        let mut json = whole_release();
        let signature = sign(&key, &json);
        // No longer JSON either: the signature has to be what is checked first.
        json[0] = b'[';
        assert_eq!(read(&json, &signature, &[&key.pk.to_base64()], "linux-x86_64"), Err(Refusal::Signature));
    }

    #[test]
    fn another_key_is_refused() {
        let (first, second, third) = (pair(), pair(), pair());
        let keys = [first.pk.to_base64(), second.pk.to_base64()];
        let json = whole_release();
        let refused = read(&json, &sign(&third, &json), &[&keys[0], &keys[1]], "linux-x86_64");
        assert_eq!(refused, Err(Refusal::Signature));
    }

    #[test]
    fn no_keys_refuse_everything() {
        let json = whole_release();
        assert_eq!(read(&json, &sign(&pair(), &json), &[], "linux-x86_64"), Err(Refusal::Signature));
    }

    #[test]
    fn a_name_with_a_path_is_refused() {
        for name in ["../x", "a/b", "a\\b", "C:x", "", ".", ".."] {
            let json = update_json(&[("linux-x86_64", file(name, 1, &digest()))]);
            assert_eq!(read_signed(&json), Err(Refusal::Unreadable), "{name:?}");
        }
    }

    #[test]
    fn a_release_that_cannot_be_right_is_unreadable() {
        let good = update_json(&[("linux-x86_64", file("x", 1, &digest()))]);
        assert!(read_signed(&good).is_ok());
        let good = String::from_utf8(good).unwrap();
        for json in [
            "not json".to_string(),
            good.replace("2.2.0", "next"),
            good.replace(r#""size":1"#, r#""size":0"#),
            good.replace(&digest(), &digest()[1..]),
            good.replace(&digest(), &digest().to_uppercase()),
            good.replace(&digest(), &"g".repeat(64)),
        ] {
            assert_eq!(read_signed(json.as_bytes()), Err(Refusal::Unreadable), "{json}");
        }
    }

    /// Copies of today will read the lists of years from now. What a list says
    /// about other systems, and what it says beyond this, is none of their business.
    #[test]
    fn only_the_entry_for_this_system_counts() {
        let ours = file("x", 1, &digest());
        for other in [r#""soon""#, "7", "null", "[1]", r#"{"url":"x"}"#, &file("../x", 0, "no digest")] {
            let json = update_json(&[("linux-x86_64", ours.clone()), ("macos-arm64", other.into())]);
            assert_eq!(read_signed(&json).unwrap().name, "x", "{other}");
            // Nothing for this system is not the same as a list that makes no sense.
            let json = update_json(&[("macos-arm64", other.into())]);
            assert_eq!(read_signed(&json), Err(Refusal::NotForThisSystem), "{other}");
            let json = update_json(&[("linux-x86_64", other.into()), ("macos-arm64", ours.clone())]);
            assert_eq!(read_signed(&json), Err(Refusal::Unreadable), "{other}");
        }
    }

    #[test]
    fn unknown_fields_are_passed_over() {
        let ours = file("x", 1, &digest()).replace(r#""size""#, r#""parts":[{"at":0}],"size""#);
        let json = String::from_utf8(update_json(&[("linux-x86_64", ours)])).unwrap();
        let json = json.replace(r#""files""#, r#""notes":{"en":"New"},"since":3,"files""#);
        let release = Release { version: "2.2.0".into(), name: "x".into(), size: 1, sha256: digest() };
        assert_eq!(read_signed(json.as_bytes()), Ok(release), "{json}");
    }

    #[test]
    fn a_system_left_out() {
        let json = update_json(&[("macos-arm64", file("x", 1, &digest()))]);
        assert_eq!(read_signed(&json), Err(Refusal::NotForThisSystem));
    }

    #[test]
    fn comments_are_no_keys() {
        assert_eq!(keys_in("# why\r\n\n untrusted comment: x\n RWQ1 \r\nRWQ2"), ["RWQ1", "RWQ2"]);
        assert!(keys_in("# Everyone has to install this one by hand.\n").is_empty());
    }

    /// A line that is no key is skipped without a word, so a slip in the file
    /// would only show when a release can't be read.
    #[test]
    fn the_keys_in_the_repo_are_keys() {
        let lines = keys_in(include_str!("../../packaging/update-keys.txt"));
        for line in &lines {
            assert!(PublicKey::from_base64(line).is_ok(), "not a public key: {line}");
        }
        // The one in use and the spare.
        assert!(lines.len() <= 2, "{} keys", lines.len());
    }

    /// Reads what `packaging/update-manifest.sh` wrote, as an installed copy
    /// would. `TANGLE_TEST_MANIFEST` names the folder, and `TANGLE_UPDATE_KEYS`
    /// has to hold the public key when this is built.
    #[test]
    #[ignore = "needs TANGLE_TEST_MANIFEST"]
    fn the_scripts_list_is_read() {
        use sha2::{Digest, Sha256};
        let folder = std::path::PathBuf::from(std::env::var_os("TANGLE_TEST_MANIFEST").expect("TANGLE_TEST_MANIFEST"));
        let json = std::fs::read(folder.join("update.json")).unwrap();
        let signature = std::fs::read_to_string(folder.join("update.json.minisig")).unwrap();
        for (system, name) in SYSTEMS {
            let release = read(&json, &signature, &keys(), system).unwrap();
            let file = std::fs::read(folder.join(name)).unwrap();
            let digest: String = Sha256::digest(&file).iter().map(|byte| format!("{byte:02x}")).collect();
            assert!(release.version.parse::<Version>().is_ok());
            assert_eq!((release.name.as_str(), release.size, release.sha256), (name, file.len() as u64, digest));
        }
    }

    #[test]
    fn versions_compare_as_numbers() {
        let version = |s: &str| s.parse::<Version>();
        assert!(version("2.10.0").unwrap() > version("2.9.9").unwrap());
        assert_eq!(version("2.10.0").unwrap().to_string(), "2.10.0");
        assert_eq!(Version::running().to_string(), env!("CARGO_PKG_VERSION"));
        for bad in ["2.0", "v2.0.0", "2.0.0-rc1", "2.0.0.1", "2..0", "+2.0.0", ""] {
            assert!(version(bad).is_err(), "{bad:?}");
        }
    }
}

//! The icon, the version and the manifest of a Windows program, for its build script.
//!
//! They are written as a `.res` file, the form `rc.exe` gives them, which the linker of Visual Studio takes as it is:
//! no resource compiler is needed. Built for another system, nothing is done.

use std::path::PathBuf;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const RT_MANIFEST: u16 = 24;
/// English (United States).
const LANGUAGE: u16 = 0x0409;
/// Moveable, pure and discardable, as `rc.exe` marks resources; Windows has not looked at it since it was 16-bit.
const MEMORY: u16 = 0x1030;

/// Runs as whoever starts it, tells its own scale on every screen, and opens files of long names.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>
"#;

/// Gives the programs of the package that is being built the icon, the version of the package, `description` and the
/// manifest. `file` is the name the program is given to people by.
///
/// # Panics
///
/// When the icon is not one or the file cannot be written: the build must not go on without them.
pub fn describe_programs(icon: &[u8], description: &str, file: &str) {
    let of = |name: &str| std::env::var(name).unwrap_or_default();
    println!("cargo::rerun-if-changed=build.rs");
    if of("CARGO_CFG_TARGET_OS") != "windows" {
        return;
    }
    if of("CARGO_CFG_TARGET_ENV") != "msvc" {
        println!("cargo::warning=no icon and no version: only the linker of Visual Studio takes them as they are written");
        return;
    }
    let res = resources(icon, &of("CARGO_PKG_VERSION"), description, file).expect("the icon is an .ico file");
    let path = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR")).join("program.res");
    std::fs::write(&path, res).expect("OUT_DIR can be written to");
    println!("cargo::rustc-link-arg-bins={}", path.display());
}

/// The `.res` file; none when the icon is not an `.ico` file.
fn resources(icon: &[u8], version: &str, description: &str, file: &str) -> Option<Vec<u8>> {
    let mut res = Vec::new();
    // an empty one to begin with: it tells the file from the 16-bit kind
    put(&mut res, 0, 0, 0, 0, &[]);
    let mut group = icon.get(..6).filter(|head| head[..4] == [0, 0, 1, 0])?.to_vec();
    let count = u16::from_le_bytes([icon[4], icon[5]]);
    for id in 1..=count {
        let entry = icon.get(usize::from(id) * 16 - 10..usize::from(id) * 16 + 6)?;
        let number = |at: usize| u32::from_le_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]]) as usize;
        let picture = icon.get(number(12)..number(12).checked_add(number(8))?)?;
        put(&mut res, RT_ICON, id, MEMORY, LANGUAGE, picture);
        // as in the file, but with the number of the picture for its place
        group.extend_from_slice(&entry[..12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    put(&mut res, RT_GROUP_ICON, 1, MEMORY, LANGUAGE, &group);
    put(&mut res, RT_VERSION, 1, MEMORY, LANGUAGE, &version_info(version, description, file));
    put(&mut res, RT_MANIFEST, 1, MEMORY, LANGUAGE, MANIFEST.as_bytes());
    Some(res)
}

/// One resource with its header, up to a whole number of four bytes.
fn put(res: &mut Vec<u8>, kind: u16, name: u16, memory: u16, language: u16, data: &[u8]) {
    res.extend_from_slice(&u32::try_from(data.len()).expect("a resource is small").to_le_bytes());
    res.extend_from_slice(&32_u32.to_le_bytes());
    for number in [kind, name] {
        res.extend_from_slice(&[0xff, 0xff]);
        res.extend_from_slice(&number.to_le_bytes());
    }
    res.extend_from_slice(&0_u32.to_le_bytes());
    res.extend_from_slice(&memory.to_le_bytes());
    res.extend_from_slice(&language.to_le_bytes());
    res.extend_from_slice(&[0; 8]);
    res.extend_from_slice(data);
    align(res);
}

fn align(bytes: &mut Vec<u8>) {
    bytes.resize(bytes.len().next_multiple_of(4), 0);
}

/// `VS_VERSIONINFO`: what the properties of the file show.
fn version_info(version: &str, description: &str, file: &str) -> Vec<u8> {
    let mut numbers = version.split('.').map(|n| n.parse::<u16>().unwrap_or(0)).chain(std::iter::repeat(0));
    let mut two = || u32::from(numbers.next().unwrap_or(0)) << 16 | u32::from(numbers.next().unwrap_or(0));
    let (high, low) = (two(), two());
    // the signature, the version of the structure, the file's and the product's; the mask, no flags, Windows NT, a program
    let fixed: Vec<u8> = [0xfeef_04bd, 0x0001_0000, high, low, high, low, 0x3f, 0, 0x0004_0004, 1, 0, 0, 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    let strings = [
        ("CompanyName", "VecScribe project"),
        ("FileDescription", description),
        ("FileVersion", version),
        ("InternalName", "VecScribe"),
        ("LegalCopyright", "MIT License. Copyright (c) 2026 xinitkey and VecScribe contributors"),
        ("OriginalFilename", file),
        ("ProductName", "VecScribe"),
        ("ProductVersion", version),
    ];
    let strings = strings.map(|(key, value)| block(key, Value::Text(value), &[]));
    let table = block("040904B0", Value::None, &strings);
    let translation = block("Translation", Value::Bytes(&[0x09, 0x04, 0xb0, 0x04]), &[]);
    let children = [block("StringFileInfo", Value::None, &[table]), block("VarFileInfo", Value::None, &[translation])];
    block("VS_VERSION_INFO", Value::Bytes(&fixed), &children)
}

enum Value<'a> {
    None,
    Text(&'a str),
    Bytes(&'a [u8]),
}

/// A piece of the version: its length, that of its value, whether that is text, its name, the value and what is in it.
fn block(key: &str, value: Value<'_>, children: &[Vec<u8>]) -> Vec<u8> {
    let wide = |text: &str| text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let (value, length, is_text) = match value {
        Value::None => (Vec::new(), 0, 1_u16),
        // counted in letters, not in bytes
        Value::Text(text) => (wide(text), wide(text).len() / 2, 1),
        Value::Bytes(bytes) => (bytes.to_vec(), bytes.len(), 0),
    };
    let mut out = vec![0, 0];
    out.extend_from_slice(&u16::try_from(length).expect("a short value").to_le_bytes());
    out.extend_from_slice(&is_text.to_le_bytes());
    out.extend_from_slice(&wide(key));
    align(&mut out);
    out.extend_from_slice(&value);
    for child in children {
        align(&mut out);
        out.extend_from_slice(child);
    }
    let length = u16::try_from(out.len()).expect("a short version");
    out[..2].copy_from_slice(&length.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICON: &[u8] = include_bytes!("../../../packaging/vecscribe.ico");

    /// The resources of a `.res` file: kind, name, what is in it.
    fn parts(mut res: &[u8]) -> Vec<(u16, u16, Vec<u8>)> {
        let mut found = Vec::new();
        while !res.is_empty() {
            let length = u32::from_le_bytes(res[..4].try_into().expect("four bytes")) as usize;
            let number = |at: usize| u16::from_le_bytes([res[at], res[at + 1]]);
            assert_eq!((res[4], number(8), number(12)), (32, 0xffff, 0xffff));
            found.push((number(10), number(14), res[32..32 + length].to_vec()));
            res = &res[32 + length.next_multiple_of(4)..];
        }
        found
    }

    #[test]
    fn the_icon_goes_in_every_size() {
        let parts = parts(&resources(ICON, "0.3.12", "Notes", "VecScribe.exe").expect("an icon"));
        assert_eq!((parts[0].0, parts[0].1, parts[0].2.len()), (0, 0, 0), "the empty one");
        let pictures: Vec<_> = parts.iter().filter(|p| p.0 == RT_ICON).collect();
        assert_eq!(pictures.len(), 9);
        let group = &parts.iter().find(|p| p.0 == RT_GROUP_ICON).expect("the list of them").2;
        assert_eq!(group.len(), 6 + 14 * 9);
        for (i, picture) in pictures.iter().enumerate() {
            let entry = &group[6 + 14 * i..][..14];
            assert_eq!(u32::from_le_bytes(entry[8..12].try_into().expect("four bytes")) as usize, picture.2.len());
            assert_eq!(u16::from_le_bytes([entry[12], entry[13]]), picture.1);
            assert!(picture.2.starts_with(b"\x89PNG"));
        }
        assert!(resources(b"GIF89a", "0.3.12", "", "").is_none());
        assert!(resources(&ICON[..200], "0.3.12", "", "").is_none(), "cut short");
    }

    #[test]
    fn the_version_says_what_it_is() {
        let info = version_info("0.3.12", "Hand-written notes on a pen plotter", "VecScribe.exe");
        assert_eq!(usize::from(u16::from_le_bytes([info[0], info[1]])), info.len());
        let wide = |t: &str| t.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        for said in ["ProductVersion", "0.3.12", "VecScribe", "Hand-written notes on a pen plotter", "VecScribe.exe"] {
            assert!(info.windows(said.len() * 2).any(|w| w == wide(said)), "{said}");
        }
        // after the name and the padding: the signature, then 0.3 and 12.0
        assert_eq!(info[40..44], 0xfeef_04bd_u32.to_le_bytes());
        assert_eq!(info[48..56], [3, 0, 0, 0, 0, 0, 12, 0]);
    }
}

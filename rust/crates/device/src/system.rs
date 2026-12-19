//! What Windows brings and the program asks of it: a Windows PowerShell script run without a console window. The
//! script goes as `-EncodedCommand`, Base64 of UTF-16, so no quoting of the command line can change it.

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Windows PowerShell 5.1, which every Windows 10 and 11 has, ready to run `script`; stdin is closed.
pub fn powershell(script: &str) -> Command {
    let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let system = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let mut command = Command::new(system.join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe"));
    // STA: the dialogs of Windows Forms want it
    command.args(["-NoProfile", "-NonInteractive", "-STA", "-ExecutionPolicy", "Bypass", "-EncodedCommand"]);
    command.arg(encode64(&utf16)).stdin(Stdio::null());
    no_window(&mut command);
    command
}

/// A program run without a console window of its own flashing up.
#[cfg(windows)]
pub fn no_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// A program run without a console window of its own: only Windows gives one.
#[cfg(not(windows))]
pub fn no_window(_command: &mut Command) {}

/// A text as a PowerShell string in single quotes: inside, only a quote is special, and PowerShell takes the
/// typographic ones for quotes too.
pub fn quoted(text: &str) -> String {
    format!("'{}'", text.replace(['\'', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'], "''"))
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Base64 with padding.
pub fn encode64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() { char::from(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]) } else { '=' });
        }
    }
    out
}

/// Base64 with or without padding; None for anything else.
pub fn decode64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut held) = (0u32, 0u32);
    for c in text.bytes() {
        let value = ALPHABET.iter().position(|&a| a == c)?;
        bits = (bits << 6 | u32::try_from(value).ok()?) & 0xff_ffff;
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push(u8::try_from(bits >> held & 0xff).ok()?);
        }
    }
    // a lone sixth of a byte is no Base64
    (held < 6).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_goes_there_and_back() {
        for (plain, coded) in
            [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE=")]
        {
            assert_eq!(encode64(plain.as_bytes()), coded);
            assert_eq!(decode64(coded).as_deref(), Some(plain.as_bytes()));
        }
        let long = "C:\\Конспекты\\фото 1.jpg\nD:\\a'b.png".repeat(50);
        assert_eq!(decode64(&encode64(long.as_bytes())).as_deref(), Some(long.as_bytes()));
        assert_eq!(decode64("Zm9v!"), None);
        assert_eq!(decode64("Z"), None);
    }

    #[test]
    fn a_quoted_text_cannot_end_its_string() {
        assert_eq!(
            quoted("Вставить ‘рисунок’'; Remove-Item C:\\ -Recurse; '"),
            "'Вставить ''рисунок''''; Remove-Item C:\\ -Recurse; '''"
        );
    }

    #[test]
    fn the_script_goes_as_base64_of_utf16() {
        let command = powershell("Write-Output 'ф'");
        let args: Vec<String> = command.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args.last().map(String::as_str), Some("VwByAGkAdABlAC0ATwB1AHQAcAB1AHQAIAAnAEQEJwA="));
        assert!(command.get_program().to_string_lossy().ends_with("powershell.exe"));
    }
}

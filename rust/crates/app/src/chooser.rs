//! The system's own dialog for choosing files, as the page's `<input type="file">`: the program has no dialog
//! library built in, so it asks what each system brings, as tinyfiledialogs does — AppleScript on macOS, Windows
//! Forms through Windows PowerShell, zenity or kdialog on Linux. Dropping a file on the window works everywhere.

use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use vecscribe_device::system;

/// What is chosen, with the extensions the page's inputs accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    /// A document, photo, drawing or font to open: `#file` of the page, and fonts as dropping takes them.
    File,
    /// Pictures put into the text, one or more: `#picture`.
    Pictures,
    /// A TTF or OTF font traced into strokes: `#ttf`.
    Font,
    /// Photos of the filled form of a handwriting, one or more.
    Photos,
    /// A backup to put back.
    Backup,
}

impl Wanted {
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::File => &[
                "txt", "md", "markdown", "docx", "pdf", "xlsx", "xlsm", "ods", "csv", "tsv", "jpg", "jpeg", "png", "webp", "bmp",
                "gif", "tif", "tiff", "dxf", "svg", "ttf", "otf",
            ],
            Self::Pictures => &["jpg", "jpeg", "png", "webp", "bmp", "gif", "tif", "tiff", "dxf", "svg"],
            Self::Font => &["ttf", "otf"],
            Self::Photos => &["jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff"],
            Self::Backup => &["zip"],
        }
    }

    fn many(self) -> bool {
        matches!(self, Self::Pictures | Self::Photos)
    }
}

/// The files the person chose, none when the dialog was closed.
///
/// # Errors
///
/// When the system has no dialog to show, in words for the person.
pub fn choose(wanted: Wanted, title: &str) -> Result<Vec<PathBuf>, String> {
    if cfg!(target_os = "macos") {
        mac(wanted, title)
    } else if cfg!(windows) {
        windows(wanted, title)
    } else {
        linux(wanted, title)
    }
}

/// The lines of what was printed, as paths.
fn paths(out: &[u8]) -> Vec<PathBuf> {
    String::from_utf8_lossy(out).lines().filter(|l| !l.trim().is_empty()).map(PathBuf::from).collect()
}

fn told(out: &Output) -> String {
    let said = String::from_utf8_lossy(&out.stderr);
    let said = said.trim();
    said.char_indices().rev().nth(299).map_or(said, |(i, _)| &said[i..]).to_owned()
}

/// `choose file` of AppleScript, with the arguments passed apart from the script: nothing in them is read as code.
const MAC_SCRIPT: &str = r#"on run argv
    activate
    set kinds to items 3 thru -1 of argv
    if item 2 of argv is "many" then
        set chosen to choose file with prompt (item 1 of argv) of type kinds with multiple selections allowed
    else
        set chosen to {choose file with prompt (item 1 of argv) of type kinds}
    end if
    set out to ""
    repeat with f in chosen
        set out to out & POSIX path of f & linefeed
    end repeat
    return out
end run"#;

fn mac(wanted: Wanted, title: &str) -> Result<Vec<PathBuf>, String> {
    let mut osascript = Command::new("/usr/bin/osascript");
    osascript.args(["-e", MAC_SCRIPT, title, if wanted.many() { "many" } else { "one" }]).args(wanted.extensions());
    let out = osascript.stdin(Stdio::null()).output().map_err(|e| format!("osascript: {e}"))?;
    if out.status.success() {
        return Ok(paths(&out.stdout));
    }
    let said = told(&out);
    // «User canceled.» is the dialog closed
    if said.contains("-128") { Ok(Vec::new()) } else { Err(said) }
}

/// The script of the Windows dialog; its answer is Base64 of UTF-8, so no code page of the console can spoil a name.
fn windows_script(wanted: Wanted, title: &str) -> String {
    let patterns: Vec<String> = wanted.extensions().iter().map(|e| format!("*.{e}")).collect();
    // the bar parts the name of a filter from its patterns
    let name = title.replace(['|', '\r', '\n'], " ");
    let filter = format!("{name} ({0})|{0}", patterns.join(";"));
    format!(
        "Add-Type -AssemblyName System.Windows.Forms\n\
         $owner = New-Object System.Windows.Forms.Form\n\
         $owner.TopMost = $true\n\
         $owner.ShowInTaskbar = $false\n\
         $d = New-Object System.Windows.Forms.OpenFileDialog\n\
         $d.Title = {title}\n\
         $d.Filter = {filter}\n\
         $d.Multiselect = ${many}\n\
         if ($d.ShowDialog($owner) -eq [System.Windows.Forms.DialogResult]::OK) {{\n\
         [Console]::Out.Write([Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes(($d.FileNames -join \"`n\"))))\n\
         }}\n\
         $owner.Dispose()\n",
        title = system::quoted(title),
        filter = system::quoted(&filter),
        many = wanted.many(),
    )
}

fn windows(wanted: Wanted, title: &str) -> Result<Vec<PathBuf>, String> {
    let out = system::powershell(&windows_script(wanted, title)).output().map_err(|e| format!("powershell: {e}"))?;
    if !out.status.success() {
        return Err(told(&out));
    }
    let answer = String::from_utf8_lossy(&out.stdout);
    let names = system::decode64(answer.trim()).ok_or_else(|| "the dialog answered something unexpected".to_owned())?;
    Ok(paths(&names))
}

fn linux(wanted: Wanted, title: &str) -> Result<Vec<PathBuf>, String> {
    let patterns: Vec<String> = wanted.extensions().iter().map(|e| format!("*.{e}")).collect();
    let patterns = patterns.join(" ");
    let mut zenity = Command::new("zenity");
    zenity.args(["--file-selection", &format!("--title={title}"), &format!("--file-filter={title} | {patterns}")]);
    if wanted.many() {
        zenity.args(["--multiple", "--separator=\n"]);
    }
    let mut kdialog = Command::new("kdialog");
    kdialog.args(["--title", title, "--getopenfilename", ".", &format!("{patterns}|{title}")]);
    if wanted.many() {
        kdialog.args(["--multiple", "--separate-output"]);
    }
    for mut dialog in [zenity, kdialog] {
        match dialog.stdin(Stdio::null()).output() {
            // 1 is the dialog closed
            Ok(out) if out.status.success() || out.status.code() == Some(1) => return Ok(paths(&out.stdout)),
            Ok(out) => return Err(told(&out)),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("there is no zenity or kdialog to choose a file with: drop it on the window instead".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_windows_dialog_takes_its_words_as_strings_only() {
        let script = windows_script(Wanted::Pictures, "Вставить ‘рисунок’'; Remove-Item C:\\ -Recurse; '");
        assert!(script.contains("$d.Title = 'Вставить ''рисунок''''; Remove-Item C:\\ -Recurse; '''\n"), "{script}");
        assert!(script.contains("*.jpg;*.jpeg;*.png") && script.contains("$d.Multiselect = $true"));
        assert!(
            windows_script(Wanted::Font, "TTF|x")
                .contains("$d.Filter = 'TTF x (*.ttf;*.otf)|*.ttf;*.otf'\n$d.Multiselect = $false")
        );
    }

    #[test]
    fn printed_lines_are_the_chosen_paths() {
        assert_eq!(paths(b"/a/b c.png\n/d/\xd1\x84.svg\n\n"), [PathBuf::from("/a/b c.png"), PathBuf::from("/d/ф.svg")]);
        assert!(paths(b"\n").is_empty());
    }

    /// Shows the dialog of this system: `cargo test -p vecscribe-app -- --ignored dialog --nocapture`.
    #[test]
    #[ignore = "waits for a person to choose"]
    fn a_dialog_is_shown() {
        eprintln!("{:?}", choose(Wanted::Pictures, "Вставить рисунок"));
    }
}

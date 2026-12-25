//! Fonts where there is no fontconfig: Windows's own folder, read as ffmpeg-skill's fonts.py and
//! drawtext.py read it.

use super::{path_child, path_stem, path_suffix};
use std::path::Path;

/// fonts.WINDOWS_FONTS and WINDOWS_LATIN_FONTS: the file each family is installed as, in the
/// order the Python tables give them (Windows has no fontconfig to ask).
const WINDOWS_FONTS: [(&str, &str); 38] = [
    ("malgun.ttf", "Malgun Gothic"),
    ("gulim.ttc", "Gulim"),
    ("batang.ttc", "Batang"),
    ("msyh.ttc", "Microsoft YaHei"),
    ("simhei.ttf", "SimHei"),
    ("simsun.ttc", "SimSun"),
    ("msjh.ttc", "Microsoft JhengHei"),
    ("mingliu.ttc", "MingLiU"),
    ("meiryo.ttc", "Meiryo"),
    ("YuGothM.ttc", "Yu Gothic Medium"),
    ("YuGothR.ttc", "Yu Gothic"),
    ("msgothic.ttc", "MS Gothic"),
    ("tahoma.ttf", "Tahoma"),
    ("arial.ttf", "Arial"),
    ("mangal.ttf", "Mangal"),
    ("Nirmala.ttf", "Nirmala UI"),
    ("Nirmala.ttc", "Nirmala UI"),
    ("NirmalaB.ttf", "Nirmala UI"),
    ("leelawui.ttf", "Leelawadee UI"),
    ("leelawad.ttf", "Leelawadee"),
    ("vrinda.ttf", "Vrinda"),
    ("latha.ttf", "Latha"),
    ("DokChamp.ttf", "DokChampa"),
    ("KhmerUI.ttf", "Khmer UI"),
    ("mmrtext.ttf", "Myanmar Text"),
    ("segoeui.ttf", "Segoe UI"),
    ("DejaVuSans.ttf", "DejaVu Sans"),
    ("times.ttf", "Times New Roman"),
    ("cour.ttf", "Courier New"),
    ("verdana.ttf", "Verdana"),
    ("georgia.ttf", "Georgia"),
    ("calibri.ttf", "Calibri"),
    ("cambria.ttc", "Cambria"),
    ("consola.ttf", "Consolas"),
    ("trebuc.ttf", "Trebuchet MS"),
    ("comic.ttf", "Comic Sans MS"),
    ("impact.ttf", "Impact"),
    ("seguiemj.ttf", "Segoe UI Emoji"),
];

fn family_key(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

/// fonts.resolve_font() on Windows: (file, family, whether it stands in for the one asked for)
/// from the Fonts folder. A family by the table, then by a file name that starts with it, a CJK
/// system font for a CJK request, Arial last.
pub fn windows_font(asked: &str, generic: &[&str]) -> Option<(String, Option<String>, bool)> {
    let root = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let fonts = path_child(&root, "Fonts");
    let at = |name: &str| path_child(&fonts, name);
    let wanted = family_key(asked);
    let own = |file: String| Some((file, Some(asked.to_string()), false));
    if !wanted.is_empty() {
        for (file, family) in WINDOWS_FONTS {
            if family_key(family) == wanted && Path::new(&at(file)).is_file() {
                return own(at(file));
            }
        }
        let mut files: Vec<String> = std::fs::read_dir(&fonts)
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        files.sort_by_key(|f| f.to_lowercase()); // Path sorts by its casefolded parts there
        for f in files {
            let ext = path_suffix(&f).to_lowercase();
            if [".ttf", ".otf", ".ttc"].contains(&ext.as_str())
                && family_key(&path_stem(&f)).starts_with(&wanted)
            {
                return own(at(&f));
            }
        }
        const CJK: [&str; 13] = [
            "cjk", "gothic", "mincho", "meiryo", "yugoth", "msgothic", "malgun", "simhei",
            "simsun", "jp", "kr", "sc", "tc",
        ];
        if CJK.iter().any(|k| wanted.contains(k)) {
            for name in [
                "NotoSansCJKjp-Regular.otf",
                "NotoSansCJK-Regular.ttc",
                "meiryo.ttc",
                "YuGothM.ttc",
                "msgothic.ttc",
                "malgun.ttf",
                "msyh.ttc",
            ] {
                if Path::new(&at(name)).exists() {
                    return Some((at(name), Some(path_stem(name)), true));
                }
            }
        }
    }
    let arial = at("arial.ttf");
    Path::new(&arial).exists().then(|| {
        let stands_in =
            !wanted.is_empty() && wanted != "arial" && !generic.contains(&wanted.as_str());
        (arial, Some("Arial".into()), stands_in)
    })
}

/// drawtext._windows_short_path(): the 8.3 form of an existing path, None off Windows or where the
/// volume keeps none.
#[cfg(windows)]
pub fn short_path(p: &str) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetShortPathNameW(long: *const u16, short: *mut u16, len: u32) -> u32;
    }
    let long: Vec<u16> = std::ffi::OsStr::new(p)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut buf = vec![0u16; 32768];
    // SAFETY: `long` is NUL-terminated and `buf` holds the length passed
    let n = unsafe { GetShortPathNameW(long.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    (n > 0 && (n as usize) < buf.len()).then(|| String::from_utf16_lossy(&buf[..n as usize]))
}

#[cfg(not(windows))]
pub fn short_path(_: &str) -> Option<String> {
    None
}

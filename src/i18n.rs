use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_ulong};
use std::path::{Path, PathBuf};

pub const DOMAIN: &str = "imprint";

#[cfg(target_os = "linux")]
const LC_ALL: c_int = 6;
#[cfg(not(target_os = "linux"))]
const LC_ALL: c_int = 0;

unsafe extern "C" {
    fn setlocale(category: c_int, locale: *const c_char) -> *const c_char;
    fn bindtextdomain(domainname: *const c_char, dirname: *const c_char) -> *const c_char;
    fn bind_textdomain_codeset(domainname: *const c_char, codeset: *const c_char) -> *const c_char;
    fn textdomain(domainname: *const c_char) -> *const c_char;
    fn dgettext(domainname: *const c_char, msgid: *const c_char) -> *const c_char;
    fn dngettext(
        domainname: *const c_char,
        msgid1: *const c_char,
        msgid2: *const c_char,
        n: c_ulong,
    ) -> *const c_char;
}

fn resolve_locale_dir() -> PathBuf {
    if let Ok(env_dir) = std::env::var("IMPRINT_LOCALEDIR") {
        let p = PathBuf::from(env_dir);
        if p.is_dir() {
            return p;
        }
    }
    let flatpak_dir = Path::new("/app/share/locale");
    if flatpak_dir.is_dir() {
        return flatpak_dir.to_path_buf();
    }
    if let Some(build_dir) = option_env!("IMPRINT_BUILD_LOCALEDIR") {
        let p = PathBuf::from(build_dir);
        if p.is_dir() {
            return p;
        }
    }
    PathBuf::from("/usr/share/locale")
}

pub fn init() {
    init_with_dir(&resolve_locale_dir());
}

fn init_with_dir(locale_dir: &Path) {
    let Ok(c_domain) = CString::new(DOMAIN) else {
        return;
    };
    let Ok(c_dir) = CString::new(locale_dir.to_string_lossy().as_ref()) else {
        return;
    };
    let c_empty = c"";
    let c_utf8 = c"UTF-8";

    unsafe {
        setlocale(LC_ALL, c_empty.as_ptr());
        bindtextdomain(c_domain.as_ptr(), c_dir.as_ptr());
        bind_textdomain_codeset(c_domain.as_ptr(), c_utf8.as_ptr());
        textdomain(c_domain.as_ptr());
    }
}

pub fn tr(msgid: &str) -> String {
    let Ok(c_domain) = CString::new(DOMAIN) else {
        return msgid.to_string();
    };
    let Ok(c_msg) = CString::new(msgid) else {
        return msgid.to_string();
    };
    unsafe {
        let ptr = dgettext(c_domain.as_ptr(), c_msg.as_ptr());
        if ptr.is_null() {
            msgid.to_string()
        } else {
            CStr::from_ptr(ptr).to_string_lossy().into_owned()
        }
    }
}

pub fn ntr(singular: &str, plural: &str, n: u64) -> String {
    let Ok(c_domain) = CString::new(DOMAIN) else {
        return if n == 1 { singular } else { plural }.to_string();
    };
    let (Ok(c_s), Ok(c_p)) = (CString::new(singular), CString::new(plural)) else {
        return if n == 1 { singular } else { plural }.to_string();
    };
    let count = c_ulong::try_from(n).unwrap_or(c_ulong::MAX);
    unsafe {
        let ptr = dngettext(c_domain.as_ptr(), c_s.as_ptr(), c_p.as_ptr(), count);
        if ptr.is_null() {
            if n == 1 { singular } else { plural }.to_string()
        } else {
            CStr::from_ptr(ptr).to_string_lossy().into_owned()
        }
    }
}

pub fn tr_fmt(msgid: &str, vars: &[(&str, &str)]) -> String {
    apply_vars(tr(msgid), vars)
}

pub fn ntr_fmt(singular: &str, plural: &str, n: u64, vars: &[(&str, &str)]) -> String {
    apply_vars(ntr(singular, plural, n), vars)
}

fn apply_vars(mut text: String, vars: &[(&str, &str)]) -> String {
    for &(key, val) in vars {
        let needle = format!("{{{key}}}");
        text = text.replace(&needle, val);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[derive(Debug, Default)]
    struct PoEntry {
        msgid: String,
        msgid_plural: Option<String>,
        msgstr: String,
        msgstr_plural: Vec<String>,
        fuzzy: bool,
    }

    fn unquote_po(line: &str) -> String {
        let trimmed = line.trim();
        let inner = trimmed
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or("");
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(ch);
            }
        }
        out
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Field {
        None,
        MsgId,
        MsgIdPlural,
        MsgStr,
        MsgStrIdx(usize),
    }

    fn parse_po(contents: &str) -> Vec<PoEntry> {
        let mut entries = Vec::new();
        let mut cur = PoEntry::default();
        let mut has_cur = false;
        let mut field = Field::None;
        let mut pending_fuzzy = false;

        for raw_line in contents.lines() {
            let line = raw_line.trim();
            if line.is_empty() {
                if has_cur {
                    entries.push(std::mem::take(&mut cur));
                    has_cur = false;
                    field = Field::None;
                }
                pending_fuzzy = false;
                continue;
            }
            if line.starts_with('#') {
                if line.starts_with("#,") && line.contains("fuzzy") {
                    if has_cur {
                        cur.fuzzy = true;
                    } else {
                        pending_fuzzy = true;
                    }
                }
                continue;
            }
            if let Some(rest) = line.strip_prefix("msgid_plural ") {
                field = Field::MsgIdPlural;
                cur.msgid_plural = Some(unquote_po(rest));
            } else if let Some(rest) = line.strip_prefix("msgid ") {
                if has_cur {
                    entries.push(std::mem::take(&mut cur));
                }
                has_cur = true;
                cur.fuzzy = pending_fuzzy;
                pending_fuzzy = false;
                field = Field::MsgId;
                cur.msgid = unquote_po(rest);
            } else if let Some(rest) = line.strip_prefix("msgstr[") {
                if let Some((idx_s, quoted)) = rest.split_once("] ")
                    && let Ok(idx) = idx_s.parse::<usize>()
                {
                    while cur.msgstr_plural.len() <= idx {
                        cur.msgstr_plural.push(String::new());
                    }
                    cur.msgstr_plural[idx] = unquote_po(quoted);
                    field = Field::MsgStrIdx(idx);
                }
            } else if let Some(rest) = line.strip_prefix("msgstr ") {
                field = Field::MsgStr;
                cur.msgstr = unquote_po(rest);
            } else if line.starts_with('"') {
                let piece = unquote_po(line);
                match field {
                    Field::MsgId => cur.msgid.push_str(&piece),
                    Field::MsgIdPlural => {
                        cur.msgid_plural.get_or_insert_with(String::new).push_str(&piece);
                    }
                    Field::MsgStr => cur.msgstr.push_str(&piece),
                    Field::MsgStrIdx(i) => {
                        if let Some(slot) = cur.msgstr_plural.get_mut(i) {
                            slot.push_str(&piece);
                        }
                    }
                    Field::None => {}
                }
            }
        }
        if has_cur {
            entries.push(cur);
        }
        entries
    }

    fn extract_placeholders(s: &str) -> BTreeSet<String> {
        let mut set = BTreeSet::new();
        let bytes = s.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'{'
                && let Some(end) = s[i + 1..].find('}')
            {
                let token = &s[i + 1..i + 1 + end];
                if !token.is_empty() && token.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    set.insert(token.to_string());
                }
                i += end + 2;
                continue;
            }
            i += 1;
        }
        set
    }

    #[test]
    fn test_po_catalogs_complete_and_placeholders_match() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("po");
        let linguas: Vec<String> = fs::read_to_string(root.join("LINGUAS"))
            .expect("po/LINGUAS should exist")
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(str::to_string)
            .collect();
        assert_eq!(linguas, vec!["es", "pt", "fr", "de", "it"]);

        let pot_entries = parse_po(&fs::read_to_string(root.join("imprint.pot")).unwrap());
        let pot_msgs: Vec<PoEntry> = pot_entries
            .into_iter()
            .filter(|e| !e.msgid.is_empty())
            .collect();
        assert!(pot_msgs.len() > 20, "POT template must not be empty");

        for lang in &linguas {
            let po_path = root.join(format!("{lang}.po"));
            let parsed = parse_po(&fs::read_to_string(&po_path).unwrap());
            let mut by_id: BTreeMap<String, PoEntry> = BTreeMap::new();
            for entry in parsed {
                assert!(!entry.fuzzy, "{lang}.po has fuzzy entry '{}'", entry.msgid);
                if !entry.msgid.is_empty() {
                    by_id.insert(entry.msgid.clone(), entry);
                }
            }

            for template in &pot_msgs {
                let tr_entry = by_id.get(&template.msgid).unwrap_or_else(|| {
                    panic!("{lang}.po is missing msgid {:?}", template.msgid)
                });
                let expected_ph = extract_placeholders(
                    template.msgid_plural.as_deref().unwrap_or(&template.msgid),
                );
                if template.msgid_plural.is_some() {
                    assert!(
                        tr_entry.msgstr_plural.len() >= 2,
                        "{lang}.po missing plural forms for {:?}",
                        template.msgid
                    );
                    for (form_idx, form) in tr_entry.msgstr_plural.iter().enumerate() {
                        assert!(
                            !form.trim().is_empty(),
                            "{lang}.po has empty msgstr[{form_idx}] for {:?}",
                            template.msgid
                        );
                        assert_eq!(
                            extract_placeholders(form),
                            expected_ph,
                            "{lang}.po placeholder mismatch in plural form {form_idx} for {:?}",
                            template.msgid
                        );
                    }
                } else {
                    assert!(
                        !tr_entry.msgstr.trim().is_empty(),
                        "{lang}.po has empty msgstr for {:?}",
                        template.msgid
                    );
                    assert_eq!(
                        extract_placeholders(&tr_entry.msgstr),
                        expected_ph,
                        "{lang}.po placeholder mismatch for {:?}",
                        template.msgid
                    );
                }
            }
        }
    }

    #[test]
    fn test_gettext_live_lookup_for_all_languages() {
        let _guard = ENV_LOCK.lock().unwrap();
        let locale_dir = env!("IMPRINT_BUILD_LOCALEDIR");
        assert!(Path::new(locale_dir).is_dir());

        let prev_lc_all = std::env::var_os("LC_ALL");
        let prev_lang = std::env::var_os("LANGUAGE");

        unsafe {
            std::env::set_var("LC_ALL", "en_US.UTF-8");
        }

        let expectations = [
            (
                "es",
                "Printers",
                "Impresoras",
                "Imprimir (2 páginas)",
                "Identificar impresora",
                "Exportar diagnóstico…",
                "Abrir interfaz web",
            ),
            (
                "pt",
                "Printers",
                "Impressoras",
                "Imprimir (2 páginas)",
                "Identificar impressora",
                "Exportar diagnóstico…",
                "Abrir interface web",
            ),
            (
                "fr",
                "Printers",
                "Imprimantes",
                "Imprimer (2 pages)",
                "Identifier l’imprimante",
                "Exporter le diagnostic…",
                "Ouvrir l’interface web",
            ),
            (
                "de",
                "Printers",
                "Drucker",
                "Drucken (2 Seiten)",
                "Drucker identifizieren",
                "Diagnose exportieren…",
                "Weboberfläche öffnen",
            ),
            (
                "it",
                "Printers",
                "Stampanti",
                "Stampa (2 pagine)",
                "Identifica stampante",
                "Esporta diagnostica…",
                "Apri interfaccia web",
            ),
        ];

        for (
            lang,
            key,
            expected_label,
            expected_plural,
            expected_identify,
            expected_diag,
            expected_web,
        ) in expectations
        {
            unsafe {
                std::env::set_var("LANGUAGE", lang);
            }
            init_with_dir(Path::new(locale_dir));
            assert_eq!(tr(key), expected_label, "tr failed for {lang}");
            assert_eq!(
                tr("Identify Printer"),
                expected_identify,
                "Identify Printer failed for {lang}"
            );
            assert_eq!(
                tr("Export Diagnostics…"),
                expected_diag,
                "Export Diagnostics failed for {lang}"
            );
            assert_eq!(
                tr("Open Web Interface"),
                expected_web,
                "Open Web Interface failed for {lang}"
            );
            assert_eq!(
                ntr_fmt(
                    "Print ({count} page)",
                    "Print ({count} pages)",
                    2,
                    &[("count", "2")],
                ),
                expected_plural,
                "ntr_fmt failed for {lang}"
            );
        }

        unsafe {
            match prev_lc_all {
                Some(v) => std::env::set_var("LC_ALL", v),
                None => std::env::remove_var("LC_ALL"),
            }
            match prev_lang {
                Some(v) => std::env::set_var("LANGUAGE", v),
                None => std::env::remove_var("LANGUAGE"),
            }
        }
    }
}

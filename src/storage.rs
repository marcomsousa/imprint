use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use gtk4::glib;

use crate::cups::DiscoveredPrinter;

const CURRENT_SCHEMA_VERSION: i32 = 1;
const META_GROUP: &str = "imprint";
const MANUAL_SECTION: &str = "manual";
const MANUAL_ENTRY_PREFIX: &str = "manual:";
const LEGACY_PRINTER_PREFIX: &str = "printer:";
const KEY_SCHEMA_VERSION: &str = "schema-version";
const KEY_MANUAL_PRINTERS: &str = "printers";

pub fn printers_config_path() -> PathBuf {
    glib::user_config_dir().join("imprint").join("printers.conf")
}

fn backup_path_for(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("printers.conf");
    path.with_file_name(format!("{file_name}.bak"))
}

pub fn load_manual_printers() -> Vec<DiscoveredPrinter> {
    load_manual_printers_from(&printers_config_path())
}

pub fn load_manual_printers_from(path: &Path) -> Vec<DiscoveredPrinter> {
    if let Ok(contents) = fs::read_to_string(path) {
        match parse_keyfile_printers(&contents) {
            Ok(list) => return list,
            Err(err) => {
                eprintln!(
                    "Warning: could not parse printers config at {}: {err}",
                    path.display()
                );
            }
        }
    }

    let backup = backup_path_for(path);
    if let Ok(contents) = fs::read_to_string(&backup) {
        match parse_keyfile_printers(&contents) {
            Ok(list) => {
                eprintln!("Recovered printers config from backup {}", backup.display());
                return list;
            }
            Err(err) => {
                eprintln!(
                    "Warning: could not parse backup printers config at {}: {err}",
                    backup.display()
                );
            }
        }
    }

    Vec::new()
}

fn parse_keyfile_printers(contents: &str) -> Result<Vec<DiscoveredPrinter>, glib::Error> {
    let kf = glib::KeyFile::new();
    kf.load_from_data(contents, glib::KeyFileFlags::NONE)?;

    if kf.has_group(META_GROUP)
        && let Ok(version) = kf.integer(META_GROUP, KEY_SCHEMA_VERSION)
        && version > CURRENT_SCHEMA_VERSION
    {
        eprintln!(
            "Info: reading printers.conf schema-version {version} with reader v{CURRENT_SCHEMA_VERSION} (forward-compatible mode)"
        );
    }

    let mut group_order: Vec<String> = Vec::new();
    let mut visited_groups = HashSet::new();

    if kf.has_group(MANUAL_SECTION)
        && let Ok(ids) = kf.string_list(MANUAL_SECTION, KEY_MANUAL_PRINTERS)
    {
        for id in ids {
            let trimmed = id.trim();
            if trimmed.is_empty() {
                continue;
            }
            let group = if trimmed.starts_with(MANUAL_ENTRY_PREFIX) {
                trimmed.to_string()
            } else {
                format!("{MANUAL_ENTRY_PREFIX}{trimmed}")
            };
            if kf.has_group(&group) && visited_groups.insert(group.clone()) {
                group_order.push(group);
            }
        }
    }

    for group in kf.groups() {
        let g = group.as_str();
        if (g.starts_with(MANUAL_ENTRY_PREFIX) || g.starts_with(LEGACY_PRINTER_PREFIX))
            && visited_groups.insert(g.to_string())
        {
            group_order.push(g.to_string());
        }
    }

    let mut seen_uris = HashSet::new();
    let mut seen_uuids = HashSet::new();
    let mut ordered: Vec<(i32, usize, DiscoveredPrinter)> = Vec::new();

    for (idx, group_name) in group_order.iter().enumerate() {
        let Some(printer) = parse_printer_group(&kf, group_name, &mut seen_uris, &mut seen_uuids)
        else {
            continue;
        };
        let order = kf.integer(group_name, "order").unwrap_or(idx as i32);
        ordered.push((order, idx, printer));
    }

    ordered.sort_by_key(|(order, idx, _)| (*order, *idx));
    Ok(ordered.into_iter().map(|(_, _, p)| p).collect())
}

fn parse_printer_group(
    kf: &glib::KeyFile,
    group_name: &str,
    seen_uris: &mut HashSet<String>,
    seen_uuids: &mut HashSet<String>,
) -> Option<DiscoveredPrinter> {
    let uri = kf.string(group_name, "uri").ok()?.trim().to_string();
    if !is_valid_ipp_uri(&uri) {
        return None;
    }

    let name = read_non_empty(kf, group_name, "name")?;
    let host = read_non_empty(kf, group_name, "host")?;

    let uuid = read_non_empty(kf, group_name, "uuid");
    if !seen_uris.insert(uri.clone()) {
        return None;
    }
    if let Some(ref u) = uuid
        && !seen_uuids.insert(u.clone())
    {
        return None;
    }

    let fallback_uri =
        read_non_empty(kf, group_name, "fallback-uri").filter(|fb| is_valid_ipp_uri(fb));
    let port = kf
        .integer(group_name, "port")
        .unwrap_or(631)
        .clamp(1, 65535);
    let resource = read_non_empty(kf, group_name, "resource")
        .unwrap_or_else(|| "/ipp/print".to_string());
    let make_and_model = read_non_empty(kf, group_name, "make-and-model");
    let location = read_non_empty(kf, group_name, "location");
    let is_ipps = kf
        .boolean(group_name, "is-ipps")
        .unwrap_or_else(|_| uri.to_ascii_lowercase().starts_with("ipps://"));

    Some(DiscoveredPrinter {
        name,
        uri,
        fallback_uri,
        host,
        port,
        resource,
        make_and_model,
        uuid,
        location,
        admin_url: None,
        pdl: None,
        supports_color: true,
        supports_duplex: false,
        is_ipps,
        is_manual: true,
    })
}

fn read_non_empty(kf: &glib::KeyFile, group: &str, key: &str) -> Option<String> {
    let val = kf.string(group, key).ok()?;
    let trimmed = val.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn is_valid_ipp_uri(uri: &str) -> bool {
    let lower = uri.to_ascii_lowercase();
    (lower.starts_with("ipps://") || lower.starts_with("ipp://")) && uri.len() > "ipp://".len()
}

pub fn save_manual_printers(printers: &[DiscoveredPrinter]) -> io::Result<()> {
    save_manual_printers_to(&printers_config_path(), printers)
}

pub fn save_manual_printers_to(path: &Path, printers: &[DiscoveredPrinter]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
        set_private_dir_mode(parent);
    }

    let existing_kf = fs::read_to_string(path).ok().and_then(|contents| {
        let kf = glib::KeyFile::new();
        kf.load_from_data(&contents, glib::KeyFileFlags::KEEP_COMMENTS)
            .ok()
            .map(|()| (contents, kf))
    });

    if let Some((ref old_contents, _)) = existing_kf {
        let backup = backup_path_for(path);
        if let Err(err) = atomic_write_private(&backup, old_contents.as_bytes()) {
            eprintln!(
                "Warning: could not write backup config {}: {err}",
                backup.display()
            );
        }
    }

    let out_kf = glib::KeyFile::new();
    let mut schema_ver = CURRENT_SCHEMA_VERSION;
    if let Some((_, ref prev)) = existing_kf {
        if let Ok(prev_ver) = prev.integer(META_GROUP, KEY_SCHEMA_VERSION)
            && prev_ver > schema_ver
        {
            schema_ver = prev_ver;
        }
        preserve_unknown_groups(prev, &out_kf);
    }
    out_kf.set_integer(META_GROUP, KEY_SCHEMA_VERSION, schema_ver);

    let known_printer_keys: &[&str] = &[
        "uri",
        "fallback-uri",
        "name",
        "host",
        "port",
        "resource",
        "make-and-model",
        "uuid",
        "location",
        "is-ipps",
        "order",
    ];

    let mut seen_uris = HashSet::new();
    let mut manual_ids = Vec::new();
    for p in printers {
        if !p.is_manual || !is_valid_ipp_uri(&p.uri) || !seen_uris.insert(&p.uri) {
            continue;
        }
        let idx = manual_ids.len();
        let id = idx.to_string();
        let group = format!("{MANUAL_ENTRY_PREFIX}{id}");

        if let Some((_, ref prev)) = existing_kf {
            preserve_unknown_printer_keys(prev, &p.uri, &out_kf, &group, known_printer_keys);
        }

        out_kf.set_string(&group, "uri", &p.uri);
        if let Some(ref fb) = p.fallback_uri {
            out_kf.set_string(&group, "fallback-uri", fb);
        }
        out_kf.set_string(&group, "name", &p.name);
        out_kf.set_string(&group, "host", &p.host);
        out_kf.set_integer(&group, "port", p.port.clamp(1, 65535));
        out_kf.set_string(
            &group,
            "resource",
            if p.resource.is_empty() {
                "/ipp/print"
            } else {
                &p.resource
            },
        );
        if let Some(ref model) = p.make_and_model {
            out_kf.set_string(&group, "make-and-model", model);
        }
        if let Some(ref uuid) = p.uuid {
            out_kf.set_string(&group, "uuid", uuid);
        }
        if let Some(ref loc) = p.location {
            out_kf.set_string(&group, "location", loc);
        }
        out_kf.set_boolean(&group, "is-ipps", p.is_ipps);
        out_kf.set_integer(&group, "order", idx as i32);
        manual_ids.push(id);
    }

    let ids_val = if manual_ids.is_empty() {
        String::new()
    } else {
        format!("{};", manual_ids.join(";"))
    };
    out_kf.set_value(MANUAL_SECTION, KEY_MANUAL_PRINTERS, &ids_val);

    let serialized = out_kf.to_data();
    atomic_write_private(path, serialized.as_bytes())
}

fn preserve_unknown_groups(prev: &glib::KeyFile, target: &glib::KeyFile) {
    for group in prev.groups() {
        let group_name = group.as_str();
        if group_name == META_GROUP {
            copy_unknown_keys(prev, group_name, target, &[KEY_SCHEMA_VERSION]);
            continue;
        }
        if group_name == MANUAL_SECTION {
            copy_unknown_keys(prev, group_name, target, &[KEY_MANUAL_PRINTERS]);
            continue;
        }
        if group_name.starts_with(MANUAL_ENTRY_PREFIX)
            || group_name.starts_with(LEGACY_PRINTER_PREFIX)
        {
            continue;
        }
        copy_unknown_keys(prev, group_name, target, &[]);
    }
}

fn copy_unknown_keys(
    prev: &glib::KeyFile,
    group_name: &str,
    target: &glib::KeyFile,
    skip_keys: &[&str],
) {
    if let Ok(keys) = prev.keys(group_name) {
        for key in keys {
            let key_name = key.as_str();
            if !skip_keys.contains(&key_name)
                && let Ok(raw) = prev.value(group_name, key_name)
            {
                target.set_value(group_name, key_name, &raw);
            }
        }
    }
}

fn preserve_unknown_printer_keys(
    prev: &glib::KeyFile,
    uri: &str,
    target: &glib::KeyFile,
    target_group: &str,
    known_keys: &[&str],
) {
    for prev_group in prev.groups() {
        let prev_name = prev_group.as_str();
        if !prev_name.starts_with(MANUAL_ENTRY_PREFIX)
            && !prev_name.starts_with(LEGACY_PRINTER_PREFIX)
        {
            continue;
        }
        let matches_uri = prev
            .string(prev_name, "uri")
            .is_ok_and(|u| u.trim() == uri);
        if !matches_uri {
            continue;
        }
        if let Ok(keys) = prev.keys(prev_name) {
            for key in keys {
                let key_name = key.as_str();
                if !known_keys.contains(&key_name)
                    && let Ok(raw) = prev.value(prev_name, key_name)
                {
                    target.set_value(target_group, key_name, &raw);
                }
            }
        }
        break;
    }
}

fn atomic_write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("printers.conf");
    let tmp_path = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));

    {
        let mut file = create_private_file(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }

    fs::rename(&tmp_path, path)?;
    Ok(())
}

#[cfg(unix)]
fn create_private_file(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
}

#[cfg(not(unix))]
fn create_private_file(path: &Path) -> io::Result<File> {
    File::create(path)
}

#[cfg(unix)]
fn set_private_dir_mode(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
fn set_private_dir_mode(_dir: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(suffix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("imprint-store-{}-{suffix}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn manual_printer(name: &str, uri: &str) -> DiscoveredPrinter {
        DiscoveredPrinter {
            name: name.to_string(),
            uri: uri.to_string(),
            fallback_uri: None,
            host: "192.168.1.50".to_string(),
            port: 631,
            resource: "/ipp/print".to_string(),
            make_and_model: Some(name.to_string()),
            uuid: None,
            location: None,
            admin_url: None,
            pdl: None,
            supports_color: true,
            supports_duplex: false,
            is_ipps: uri.starts_with("ipps://"),
            is_manual: true,
        }
    }

    #[test]
    fn test_round_trip_keyfile_special_chars_and_filtering() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("printers.conf");

        let mut p1 = manual_printer(
            "Office; \"EcoTank\" \\ Pro",
            "ipps://printer.local:631/ipp/print",
        );
        p1.fallback_uri = Some("ipp://printer.local:631/ipp/print".to_string());
        p1.host = "printer.local".to_string();
        p1.make_and_model = Some("EcoTank\nSeries".to_string());
        p1.uuid = Some("urn:uuid:1234-5678".to_string());
        p1.location = Some("2nd Floor".to_string());

        let p2 = manual_printer("Warehouse Laser", "ipp://192.168.1.50:631/ipp/print");

        let mut auto = manual_printer("Auto mDNS", "ipps://auto.local:631/ipp/print");
        auto.is_manual = false;

        save_manual_printers_to(&path, &[p1, p2, auto]).expect("save should succeed");

        let saved_text = fs::read_to_string(&path).unwrap();
        assert!(saved_text.contains("[manual]"));
        assert!(saved_text.contains("printers=0;1;"));
        assert!(saved_text.contains("[manual:0]"));
        assert!(saved_text.contains("[manual:1]"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        assert!(
            !dir.join(format!(".printers.conf.{}.tmp", std::process::id()))
                .exists()
        );

        let loaded = load_manual_printers_from(&path);
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].name, "Office; \"EcoTank\" \\ Pro");
        assert_eq!(loaded[0].make_and_model.as_deref(), Some("EcoTank\nSeries"));
        assert_eq!(loaded[0].uuid.as_deref(), Some("urn:uuid:1234-5678"));
        assert!(loaded[0].is_ipps);
        assert!(loaded[0].is_manual);

        assert_eq!(loaded[1].name, "Warehouse Laser");
        assert!(!loaded[1].is_ipps);
        assert!(loaded[1].is_manual);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_forward_compatibility_preserves_future_schema_groups_and_keys() {
        let dir = temp_dir("forward");
        let path = dir.join("printers.conf");

        let future_conf = "\
[imprint]
schema-version=2
future-global-flag=true

[preferences]
default-duplex=two-sided-long-edge

[manual]
printers=0;
auto-probe-on-startup=true

[manual:0]
uri=ipps://printer.local:631/ipp/print
name=Studio Inkjet
host=printer.local
port=631
resource=/ipp/print
is-ipps=true
order=0
nickname=Studio
";
        fs::write(&path, future_conf).unwrap();

        let loaded = load_manual_printers_from(&path);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Studio Inkjet");

        let mut updated = loaded;
        updated[0].location = Some("Studio Desk".to_string());
        save_manual_printers_to(&path, &updated).expect("save should preserve future keys");

        let saved_text = fs::read_to_string(&path).unwrap();
        assert!(saved_text.contains("schema-version=2"));
        assert!(saved_text.contains("future-global-flag=true"));
        assert!(saved_text.contains("[preferences]"));
        assert!(saved_text.contains("default-duplex=two-sided-long-edge"));
        assert!(saved_text.contains("auto-probe-on-startup=true"));
        assert!(saved_text.contains("nickname=Studio"));
        assert!(saved_text.contains("location=Studio Desk"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_corruption_automatically_recovers_from_backup() {
        let dir = temp_dir("backup");
        let path = dir.join("printers.conf");

        let p1 = manual_printer("Primary Printer", "ipps://192.168.1.50:631/ipp/print");
        save_manual_printers_to(&path, std::slice::from_ref(&p1)).unwrap();

        let p2 = manual_printer("Second Printer", "ipp://192.168.1.51:631/ipp/print");
        save_manual_printers_to(&path, &[p1.clone(), p2]).unwrap();
        assert!(backup_path_for(&path).exists());

        fs::write(&path, "not valid keyfile = = [broken").unwrap();

        let recovered = load_manual_printers_from(&path);
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].uri, p1.uri);
        assert_eq!(recovered[0].name, "Primary Printer");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_validation_rejects_invalid_uris_and_deduplicates() {
        let dir = temp_dir("validate");
        let missing = dir.join("missing.conf");
        assert!(load_manual_printers_from(&missing).is_empty());

        let path = dir.join("printers.conf");
        let conf = "\
[imprint]
schema-version=1

[manual]
printers=0;1;2;3;

[manual:0]
uri=http://insecure.local/ipp/print
name=Bad Scheme
host=insecure.local

[manual:1]
uri=ipp://192.168.1.60:631/ipp/print
name=Valid Second
host=192.168.1.60
port=99999
order=20
uuid=urn:uuid:same

[manual:2]
uri=ipps://192.168.1.61:631/ipp/print
name=Duplicate UUID
host=192.168.1.61
uuid=urn:uuid:same

[manual:3]
uri=ipps://192.168.1.62:631/ipp/print
name=Valid First
host=192.168.1.62
order=5
";
        fs::write(&path, conf).unwrap();

        let loaded = load_manual_printers_from(&path);
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].name, "Valid First");
        assert_eq!(loaded[1].name, "Valid Second");
        assert_eq!(loaded[1].port, 65535);

        save_manual_printers_to(&path, &[]).unwrap();
        assert!(load_manual_printers_from(&path).is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}

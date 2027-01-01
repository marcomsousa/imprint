//! End-to-end mock IPP integration tests.
//!
//! Each test spawns its own ephemeral `ippeveprinter` (from `libcups` 3.0) bound to
//! `localhost` on a free port, runs the real `imprint` binary against it, and inspects
//! the output and the spool directory. Nothing here ever talks to a real printer:
//! every URI is built from a [`MockPrinter`].
//!
//! Requirements: `ippeveprinter` in `PATH`, plus a running system D-Bus and
//! `avahi-daemon` (ippeveprinter registers DNS-SD services). If `ippeveprinter` is
//! missing the tests are skipped locally, but fail when `CI` is set.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_imprint");
const PWG_MAGIC: &[u8] = b"RaS2";
const URF_MAGIC: &[u8] = b"UNIRAST\0";
const PDF_MAGIC: &[u8] = b"%PDF-";
const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

const FORWARDED_ENV: &[&str] = &[
    "PATH",
    "LD_LIBRARY_PATH",
    "HOME",
    "TMPDIR",
    "DBUS_SYSTEM_BUS_ADDRESS",
    "AVAHI_DAEMON_SOCKET",
    "LANG",
    "LC_ALL",
];

static COUNTER: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy)]
enum Kind {
    /// PWG Raster + Apple Raster (URF) + JPEG, color, duplex.
    Color,
    /// Apple Raster (URF) only, monochrome, simplex.
    MonoUrf,
    /// Direct PDF only, color, duplex.
    PdfOnly,
    /// PWG Raster + URF + JPEG, color, duplex, multi-tray + borderless (0 margins on all 4 sides).
    BorderlessTrays,
    /// PWG Raster + URF + JPEG, color, duplex, fixed 423 mm/100 margins, no media-source-supported.
    MarginedNoSource,
}

struct MockPrinter {
    child: Child,
    dir: PathBuf,
    uri: String,
    ipps_uri: String,
    name: String,
    model: String,
}

/// Returns `false` (and prints a note) when `ippeveprinter` is unavailable and we are
/// not running in CI, so developers without libcups tooling can still run `cargo test`.
fn mock_available() -> bool {
    let found = Command::new("ippeveprinter")
        .arg("--help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok();
    if !found {
        assert!(
            std::env::var_os("CI").is_none(),
            "ippeveprinter is required in CI but was not found in PATH"
        );
        eprintln!("SKIP: ippeveprinter not found in PATH");
    }
    found
}

fn free_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0))
        .expect("bind ephemeral port")
        .local_addr()
        .expect("local addr")
        .port()
}

fn unique_dir(prefix: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("imprint-{prefix}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

/// Runs `imprint` with the dry-run guard and password env vars cleared so every test
/// controls them explicitly.
fn imprint(args: &[&str]) -> Command {
    let mut cmd = Command::new(BIN);
    cmd.args(args)
        .env_remove("IMPRINT_DRY_RUN")
        .env_remove("IMPRINT_PDF_PASSWORD");
    cmd
}

fn stdout_of(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn run_ok(mut cmd: Command) -> String {
    let out = cmd.output().expect("run imprint");
    let stdout = stdout_of(&out);
    assert!(
        out.status.success(),
        "imprint failed ({:?}):\nstdout:\n{stdout}\nstderr:\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    stdout
}

impl MockPrinter {
    fn attr_conf_for(kind: Kind) -> Option<(&'static str, &'static str)> {
        match kind {
            Kind::BorderlessTrays => Some((
                "Imprint Mock Borderless Trays",
                "\
ATTR boolean color-supported true
ATTR integer copies-default 1
ATTR rangeOfInteger copies-supported 1-99
ATTR mimeMediaType document-format-default image/pwg-raster
ATTR mimeMediaType document-format-supported image/pwg-raster,image/urf,image/jpeg
ATTR integer pages-per-minute 20
ATTR integer pages-per-minute-color 10
ATTR keyword sides-default one-sided
ATTR keyword sides-supported one-sided,two-sided-long-edge,two-sided-short-edge
ATTR keyword print-color-mode-default auto
ATTR keyword print-color-mode-supported auto,color,monochrome
ATTR enum print-quality-default 4
ATTR enum print-quality-supported 3,4,5
ATTR resolution printer-resolution-default 300dpi
ATTR resolution printer-resolution-supported 300dpi,600dpi
ATTR enum orientation-requested-default 3
ATTR enum orientation-requested-supported 3,4,5,6
ATTR keyword media-default iso_a4_210x297mm
ATTR keyword media-ready iso_a4_210x297mm,na_letter_8.5x11in
ATTR keyword media-supported iso_a4_210x297mm,na_letter_8.5x11in
ATTR collection media-size-supported {
    MEMBER integer x-dimension 21000
    MEMBER integer y-dimension 29700
},{
    MEMBER integer x-dimension 21590
    MEMBER integer y-dimension 27940
}
ATTR keyword media-type-supported stationery,photographic-glossy
ATTR keyword media-source-supported main,alternate,manual,photo,rear
ATTR integer media-top-margin-supported 0,423
ATTR integer media-bottom-margin-supported 0,423
ATTR integer media-left-margin-supported 0,423
ATTR integer media-right-margin-supported 0,423
ATTR collection media-col-default {
    MEMBER integer media-bottom-margin 423
    MEMBER integer media-left-margin 423
    MEMBER integer media-right-margin 423
    MEMBER collection media-size {
        MEMBER integer x-dimension 21000
        MEMBER integer y-dimension 29700
    }
    MEMBER keyword media-source main
    MEMBER integer media-top-margin 423
    MEMBER keyword media-type stationery
}
ATTR collection media-col-ready {
    MEMBER integer media-bottom-margin 423
    MEMBER integer media-left-margin 423
    MEMBER integer media-right-margin 423
    MEMBER collection media-size {
        MEMBER integer x-dimension 21000
        MEMBER integer y-dimension 29700
    }
    MEMBER keyword media-source main
    MEMBER integer media-top-margin 423
    MEMBER keyword media-type stationery
},{
    MEMBER integer media-bottom-margin 423
    MEMBER integer media-left-margin 423
    MEMBER integer media-right-margin 423
    MEMBER collection media-size {
        MEMBER integer x-dimension 21590
        MEMBER integer y-dimension 27940
    }
    MEMBER keyword media-source alternate
    MEMBER integer media-top-margin 423
    MEMBER keyword media-type stationery
}
ATTR collection media-col-database {
    MEMBER collection media-size {
        MEMBER integer x-dimension 21000
        MEMBER integer y-dimension 29700
    }
},{
    MEMBER collection media-size {
        MEMBER integer x-dimension 21590
        MEMBER integer y-dimension 27940
    }
}
ATTR octetString printer-input-tray
     \"type=sheetFeedAutoRemovableTray;mediafeed=0;mediaxfeed=0;maxcapacity=250;level=-2;status=0;name=main\",
     \"type=sheetFeedAutoRemovableTray;mediafeed=0;mediaxfeed=0;maxcapacity=250;level=-2;status=0;name=alternate\",
     \"type=sheetFeedManual;mediafeed=0;mediaxfeed=0;maxcapacity=1;level=-2;status=0;name=manual\",
     \"type=sheetFeedAutoRemovableTray;mediafeed=0;mediaxfeed=0;maxcapacity=20;level=-2;status=0;name=photo\",
     \"type=sheetFeedManual;mediafeed=0;mediaxfeed=0;maxcapacity=1;level=-2;status=0;name=rear\"
ATTR text printer-make-and-model \"Imprint Mock Borderless Trays\"
",
            )),
            Kind::MarginedNoSource => Some((
                "Imprint Mock Margined NoSource",
                "\
ATTR boolean color-supported true
ATTR integer copies-default 1
ATTR rangeOfInteger copies-supported 1-99
ATTR mimeMediaType document-format-default image/pwg-raster
ATTR mimeMediaType document-format-supported image/pwg-raster,image/urf,image/jpeg
ATTR integer pages-per-minute 20
ATTR integer pages-per-minute-color 10
ATTR keyword sides-default one-sided
ATTR keyword sides-supported one-sided,two-sided-long-edge,two-sided-short-edge
ATTR keyword print-color-mode-default auto
ATTR keyword print-color-mode-supported auto,color,monochrome
ATTR enum print-quality-default 4
ATTR enum print-quality-supported 3,4,5
ATTR resolution printer-resolution-default 300dpi
ATTR resolution printer-resolution-supported 300dpi,600dpi
ATTR enum orientation-requested-default 3
ATTR enum orientation-requested-supported 3,4,5,6
ATTR keyword media-default iso_a4_210x297mm
ATTR keyword media-ready iso_a4_210x297mm
ATTR keyword media-supported iso_a4_210x297mm,na_letter_8.5x11in
ATTR collection media-size-supported {
    MEMBER integer x-dimension 21000
    MEMBER integer y-dimension 29700
},{
    MEMBER integer x-dimension 21590
    MEMBER integer y-dimension 27940
}
ATTR keyword media-type-supported stationery
ATTR integer media-top-margin-supported 423
ATTR integer media-bottom-margin-supported 423
ATTR integer media-left-margin-supported 423
ATTR integer media-right-margin-supported 423
ATTR collection media-col-default {
    MEMBER integer media-bottom-margin 423
    MEMBER integer media-left-margin 423
    MEMBER integer media-right-margin 423
    MEMBER collection media-size {
        MEMBER integer x-dimension 21000
        MEMBER integer y-dimension 29700
    }
    MEMBER integer media-top-margin 423
    MEMBER keyword media-type stationery
}
ATTR collection media-col-ready {
    MEMBER integer media-bottom-margin 423
    MEMBER integer media-left-margin 423
    MEMBER integer media-right-margin 423
    MEMBER collection media-size {
        MEMBER integer x-dimension 21000
        MEMBER integer y-dimension 29700
    }
    MEMBER integer media-top-margin 423
    MEMBER keyword media-type stationery
}
ATTR text printer-make-and-model \"Imprint Mock Margined NoSource\"
",
            )),
            _ => None,
        }
    }

    fn start(kind: Kind) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let attr_conf = Self::attr_conf_for(kind);
        type LegacyPrinterArgs<'a> = (&'a str, &'a str, &'a [&'a str]);
        let (model_label, legacy_args): (String, Option<LegacyPrinterArgs<'_>>) = match kind {
            Kind::Color => (
                "Imprint Mock Color ET-3850".to_string(),
                Some((
                    "Mock Color ET-3850",
                    "image/pwg-raster,image/urf,image/jpeg",
                    &["-k", "-2", "-s", "20,10"],
                )),
            ),
            Kind::MonoUrf => (
                "Imprint Mock Mono URF".to_string(),
                Some(("Mock Mono URF", "image/urf", &["-k", "-s", "20"])),
            ),
            Kind::PdfOnly => (
                "Imprint Mock Direct PDF".to_string(),
                Some(("Mock Direct PDF", "application/pdf", &["-k", "-2", "-s", "20,10"])),
            ),
            Kind::BorderlessTrays | Kind::MarginedNoSource => {
                let (m, _) = attr_conf.expect("attr conf");
                (m.to_string(), None)
            }
        };
        let name = format!("Imprint Mock {n} {}", std::process::id());

        for attempt in 1..=3 {
            let port = free_port();
            let dir = unique_dir("spool");
            let log = fs::File::create(dir.join("ippeveprinter.log")).expect("create log");
            let spool = dir.join("spool");
            fs::create_dir_all(&spool).expect("create spool");
            let keystore = dir.join("keys");
            fs::create_dir_all(&keystore).expect("create keystore");
            fs::set_permissions(&keystore, fs::Permissions::from_mode(0o700))
                .expect("chmod 0700 keystore");

            let hook_path = dir.join("capture-job.sh");
            let dir_escaped = dir.to_string_lossy().replace('\'', "'\\''");
            let hook_script = format!(
                "#!/bin/sh\nout_dir='{dir_escaped}'\njid=\"${{IPP_JOB_ID:-0}}\"\ntmp=\"$out_dir/job-$jid.env.tmp\"\ndst=\"$out_dir/job-$jid.env\"\nenv | grep -E '^(CONTENT_TYPE=|IPP_)' | sort > \"$tmp\"\nmv \"$tmp\" \"$dst\"\n"
            );
            fs::write(&hook_path, hook_script).expect("write capture-job hook");
            fs::set_permissions(&hook_path, fs::Permissions::from_mode(0o700))
                .expect("chmod 0700 capture-job hook");

            let mut cmd = Command::new("ippeveprinter");
            cmd.env_clear();
            for key in FORWARDED_ENV {
                if let Some(val) = std::env::var_os(key) {
                    cmd.env(key, val);
                }
            }
            cmd.args(["-v", "-n", "localhost", "-p", &port.to_string(), "-d"])
                .arg(&spool)
                .arg("-K")
                .arg(&keystore)
                .args(["-D", "file:///dev/null"])
                .arg("-c")
                .arg(&hook_path);
            if let Some((model, formats, extra)) = legacy_args {
                cmd.args(extra)
                    .args(["-M", "Imprint", "-m", model, "-f", formats]);
            } else if let Some((_, conf_body)) = attr_conf {
                // libcups 3.0.5 forbids combining -a with -2/-f/-m/-M/-s.
                let conf_path = dir.join("attrs.conf");
                fs::write(&conf_path, conf_body).expect("write ippeveprinter attrs.conf");
                cmd.arg("-k").arg("-a").arg(&conf_path);
            }
            let child = cmd
                .arg(&name)
                .stdout(log.try_clone().expect("clone log"))
                .stderr(log)
                .spawn()
                .expect("spawn ippeveprinter");

            let mut printer = MockPrinter {
                child,
                dir,
                uri: format!("ipp://127.0.0.1:{port}/ipp/print"),
                ipps_uri: format!("ipps://127.0.0.1:{port}/ipp/print"),
                name: name.clone(),
                model: model_label.clone(),
            };
            if printer.wait_ready() {
                return printer;
            }
            eprintln!(
                "mock printer attempt {attempt} failed on port {port}; log:\n{}",
                printer.read_log()
            );
        }
        panic!("could not start ippeveprinter after 3 attempts");
    }

    fn read_log(&self) -> String {
        fs::read_to_string(self.dir.join("ippeveprinter.log")).unwrap_or_default()
    }

    fn wait_job_env(&self, job_id: i32) -> HashMap<String, String> {
        let env_path = self.dir.join(format!("job-{job_id}.env"));
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Ok(contents) = fs::read_to_string(&env_path) {
                let mut map = HashMap::new();
                for line in contents.lines() {
                    if let Some((k, v)) = line.split_once('=') {
                        map.insert(k.to_string(), v.to_string());
                    }
                }
                return map;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!(
            "timed out waiting for captured job env file {env_path:?}; log:\n{}",
            self.read_log()
        );
    }

    fn wait_ready(&mut self) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return false;
            }
            let ok = imprint(&["--probe", &self.uri])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            if ok {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    fn spool_dir(&self) -> PathBuf {
        self.dir.join("spool")
    }

    /// All files ippeveprinter kept for received jobs, sorted by name.
    fn spool_files(&self) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = fs::read_dir(self.spool_dir())
            .map(|rd| {
                rd.filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.is_file())
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        files
    }

    fn assert_nothing_spooled(&self) {
        assert!(
            self.spool_files().is_empty(),
            "dry run must not submit a job, found: {:?}",
            self.spool_files()
        );
    }

    fn last_spool_file(&self) -> PathBuf {
        let file = self
            .spool_files()
            .pop()
            .expect("expected a spooled job file");
        assert!(
            fs::metadata(&file).map(|m| m.len() > 0).unwrap_or(false),
            "spool file {file:?} is empty"
        );
        file
    }
}

impl Drop for MockPrinter {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn read_prefix(path: &Path, len: usize) -> Vec<u8> {
    let mut buf = vec![0u8; len];
    let mut f = fs::File::open(path).expect("open file");
    let n = f.read(&mut buf).expect("read file");
    buf.truncate(n);
    buf
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

/// Writes a valid 4-page full-bleed A4 (595x842 pt) PDF with vivid distinct solid colors:
/// page 1 = red, page 2 = green, page 3 = blue, page 4 = yellow.
fn write_color_4p_pdf(path: &Path) -> PathBuf {
    let page_colors = [
        (1.0, 0.0, 0.0), // Page 1: Red
        (0.0, 1.0, 0.0), // Page 2: Green
        (0.0, 0.0, 1.0), // Page 3: Blue
        (1.0, 1.0, 0.0), // Page 4: Yellow
    ];
    let mut pdf = Vec::from(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".as_slice());
    let mut offsets = vec![0usize]; // object 0 unused

    let push_obj = |buf: &mut Vec<u8>, offs: &mut Vec<usize>, id: usize, body: &str| {
        assert_eq!(offs.len(), id);
        offs.push(buf.len());
        buf.extend_from_slice(format!("{id} 0 obj\n{body}\nendobj\n").as_bytes());
    };

    push_obj(&mut pdf, &mut offsets, 1, "<< /Type /Catalog /Pages 2 0 R >>");
    push_obj(
        &mut pdf,
        &mut offsets,
        2,
        "<< /Type /Pages /Kids [3 0 R 5 0 R 7 0 R 9 0 R] /Count 4 >>",
    );
    for (i, (r, g, b)) in page_colors.iter().enumerate() {
        let page_id = 3 + i * 2;
        let stream_id = page_id + 1;
        push_obj(
            &mut pdf,
            &mut offsets,
            page_id,
            &format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents {stream_id} 0 R /Resources << >> >>"
            ),
        );
        let content = format!("{r:.1} {g:.1} {b:.1} rg 0 0 595 842 re f\n");
        push_obj(
            &mut pdf,
            &mut offsets,
            stream_id,
            &format!(
                "<< /Length {} >>\nstream\n{content}endstream",
                content.len()
            ),
        );
    }

    let xref_pos = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n", offsets.len()).as_bytes());
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets.iter().skip(1) {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
            offsets.len()
        )
        .as_bytes(),
    );
    fs::write(path, pdf).expect("write synthetic color-4p.pdf");
    path.to_path_buf()
}

fn decode_packbits_page(
    data: &[u8],
    pos: &mut usize,
    height: u32,
    bytes_per_line: usize,
    pixel_bytes: usize,
    mut on_row: impl FnMut(u32, &[u8]),
) -> Result<(), String> {
    if pixel_bytes == 0 || bytes_per_line == 0 {
        return Err("invalid zero pixel_bytes or bytes_per_line".to_string());
    }
    let mut line_buf = vec![0u8; bytes_per_line];
    let mut rows_done: u32 = 0;
    while rows_done < height {
        let repeat = *data
            .get(*pos)
            .ok_or_else(|| format!("unexpected EOF reading row repeat at offset {}", *pos))?
            as u32;
        *pos += 1;

        let mut line_bytes: usize = 0;
        while line_bytes < bytes_per_line {
            let ctrl = *data
                .get(*pos)
                .ok_or_else(|| format!("unexpected EOF reading packbits ctrl at offset {}", *pos))?
                as i8;
            *pos += 1;

            if ctrl >= 0 {
                let count = (ctrl as usize) + 1;
                let px = data
                    .get(*pos..*pos + pixel_bytes)
                    .ok_or_else(|| format!("truncated repeated pixel at offset {}", *pos))?;
                *pos += pixel_bytes;
                let next = line_bytes
                    .checked_add(count * pixel_bytes)
                    .ok_or_else(|| "scanline byte overflow".to_string())?;
                if next > bytes_per_line {
                    return Err(format!(
                        "decoded scanline overflowed bytes_per_line ({next} > {bytes_per_line})"
                    ));
                }
                for c in 0..count {
                    let dst = line_bytes + c * pixel_bytes;
                    line_buf[dst..dst + pixel_bytes].copy_from_slice(px);
                }
                line_bytes = next;
            } else {
                let count = (-(ctrl as i16) + 1) as usize;
                let span = count * pixel_bytes;
                let src = data
                    .get(*pos..*pos + span)
                    .ok_or_else(|| format!("truncated literal pixels at offset {}", *pos))?;
                *pos += span;
                let next = line_bytes
                    .checked_add(span)
                    .ok_or_else(|| "scanline byte overflow".to_string())?;
                if next > bytes_per_line {
                    return Err(format!(
                        "decoded scanline overflowed bytes_per_line ({next} > {bytes_per_line})"
                    ));
                }
                line_buf[line_bytes..next].copy_from_slice(src);
                line_bytes = next;
            }
        }
        for r in 0..=repeat {
            on_row(rows_done + r, &line_buf);
        }
        rows_done = rows_done
            .checked_add(repeat + 1)
            .ok_or_else(|| "row counter overflow".to_string())?;
    }
    if rows_done != height {
        return Err(format!(
            "decoded row count mismatch ({rows_done} != {height})"
        ));
    }
    Ok(())
}

type SampledPwgPage = (PwgPageHeader, Vec<[u8; 3]>);

/// Samples specific `(x, y)` coordinates from every page in a 24-bpp PWG Raster stream
/// using O(width) memory.
fn sample_pwg_raster_rgb(
    data: &[u8],
    coords_for_page: impl Fn(&PwgPageHeader) -> Vec<(u32, u32)>,
) -> Result<Vec<SampledPwgPage>, String> {
    if !data.starts_with(PWG_MAGIC) {
        return Err("missing RaS2 magic header".to_string());
    }
    let mut pos = PWG_MAGIC.len();
    let mut out = Vec::new();
    while pos < data.len() {
        let hdr = data
            .get(pos..pos + 1796)
            .ok_or_else(|| format!("truncated PWG page header at offset {pos}"))?;
        let page = PwgPageHeader {
            duplex: read_be_u32(hdr, 272)?,
            xdpi: read_be_u32(hdr, 276)?,
            ydpi: read_be_u32(hdr, 280)?,
            tumble: read_be_u32(hdr, 368)?,
            width: read_be_u32(hdr, 372)?,
            height: read_be_u32(hdr, 376)?,
            bits_per_color: read_be_u32(hdr, 384)?,
            bits_per_pixel: read_be_u32(hdr, 388)?,
            bytes_per_line: read_be_u32(hdr, 392)?,
            color_space: read_be_u32(hdr, 400)?,
            total_page_count: read_be_u32(hdr, 452)?,
        };
        if page.bits_per_pixel != 24 {
            return Err(format!(
                "expected 24-bpp PWG raster for RGB sampling, got {}",
                page.bits_per_pixel
            ));
        }
        pos += 1796;
        let coords = coords_for_page(&page);
        let mut samples = vec![[0u8; 3]; coords.len()];
        decode_packbits_page(
            data,
            &mut pos,
            page.height,
            page.bytes_per_line as usize,
            3,
            |y, row| {
                for (i, &(sx, sy)) in coords.iter().enumerate() {
                    if sy == y {
                        let off = (sx as usize) * 3;
                        samples[i] = [row[off], row[off + 1], row[off + 2]];
                    }
                }
            },
        )?;
        out.push((page, samples));
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PageColor {
    White,
    Red,
    Green,
    Blue,
    Yellow,
}

fn classify_rgb(rgb: [u8; 3]) -> PageColor {
    let [r, g, b] = rgb;
    if r >= 235 && g >= 235 && b >= 235 {
        PageColor::White
    } else if r >= 200 && g <= 55 && b <= 55 {
        PageColor::Red
    } else if r <= 55 && g >= 200 && b <= 55 {
        PageColor::Green
    } else if r <= 55 && g <= 55 && b >= 200 {
        PageColor::Blue
    } else if r >= 200 && g >= 200 && b <= 55 {
        PageColor::Yellow
    } else {
        panic!("unexpected sampled RGB pixel {rgb:?}");
    }
}

fn assert_png(path: &Path) {
    let meta = fs::metadata(path).unwrap_or_else(|e| panic!("missing {path:?}: {e}"));
    assert!(meta.len() > 0, "{path:?} is empty");
    assert_eq!(read_prefix(path, 8), PNG_MAGIC, "invalid PNG header");
}

// --- Zero-dependency PWG Raster / Apple Raster (URF) header parsers -----------------

#[derive(Debug, Clone, Copy)]
struct PwgPageHeader {
    duplex: u32,
    xdpi: u32,
    ydpi: u32,
    #[allow(dead_code)]
    tumble: u32,
    width: u32,
    height: u32,
    #[allow(dead_code)]
    bits_per_color: u32,
    bits_per_pixel: u32,
    bytes_per_line: u32,
    color_space: u32,
    total_page_count: u32,
}

#[derive(Debug, Clone, Copy)]
struct UrfPageHeader {
    bits_per_pixel: u8,
    color_space: u8,
    #[allow(dead_code)]
    duplex: u8,
    #[allow(dead_code)]
    quality: u8,
    width: u32,
    height: u32,
    dpi: u32,
}

fn read_be_u32(slice: &[u8], offset: usize) -> Result<u32, String> {
    let bytes: [u8; 4] = slice
        .get(offset..offset + 4)
        .ok_or_else(|| format!("header truncated at offset {offset}"))?
        .try_into()
        .map_err(|_| format!("invalid u32 at offset {offset}"))?;
    Ok(u32::from_be_bytes(bytes))
}

fn skip_packbits_page(
    data: &[u8],
    pos: &mut usize,
    height: u32,
    bytes_per_line: usize,
    pixel_bytes: usize,
) -> Result<(), String> {
    if pixel_bytes == 0 || bytes_per_line == 0 {
        return Err("invalid zero pixel_bytes or bytes_per_line".to_string());
    }
    let mut rows_done: u32 = 0;
    while rows_done < height {
        let repeat = *data
            .get(*pos)
            .ok_or_else(|| format!("unexpected EOF reading row repeat at offset {}", *pos))?
            as u32;
        *pos += 1;

        let mut line_bytes: usize = 0;
        while line_bytes < bytes_per_line {
            let ctrl = *data
                .get(*pos)
                .ok_or_else(|| format!("unexpected EOF reading packbits ctrl at offset {}", *pos))?
                as i8;
            *pos += 1;

            if ctrl >= 0 {
                let count = (ctrl as usize) + 1;
                if *pos + pixel_bytes > data.len() {
                    return Err(format!("truncated repeated pixel at offset {}", *pos));
                }
                *pos += pixel_bytes;
                line_bytes = line_bytes
                    .checked_add(count * pixel_bytes)
                    .ok_or_else(|| "scanline byte overflow".to_string())?;
            } else {
                let count = (-(ctrl as i16) + 1) as usize;
                let span = count * pixel_bytes;
                if *pos + span > data.len() {
                    return Err(format!("truncated literal pixels at offset {}", *pos));
                }
                *pos += span;
                line_bytes = line_bytes
                    .checked_add(span)
                    .ok_or_else(|| "scanline byte overflow".to_string())?;
            }
            if line_bytes > bytes_per_line {
                return Err(format!(
                    "decoded scanline overflowed bytes_per_line ({line_bytes} > {bytes_per_line})"
                ));
            }
        }
        rows_done = rows_done
            .checked_add(repeat + 1)
            .ok_or_else(|| "row counter overflow".to_string())?;
    }
    if rows_done != height {
        return Err(format!(
            "decoded row count mismatch ({rows_done} != {height})"
        ));
    }
    Ok(())
}

fn parse_pwg_raster(data: &[u8]) -> Result<Vec<PwgPageHeader>, String> {
    if !data.starts_with(PWG_MAGIC) {
        return Err("missing RaS2 magic header".to_string());
    }
    let mut pos = PWG_MAGIC.len();
    let mut pages = Vec::new();
    while pos < data.len() {
        let hdr = data
            .get(pos..pos + 1796)
            .ok_or_else(|| format!("truncated PWG page header at offset {pos}"))?;
        let page = PwgPageHeader {
            duplex: read_be_u32(hdr, 272)?,
            xdpi: read_be_u32(hdr, 276)?,
            ydpi: read_be_u32(hdr, 280)?,
            tumble: read_be_u32(hdr, 368)?,
            width: read_be_u32(hdr, 372)?,
            height: read_be_u32(hdr, 376)?,
            bits_per_color: read_be_u32(hdr, 384)?,
            bits_per_pixel: read_be_u32(hdr, 388)?,
            bytes_per_line: read_be_u32(hdr, 392)?,
            color_space: read_be_u32(hdr, 400)?,
            total_page_count: read_be_u32(hdr, 452)?,
        };
        pos += 1796;
        let pixel_bytes = (page.bits_per_pixel as usize).div_ceil(8);
        skip_packbits_page(
            data,
            &mut pos,
            page.height,
            page.bytes_per_line as usize,
            pixel_bytes,
        )?;
        pages.push(page);
    }
    Ok(pages)
}

fn parse_urf_raster(data: &[u8]) -> Result<(u32, Vec<UrfPageHeader>), String> {
    if !data.starts_with(URF_MAGIC) || data.len() < 12 {
        return Err("missing UNIRAST magic header".to_string());
    }
    let declared_pages = read_be_u32(data, 8)?;
    let mut pos = 12usize;
    let mut pages = Vec::new();
    while pos < data.len() {
        let hdr = data
            .get(pos..pos + 32)
            .ok_or_else(|| format!("truncated URF page header at offset {pos}"))?;
        let page = UrfPageHeader {
            bits_per_pixel: hdr[0],
            color_space: hdr[1],
            duplex: hdr[2],
            quality: hdr[3],
            width: read_be_u32(hdr, 12)?,
            height: read_be_u32(hdr, 16)?,
            dpi: read_be_u32(hdr, 20)?,
        };
        pos += 32;
        let pixel_bytes = (page.bits_per_pixel as usize).div_ceil(8);
        let bytes_per_line = (page.width as usize) * pixel_bytes;
        skip_packbits_page(data, &mut pos, page.height, bytes_per_line, pixel_bytes)?;
        pages.push(page);
    }
    if pages.len() != declared_pages as usize {
        return Err(format!(
            "URF page count mismatch: header declared {declared_pages}, parsed {}",
            pages.len()
        ));
    }
    Ok((declared_pages, pages))
}

// --- Discovery / probe ---------------------------------------------------------------

#[test]
fn probe_color_printer_reports_pwg_raster_capabilities() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::Color);
    let out = run_ok(imprint(&["--probe", &p.uri]));
    assert!(out.contains(&p.model), "model missing:\n{out}");
    assert!(out.contains("Test Print  : image/pwg-raster"), "{out}");
}

#[test]
fn probe_mono_printer_reports_urf_only() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::MonoUrf);
    let out = run_ok(imprint(&["--probe", &p.uri]));
    assert!(out.contains(&p.model), "model missing:\n{out}");
    assert!(out.contains("Test Print  : image/urf"), "{out}");
}

// --- Test page -----------------------------------------------------------------------

#[test]
fn test_print_dry_run_exports_png_and_sends_nothing() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::Color);
    let png = p.dir.join("mock-color.png");
    let out = run_ok(imprint(&[
        "--test-print",
        &p.uri,
        "--dry-run",
        "--save-png",
        png.to_str().unwrap(),
    ]));
    assert!(out.contains("Dry-run OK"), "{out}");
    assert_png(&png);
    p.assert_nothing_spooled();
}

#[test]
fn env_dry_run_guard_blocks_test_print() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::Color);
    let mut cmd = imprint(&["--test-print", &p.uri]);
    cmd.env("IMPRINT_DRY_RUN", "1");
    let out = run_ok(cmd);
    assert!(out.contains("Dry-run OK"), "{out}");
    p.assert_nothing_spooled();
}

#[test]
fn test_print_submits_pwg_raster_job() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::Color);
    let out = run_ok(imprint(&["--test-print", &p.uri]));
    assert!(out.contains("Submitted job #1"), "{out}");
    assert_eq!(read_prefix(&p.last_spool_file(), 4), PWG_MAGIC);
}

#[test]
fn test_print_submits_apple_raster_job() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::MonoUrf);
    let out = run_ok(imprint(&["--test-print", &p.uri]));
    assert!(out.contains("Submitted job #1"), "{out}");
    assert_eq!(read_prefix(&p.last_spool_file(), 8), URF_MAGIC);
}

// --- PDF printing --------------------------------------------------------------------

#[test]
fn print_pdf_dry_run_with_options_exports_preview_png() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::Color);
    let pdf = fixture("sample-3p.pdf");
    let png = p.dir.join("pdf-preview.png");
    let out = run_ok(imprint(&[
        "--print-pdf",
        &p.uri,
        pdf.to_str().unwrap(),
        "--pages",
        "1-2",
        "--color",
        "monochrome",
        "--dpi",
        "300",
        "--orientation",
        "portrait",
        "--scaling",
        "fit",
        "--dry-run",
        "--save-preview-png",
        png.to_str().unwrap(),
    ]));
    assert!(out.contains("2 selected page(s), 2 total sheet(s)"), "{out}");
    assert!(out.contains("Dry-run OK"), "{out}");
    assert_png(&png);
    p.assert_nothing_spooled();
}

#[test]
fn env_dry_run_guard_blocks_print_pdf() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::Color);
    let pdf = fixture("sample-3p.pdf");
    let mut cmd = imprint(&["--print-pdf", &p.uri, pdf.to_str().unwrap(), "--pages", "1"]);
    cmd.env("IMPRINT_DRY_RUN", "1");
    let out = run_ok(cmd);
    assert!(out.contains("Dry-run OK"), "{out}");
    p.assert_nothing_spooled();
}

#[test]
fn print_pdf_submits_multipage_pwg_raster_job() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::Color);
    let pdf = fixture("sample-3p.pdf");
    let out = run_ok(imprint(&[
        "--print-pdf",
        &p.uri,
        pdf.to_str().unwrap(),
        "--pages",
        "1-2",
        "--dpi",
        "300",
        "--quality",
        "high",
        "--orientation",
        "portrait",
    ]));
    assert!(out.contains("Submitted job #1"), "{out}");
    assert_eq!(read_prefix(&p.last_spool_file(), 4), PWG_MAGIC);
}

#[test]
fn print_pdf_submits_multipage_apple_raster_job() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::MonoUrf);
    let pdf = fixture("sample-3p.pdf");
    let out = run_ok(imprint(&[
        "--print-pdf",
        &p.uri,
        pdf.to_str().unwrap(),
        "--pages",
        "1,3",
        "--color",
        "monochrome",
    ]));
    assert!(out.contains("Submitted job #1"), "{out}");
    let header = read_prefix(&p.last_spool_file(), 12);
    assert_eq!(&header[..8], URF_MAGIC, "expected UNIRAST header");
    assert_eq!(&header[8..12], &[0, 0, 0, 2], "expected 2 pages in URF header");
}

// --- Password-protected PDFs ---------------------------------------------------------

#[test]
fn encrypted_pdf_requires_the_correct_password() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::Color);
    let pdf = fixture("encrypted.pdf");
    let pdf = pdf.to_str().unwrap();

    let no_password = imprint(&["--print-pdf", &p.uri, pdf, "--dry-run"])
        .output()
        .expect("run imprint");
    assert!(!no_password.status.success(), "missing password must fail");

    let wrong = imprint(&["--print-pdf", &p.uri, pdf, "--password", "wrong-pw", "--dry-run"])
        .output()
        .expect("run imprint");
    assert!(!wrong.status.success(), "wrong password must fail");

    let by_arg = run_ok(imprint(&[
        "--print-pdf",
        &p.uri,
        pdf,
        "--password",
        "imprint-secret",
        "--dry-run",
    ]));
    assert!(by_arg.contains("Dry-run OK"), "{by_arg}");

    let mut by_env = imprint(&["--print-pdf", &p.uri, pdf, "--dry-run"]);
    by_env.env("IMPRINT_PDF_PASSWORD", "imprint-secret");
    let by_env = run_ok(by_env);
    assert!(by_env.contains("Dry-run OK"), "{by_env}");

    p.assert_nothing_spooled();
}

// --- Redacted Diagnostics ------------------------------------------------------------

#[test]
fn diagnostics_cli_redacts_local_ip_and_reports_capabilities() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::Color);
    let out = run_ok(imprint(&["--diagnostics", &p.uri]));

    assert!(!out.contains("127.0.0.1"), "diagnostic report must redact IP: {out}");
    assert!(out.contains("redacted_uri:"), "{out}");
    assert!(out.contains("make_and_model:"), "{out}");
    assert!(out.contains("operations_supported:"), "{out}");
    p.assert_nothing_spooled();
}

// --- Job attribute verification via ippeveprinter -c ---------------------------------

#[test]
fn print_pdf_forwards_ipp_job_attributes_to_printer() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::Color);
    let pdf = fixture("sample-3p.pdf");

    let out1 = run_ok(imprint(&[
        "--print-pdf",
        &p.uri,
        pdf.to_str().unwrap(),
        "--pages",
        "1-2",
        "--copies",
        "2",
        "--color",
        "monochrome",
        "--sides",
        "two-sided-long-edge",
        "--media",
        "na_letter_8.5x11in",
        "--media-type",
        "stationery",
        "--quality",
        "high",
        "--dpi",
        "300",
    ]));
    assert!(out1.contains("Submitted job #1"), "{out1}");

    let env1 = p.wait_job_env(1);
    assert_eq!(
        env1.get("CONTENT_TYPE").map(String::as_str),
        Some("image/pwg-raster"),
        "env1={env1:?}"
    );
    assert_eq!(
        env1.get("IPP_JOB_NAME").map(String::as_str),
        Some("sample-3p.pdf"),
        "env1={env1:?}"
    );
    assert_eq!(
        env1.get("IPP_COPIES").map(String::as_str),
        Some("2"),
        "env1={env1:?}"
    );
    assert_eq!(
        env1.get("IPP_SIDES").map(String::as_str),
        Some("two-sided-long-edge"),
        "env1={env1:?}"
    );
    assert_eq!(
        env1.get("IPP_PRINT_COLOR_MODE").map(String::as_str),
        Some("monochrome"),
        "env1={env1:?}"
    );
    assert!(
        matches!(
            env1.get("IPP_PRINT_QUALITY").map(String::as_str),
            Some("high" | "5")
        ),
        "unexpected IPP_PRINT_QUALITY in env1={env1:?}"
    );
    let media_col = env1
        .get("IPP_MEDIA_COL")
        .unwrap_or_else(|| panic!("expected IPP_MEDIA_COL in env1={env1:?}"));
    assert!(
        media_col.contains("stationery")
            && media_col.contains("21590")
            && media_col.contains("27940"),
        "unexpected IPP_MEDIA_COL={media_col:?}"
    );

    let out2 = run_ok(imprint(&[
        "--print-pdf",
        &p.uri,
        pdf.to_str().unwrap(),
        "--pages",
        "1",
        "--media",
        "iso_a4_210x297mm",
    ]));
    assert!(out2.contains("Submitted job #2"), "{out2}");

    let env2 = p.wait_job_env(2);
    let media_col2 = env2
        .get("IPP_MEDIA_COL")
        .unwrap_or_else(|| panic!("expected IPP_MEDIA_COL in env2={env2:?}"));
    assert!(
        media_col2.contains("21000") && media_col2.contains("29700") && media_col2.contains("stationery"),
        "unexpected IPP_MEDIA_COL={media_col2:?}"
    );
}

// --- Direct application/pdf-only printer ---------------------------------------------

#[test]
fn pdf_only_printer_probe_direct_print_and_encrypted_rejection() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::PdfOnly);

    let details =
        imprint::cups::probe_printer(&p.uri, None, 5000).expect("probe pdf-only printer");
    assert!(details.supports_pdf_direct());
    assert!(details.supports_pdf_printing());
    assert!(!imprint::cups::supports_driverless_raster(&details));

    let probe_out = run_ok(imprint(&["--probe", &p.uri]));
    assert!(probe_out.contains("application/pdf"), "{probe_out}");
    assert!(probe_out.contains("Test Print  : Unsupported"), "{probe_out}");

    let pdf = fixture("sample-3p.pdf");
    let png = p.dir.join("pdf-only-preview.png");
    let dry_out = run_ok(imprint(&[
        "--print-pdf",
        &p.uri,
        pdf.to_str().unwrap(),
        "--dry-run",
        "--save-preview-png",
        png.to_str().unwrap(),
    ]));
    assert!(dry_out.contains("application/pdf"), "{dry_out}");
    assert!(dry_out.contains("Dry-run OK"), "{dry_out}");
    assert_png(&png);
    p.assert_nothing_spooled();

    let print_out = run_ok(imprint(&[
        "--print-pdf",
        &p.uri,
        pdf.to_str().unwrap(),
        "--copies",
        "2",
        "--sides",
        "two-sided-long-edge",
    ]));
    assert!(print_out.contains("Submitted job #1"), "{print_out}");
    assert!(print_out.contains("Format      : application/pdf"), "{print_out}");

    let spool = p.last_spool_file();
    assert_eq!(read_prefix(&spool, PDF_MAGIC.len()), PDF_MAGIC);
    assert_eq!(
        fs::metadata(&spool).expect("spool meta").len(),
        fs::metadata(&pdf).expect("fixture meta").len()
    );

    let env = p.wait_job_env(1);
    assert_eq!(
        env.get("CONTENT_TYPE").map(String::as_str),
        Some("application/pdf"),
        "env={env:?}"
    );
    assert_eq!(
        env.get("IPP_COPIES").map(String::as_str),
        Some("2"),
        "env={env:?}"
    );
    assert_eq!(
        env.get("IPP_SIDES").map(String::as_str),
        Some("two-sided-long-edge"),
        "env={env:?}"
    );

    let enc = fixture("encrypted.pdf");
    let enc_out = imprint(&[
        "--print-pdf",
        &p.uri,
        enc.to_str().unwrap(),
        "--password",
        "imprint-secret",
        "--dry-run",
    ])
    .output()
    .expect("run encrypted pdf against pdf-only printer");
    assert!(!enc_out.status.success(), "encrypted PDF must fail on pdf-only printer");
    let stderr = String::from_utf8_lossy(&enc_out.stderr);
    assert!(
        stderr.contains("Password-protected PDFs require raster printing"),
        "unexpected stderr: {stderr}"
    );
}

// --- DNS-SD discovery ----------------------------------------------------------------

#[test]
fn discover_cli_and_api_find_live_ippeveprinter() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::Color);

    let discovered =
        imprint::cups::discover_printers(5000).expect("discover_printers should succeed");
    let matches: Vec<_> = discovered.iter().filter(|d| d.name == p.name).collect();
    assert_eq!(
        matches.len(),
        1,
        "expected exactly 1 deduplicated entry for '{}', got: {discovered:?}",
        p.name
    );
    let entry = matches[0];
    assert!(entry.is_ipps, "expected IPPS preference: {entry:?}");
    assert!(
        entry.fallback_uri.is_some(),
        "expected IPP fallback URI: {entry:?}"
    );
    assert!(entry.supports_color, "expected color TXT flag: {entry:?}");
    assert!(entry.supports_duplex, "expected duplex TXT flag: {entry:?}");
    assert_eq!(entry.make_and_model.as_deref(), Some(p.model.as_str()));

    let cli_out = run_ok(imprint(&["--discover-cli"]));
    assert!(
        cli_out.contains(&p.name),
        "printer name '{}' missing from --discover-cli output:\n{cli_out}",
        p.name
    );
    assert!(
        cli_out.contains(&p.model),
        "printer model '{}' missing from --discover-cli output:\n{cli_out}",
        p.model
    );

    let json_out = run_ok(imprint(&["--discover-cli", "--json"]));
    let trimmed = json_out.trim();
    assert!(
        trimmed.starts_with('[') && trimmed.ends_with(']'),
        "expected JSON array from --discover-cli --json:\n{json_out}"
    );
    assert!(
        trimmed.contains(&p.name) && trimmed.contains("\"uri\":") && trimmed.contains("\"source\": \"mdns\""),
        "expected live mock printer in --discover-cli --json:\n{json_out}"
    );
}

// --- TLS (ipps://) & ipps:// -> ipp:// fallback --------------------------------------

#[test]
fn ipps_tls_probe_and_print_pdf() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::Color);

    let details = imprint::cups::probe_printer(&p.ipps_uri, None, 5000)
        .unwrap_or_else(|e| panic!("ipps probe failed: {e}\nlog:\n{}", p.read_log()));
    assert_eq!(details.active_uri, p.ipps_uri);
    assert_eq!(details.make_and_model.as_deref(), Some(p.model.as_str()));

    let pdf = fixture("sample-3p.pdf");
    let out = run_ok(imprint(&[
        "--print-pdf",
        &p.ipps_uri,
        pdf.to_str().unwrap(),
        "--pages",
        "1",
    ]));
    assert!(out.contains("Submitted job #1"), "{out}");
    assert!(out.contains("Active URI  : ipps://"), "{out}");

    let data = fs::read(p.last_spool_file()).expect("read spooled PWG raster");
    let pages = parse_pwg_raster(&data).expect("parse PWG raster");
    assert_eq!(pages.len(), 1);
}

#[test]
fn ipps_falls_back_to_ipp_when_primary_unreachable() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::Color);

    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind drop listener");
    let bad_port = listener.local_addr().expect("listener addr").port();
    listener
        .set_nonblocking(true)
        .expect("set listener nonblocking");
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let drop_thread = std::thread::spawn(move || {
        while !stop_bg.load(Ordering::SeqCst) {
            if let Ok((stream, _)) = listener.accept() {
                drop(stream);
            } else {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    });

    let bad_ipps = format!("ipps://127.0.0.1:{bad_port}/ipp/print");
    let details = imprint::cups::probe_printer(&bad_ipps, Some(&p.uri), 5000)
        .expect("probe should fall back to ipp://");
    assert_eq!(details.active_uri, p.uri);

    let mut opts = imprint::cups::PrintJobOptions::from_printer_details(&details);
    opts.page_range = "1".to_string();
    let summary = imprint::pdf::print_pdf(
        &bad_ipps,
        Some(&p.uri),
        Some(&details),
        &fixture("sample-3p.pdf"),
        None,
        &opts,
        false,
        None,
        |_, _| {},
    )
    .expect("print_pdf should fall back to ipp://");
    assert_eq!(summary.result.active_uri, p.uri);

    let data = fs::read(p.last_spool_file()).expect("read fallback spool");
    let pages = parse_pwg_raster(&data).expect("parse fallback PWG raster");
    assert_eq!(pages.len(), 1);

    stop.store(true, Ordering::SeqCst);
    let _ = drop_thread.join();
}

// --- Identify-Printer over IPP and IPPS ----------------------------------------------

#[test]
fn identify_printer_succeeds_over_ipp_and_ipps() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::Color);

    let details = imprint::cups::probe_printer(&p.uri, None, 5000).expect("probe printer");
    assert!(
        details.supports_identify_printer,
        "expected Identify-Printer support"
    );
    assert!(
        details
            .operations_supported
            .as_deref()
            .is_some_and(|ops| ops.contains("Identify-Printer")),
        "missing Identify-Printer in operations_supported: {:?}",
        details.operations_supported
    );

    imprint::cups::identify_printer(&p.uri, None, 5000, Some("display"), Some("Imprint Test"))
        .expect("identify over ipp");
    imprint::cups::identify_printer(&p.ipps_uri, None, 5000, Some("sound"), None)
        .expect("identify over ipps");

    let log = p.read_log();
    assert!(
        log.contains("Identify-Printer"),
        "expected Identify-Printer in verbose log:\n{log}"
    );

    let closed_port = free_port();
    let closed_uri = format!("ipp://127.0.0.1:{closed_port}/ipp/print");
    assert!(
        imprint::cups::identify_printer(&closed_uri, None, 1000, Some("flash"), None).is_err(),
        "identify against closed port must fail"
    );
}

// --- Deep PWG Raster & Apple Raster (URF) header validation --------------------------

#[test]
fn pwg_raster_headers_verify_dpi_colorspace_duplex_and_pages() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::Color);
    let pdf = fixture("sample-3p.pdf");

    let out1 = run_ok(imprint(&[
        "--print-pdf",
        &p.uri,
        pdf.to_str().unwrap(),
        "--pages",
        "1-2",
        "--dpi",
        "300",
        "--color",
        "color",
        "--sides",
        "two-sided-long-edge",
        "--media",
        "iso_a4_210x297mm",
    ]));
    assert!(out1.contains("Submitted job #1"), "{out1}");
    let spool1 = fs::read(p.last_spool_file()).expect("read job 1 spool");
    let pages1 = parse_pwg_raster(&spool1).expect("parse job 1 PWG raster");
    assert_eq!(pages1.len(), 2);
    for (i, hdr) in pages1.iter().enumerate() {
        assert_eq!(hdr.xdpi, 300, "job1 page {i}: {hdr:?}");
        assert_eq!(hdr.ydpi, 300, "job1 page {i}: {hdr:?}");
        assert_eq!(hdr.width, 2480, "job1 page {i}: {hdr:?}");
        assert_eq!(hdr.height, 3507, "job1 page {i}: {hdr:?}");
        assert_eq!(hdr.bits_per_pixel, 24, "job1 page {i}: {hdr:?}");
        assert_eq!(hdr.color_space, 19, "job1 page {i}: {hdr:?}");
        assert_eq!(hdr.duplex, 1, "job1 page {i}: {hdr:?}");
        assert_eq!(hdr.total_page_count, 2, "job1 page {i}: {hdr:?}");
    }

    let out2 = run_ok(imprint(&[
        "--print-pdf",
        &p.uri,
        pdf.to_str().unwrap(),
        "--pages",
        "1-2",
        "--dpi",
        "600",
        "--color",
        "monochrome",
        "--sides",
        "one-sided",
        "--media",
        "na_letter_8.5x11in",
    ]));
    assert!(out2.contains("Submitted job #2"), "{out2}");
    let spool2 = fs::read(p.last_spool_file()).expect("read job 2 spool");
    let pages2 = parse_pwg_raster(&spool2).expect("parse job 2 PWG raster");
    assert_eq!(pages2.len(), 2);
    for (i, hdr) in pages2.iter().enumerate() {
        assert_eq!(hdr.xdpi, 600, "job2 page {i}: {hdr:?}");
        assert_eq!(hdr.ydpi, 600, "job2 page {i}: {hdr:?}");
        assert_eq!(hdr.width, 5100, "job2 page {i}: {hdr:?}");
        assert_eq!(hdr.height, 6600, "job2 page {i}: {hdr:?}");
        assert_eq!(hdr.bits_per_pixel, 8, "job2 page {i}: {hdr:?}");
        assert!(
            matches!(hdr.color_space, 18 | 3),
            "job2 page {i} unexpected color_space: {hdr:?}"
        );
        assert_eq!(hdr.duplex, 0, "job2 page {i}: {hdr:?}");
        assert_eq!(hdr.total_page_count, 2, "job2 page {i}: {hdr:?}");
    }
}

#[test]
fn emulated_copies_and_urf_headers_on_mono_urf_printer() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::MonoUrf);
    let pdf = fixture("sample-3p.pdf");

    let out = run_ok(imprint(&[
        "--print-pdf",
        &p.uri,
        pdf.to_str().unwrap(),
        "--pages",
        "1,3",
        "--copies",
        "2",
        "--color",
        "monochrome",
    ]));
    assert!(out.contains("Submitted job #1"), "{out}");
    assert!(out.contains("2 selected page(s), 4 total sheet(s)"), "{out}");

    let data = fs::read(p.last_spool_file()).expect("read URF spool");
    let (declared_pages, pages) = parse_urf_raster(&data).expect("parse URF raster");
    assert_eq!(declared_pages, 4);
    assert_eq!(pages.len(), 4);
    for (i, hdr) in pages.iter().enumerate() {
        assert_eq!(hdr.bits_per_pixel, 8, "urf page {i}: {hdr:?}");
        assert_eq!(hdr.color_space, 0, "urf page {i}: {hdr:?}");
        assert_eq!(hdr.dpi, 600, "urf page {i}: {hdr:?}");
        assert!(hdr.width > 0 && hdr.height > 0, "urf page {i}: {hdr:?}");
    }

    let env = p.wait_job_env(1);
    assert_eq!(
        env.get("CONTENT_TYPE").map(String::as_str),
        Some("image/urf"),
        "env={env:?}"
    );
    assert!(
        matches!(env.get("IPP_COPIES").map(String::as_str), None | Some("1")),
        "expected client-side emulated copies, got IPP_COPIES in env={env:?}"
    );
}

#[test]
fn cli_help_and_version_exit_zero() {
    let help = run_ok(imprint(&["--help"]));
    assert!(help.contains("--discover-cli"), "{help}");
    assert!(help.contains("--identify"), "{help}");
    assert!(help.contains("--json"), "{help}");

    let ver = run_ok(imprint(&["--version"]));
    assert!(
        ver.trim().starts_with(&format!("imprint {}", env!("CARGO_PKG_VERSION"))),
        "{ver}"
    );
}

#[test]
fn probe_json_and_identify_cli() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::Color);
    let json = run_ok(imprint(&["--probe", &p.uri, "--json"]));
    assert!(json.trim_start().starts_with('{'), "{json}");
    assert!(json.contains("\"active_uri\":"), "{json}");
    assert!(json.contains("\"make_model\":"), "{json}");
    assert!(json.contains("\"formats\":"), "{json}");
    assert!(json.contains("\"image/pwg-raster\""), "{json}");

    let dry = run_ok(imprint(&["--identify", &p.uri, "--action", "flash", "--dry-run"]));
    assert!(dry.contains("Identify dry-run OK"), "{dry}");

    let identify_out = imprint(&[
        "--identify",
        &p.uri,
        "--action",
        "display",
        "--message",
        "Imprint test",
    ])
    .output()
    .expect("run --identify");
    if identify_out.status.success() {
        let stdout = String::from_utf8_lossy(&identify_out.stdout);
        assert!(stdout.contains("Identify signal sent"), "{stdout}");
    } else {
        let stderr = String::from_utf8_lossy(&identify_out.stderr);
        assert!(
            stderr.contains("not-supported") || stderr.contains("Identify-Printer failed"),
            "unexpected identify failure: {stderr}"
        );
    }
}

#[test]
fn streaming_raster_duplex_odd_page_emulated_copies_pads_blank_back() {
    if !mock_available() {
        return;
    }
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    let p = MockPrinter::start(Kind::MonoUrf);
    let mut details = imprint::cups::probe_printer(&p.uri, None, 5000).expect("probe mono urf");
    // Force client-side copy emulation even if ippeveprinter advertises copies > 1.
    details.copies_max = 1;

    let pdf_path = fixture("sample-3p.pdf");
    let doc = Arc::new(Mutex::new(
        imprint::pdf::PdfDocument::open(&pdf_path).expect("open sample-3p.pdf"),
    ));
    let mut opts = imprint::cups::PrintJobOptions::from_printer_details(&details);
    opts.copies = 2;
    opts.sides = Some("two-sided-long-edge".to_string());
    opts.color_mode = Some("monochrome".to_string());

    let cancel = AtomicBool::new(false);
    let mut progress_steps = Vec::new();
    let summary = imprint::pdf::print_pdf_document(
        &p.uri,
        None,
        Some(&details),
        &doc,
        Some(&pdf_path),
        "duplex-odd-emulated.pdf",
        false,
        &opts,
        false,
        None,
        &cancel,
        &mut |step, total| progress_steps.push((step, total)),
    )
    .expect("streaming duplex odd-page emulated copies should succeed");

    assert_eq!(summary.pages_printed, 3);
    assert_eq!(summary.total_sheets, 4, "3 pages duplex = 2 sheets/copy * 2 copies = 4");
    assert_eq!(progress_steps.last().copied(), Some((7, 7)));

    let data = fs::read(p.last_spool_file()).expect("read URF spool");
    let (declared_pages, pages) = parse_urf_raster(&data).expect("parse URF raster");
    assert_eq!(declared_pages, 7, "expected 3 + 1 blank back + 3 pages");
    assert_eq!(pages.len(), 7);
}

#[test]
fn streaming_raster_mid_job_cancel_returns_canceled() {
    if !mock_available() {
        return;
    }
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    let p = MockPrinter::start(Kind::Color);
    let details = imprint::cups::probe_printer(&p.uri, None, 5000).expect("probe color");
    let pdf_path = fixture("sample-3p.pdf");
    let doc = Arc::new(Mutex::new(
        imprint::pdf::PdfDocument::open(&pdf_path).expect("open sample-3p.pdf"),
    ));
    let opts = imprint::cups::PrintJobOptions::from_printer_details(&details);
    let cancel = AtomicBool::new(false);
    let mut calls = 0usize;

    let res = imprint::pdf::print_pdf_document(
        &p.uri,
        None,
        Some(&details),
        &doc,
        Some(&pdf_path),
        "cancel-test.pdf",
        false,
        &opts,
        false,
        None,
        &cancel,
        &mut |step, _total| {
            calls += 1;
            if step == 1 {
                cancel.store(true, Ordering::Relaxed);
            }
        },
    );

    assert!(
        matches!(res, Err(imprint::pdf::PdfPrintError::Canceled)),
        "expected Canceled, got {res:?}"
    );
    assert_eq!(calls, 1, "should stop immediately after page 1 callback");
}

#[test]
fn direct_pdf_forwards_orientation_and_scaling_and_page_ranges() {
    if !mock_available() {
        return;
    }
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    let p = MockPrinter::start(Kind::PdfOnly);
    let details = imprint::cups::probe_printer(&p.uri, None, 5000).expect("probe pdf-only");
    let pdf_path = fixture("sample-3p.pdf");
    let doc = Arc::new(Mutex::new(
        imprint::pdf::PdfDocument::open(&pdf_path).expect("open sample-3p.pdf"),
    ));
    let mut opts = imprint::cups::PrintJobOptions::from_printer_details(&details);
    opts.page_range = "1-2".to_string();
    opts.orientation = imprint::cups::PageOrientation::Landscape;
    opts.scaling = imprint::cups::PageScaling::ActualSize;

    let cancel = AtomicBool::new(false);
    let summary = imprint::pdf::print_pdf_document(
        &p.uri,
        None,
        Some(&details),
        &doc,
        Some(&pdf_path),
        "direct-pdf-opts.pdf",
        false,
        &opts,
        false,
        None,
        &cancel,
        &mut |_, _| {},
    )
    .expect("direct pdf with orientation/scaling/page-ranges should succeed");

    assert_eq!(summary.result.document_format, "application/pdf");
    assert_eq!(summary.pages_printed, 2);
    assert_eq!(read_prefix(&p.last_spool_file(), PDF_MAGIC.len()), PDF_MAGIC);

    let env = p.wait_job_env(1);
    assert_eq!(
        env.get("CONTENT_TYPE").map(String::as_str),
        Some("application/pdf"),
        "env={env:?}"
    );
    assert_eq!(
        env.get("IPP_ORIENTATION_REQUESTED").map(String::as_str),
        Some("landscape"),
        "env={env:?}"
    );
    assert_eq!(
        env.get("IPP_PRINT_SCALING").map(String::as_str),
        Some("none"),
        "env={env:?}"
    );
    assert_eq!(
        env.get("IPP_PAGE_RANGES").map(String::as_str),
        Some("1-2"),
        "env={env:?}"
    );
}

// --- Issue #36: Paper trays, borderless/margins, N-up, odd/even, reverse -------------

#[test]
fn probe_borderless_trays_and_margined_no_source() {
    if !mock_available() {
        return;
    }
    let full = MockPrinter::start(Kind::BorderlessTrays);
    let full_details =
        imprint::cups::probe_printer(&full.uri, None, 5000).expect("probe borderless+trays");
    assert_eq!(
        full_details.supported_media_sources(),
        vec!["main", "alternate", "manual", "photo", "rear"]
    );
    assert_eq!(full_details.media_source_default.as_deref(), Some("main"));
    assert!(full_details.supports_borderless);
    assert_eq!(
        full_details.hardware_margins_mm100(),
        imprint::cups::PageMarginsMm100 {
            top: 423,
            bottom: 423,
            left: 423,
            right: 423,
        }
    );
    assert_eq!(
        full_details.effective_margins_mm100(true),
        imprint::cups::PageMarginsMm100::ZERO
    );
    assert_eq!(
        full_details.effective_margins_mm100(false),
        imprint::cups::PageMarginsMm100 {
            top: 423,
            bottom: 423,
            left: 423,
            right: 423,
        }
    );

    let margined = MockPrinter::start(Kind::MarginedNoSource);
    let margined_details =
        imprint::cups::probe_printer(&margined.uri, None, 5000).expect("probe margined no-source");
    assert!(
        margined_details.supported_media_sources().is_empty(),
        "expected no media sources, got {:?}",
        margined_details.supported_media_sources()
    );
    assert_eq!(margined_details.media_source_default, None);
    assert!(!margined_details.supports_borderless);
    assert_eq!(
        margined_details.hardware_margins_mm100(),
        imprint::cups::PageMarginsMm100 {
            top: 423,
            bottom: 423,
            left: 423,
            right: 423,
        }
    );
    assert_eq!(
        margined_details.effective_margins_mm100(true),
        imprint::cups::PageMarginsMm100 {
            top: 423,
            bottom: 423,
            left: 423,
            right: 423,
        }
    );
}

#[test]
fn print_pdf_forwards_media_source_and_borderless_margins_in_media_col() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::BorderlessTrays);
    let details = imprint::cups::probe_printer(&p.uri, None, 5000).expect("probe borderless+trays");
    let pdf_path = write_color_4p_pdf(&p.dir.join("color-4p.pdf"));
    let doc = Arc::new(Mutex::new(
        imprint::pdf::PdfDocument::open(&pdf_path).expect("open color-4p.pdf"),
    ));

    let mut opts = imprint::cups::PrintJobOptions::from_printer_details(&details);
    opts.page_range = "1".to_string();
    opts.media = Some("iso_a4_210x297mm".to_string());
    opts.media_type = Some("photographic-glossy".to_string());
    opts.media_source = Some("photo".to_string());
    opts.borderless = true;
    opts.color_mode = Some("color".to_string());
    opts.resolution_dpi = Some(300);

    let cancel = AtomicBool::new(false);
    let summary = imprint::pdf::print_pdf_document(
        &p.uri,
        None,
        Some(&details),
        &doc,
        Some(&pdf_path),
        "borderless-photo.pdf",
        false,
        &opts,
        false,
        None,
        &cancel,
        &mut |_, _| {},
    )
    .expect("submit borderless photo tray job");
    assert_eq!(summary.result.job_id, 1);

    let env = p.wait_job_env(1);
    assert!(
        !env.contains_key("IPP_MEDIA"),
        "must not emit bare media alongside media-col: env={env:?}"
    );
    let media_col = env
        .get("IPP_MEDIA_COL")
        .unwrap_or_else(|| panic!("expected IPP_MEDIA_COL in env={env:?}"));
    for needle in [
        "media-source=photo",
        "media-type=photographic-glossy",
        "media-top-margin=0",
        "media-bottom-margin=0",
        "media-left-margin=0",
        "media-right-margin=0",
        "21000",
        "29700",
    ] {
        assert!(
            media_col.contains(needle),
            "expected {needle:?} in IPP_MEDIA_COL={media_col:?}"
        );
    }
}

#[test]
fn non_borderless_honors_hardware_margins_and_borderless_fills_edges() {
    if !mock_available() {
        return;
    }
    let edge_coords = |hdr: &PwgPageHeader| {
        let w = hdr.width;
        let h = hdr.height;
        vec![
            (w / 2, h / 2), // 0: center
            (w / 2, 2),     // 1: top edge
            (w / 2, h - 3), // 2: bottom edge
            (2, h / 2),     // 3: left edge
            (w - 3, h / 2), // 4: right edge
            (w / 2, 30),    // 5: inside 423mm100 (~50px @ 300dpi) top margin
            (w / 2, h - 31),// 6: inside bottom margin
            (30, h / 2),    // 7: inside left margin
            (w - 31, h / 2),// 8: inside right margin
        ]
    };

    // 1. Non-borderless printer clamps borderless=true back to hardware margins (423mm100).
    let margined = MockPrinter::start(Kind::MarginedNoSource);
    let margined_det =
        imprint::cups::probe_printer(&margined.uri, None, 5000).expect("probe margined");
    let pdf_m = write_color_4p_pdf(&margined.dir.join("color-4p.pdf"));
    let doc_m = Arc::new(Mutex::new(
        imprint::pdf::PdfDocument::open(&pdf_m).expect("open color-4p.pdf"),
    ));
    let mut opts_m = imprint::cups::PrintJobOptions::from_printer_details(&margined_det);
    opts_m.page_range = "1".to_string();
    opts_m.borderless = true; // must be clamped because supports_borderless == false
    opts_m.color_mode = Some("color".to_string());
    opts_m.scaling = imprint::cups::PageScaling::FitToPage;
    opts_m.resolution_dpi = Some(300);
    let cancel = AtomicBool::new(false);
    imprint::pdf::print_pdf_document(
        &margined.uri,
        None,
        Some(&margined_det),
        &doc_m,
        Some(&pdf_m),
        "clamped-margin.pdf",
        false,
        &opts_m,
        false,
        None,
        &cancel,
        &mut |_, _| {},
    )
    .expect("print clamped margined page");
    let raw_m = fs::read(margined.last_spool_file()).expect("read margined spool");
    let pages_m = sample_pwg_raster_rgb(&raw_m, edge_coords).expect("sample margined raster");
    assert_eq!(pages_m.len(), 1);
    let sm = &pages_m[0].1;
    assert_eq!(classify_rgb(sm[0]), PageColor::Red, "center should be red: {sm:?}");
    for i in 1..sm.len() {
        assert_eq!(
            classify_rgb(sm[i]),
            PageColor::White,
            "clamped non-borderless margin sample[{i}] should be white: {sm:?}"
        );
    }

    // 2. Borderless printer: borderless=false leaves margins white; borderless=true fills edges.
    let full = MockPrinter::start(Kind::BorderlessTrays);
    let full_det = imprint::cups::probe_printer(&full.uri, None, 5000).expect("probe borderless");
    let pdf_f = write_color_4p_pdf(&full.dir.join("color-4p.pdf"));
    let doc_f = Arc::new(Mutex::new(
        imprint::pdf::PdfDocument::open(&pdf_f).expect("open color-4p.pdf"),
    ));

    let mut opts_off = imprint::cups::PrintJobOptions::from_printer_details(&full_det);
    opts_off.page_range = "1".to_string();
    opts_off.borderless = false;
    opts_off.color_mode = Some("color".to_string());
    opts_off.scaling = imprint::cups::PageScaling::FitToPage;
    opts_off.resolution_dpi = Some(300);
    imprint::pdf::print_pdf_document(
        &full.uri,
        None,
        Some(&full_det),
        &doc_f,
        Some(&pdf_f),
        "borderless-off.pdf",
        false,
        &opts_off,
        false,
        None,
        &cancel,
        &mut |_, _| {},
    )
    .expect("print borderless=false");
    let raw_off = fs::read(full.last_spool_file()).expect("read borderless-off spool");
    let pages_off = sample_pwg_raster_rgb(&raw_off, edge_coords).expect("sample borderless-off");
    assert_eq!(classify_rgb(pages_off[0].1[0]), PageColor::Red);
    for i in 1..pages_off[0].1.len() {
        assert_eq!(
            classify_rgb(pages_off[0].1[i]),
            PageColor::White,
            "borderless=false margin sample[{i}] should be white: {:?}",
            pages_off[0].1
        );
    }

    let mut opts_on = opts_off;
    opts_on.borderless = true;
    imprint::pdf::print_pdf_document(
        &full.uri,
        None,
        Some(&full_det),
        &doc_f,
        Some(&pdf_f),
        "borderless-on.pdf",
        false,
        &opts_on,
        false,
        None,
        &cancel,
        &mut |_, _| {},
    )
    .expect("print borderless=true");
    let raw_on = fs::read(full.last_spool_file()).expect("read borderless-on spool");
    let pages_on = sample_pwg_raster_rgb(&raw_on, edge_coords).expect("sample borderless-on");
    for i in 0..pages_on[0].1.len() {
        assert_eq!(
            classify_rgb(pages_on[0].1[i]),
            PageColor::Red,
            "borderless=true edge sample[{i}] should be red: {:?}",
            pages_on[0].1
        );
    }
}

#[test]
fn nup_two_up_and_four_up_render_expected_sheets_and_cell_colors() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::BorderlessTrays);
    let details = imprint::cups::probe_printer(&p.uri, None, 5000).expect("probe borderless");
    let pdf_path = write_color_4p_pdf(&p.dir.join("color-4p.pdf"));
    let doc = Arc::new(Mutex::new(
        imprint::pdf::PdfDocument::open(&pdf_path).expect("open color-4p.pdf"),
    ));
    let cancel = AtomicBool::new(false);

    // 2-up + Auto on portrait PDF composes a landscape logical sheet (page 1 left, page 2 right)
    // rotated -90 deg CCW onto physical portrait A4 (page 1 bottom, page 2 top).
    let mut opts_2 = imprint::cups::PrintJobOptions::from_printer_details(&details);
    opts_2.pages_per_sheet = imprint::cups::PagesPerSheet::Two;
    opts_2.color_mode = Some("color".to_string());
    opts_2.borderless = true;
    opts_2.resolution_dpi = Some(300);
    let sum_2 = imprint::pdf::print_pdf_document(
        &p.uri,
        None,
        Some(&details),
        &doc,
        Some(&pdf_path),
        "nup-2.pdf",
        false,
        &opts_2,
        false,
        None,
        &cancel,
        &mut |_, _| {},
    )
    .expect("print 2-up");
    assert_eq!(sum_2.pages_printed, 4);
    assert_eq!(sum_2.total_sheets, 2);

    let raw_2 = fs::read(p.last_spool_file()).expect("read 2-up spool");
    let pages_2 = sample_pwg_raster_rgb(&raw_2, |h| {
        vec![(h.width / 2, (3 * h.height) / 4), (h.width / 2, h.height / 4)]
    })
    .expect("sample 2-up");
    assert_eq!(pages_2.len(), 2);
    assert_eq!(
        [classify_rgb(pages_2[0].1[0]), classify_rgb(pages_2[0].1[1])],
        [PageColor::Red, PageColor::Green]
    );
    assert_eq!(
        [classify_rgb(pages_2[1].1[0]), classify_rgb(pages_2[1].1[1])],
        [PageColor::Blue, PageColor::Yellow]
    );

    // 4-up on portrait A4 => 2 cols x 2 rows (TL, TR, BL, BR)
    let mut opts_4 = opts_2;
    opts_4.pages_per_sheet = imprint::cups::PagesPerSheet::Four;
    let sum_4 = imprint::pdf::print_pdf_document(
        &p.uri,
        None,
        Some(&details),
        &doc,
        Some(&pdf_path),
        "nup-4.pdf",
        false,
        &opts_4,
        false,
        None,
        &cancel,
        &mut |_, _| {},
    )
    .expect("print 4-up");
    assert_eq!(sum_4.pages_printed, 4);
    assert_eq!(sum_4.total_sheets, 1);

    let raw_4 = fs::read(p.last_spool_file()).expect("read 4-up spool");
    let pages_4 = sample_pwg_raster_rgb(&raw_4, |h| {
        vec![
            (h.width / 4, h.height / 4),
            ((3 * h.width) / 4, h.height / 4),
            (h.width / 4, (3 * h.height) / 4),
            ((3 * h.width) / 4, (3 * h.height) / 4),
        ]
    })
    .expect("sample 4-up");
    assert_eq!(pages_4.len(), 1);
    assert_eq!(
        [
            classify_rgb(pages_4[0].1[0]),
            classify_rgb(pages_4[0].1[1]),
            classify_rgb(pages_4[0].1[2]),
            classify_rgb(pages_4[0].1[3]),
        ],
        [
            PageColor::Red,
            PageColor::Green,
            PageColor::Blue,
            PageColor::Yellow,
        ]
    );
}

#[test]
fn page_subset_reverse_and_combined_nup_pipeline() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::BorderlessTrays);
    let details = imprint::cups::probe_printer(&p.uri, None, 5000).expect("probe borderless");
    let pdf_path = write_color_4p_pdf(&p.dir.join("color-4p.pdf"));
    let doc = Arc::new(Mutex::new(
        imprint::pdf::PdfDocument::open(&pdf_path).expect("open color-4p.pdf"),
    ));
    let cancel = AtomicBool::new(false);
    let center = |h: &PwgPageHeader| vec![(h.width / 2, h.height / 2)];
    let two_up_cells = |h: &PwgPageHeader| {
        // Logical left cell -> physical bottom half; logical right cell -> physical top half.
        vec![(h.width / 2, (3 * h.height) / 4), (h.width / 2, h.height / 4)]
    };

    // Odd => [Red, Blue]
    let mut opts_odd = imprint::cups::PrintJobOptions::from_printer_details(&details);
    opts_odd.page_subset = imprint::cups::PageSubset::Odd;
    opts_odd.color_mode = Some("color".to_string());
    opts_odd.borderless = true;
    opts_odd.resolution_dpi = Some(300);
    imprint::pdf::print_pdf_document(
        &p.uri, None, Some(&details), &doc, Some(&pdf_path), "odd.pdf", false,
        &opts_odd, false, None, &cancel, &mut |_, _| {},
    )
    .expect("print odd");
    let odd_pages = sample_pwg_raster_rgb(&fs::read(p.last_spool_file()).unwrap(), center).unwrap();
    assert_eq!(
        odd_pages.iter().map(|(_, s)| classify_rgb(s[0])).collect::<Vec<_>>(),
        vec![PageColor::Red, PageColor::Blue]
    );

    // Even => [Green, Yellow]
    let mut opts_even = opts_odd.clone();
    opts_even.page_subset = imprint::cups::PageSubset::Even;
    imprint::pdf::print_pdf_document(
        &p.uri, None, Some(&details), &doc, Some(&pdf_path), "even.pdf", false,
        &opts_even, false, None, &cancel, &mut |_, _| {},
    )
    .expect("print even");
    let even_pages =
        sample_pwg_raster_rgb(&fs::read(p.last_spool_file()).unwrap(), center).unwrap();
    assert_eq!(
        even_pages.iter().map(|(_, s)| classify_rgb(s[0])).collect::<Vec<_>>(),
        vec![PageColor::Green, PageColor::Yellow]
    );

    // Reverse => [Yellow, Blue, Green, Red]
    let mut opts_rev = opts_odd.clone();
    opts_rev.page_subset = imprint::cups::PageSubset::All;
    opts_rev.reverse_order = true;
    imprint::pdf::print_pdf_document(
        &p.uri, None, Some(&details), &doc, Some(&pdf_path), "reverse.pdf", false,
        &opts_rev, false, None, &cancel, &mut |_, _| {},
    )
    .expect("print reverse");
    let rev_pages = sample_pwg_raster_rgb(&fs::read(p.last_spool_file()).unwrap(), center).unwrap();
    assert_eq!(
        rev_pages.iter().map(|(_, s)| classify_rgb(s[0])).collect::<Vec<_>>(),
        vec![
            PageColor::Yellow,
            PageColor::Blue,
            PageColor::Green,
            PageColor::Red,
        ]
    );

    // Reverse + 2-up => sheet-level reverse: [[p3, p4], [p1, p2]]
    let mut opts_combo = opts_rev;
    opts_combo.pages_per_sheet = imprint::cups::PagesPerSheet::Two;
    imprint::pdf::print_pdf_document(
        &p.uri, None, Some(&details), &doc, Some(&pdf_path), "rev-2up.pdf", false,
        &opts_combo, false, None, &cancel, &mut |_, _| {},
    )
    .expect("print reverse+2up");
    let combo_pages =
        sample_pwg_raster_rgb(&fs::read(p.last_spool_file()).unwrap(), two_up_cells).unwrap();
    assert_eq!(combo_pages.len(), 2);
    assert_eq!(
        [classify_rgb(combo_pages[0].1[0]), classify_rgb(combo_pages[0].1[1])],
        [PageColor::Blue, PageColor::Yellow]
    );
    assert_eq!(
        [classify_rgb(combo_pages[1].1[0]), classify_rgb(combo_pages[1].1[1])],
        [PageColor::Red, PageColor::Green]
    );
}

#[test]
fn cli_probe_json_and_print_pdf_layout_flags_dry_run() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::BorderlessTrays);
    let json = run_ok(imprint(&["--probe", &p.uri, "--json"]));
    for needle in [
        "\"media_sources\"",
        "\"media_source_default\"",
        "\"supports_borderless\": true",
        "\"margins_mm100\"",
        "\"photo\"",
        "\"rear\"",
    ] {
        assert!(json.contains(needle), "missing {needle} in JSON:\n{json}");
    }

    let pdf_path = write_color_4p_pdf(&p.dir.join("color-4p.pdf"));
    let out = run_ok(imprint(&[
        "--print-pdf",
        &p.uri,
        pdf_path.to_str().unwrap(),
        "--media-source",
        "photo",
        "--borderless",
        "--nup",
        "2",
        "--page-set",
        "odd",
        "--reverse",
        "--dry-run",
    ]));
    assert!(out.contains("Dry-run OK"), "{out}");
    p.assert_nothing_spooled();
}

#[test]
fn direct_pdf_rejects_imposition_and_forwards_media_source() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::PdfOnly);
    let details = imprint::cups::probe_printer(&p.uri, None, 5000).expect("probe pdf-only");
    let pdf_path = fixture("sample-3p.pdf");
    let doc = Arc::new(Mutex::new(
        imprint::pdf::PdfDocument::open(&pdf_path).expect("open sample-3p.pdf"),
    ));
    let cancel = AtomicBool::new(false);

    for (label, tweak) in [
        (
            "2-up",
            Box::new(|o: &mut imprint::cups::PrintJobOptions| {
                o.pages_per_sheet = imprint::cups::PagesPerSheet::Two;
            }) as Box<dyn Fn(&mut imprint::cups::PrintJobOptions)>,
        ),
        (
            "odd",
            Box::new(|o: &mut imprint::cups::PrintJobOptions| {
                o.page_subset = imprint::cups::PageSubset::Odd;
            }),
        ),
        (
            "reverse",
            Box::new(|o: &mut imprint::cups::PrintJobOptions| {
                o.reverse_order = true;
            }),
        ),
    ] {
        let mut opts = imprint::cups::PrintJobOptions::from_printer_details(&details);
        tweak(&mut opts);
        let err = imprint::pdf::print_pdf_document(
            &p.uri, None, Some(&details), &doc, Some(&pdf_path), "reject.pdf", false,
            &opts, false, None, &cancel, &mut |_, _| {},
        )
        .expect_err(&format!("direct PDF must reject {label}"));
        let msg = err.to_string().to_lowercase();
        assert!(
            msg.contains("raster"),
            "expected raster fallback error for {label}, got: {err}"
        );
    }

    // Normal 1-up direct PDF forwards media-source and actual Letter dimensions via media-col.
    let mut ok_opts = imprint::cups::PrintJobOptions::from_printer_details(&details);
    ok_opts.media = Some("na_letter_8.5x11in".to_string());
    ok_opts.media_source = Some("photo".to_string());
    let summary = imprint::pdf::print_pdf_document(
        &p.uri, None, Some(&details), &doc, Some(&pdf_path), "direct-tray.pdf", false,
        &ok_opts, false, None, &cancel, &mut |_, _| {},
    )
    .expect("direct PDF should forward media-source");
    assert_eq!(summary.result.document_format, "application/pdf");
    let env = p.wait_job_env(1);
    let media_col = env
        .get("IPP_MEDIA_COL")
        .unwrap_or_else(|| panic!("expected IPP_MEDIA_COL in env={env:?}"));
    assert!(
        media_col.contains("media-source=photo")
            && media_col.contains("21590")
            && media_col.contains("27940")
            && !media_col.contains("21000")
            && !media_col.contains("29700"),
        "expected media-source=photo and Letter dims (21590x27940) in IPP_MEDIA_COL={media_col:?}"
    );
}

/// Writes a 2-page asymmetric quadrant PDF: page 1 portrait (595x842), page 2 landscape (842x595).
/// Each page has TL=Red, TR=Green, BL=Blue, BR=Yellow in PDF upright orientation.
fn write_orient_quadrant_pdf(path: &Path) -> PathBuf {
    let dims = [(595u32, 842u32), (842u32, 595u32)];
    let mut pdf = Vec::from(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".as_slice());
    let mut offsets = vec![0usize];
    let push_obj = |buf: &mut Vec<u8>, offs: &mut Vec<usize>, id: usize, body: &str| {
        assert_eq!(offs.len(), id);
        offs.push(buf.len());
        buf.extend_from_slice(format!("{id} 0 obj\n{body}\nendobj\n").as_bytes());
    };
    push_obj(&mut pdf, &mut offsets, 1, "<< /Type /Catalog /Pages 2 0 R >>");
    push_obj(&mut pdf, &mut offsets, 2, "<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>");
    for (i, &(w, h)) in dims.iter().enumerate() {
        let pid = 3 + i * 2;
        let cid = pid + 1;
        let hw = w / 2;
        let hh = h / 2;
        push_obj(
            &mut pdf,
            &mut offsets,
            pid,
            &format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents {cid} 0 R /Resources << >> >>"
            ),
        );
        let content = format!(
            "1.0 0.0 0.0 rg 0 {hh} {hw} {hh} re f \
             0.0 1.0 0.0 rg {hw} {hh} {hw} {hh} re f \
             0.0 0.0 1.0 rg 0 0 {hw} {hh} re f \
             1.0 1.0 0.0 rg {hw} 0 {hw} {hh} re f\n"
        );
        push_obj(
            &mut pdf,
            &mut offsets,
            cid,
            &format!("<< /Length {} >>\nstream\n{content}endstream", content.len()),
        );
    }
    let xref_pos = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n", offsets.len()).as_bytes());
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets.iter().skip(1) {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
            offsets.len()
        )
        .as_bytes(),
    );
    fs::write(path, pdf).expect("write orient-quadrant.pdf");
    path.to_path_buf()
}

#[test]
fn landscape_orientation_raster_geometry_on_portrait_and_landscape_pdfs() {
    if !mock_available() {
        return;
    }
    let p = MockPrinter::start(Kind::BorderlessTrays);
    let details = imprint::cups::probe_printer(&p.uri, None, 5000).expect("probe borderless");
    let pdf_path = write_orient_quadrant_pdf(&p.dir.join("orient-quadrant.pdf"));
    let doc = Arc::new(Mutex::new(
        imprint::pdf::PdfDocument::open(&pdf_path).expect("open orient-quadrant.pdf"),
    ));
    let cancel = AtomicBool::new(false);

    // 1. Portrait PDF (page 1) + Landscape orientation on borderless portrait A4:
    // Logical sheet is landscape 297x210 with centered portrait content (white left/right bands),
    // rotated -90 deg CCW onto physical portrait A4 (white top/bottom bands, inked left/right).
    let mut opts_pl = imprint::cups::PrintJobOptions::from_printer_details(&details);
    opts_pl.page_range = "1".to_string();
    opts_pl.orientation = imprint::cups::PageOrientation::Landscape;
    opts_pl.borderless = true;
    opts_pl.color_mode = Some("color".to_string());
    opts_pl.resolution_dpi = Some(300);
    imprint::pdf::print_pdf_document(
        &p.uri, None, Some(&details), &doc, Some(&pdf_path), "orient-pl.pdf", false,
        &opts_pl, false, None, &cancel, &mut |_, _| {},
    )
    .expect("print portrait PDF in landscape");
    let raw_pl = fs::read(p.last_spool_file()).expect("read orient-pl spool");
    let pages_pl = sample_pwg_raster_rgb(&raw_pl, |h| {
        vec![
            (h.width / 2, 20),             // 0: physical top band (logical right letterbox -> white)
            (h.width / 2, h.height - 21),  // 1: physical bottom band (logical left letterbox -> white)
            (h.width / 4, (5 * h.height) / 8), // 2: logical TL (red) -> phys BL
            (h.width / 4, (3 * h.height) / 8), // 3: logical TR (green) -> phys TL
            ((3 * h.width) / 4, (5 * h.height) / 8), // 4: logical BL (blue) -> phys BR
            ((3 * h.width) / 4, (3 * h.height) / 8), // 5: logical BR (yellow) -> phys TR
        ]
    })
    .expect("sample orient-pl");
    assert_eq!(pages_pl.len(), 1);
    let spl = &pages_pl[0].1;
    assert_eq!(classify_rgb(spl[0]), PageColor::White);
    assert_eq!(classify_rgb(spl[1]), PageColor::White);
    assert_eq!(
        [
            classify_rgb(spl[2]),
            classify_rgb(spl[3]),
            classify_rgb(spl[4]),
            classify_rgb(spl[5]),
        ],
        [PageColor::Red, PageColor::Green, PageColor::Blue, PageColor::Yellow]
    );

    // 2. Landscape PDF (page 2) + Auto orientation on borderless portrait A4:
    // Fills entire physical sheet edge-to-edge under -90 deg CCW rotation.
    let mut opts_la = opts_pl.clone();
    opts_la.page_range = "2".to_string();
    opts_la.orientation = imprint::cups::PageOrientation::Auto;
    imprint::pdf::print_pdf_document(
        &p.uri, None, Some(&details), &doc, Some(&pdf_path), "orient-la.pdf", false,
        &opts_la, false, None, &cancel, &mut |_, _| {},
    )
    .expect("print landscape PDF in auto");
    let raw_la = fs::read(p.last_spool_file()).expect("read orient-la spool");
    let pages_la = sample_pwg_raster_rgb(&raw_la, |h| {
        vec![
            (10, h.height - 11),           // 0: phys BL = logical TL (red)
            (10, 10),                      // 1: phys TL = logical TR (green)
            (h.width - 11, h.height - 11), // 2: phys BR = logical BL (blue)
            (h.width - 11, 10),            // 3: phys TR = logical BR (yellow)
        ]
    })
    .expect("sample orient-la");
    assert_eq!(pages_la.len(), 1);
    assert_eq!(
        [
            classify_rgb(pages_la[0].1[0]),
            classify_rgb(pages_la[0].1[1]),
            classify_rgb(pages_la[0].1[2]),
            classify_rgb(pages_la[0].1[3]),
        ],
        [PageColor::Red, PageColor::Green, PageColor::Blue, PageColor::Yellow]
    );

    // 3. Landscape PDF + Landscape orientation with hardware margins (423mm100):
    // Keeps upright rotated quadrants and white border on all 4 physical edges.
    let mut opts_lm = opts_la;
    opts_lm.orientation = imprint::cups::PageOrientation::Landscape;
    opts_lm.borderless = false;
    imprint::pdf::print_pdf_document(
        &p.uri, None, Some(&details), &doc, Some(&pdf_path), "orient-lm.pdf", false,
        &opts_lm, false, None, &cancel, &mut |_, _| {},
    )
    .expect("print landscape PDF with margins");
    let raw_lm = fs::read(p.last_spool_file()).expect("read orient-lm spool");
    let pages_lm = sample_pwg_raster_rgb(&raw_lm, |h| {
        vec![
            (h.width / 2, 10),                       // 0: top margin white
            (h.width / 2, h.height - 11),            // 1: bottom margin white
            (10, h.height / 2),                      // 2: left margin white
            (h.width - 11, h.height / 2),            // 3: right margin white
            (h.width / 4, (3 * h.height) / 4),       // 4: phys BL = logical TL (red)
            (h.width / 4, h.height / 4),             // 5: phys TL = logical TR (green)
            ((3 * h.width) / 4, (3 * h.height) / 4), // 6: phys BR = logical BL (blue)
            ((3 * h.width) / 4, h.height / 4),       // 7: phys TR = logical BR (yellow)
        ]
    })
    .expect("sample orient-lm");
    let slm = &pages_lm[0].1;
    for i in 0..4 {
        assert_eq!(classify_rgb(slm[i]), PageColor::White, "edge margin[{i}] should be white: {slm:?}");
    }
    assert_eq!(
        [
            classify_rgb(slm[4]),
            classify_rgb(slm[5]),
            classify_rgb(slm[6]),
            classify_rgb(slm[7]),
        ],
        [PageColor::Red, PageColor::Green, PageColor::Blue, PageColor::Yellow]
    );
}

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

use std::fs;
use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_imprint");
const PWG_MAGIC: &[u8] = b"RaS2";
const URF_MAGIC: &[u8] = b"UNIRAST\0";
const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

static COUNTER: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy)]
enum Kind {
    /// PWG Raster + Apple Raster (URF) + JPEG, color, duplex.
    Color,
    /// Apple Raster (URF) only, monochrome, simplex.
    MonoUrf,
}

struct MockPrinter {
    child: Child,
    dir: PathBuf,
    uri: String,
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
    fn start(kind: Kind) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let (model, formats, extra): (&str, &str, &[&str]) = match kind {
            Kind::Color => (
                "Mock Color ET-3850",
                "image/pwg-raster,image/urf,image/jpeg",
                &["-k", "-2", "-s", "20,10"],
            ),
            Kind::MonoUrf => ("Mock Mono URF", "image/urf", &["-k", "-s", "20"]),
        };
        let name = format!("Imprint Mock {n} {}", std::process::id());

        for attempt in 1..=3 {
            let port = free_port();
            let dir = unique_dir("spool");
            let log = fs::File::create(dir.join("ippeveprinter.log")).expect("create log");
            let spool = dir.join("spool");
            fs::create_dir_all(&spool).expect("create spool");

            let child = Command::new("ippeveprinter")
                .args(["-n", "localhost", "-p", &port.to_string(), "-d"])
                .arg(&spool)
                .args(extra)
                .args(["-M", "Imprint", "-m", model, "-f", formats])
                .arg(&name)
                .stdout(log.try_clone().expect("clone log"))
                .stderr(log)
                .spawn()
                .expect("spawn ippeveprinter");

            let mut printer = MockPrinter {
                child,
                dir,
                uri: format!("ipp://127.0.0.1:{port}/ipp/print"),
                model: model.to_string(),
            };
            if printer.wait_ready() {
                return printer;
            }
            eprintln!(
                "mock printer attempt {attempt} failed on port {port}; log:\n{}",
                fs::read_to_string(printer.dir.join("ippeveprinter.log")).unwrap_or_default()
            );
        }
        panic!("could not start ippeveprinter after 3 attempts");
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

fn assert_png(path: &Path) {
    let meta = fs::metadata(path).unwrap_or_else(|e| panic!("missing {path:?}: {e}"));
    assert!(meta.len() > 0, "{path:?} is empty");
    assert_eq!(read_prefix(path, 8), PNG_MAGIC, "invalid PNG header");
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

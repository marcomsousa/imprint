#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if data.len() < 2 {
        return;
    }
    let total_pages = usize::from(u16::from_le_bytes([data[0], data[1]]));
    if let Ok(spec) = std::str::from_utf8(&data[2..]) {
        let _ = imprint::pdf::parse_page_range(spec, total_pages);
    }
});

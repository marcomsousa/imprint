#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(input) = std::str::from_utf8(data) {
        let _ = imprint::cups::normalize_manual_uri(input);
        let _ = imprint::cups::friendly_media_label(input);
        let _ = imprint::cups::friendly_option_label(input);
        let _ = imprint::cups::resolve_media_dimensions(input);
    }
});

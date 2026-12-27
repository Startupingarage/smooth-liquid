/// A DOS device name, with or without an extension (CON, com1.jpg, CONIN$): Windows opens the device, not a file.
pub(crate) fn is_device_name(c: &str) -> bool {
    const DEVICES: [&str; 8] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$", "KEYBD$"];
    let base = c.split('.').next().unwrap_or("").trim_end_matches(' ').to_uppercase();
    let numbered = (base.starts_with("COM") || base.starts_with("LPT")) && base[3..].chars().count() == 1 && base[3..].chars().all(|d| d.is_ascii_digit() || matches!(d, '¹' | '²' | '³'));
    DEVICES.contains(&base.as_str()) || numbered
}

//! The link for pairing as a picture for the camera of a phone.

/// Its rows, `1` for black, with the white edge that cameras need.
pub fn rows(link: &str) -> Option<Vec<String>> {
    const EDGE: i32 = 2;
    let code = qrcodegen::QrCode::encode_text(link, qrcodegen::QrCodeEcc::Low).ok()?;
    let all = || -EDGE..code.size() + EDGE;
    let dot = |x, y| if code.get_module(x, y) { '1' } else { '0' };
    Some(all().map(|y| all().map(|x| dot(x, y)).collect()).collect())
}

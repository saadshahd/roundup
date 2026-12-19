use objc2::msg_send;
use objc2_app_kit::{
    NSBitmapImageRep, NSPasteboard, NSPasteboardTypeFileURL, NSPasteboardTypePNG,
    NSPasteboardTypeString, NSPasteboardTypeTIFF,
};
use objc2_foundation::{NSData, NSString};

use super::{pasteboard_files, pasteboard_png};

const ONE_PIXEL_PNG: [u8; 69] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0x00,
    0x00, 0x03, 0x01, 0x01, 0x00, 0xc9, 0xfe, 0x92, 0xef, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

pub(crate) fn u418_a_pasteboard_png_is_kept_and_a_tiff_becomes_png() {
    let pasteboard = NSPasteboard::pasteboardWithUniqueName();
    let png_data = NSData::with_bytes(&ONE_PIXEL_PNG);
    // SAFETY: both pasteboard types are process-global constants of the AppKit framework.
    let (png, tiff) = unsafe { (NSPasteboardTypePNG, NSPasteboardTypeTIFF) };

    pasteboard.clearContents();
    assert_eq!(pasteboard_png(&pasteboard), None);

    pasteboard.setData_forType(Some(&png_data), png);
    assert_eq!(pasteboard_png(&pasteboard), Some(ONE_PIXEL_PNG.to_vec()));

    let tiff_data = NSBitmapImageRep::imageRepWithData(&png_data)
        .and_then(|image| image.TIFFRepresentation())
        .expect("AppKit encodes the PNG as TIFF");
    pasteboard.clearContents();
    pasteboard.setData_forType(Some(&tiff_data), tiff);
    let converted = pasteboard_png(&pasteboard).expect("a TIFF pasteboard yields PNG bytes");
    assert!(
        converted.starts_with(&ONE_PIXEL_PNG[..8]),
        "PNG signature, got {converted:?}"
    );
    // SAFETY: `releaseGlobally` takes no arguments and frees only this test's unique pasteboard.
    let _: () = unsafe { msg_send![&*pasteboard, releaseGlobally] };
}

pub(crate) fn u7659a_a_pasteboard_file_url_yields_its_path() {
    let pasteboard = NSPasteboard::pasteboardWithUniqueName();
    // SAFETY: both pasteboard types are process-global constants of the AppKit framework.
    let (file_url, string) = unsafe { (NSPasteboardTypeFileURL, NSPasteboardTypeString) };

    pasteboard.clearContents();
    pasteboard.setString_forType(&NSString::from_str("Shot 1.png"), string);
    assert_eq!(pasteboard_files(&pasteboard), Vec::<String>::new());

    pasteboard.clearContents();
    pasteboard.setString_forType(&NSString::from_str("file:///tmp/Shot%201.png"), file_url);
    assert_eq!(
        pasteboard_files(&pasteboard),
        vec!["/tmp/Shot 1.png".to_owned()]
    );
    // SAFETY: `releaseGlobally` takes no arguments and frees only this test's unique pasteboard.
    let _: () = unsafe { msg_send![&*pasteboard, releaseGlobally] };
}

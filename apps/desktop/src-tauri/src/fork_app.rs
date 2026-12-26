use contracts::data::{ForkColour, ForkRecord};
#[cfg(any(test, target_vendor = "apple"))]
use icns::{Image as Icon, PixelFormat};
use std::fs;
use std::path::Path;
use tauri::image::Image;

#[cfg(any(test, target_vendor = "apple"))]
const ARTWORK: &[u8] = include_bytes!("../icons/artwork.png");

#[cfg(any(test, target_vendor = "apple"))]
const PLATE: [u8; 3] = [0xe8, 0x57, 0x2a];

#[cfg(any(test, target_vendor = "apple"))]
const PLATE_REACH: f64 = 60.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fork {
    pub name: String,
    pub colour: ForkColour,
}

#[derive(Debug, Default)]
pub(crate) struct Identity(pub Option<Fork>);

impl Identity {
    pub(crate) fn of(folder: Option<&Path>) -> Self {
        Self(folder.and_then(read))
    }

    pub(crate) fn colour(&self) -> Option<ForkColour> {
        self.0.as_ref().map(|fork| fork.colour)
    }

    pub(crate) fn name(&self) -> Option<&str> {
        self.0.as_ref().map(|fork| fork.name.as_str())
    }
}

pub(crate) fn read(folder: &Path) -> Option<Fork> {
    let text = fs::read_to_string(folder.join("fork.json")).ok()?;
    serde_json::from_str::<ForkRecord>(&text)
        .ok()
        .map(|record| Fork {
            name: record.name,
            colour: record.colour,
        })
}

#[cfg(any(test, target_vendor = "apple"))]
fn hue(colour: ForkColour) -> f64 {
    match colour {
        ForkColour::Red => 355.0,
        ForkColour::Orange => 17.0,
        ForkColour::Amber => 38.0,
        ForkColour::Green => 145.0,
        ForkColour::Teal => 175.0,
        ForkColour::Blue => 215.0,
        ForkColour::Violet => 268.0,
        ForkColour::Pink => 328.0,
    }
}

pub(crate) fn accent(colour: ForkColour) -> [u8; 3] {
    match colour {
        ForkColour::Red => [0xcb, 0x00, 0x11],
        ForkColour::Orange => [0xb2, 0x33, 0x00],
        ForkColour::Amber => [0x90, 0x5b, 0x00],
        ForkColour::Green => [0x00, 0x75, 0x31],
        ForkColour::Teal => [0x00, 0x71, 0x68],
        ForkColour::Blue => [0x00, 0x57, 0xd1],
        ForkColour::Violet => [0x62, 0x00, 0xd1],
        ForkColour::Pink => [0xc4, 0x00, 0x69],
    }
}

#[cfg(any(test, target_vendor = "apple"))]
pub(crate) fn is_plate(rgb: [u8; 3]) -> bool {
    let sum: f64 = rgb
        .iter()
        .zip(PLATE)
        .map(|(a, b)| (f64::from(*a) - f64::from(b)).powi(2))
        .sum();
    sum.sqrt() <= PLATE_REACH
}

#[cfg(any(test, target_vendor = "apple"))]
fn to_hsl([r, g, b]: [u8; 3]) -> (f64, f64, f64) {
    let [r, g, b] = [r, g, b].map(|c| f64::from(c) / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let lightness = (max + min) / 2.0;
    let delta = max - min;
    if delta == 0.0 {
        return (0.0, 0.0, lightness);
    }
    let saturation = delta / (1.0 - (2.0 * lightness - 1.0).abs());
    let hue = if max == r {
        ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    (hue * 60.0, saturation, lightness)
}

#[cfg(any(test, target_vendor = "apple"))]
fn from_hsl(hue: f64, saturation: f64, lightness: f64) -> [u8; 3] {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = hue.rem_euclid(360.0) / 60.0;
    let second = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
    let (r, g, b) = match sector as u8 {
        0 => (chroma, second, 0.0),
        1 => (second, chroma, 0.0),
        2 => (0.0, chroma, second),
        3 => (0.0, second, chroma),
        4 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    let base = lightness - chroma / 2.0;
    [r, g, b].map(|c| ((c + base).clamp(0.0, 1.0) * 255.0).round() as u8)
}

#[cfg(any(test, target_vendor = "apple"))]
pub(crate) fn render_icon(artwork: &[u8], colour: ForkColour) -> Result<Icon, String> {
    let mut icon = Icon::read_png(std::io::Cursor::new(artwork)).map_err(|e| e.to_string())?;
    if icon.pixel_format() != PixelFormat::RGBA {
        icon = icon.convert_to(PixelFormat::RGBA);
    }
    let target = hue(colour);
    for pixel in icon.data_mut().as_chunks_mut::<4>().0.iter_mut() {
        let rgb = [pixel[0], pixel[1], pixel[2]];
        if pixel[3] > 0 && is_plate(rgb) {
            let (_, saturation, lightness) = to_hsl(rgb);
            pixel[..3].copy_from_slice(&from_hsl(target, saturation, lightness));
        }
    }
    Ok(icon)
}

#[cfg(any(test, target_vendor = "apple"))]
pub(crate) fn channel_icon(colour: ForkColour) -> Option<Image<'static>> {
    let icon = render_icon(ARTWORK, colour).ok()?;
    Some(Image::new_owned(icon.into_data().into_vec(), 1024, 1024))
}

#[cfg(any(test, target_vendor = "apple"))]
pub(crate) fn png(image: &Image<'_>) -> Option<Vec<u8>> {
    let icon = Icon::from_data(
        PixelFormat::RGBA,
        image.width(),
        image.height(),
        image.rgba().to_vec(),
    )
    .ok()?;
    let mut out = Vec::new();
    icon.write_png(&mut out).ok()?;
    Some(out)
}

pub(crate) fn window_title(fork: Option<&str>, title: &str) -> String {
    match fork {
        Some(name) => format!("{title} — {name}"),
        None => title.to_owned(),
    }
}

pub(crate) fn tint(image: &Image<'_>, colour: ForkColour) -> Image<'static> {
    let [r, g, b] = accent(colour);
    let mut rgba = image.rgba().to_vec();
    for pixel in rgba.as_chunks_mut::<4>().0.iter_mut() {
        pixel[..3].copy_from_slice(&[r, g, b]);
    }
    Image::new_owned(rgba, image.width(), image.height())
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLOURS: [ForkColour; 8] = [
        ForkColour::Red,
        ForkColour::Orange,
        ForkColour::Amber,
        ForkColour::Green,
        ForkColour::Teal,
        ForkColour::Blue,
        ForkColour::Violet,
        ForkColour::Pink,
    ];

    fn source() -> Icon {
        Icon::read_png(std::io::Cursor::new(ARTWORK)).unwrap()
    }

    fn fork_in(parent: &Path, folder: &str, name: &str, colour: ForkColour) -> std::path::PathBuf {
        let dir = parent.join(folder);
        fs::create_dir_all(&dir).unwrap();
        let record = ForkRecord {
            name: name.into(),
            colour,
            source: "live".into(),
            created_ms: 1,
            projects: None,
        };
        fs::write(
            dir.join("fork.json"),
            serde_json::to_string(&record).unwrap(),
        )
        .unwrap();
        dir
    }

    fn hue_gap(a: f64, b: f64) -> f64 {
        let d = (a - b).rem_euclid(360.0);
        d.min(360.0 - d)
    }

    fn plate_hue(from: &Icon, to: &[u8]) -> (f64, usize) {
        let (mut sin, mut cos, mut plate) = (0.0f64, 0.0f64, 0usize);
        for (a, b) in from
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(to.as_chunks::<4>().0.iter())
        {
            assert_eq!(a[3], b[3], "alpha");
            if a[3] > 0 && is_plate([a[0], a[1], a[2]]) {
                let (h, s, _) = to_hsl([b[0], b[1], b[2]]);
                if s > 0.3 {
                    sin += h.to_radians().sin();
                    cos += h.to_radians().cos();
                    plate += 1;
                }
            } else {
                assert_eq!(a, b, "a pixel outside the plate changed");
            }
        }
        (sin.atan2(cos).to_degrees().rem_euclid(360.0), plate)
    }

    #[test]
    fn u6044a_fork_colour_reads_fork_json() {
        let tmp = tempfile::tempdir().unwrap();
        let fork = fork_in(tmp.path(), "a", "A", ForkColour::Violet);
        assert_eq!(Identity::of(Some(&fork)).colour(), Some(ForkColour::Violet));
        assert_eq!(Identity::of(Some(&tmp.path().join("live"))).colour(), None);
        fs::write(fork.join("fork.json"), "{").unwrap();
        assert_eq!(Identity::of(Some(&fork)).colour(), None);
    }

    #[test]
    fn fa5980a_only_the_plate_takes_the_fork_hue() {
        let from = source();
        for colour in COLOURS {
            let to = render_icon(ARTWORK, colour).unwrap();
            assert_eq!((to.width(), to.height()), (1024, 1024));
            let (mean, plate) = plate_hue(&from, to.data());
            assert!(plate > 400_000);
            assert!(hue_gap(mean, hue(colour)) < 6.0, "{colour:?}: {mean}");
        }
    }

    #[test]
    fn ai7152a_dev_and_source_render_their_own_plate() {
        let rgba = |colour| channel_icon(colour).unwrap().rgba().to_vec();
        assert_ne!(rgba(ForkColour::Violet), rgba(ForkColour::Blue));
        assert_ne!(rgba(ForkColour::Violet), rgba(ForkColour::Orange));
        let committed = |name: &str| {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("icons")
                .join(name);
            Icon::read_png(std::io::Cursor::new(fs::read(path).unwrap()))
                .unwrap()
                .into_data()
                .into_vec()
        };
        assert_eq!(committed("dev@2x.png"), rgba(ForkColour::Violet));
        assert_eq!(committed("source@2x.png"), rgba(ForkColour::Blue));
        assert_eq!(committed("icon@2x.png"), source().into_data().into_vec());
        let from = source();
        for (name, colour) in [
            ("dev@2x.png", ForkColour::Violet),
            ("source@2x.png", ForkColour::Blue),
        ] {
            let (mean, plate) = plate_hue(&from, &committed(name));
            assert!(plate > 400_000);
            assert!(hue_gap(mean, hue(colour)) < 6.0, "{name}: {mean}");
        }
    }

    #[test]
    fn fa5980a_orange_stays_near_the_source_plate() {
        let from = source();
        let to = render_icon(ARTWORK, ForkColour::Orange).unwrap();
        for (a, b) in from
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(to.data().as_chunks::<4>().0.iter())
        {
            for c in (0..3).filter(|_| a[3] > 200) {
                assert!(a[c].abs_diff(b[c]) <= 24, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn fa5980c_the_dock_image_is_a_png() {
        let image = channel_icon(ForkColour::Green).unwrap();
        assert_eq!((image.width(), image.height()), (1024, 1024));
        assert!(png(&image).unwrap().starts_with(b"\x89PNG"));
    }

    #[test]
    fn fa5980d_the_title_keeps_the_fork_name() {
        let long = "x".repeat(40);
        for name in ["a", long.as_str(), "🤌 fork"] {
            assert_eq!(
                window_title(Some(name), "roundup"),
                format!("roundup — {name}")
            );
            assert!(window_title(Some(name), "Project").ends_with(&format!(" — {name}")));
        }
        assert_eq!(window_title(None, "roundup"), "roundup");
    }
}

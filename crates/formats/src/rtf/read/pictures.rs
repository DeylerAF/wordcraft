//! The pictures, which a file has as the digits of their bytes.

use wordcraft_doc::InlineObject;
use wordcraft_doc::para::Float;
use wordcraft_doc::picfx::PicFx;

use super::Reader;
use super::shapes::Props;
use super::state::Dest;

/// Pictures wider or higher than this, in twips, are as wide or as high as it.
const MAX_SIZE: i32 = 31_680;
/// The size of a picture that says none, in points.
const SIZE: f32 = 96.0;

/// A picture as it is read.
#[derive(Default)]
pub(super) struct Pict {
    /// The bytes of its file, and the first digit of the one that comes.
    pub(super) data: Vec<u8>,
    pub(super) half: Option<u32>,
    /// It is what a program wrote of a shape for the ones that read no shapes.
    pub(super) of_shape: bool,
    pub(super) props: Props,
    /// How a metafile measures.
    mapping: i32,
    /// It is a bitmap of Windows, without the header that its file would have.
    bare: bool,
    /// Its size as its file has it, and the one it is to have, in twips.
    own: (i32, i32),
    goal: (i32, i32),
    /// In hundredths.
    scale: (Option<i32>, Option<i32>),
    /// What is cut off at the left, above, at the right and below, in twips.
    crop: [i32; 4],
}

/// A picture that is among those of the document.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Picture {
    pub(super) media: String,
    pub(super) size: (f32, f32),
    pub(super) crop: [f32; 4],
    pub(super) alt: String,
}

impl Pict {
    /// Its file with its kind, and the size it has when nothing says another, in points.
    fn file(&mut self) -> Option<(Vec<u8>, &'static str, Option<(f32, f32)>)> {
        let data = std::mem::take(&mut self.data);
        if craft_metafile::is_metafile(&data) {
            // what it is its bytes say: files call one by the name of the other
            let enhanced = data.starts_with(&[1, 0, 0, 0]);
            let unit = match self.mapping {
                1 if !enhanced => 0.75,
                2 if !enhanced => 72.0 / 254.0,
                4 if !enhanced => 0.72,
                5 if !enhanced => 0.072,
                6 if !enhanced => 0.05,
                _ => 72.0 / 2540.0,
            };
            let length = |n: i32| (n > 0).then(|| n.min(1_000_000) as f32 * unit);
            let size = length(self.own.0).zip(length(self.own.1));
            return Some((data, if enhanced { "emf" } else { "wmf" }, size));
        }
        let data = if self.bare { with_header(&data)? } else { data };
        let ext = match wordcraft_geom::picture::guess_format(&data)? {
            image::ImageFormat::Png => "png",
            image::ImageFormat::Jpeg => "jpeg",
            image::ImageFormat::Gif => "gif",
            image::ImageFormat::Bmp => "bmp",
            image::ImageFormat::Tiff => "tiff",
            image::ImageFormat::WebP => "webp",
            _ => return None,
        };
        let size = wordcraft_geom::picture::dimensions(&data).map(|(w, h)| wordcraft_geom::picture::natural_size(&data, w, h));
        Some((data, ext, size))
    }
}

/// The file of a bitmap that has all but the header of one.
fn with_header(data: &[u8]) -> Option<Vec<u8>> {
    let long = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let (head, compression, used) = (long(0)?, long(16)?, long(32)?);
    let bits = u16::from_le_bytes(data.get(14..16)?.try_into().ok()?);
    if !(40..=124).contains(&head) {
        return None;
    }
    let colors = if used > 0 { used.min(256) } else { [0, 1 << bits.min(8)][usize::from(bits <= 8)] };
    // three masks say which bits are which color
    let masks = if head == 40 && compression == 3 { 12 } else { 0 };
    let start = 14 + head + masks + colors * 4;
    let mut file = Vec::with_capacity(data.len() + 14);
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&u32::try_from(data.len() + 14).ok()?.to_le_bytes());
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(&start.to_le_bytes());
    file.extend_from_slice(data);
    Some(file)
}

impl Reader {
    pub(super) fn begin_pict(&mut self) {
        self.pict = Pict::default();
        self.st.dest = Dest::Pict;
        self.at_end(super::End::Pict);
    }

    pub(super) fn pict_word(&mut self, w: &str, n: i32) {
        let pict = &mut self.pict;
        let cut = n.clamp(-MAX_SIZE, MAX_SIZE);
        match w {
            "wmetafile" => pict.mapping = n,
            "dibitmap" => pict.bare = true,
            "picw" => pict.own.0 = n,
            "pich" => pict.own.1 = n,
            "picwgoal" => pict.goal.0 = n.clamp(0, MAX_SIZE),
            "pichgoal" => pict.goal.1 = n.clamp(0, MAX_SIZE),
            "picscalex" => pict.scale.0 = Some(n.clamp(1, 10_000)),
            "picscaley" => pict.scale.1 = Some(n.clamp(1, 10_000)),
            "piccropl" => pict.crop[0] = cut,
            "piccropt" => pict.crop[1] = cut,
            "piccropr" => pict.crop[2] = cut,
            "piccropb" => pict.crop[3] = cut,
            "defshp" => pict.of_shape = true,
            _ => {}
        }
    }

    /// Puts what was read among the pictures of the document.
    fn picture(&mut self, mut pict: Pict) -> Option<Picture> {
        let (data, ext, own) = pict.file()?;
        let goal = |n: i32| (n > 0).then_some(n as f32 / 20.0);
        let whole = (goal(pict.goal.0).or(own.map(|own| own.0)).unwrap_or(SIZE), goal(pict.goal.1).or(own.map(|own| own.1)).unwrap_or(SIZE));
        let share = |cut: i32, whole: f32| (cut as f32 / 20.0 / whole.max(1.0)).clamp(-0.95, 0.95);
        let [left, top, right, bottom] = pict.crop;
        let mut crop = [share(left, whole.0), share(top, whole.1), share(right, whole.0), share(bottom, whole.1)];
        if crop[0] + crop[2] > 0.95 || crop[1] + crop[3] > 0.95 {
            crop = [0.0; 4];
        }
        let scale = |n: Option<i32>| n.unwrap_or(100) as f32 / 100.0;
        let size = (whole.0 * (1.0 - crop[0] - crop[2]) * scale(pict.scale.0), whole.1 * (1.0 - crop[1] - crop[3]) * scale(pict.scale.1));
        let alt = pict.props.text("wzDescription").unwrap_or_default().to_string();
        let media = self.doc.add_media(data, ext);
        Some(Picture { media, size, crop, alt })
    }

    pub(super) fn end_pict(&mut self) {
        let mut pict = std::mem::take(&mut self.pict);
        // the one after a shape is that shape, for a program that has none
        if std::mem::take(&mut pict.of_shape) && self.after_shape {
            return;
        }
        let outer = self.stack.last().map_or(Dest::Body, |outer| outer.dest);
        let Some(picture) = self.picture(pict) else { return };
        match outer {
            Dest::ShapeValue => self.shape_picture(picture),
            Dest::Body => {
                let look = self.look();
                let Picture { media, size: (w, h), crop, alt } = picture;
                self.put(InlineObject::Image { media, w, h, alt, float: Float::default(), crop, fx: PicFx::default(), ole: None }, &look);
            }
            _ => {}
        }
    }
}

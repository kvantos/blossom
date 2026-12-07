//! Pictures to read text from (S20 R13): the page images of a scanned
//! PDF, or an imported picture, as grey pixels for an OCR engine. A PDF
//! page isn't rendered: scanners store one image per page, and the largest
//! one on the page is taken. Nothing here reads files or runs programs.

use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};

use lopdf::{Dictionary, Object};

/// Larger pictures are skipped (S20 R16): about 60 megapixels, a page
/// scanned at 1200 dpi.
pub const MAX_PIXELS: u64 = 60_000_000;

/// A picture as grey pixels, one byte each, row by row (0 is black).
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width × height` grey values.
    pub grey: Vec<u8>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}×{})", self.width, self.height)
    }
}

impl Picture {
    /// The picture shrunk by a whole factor so its longer side is at most
    /// `max` pixels, each new pixel the mean of the block it covers (S20
    /// R16: it bounds the built-in engine's time per page); `None` when it
    /// is small enough already.
    #[must_use]
    pub fn at_most(&self, max: u32) -> Option<Picture> {
        let side = self.width.max(self.height);
        if side <= max || max == 0 {
            return None;
        }
        let k = side.div_ceil(max) as usize;
        let (w, h) = (self.width as usize, self.height as usize);
        let (nw, nh) = (w.div_ceil(k), h.div_ceil(k));
        let mut grey = Vec::with_capacity(nw * nh);
        for by in 0..nh {
            for bx in 0..nw {
                let (mut sum, mut n) = (0u32, 0u32);
                for y in by * k..((by + 1) * k).min(h) {
                    let row = &self.grey[y * w..y * w + w];
                    for &v in &row[bx * k..((bx + 1) * k).min(w)] {
                        sum += u32::from(v);
                        n += 1;
                    }
                }
                grey.push(u8::try_from(sum / n.max(1)).unwrap_or(255));
            }
        }
        Some(Picture {
            width: u32::try_from(nw).unwrap_or(u32::MAX),
            height: u32::try_from(nh).unwrap_or(u32::MAX),
            grey,
        })
    }

    /// The picture as a binary PGM file, which Tesseract reads.
    #[must_use]
    pub fn pgm(&self) -> Vec<u8> {
        let mut out = format!("P5\n{} {}\n255\n", self.width, self.height).into_bytes();
        out.extend_from_slice(&self.grey);
        out
    }
}

/// An imported picture (`.png`, `.jpg`): `None` when it can't be read or
/// is larger than [`MAX_PIXELS`].
#[must_use]
pub fn picture(bytes: &[u8]) -> Option<Picture> {
    catch_unwind(|| {
        let reader = image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        let (w, h) = reader.into_dimensions().ok()?;
        if u64::from(w) * u64::from(h) > MAX_PIXELS {
            return None;
        }
        let img = image::load_from_memory(bytes).ok()?.into_luma8();
        Some(Picture {
            width: img.width(),
            height: img.height(),
            grey: img.into_raw(),
        })
    })
    .ok()
    .flatten()
}

/// A PDF opened to take page images from.
pub struct Scan {
    doc: lopdf::Document,
}

impl Scan {
    /// Opens the PDF in `bytes`; `None` when it can't be read.
    #[must_use]
    pub fn open(bytes: &[u8]) -> Option<Scan> {
        let doc = catch_unwind(|| lopdf::Document::load_mem(bytes).ok())
            .ok()
            .flatten()?;
        (!doc.is_encrypted()).then_some(Scan { doc })
    }

    /// The largest image on 1-based page `n` that can be decoded, as grey
    /// pixels. `None` when the page has none, or none this can read
    /// (JPEG 2000, JBIG2, …).
    #[must_use]
    pub fn page(&self, n: u32) -> Option<Picture> {
        catch_unwind(AssertUnwindSafe(|| {
            let id = *self.doc.get_pages().get(&n)?;
            let mut images = self.doc.get_page_images(id).ok()?;
            images.retain(|i| i.width > 0 && i.height > 0);
            images.sort_by_key(|i| std::cmp::Reverse(i.width.saturating_mul(i.height)));
            images.iter().find_map(|i| self.decode(i))
        }))
        .ok()
        .flatten()
    }

    fn decode(&self, image: &lopdf::xobject::PdfImage<'_>) -> Option<Picture> {
        let width = u32::try_from(image.width).ok()?;
        let height = u32::try_from(image.height).ok()?;
        if u64::from(width) * u64::from(height) > MAX_PIXELS {
            return None;
        }
        let filters = image.filters.clone().unwrap_or_default();
        let dict = image.origin_dict;
        match filters.last().map(String::as_str) {
            Some("DCTDecode" | "DCT") if filters.len() == 1 => jpeg(image.content, width, height),
            Some("CCITTFaxDecode" | "CCF") if filters.len() == 1 => {
                ccitt(image.content, width, height, &parms(&self.doc, dict))
            }
            Some("JPXDecode" | "JBIG2Decode" | "DCTDecode" | "DCT" | "CCITTFaxDecode" | "CCF") => {
                None
            }
            _ => {
                let stream = self.doc.get_object(image.id).ok()?.as_stream().ok()?;
                let limit = usize::try_from(MAX_PIXELS * 4).ok()?;
                let data = if filters.is_empty() {
                    stream.content.clone()
                } else {
                    stream.decompressed_content_with_limit(limit).ok()?
                };
                let bits = image.bits_per_component.unwrap_or(8);
                let invert = decode_inverted(dict);
                raw(&data, width, height, bits, invert)
            }
        }
    }
}

/// A JPEG's grey pixels, when it has the size the PDF gives.
fn jpeg(bytes: &[u8], width: u32, height: u32) -> Option<Picture> {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg)
        .ok()?
        .into_luma8();
    (img.width() == width && img.height() == height).then(|| Picture {
        width,
        height,
        grey: img.into_raw(),
    })
}

/// The `/DecodeParms` dictionary of an image, followed when it is a
/// reference or the first of an array.
fn parms(doc: &lopdf::Document, dict: &Dictionary) -> Dictionary {
    let Ok(p) = dict.get(b"DecodeParms") else {
        return Dictionary::new();
    };
    let p = match p {
        Object::Array(a) => a.first().unwrap_or(&Object::Null),
        other => other,
    };
    let p = match p {
        Object::Reference(id) => doc.get_object(*id).unwrap_or(&Object::Null),
        other => other,
    };
    p.as_dict().cloned().unwrap_or_default()
}

/// Whether `/Decode [1 0]` swaps black and white.
fn decode_inverted(dict: &Dictionary) -> bool {
    dict.get(b"Decode")
        .and_then(Object::as_array)
        .ok()
        .and_then(|a| a.first())
        .and_then(|o| o.as_float().ok())
        .is_some_and(|v| v > 0.5)
}

/// A CCITT fax image (group 4 for `/K` below 0, else group 3).
fn ccitt(bytes: &[u8], width: u32, height: u32, parms: &Dictionary) -> Option<Picture> {
    let int = |k: &[u8], d: i64| parms.get(k).and_then(Object::as_i64).unwrap_or(d);
    let k = int(b"K", 0);
    let columns = u16::try_from(int(b"Columns", 1728)).ok()?;
    let black_is_1 = parms
        .get(b"BlackIs1")
        .and_then(Object::as_bool)
        .unwrap_or(false);
    let rows = u16::try_from(height).ok()?;
    let size = usize::try_from(u64::from(width) * u64::from(height)).ok()?;
    let mut grey = Vec::with_capacity(size);
    let mut line = |changes: &[u16]| {
        if grey.len() < size {
            grey.extend(
                fax::decoder::pels(changes, columns)
                    .take(width as usize)
                    .map(|c| match c {
                        fax::Color::Black => 0,
                        fax::Color::White => 255,
                    }),
            );
        }
    };
    if k < 0 {
        fax::decoder::decode_g4(bytes.iter().copied(), columns, Some(rows), &mut line)?;
    } else {
        fax::decoder::decode_g3(bytes.iter().copied(), &mut line)?;
    }
    // `BlackIs1` means the encoder swapped the colours.
    if black_is_1 {
        for g in &mut grey {
            *g = 255 - *g;
        }
    }
    // Exactly `width × height`: a last line may run over, and the capacity
    // may be larger than asked for (S25, found by fuzzing).
    grey.resize(size, 255);
    Some(Picture {
        width,
        height,
        grey,
    })
}

/// Unpacked samples: 1-bit grey, or 8-bit grey, RGB or CMYK (the channel
/// count follows from the length).
fn raw(data: &[u8], width: u32, height: u32, bits: i64, invert: bool) -> Option<Picture> {
    let (w, h) = (width as usize, height as usize);
    let mut grey = match bits {
        1 => {
            let row = w.div_ceil(8);
            if data.len() < row * h {
                return None;
            }
            let mut out = Vec::with_capacity(w * h);
            for y in 0..h {
                let line = &data[y * row..(y + 1) * row];
                out.extend((0..w).map(|x| {
                    if line[x / 8] & (0x80 >> (x % 8)) == 0 {
                        0
                    } else {
                        255
                    }
                }));
            }
            out
        }
        8 => {
            let pixels = w * h;
            match data.len().checked_div(pixels)? {
                1 => data[..pixels].to_vec(),
                3 => data
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .take(pixels)
                    .map(|p| luma(p[0], p[1], p[2]))
                    .collect(),
                4 => data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .take(pixels)
                    .map(|p| {
                        let k = 255 - u16::from(p[3]);
                        let c = |v: u8| u8::try_from((255 - u16::from(v)) * k / 255).unwrap_or(0);
                        luma(c(p[0]), c(p[1]), c(p[2]))
                    })
                    .collect(),
                _ => return None,
            }
        }
        _ => return None,
    };
    if invert {
        for g in &mut grey {
            *g = 255 - *g;
        }
    }
    Some(Picture {
        width,
        height,
        grey,
    })
}

fn luma(r: u8, g: u8, b: u8) -> u8 {
    let y = (299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b)) / 1000;
    u8::try_from(y).unwrap_or(255)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{Stream, dictionary};

    /// A one-page PDF whose page shows one image `XObject`.
    fn pdf_with_image(image: Stream) -> Vec<u8> {
        let mut doc = lopdf::Document::with_version("1.5");
        let pages = doc.new_object_id();
        let img = doc.add_object(image);
        let content = doc.add_object(Stream::new(
            dictionary! {},
            b"q 595 0 0 842 0 0 cm /Im1 Do Q".to_vec(),
        ));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
            "Resources" => dictionary! { "XObject" => dictionary! { "Im1" => img } },
        });
        doc.objects.insert(
            pages,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", catalog);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap_or_default();
        out
    }

    fn image_dict(w: i64, h: i64, bits: i64, cs: &str) -> Dictionary {
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => w, "Height" => h,
            "BitsPerComponent" => bits, "ColorSpace" => cs,
        }
    }

    #[test]
    fn raw_grey_and_rgb_pages() {
        let grey = Stream::new(image_dict(2, 2, 8, "DeviceGray"), vec![0, 255, 10, 20]);
        let p = Scan::open(&pdf_with_image(grey))
            .and_then(|s| s.page(1))
            .map(|p| (p.width, p.height, p.grey));
        assert_eq!(p, Some((2, 2, vec![0, 255, 10, 20])));
        let rgb = Stream::new(image_dict(1, 1, 8, "DeviceRGB"), vec![255, 255, 255]);
        let p = Scan::open(&pdf_with_image(rgb)).and_then(|s| s.page(1));
        assert_eq!(p.map(|p| p.grey), Some(vec![255]));
        // One bit per pixel, rows padded to a byte: 0 is black.
        let bits = Stream::new(image_dict(3, 1, 1, "DeviceGray"), vec![0b0100_0000]);
        let p = Scan::open(&pdf_with_image(bits)).and_then(|s| s.page(1));
        assert_eq!(p.map(|p| p.grey), Some(vec![0, 255, 0]));
        // A page without an image, and one past the end.
        let s = Scan::open(&pdf_with_image(Stream::new(dictionary! {}, vec![])));
        assert_eq!(s.and_then(|s| s.page(1).or_else(|| s.page(2))), None);
    }

    #[test]
    fn a_jpeg_page_and_a_picture() {
        let img =
            image::GrayImage::from_fn(16, 8, |x, _| image::Luma([if x < 8 { 0 } else { 255 }]));
        let mut jpg = Vec::new();
        image::DynamicImage::ImageLuma8(img)
            .write_to(&mut Cursor::new(&mut jpg), image::ImageFormat::Jpeg)
            .unwrap_or_default();
        let mut dict = image_dict(16, 8, 8, "DeviceGray");
        dict.set("Filter", "DCTDecode");
        let p = Scan::open(&pdf_with_image(Stream::new(dict, jpg.clone())))
            .and_then(|s| s.page(1))
            .unwrap_or_else(|| Picture {
                width: 0,
                height: 0,
                grey: vec![],
            });
        assert_eq!((p.width, p.height), (16, 8));
        assert!(p.grey[0] < 40 && p.grey[15] > 215, "{:?}", &p.grey[..16]);
        let p = picture(&jpg).map(|p| (p.width, p.height));
        assert_eq!(p, Some((16, 8)));
        assert_eq!(picture(b"not a picture"), None);
    }

    #[test]
    fn a_ccitt_page() {
        // Group 4, 8 white pixels wide, 2 rows: each row is a vertical-0
        // code ("1") against the all-white line above.
        let mut dict = image_dict(8, 2, 1, "DeviceGray");
        dict.set("Filter", "CCITTFaxDecode");
        dict.set("DecodeParms", dictionary! { "K" => -1, "Columns" => 8 });
        let p = Scan::open(&pdf_with_image(Stream::new(dict, vec![0b1100_0000])))
            .and_then(|s| s.page(1));
        assert_eq!(p.map(|p| p.grey), Some(vec![255; 16]));
    }

    #[test]
    fn a_ccitt_page_is_its_size() {
        // Found by fuzzing: lines narrower than the picture ran past its end.
        let pdf = include_bytes!("../tests/fixtures/ccitt-overrun.pdf");
        let doc = crate::document::extract("pdf", pdf);
        let s = Scan::open(pdf).unwrap();
        for n in doc.pages_without_text.iter().take(3) {
            if let Some(p) = s.page(*n) {
                assert_eq!(
                    p.grey.len() as u64,
                    u64::from(p.width) * u64::from(p.height)
                );
            }
        }
    }

    #[test]
    fn large_pictures_are_shrunk() {
        let p = Picture {
            width: 5,
            height: 2,
            grey: vec![0, 100, 200, 200, 50, 0, 100, 200, 200, 50],
        };
        let small = p.at_most(3).map(|s| (s.width, s.height, s.grey));
        assert_eq!(small, Some((3, 1, vec![50, 200, 50])));
        assert_eq!(p.at_most(5), None);
    }

    #[test]
    fn pgm() {
        let p = Picture {
            width: 2,
            height: 1,
            grey: vec![0, 255],
        };
        assert_eq!(p.pgm(), b"P5\n2 1\n255\n\x00\xff");
    }
}

//! Sections as a PDF (S32 R4). The text is laid out by the same library
//! iced uses, so characters a font lacks come from another installed one;
//! `krilla` writes the pages.
//!
//! Everything becomes [`Band`]s, strips as wide as the page that are never
//! cut: a line of text, a row of table lines, a picture. Pages are filled
//! with bands from the top.

use std::collections::HashMap;
use std::path::PathBuf;

use blossom_core::export::{Section, travels};
use blossom_core::render::{Block, Span};
use iced::advanced::graphics::text::cosmic_text::{
    Attrs, Buffer, CacheKeyFlags, Family, FontSystem, Metrics, Shaping, Style, Weight, fontdb,
};
use krilla::action::LinkAction;
use krilla::annotation::{Annotation, LinkAnnotation, Target};
use krilla::color::rgb;
use krilla::geom::{PathBuilder, Point, Rect, Size, Transform};
use krilla::image::Image;
use krilla::metadata::Metadata;
use krilla::page::PageSettings;
use krilla::paint::{Fill, Stroke};
use krilla::surface::Surface;
use krilla::text::{Font, GlyphId, KrillaGlyph, Tag};

/// A4 in points, and the empty edge.
const PAGE: (f32, f32) = (595.0, 842.0);
const EDGE: f32 = 56.0;
const WIDTH: f32 = PAGE.0 - 2.0 * EDGE;
const HEIGHT: f32 = PAGE.1 - 2.0 * EDGE;

/// The text's size, and a line's height as a multiple of its size.
const SIZE: f32 = 10.5;
const LINE: f32 = 1.45;
/// Titles' sizes by level.
const TITLES: [f32; 4] = [20.0, 15.0, 13.0, 11.5];
/// The space between blocks.
const GAP: f32 = 7.0;
/// How far a list's text or a quote is moved in.
const STEP: f32 = 18.0;
/// The space around a table cell's text.
const PAD: f32 = 5.0;

type Ink = (u8, u8, u8);
const BLACK: Ink = (25, 25, 28);
const GREY: Ink = (110, 110, 118);
const BLUE: Ink = (25, 85, 170);
const PALE: Ink = (243, 243, 246);
const RULE: Ink = (205, 205, 212);

/// The font families to use; `None` for the system's own.
#[derive(Clone, Debug, Default)]
pub struct Fonts {
    /// For text.
    pub text: Option<String>,
    /// For code.
    pub code: Option<String>,
}

/// A picture ready for the page: with its size in points.
pub struct Picture {
    /// The pixels.
    pub image: Image,
    /// Its natural size.
    pub size: (f32, f32),
}

/// One thing drawn; places count from the page's left edge and the
/// band's top.
#[derive(Clone)]
enum Op {
    Glyphs {
        at: (f32, f32),
        font: (fontdb::ID, u16),
        size: f32,
        ink: Ink,
        slant: bool,
        glyphs: Vec<KrillaGlyph>,
        text: String,
    },
    Box {
        at: (f32, f32),
        size: (f32, f32),
        ink: Ink,
    },
    Picture {
        at: (f32, f32),
        size: (f32, f32),
        image: Image,
    },
    /// A checkbox: `true` when ticked.
    Tick((f32, f32), bool),
    Link {
        at: (f32, f32),
        size: (f32, f32),
        to: String,
    },
}

/// A strip of the page.
#[derive(Clone, Default)]
struct Band {
    height: f32,
    ops: Vec<Op>,
    /// Stays on the page of the band after it (titles).
    keep: bool,
    /// Only space: dropped at a page's top.
    gap: bool,
}

fn gap(height: f32) -> Band {
    Band {
        height,
        gap: true,
        ..Band::default()
    }
}

/// How a run of text looks.
#[derive(Clone, Copy)]
struct Look {
    size: f32,
    ink: Ink,
    bold: bool,
    italic: bool,
    code: bool,
}

const TEXT: Look = Look {
    size: SIZE,
    ink: BLACK,
    bold: false,
    italic: false,
    code: false,
};

struct Layout<'a> {
    system: FontSystem,
    fonts: &'a Fonts,
    pictures: &'a HashMap<String, Picture>,
}

impl Layout<'_> {
    /// `spans` shaped and broken into lines at most `width` wide.
    fn shape(&mut self, spans: &[Span], look: Look, width: f32) -> Buffer {
        let line = look.size * LINE;
        let mut buffer = Buffer::new(&mut self.system, Metrics::new(look.size, line));
        buffer.set_size(&mut self.system, Some(width.max(1.0)), None);
        let attrs = |n: usize, s: Option<&Span>| {
            let style = s.map_or_default(|s| s.style);
            let code = look.code || style.code;
            let family = if code {
                self.fonts
                    .code
                    .as_deref()
                    .map_or(Family::Monospace, Family::Name)
            } else {
                self.fonts
                    .text
                    .as_deref()
                    .map_or(Family::SansSerif, Family::Name)
            };
            Attrs::new()
                .family(family)
                .weight(if look.bold || style.bold {
                    Weight::BOLD
                } else {
                    Weight::NORMAL
                })
                .style(if look.italic || style.italic {
                    Style::Italic
                } else {
                    Style::Normal
                })
                .metadata(n)
        };
        buffer.set_rich_text(
            &mut self.system,
            spans
                .iter()
                .enumerate()
                .map(|(n, s)| (s.text.as_str(), attrs(n, Some(s)))),
            &attrs(0, None),
            Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(&mut self.system, false);
        buffer
    }

    /// `spans` in lines at most `width` wide, starting at `x`.
    fn text(&mut self, spans: &[Span], look: Look, x: f32, width: f32) -> Vec<Band> {
        let line = look.size * LINE;
        let mut out = Vec::new();
        for run in self.shape(spans, look, width).layout_runs() {
            let mut band = Band {
                height: line,
                ..Band::default()
            };
            let base = run.line_y - run.line_top;
            // Glyphs that look the same are drawn together.
            for g in run.glyphs.chunk_by(|a, b| {
                (a.font_id, a.font_weight, a.metadata) == (b.font_id, b.font_weight, b.metadata)
            }) {
                let (Some(first), Some(last)) = (g.first(), g.last()) else {
                    continue;
                };
                let span = spans.get(first.metadata);
                let style = span.map_or_default(|s| s.style);
                let to = span.and_then(|s| s.link.as_deref()).filter(|l| travels(l));
                let ink = if to.is_some() { BLUE } else { look.ink };
                let from = x + first.x.min(last.x);
                let wide = (last.x + last.w).max(first.x + first.w) - first.x.min(last.x);
                if style.code && !look.code {
                    band.ops.push(Op::Box {
                        at: (from - 1.0, 1.5),
                        size: (wide + 2.0, line - 3.0),
                        ink: PALE,
                    });
                }
                band.ops.push(Op::Glyphs {
                    at: (from, base),
                    font: (first.font_id, first.font_weight.0),
                    size: look.size,
                    ink,
                    slant: first.cache_key_flags.contains(CacheKeyFlags::FAKE_ITALIC),
                    glyphs: g
                        .iter()
                        .map(|g| {
                            KrillaGlyph::new(
                                GlyphId::new(u32::from(g.glyph_id)),
                                g.w / look.size,
                                g.x_offset,
                                g.y_offset,
                                0.0,
                                g.start..g.end,
                                None,
                            )
                        })
                        .collect(),
                    text: run.text.to_string(),
                });
                let mut stroke = |y: f32| {
                    band.ops.push(Op::Box {
                        at: (from, y),
                        size: (wide, look.size / 16.0),
                        ink,
                    });
                };
                if style.underline || to.is_some() {
                    stroke(base + look.size * 0.13);
                }
                if style.strike {
                    stroke(base - look.size * 0.28);
                }
                if let Some(to) = to {
                    band.ops.push(Op::Link {
                        at: (from, 0.0),
                        size: (wide, line),
                        to: to.to_string(),
                    });
                }
            }
            out.push(band);
        }
        out
    }

    /// How wide `spans` are on one line.
    fn natural(&mut self, spans: &[Span], look: Look) -> f32 {
        let bands = self.text(spans, look, 0.0, 100_000.0);
        let ends = bands.iter().flat_map(|b| &b.ops).map(|op| match op {
            Op::Glyphs {
                at, glyphs, size, ..
            } => at.0 + glyphs.iter().map(|g| g.x_advance * size).sum::<f32>(),
            _ => 0.0,
        });
        ends.fold(0.0, f32::max)
    }

    fn blocks(&mut self, blocks: &[Block], x: f32, width: f32) -> Vec<Band> {
        let mut out: Vec<Band> = Vec::new();
        let mut last_item = false;
        for b in blocks {
            let item = matches!(b, Block::ListItem { .. });
            let bands = match b {
                Block::Paragraph(spans) => self.text(spans, TEXT, x, width),
                Block::Code { text, .. } => self.code(text, x, width),
                Block::Quote(inner) => {
                    let mut bands = self.blocks(inner, x + STEP * 0.7, width - STEP * 0.7);
                    for b in &mut bands {
                        b.ops.push(Op::Box {
                            at: (x, 0.0),
                            size: (2.0, b.height),
                            ink: RULE,
                        });
                        b.gap = false;
                    }
                    bands
                }
                Block::Rule => vec![Band {
                    height: 9.0,
                    ops: vec![Op::Box {
                        at: (x, 4.0),
                        size: (width, 0.8),
                        ink: RULE,
                    }],
                    ..Band::default()
                }],
                Block::Image { path, .. } => self.picture(path, x, width),
                Block::ListItem {
                    bullet,
                    checkbox,
                    children,
                    ..
                } => self.item(bullet, *checkbox, children, x, width),
                Block::Table(rows) => self.table(rows, x, width),
                Block::Drawer { .. } => continue,
            };
            if !out.is_empty() {
                out.push(gap(if item && last_item { 2.0 } else { GAP }));
            }
            out.extend(bands);
            last_item = item;
        }
        out
    }

    fn code(&mut self, code: &str, x: f32, width: f32) -> Vec<Band> {
        let look = Look {
            size: SIZE - 1.5,
            code: true,
            ..TEXT
        };
        let space = || Band {
            height: 5.0,
            ..Band::default()
        };
        let mut bands = vec![space()];
        bands.extend(self.text(&words(code), look, x + 8.0, width - 16.0));
        bands.push(space());
        for b in &mut bands {
            b.ops.insert(
                0,
                Op::Box {
                    at: (x, 0.0),
                    // A hair more, so that no line shows between two.
                    size: (width, b.height + 0.2),
                    ink: PALE,
                },
            );
        }
        bands
    }

    fn picture(&mut self, path: &str, x: f32, width: f32) -> Vec<Band> {
        let Some(p) = self.pictures.get(path) else {
            let look = Look {
                ink: GREY,
                italic: true,
                ..TEXT
            };
            return self.text(&words(&format!("Picture missing: {path}")), look, x, width);
        };
        let (w, h) = p.size;
        let fit = (width / w).min(HEIGHT * 0.85 / h).min(1.0);
        vec![Band {
            height: h * fit,
            ops: vec![Op::Picture {
                at: (x, 0.0),
                size: (w * fit, h * fit),
                image: p.image.clone(),
            }],
            ..Band::default()
        }]
    }

    fn item(
        &mut self,
        bullet: &str,
        checkbox: Option<char>,
        children: &[Block],
        x: f32,
        width: f32,
    ) -> Vec<Band> {
        let numbered = bullet.ends_with(['.', ')']);
        let mark = match checkbox {
            Some(_) if !numbered => String::new(),
            _ if numbered => bullet.to_string(),
            _ => "•".to_string(),
        };
        let mark = words(&mark);
        let mut step = STEP.max(self.natural(&mark, TEXT) + 5.0);
        let mut lead: Vec<Op> = self
            .text(&mark, TEXT, x + 2.0, step)
            .into_iter()
            .next()
            .map_or_else(Vec::new, |b| b.ops);
        if let Some(c) = checkbox {
            let at = if numbered { x + step } else { x + 2.0 };
            lead.push(Op::Tick((at, SIZE * 0.32), matches!(c, 'X' | 'x')));
            if numbered {
                step += STEP;
            }
        }
        let mut bands = self.blocks(children, x + step, width - step);
        if bands.is_empty() {
            bands.push(Band {
                height: SIZE * LINE,
                ..Band::default()
            });
        }
        // A nested list follows its text closely.
        for b in bands.iter_mut().filter(|b| b.gap) {
            b.height = b.height.min(4.0);
        }
        bands[0].ops.extend(lead);
        bands
    }

    fn table(&mut self, rows: &[Vec<Vec<Span>>], x: f32, width: f32) -> Vec<Band> {
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        let look = |row: usize| Look {
            bold: row == 0 && rows.len() > 1,
            size: SIZE - 0.5,
            ..TEXT
        };
        let mut wide = vec![0.0_f32; columns];
        for (r, row) in rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                wide[c] = wide[c].max(self.natural(cell, look(r)) + 2.0 * PAD + 0.5);
            }
        }
        shares(&mut wide, width);
        let whole: f32 = wide.iter().sum();
        let rule = Op::Box {
            at: (x, 0.0),
            size: (whole, 0.6),
            ink: RULE,
        };
        let edge = |rule: bool, ops: &Op| Band {
            height: 3.0,
            ops: if rule { vec![ops.clone()] } else { Vec::new() },
            ..Band::default()
        };
        let mut out = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            out.push(edge(true, &rule));
            // Line N of every cell is one band, so long cells may go on
            // on the next page.
            let mut lines: Vec<Band> = Vec::new();
            let mut left = x;
            for (cell, w) in row.iter().zip(&wide) {
                let bands = self.text(cell, look(r), left + PAD, w - 2.0 * PAD);
                for (n, b) in bands.into_iter().enumerate() {
                    match lines.get_mut(n) {
                        Some(l) => l.ops.extend(b.ops),
                        None => lines.push(b),
                    }
                }
                left += w;
            }
            out.extend(lines);
            out.push(edge(false, &rule));
        }
        out.push(edge(true, &rule));
        // The titles stay with the first row.
        let first = rows.first().map_or(0, |_| 3);
        for b in out.iter_mut().take(first) {
            b.keep = true;
        }
        out
    }

    fn section(&mut self, s: &Section, out: &mut Vec<Band>) {
        let size = TITLES[(s.level - 1).min(TITLES.len() - 1)];
        if !out.is_empty() {
            out.push(gap(size));
        }
        let look = Look {
            size,
            bold: true,
            ..TEXT
        };
        let start = out.len();
        out.extend(self.text(&s.title, look, EDGE, WIDTH));
        if !s.details.is_empty() {
            let look = Look {
                size: SIZE - 1.0,
                ink: GREY,
                ..TEXT
            };
            out.extend(self.text(&words(&s.details), look, EDGE, WIDTH));
        }
        if !s.blocks.is_empty() {
            out.push(gap(4.0));
            for b in &mut out[start..] {
                b.keep = true;
            }
            out.extend(self.blocks(&s.blocks, EDGE, WIDTH));
        }
    }
}

/// Plain text as spans.
fn words(text: &str) -> Vec<Span> {
    vec![Span {
        text: text.to_string(),
        style: blossom_core::render::Style::default(),
        link: None,
        image: false,
    }]
}

/// Makes the columns fit `width`: narrow ones keep their width, the wide
/// ones share what is left.
fn shares(wide: &mut [f32], width: f32) {
    if wide.iter().sum::<f32>() <= width {
        return;
    }
    let mut order: Vec<usize> = (0..wide.len()).collect();
    order.sort_by(|a, b| wide[*a].total_cmp(&wide[*b]));
    let mut left = width;
    let mut columns = 0.0;
    for _ in &order {
        columns += 1.0;
    }
    for i in order {
        wide[i] = wide[i].min(left / columns);
        left -= wide[i];
        columns -= 1.0;
    }
}

/// Which bands go on which page.
fn pages(bands: Vec<Band>) -> Vec<Vec<Band>> {
    let mut out: Vec<Vec<Band>> = vec![Vec::new()];
    let mut used = 0.0;
    let mut rest = bands.into_iter().peekable();
    while let Some(b) = rest.next() {
        // Kept bands move together with the one after them.
        let mut group = vec![b];
        while group.last().is_some_and(|b| b.keep) {
            let Some(next) = rest.next() else { break };
            group.push(next);
        }
        let height: f32 = group.iter().map(|b| b.height).sum();
        if used + height > HEIGHT && used > 0.0 {
            out.push(Vec::new());
            used = 0.0;
        }
        for b in group {
            if b.gap && used == 0.0 {
                continue;
            }
            // A group taller than a page is cut after all.
            if used + b.height > HEIGHT && used > 0.0 {
                out.push(Vec::new());
                used = 0.0;
            }
            used += b.height;
            if let Some(page) = out.last_mut() {
                page.push(b);
            }
        }
    }
    out
}

fn fill((r, g, b): Ink) -> Fill {
    Fill {
        paint: rgb::Color::new(r, g, b).into(),
        ..Fill::default()
    }
}

/// The fonts used, as krilla wants them.
#[derive(Default)]
struct Loaded(HashMap<(fontdb::ID, u16), Option<Font>>);

impl Loaded {
    fn get(&mut self, system: &FontSystem, key: (fontdb::ID, u16)) -> Option<Font> {
        self.0
            .entry(key)
            .or_insert_with(|| {
                let (data, index) = system
                    .db()
                    .with_face_data(key.0, |data, index| (data.to_vec(), index))?;
                let weight = (Tag::new(b"wght"), f32::from(key.1));
                Font::new_variable(data.into(), index, &[weight])
            })
            .clone()
    }
}

/// Draws `op` with its band's top at `top`; a link is given back.
fn draw(
    op: Op,
    top: f32,
    surface: &mut Surface<'_>,
    system: &FontSystem,
    fonts: &mut Loaded,
) -> Option<Annotation> {
    let rect = |at: (f32, f32), size: (f32, f32)| Rect::from_xywh(at.0, top + at.1, size.0, size.1);
    match op {
        Op::Glyphs {
            at,
            font,
            size,
            ink,
            slant,
            glyphs,
            text,
        } => {
            let font = fonts.get(system, font)?;
            surface.set_fill(Some(fill(ink)));
            let lean = if slant { -0.25 } else { 0.0 };
            surface.push_transform(&Transform::from_row(1.0, 0.0, lean, 1.0, at.0, top + at.1));
            surface.draw_glyphs(Point::from_xy(0.0, 0.0), &glyphs, font, &text, size, false);
            surface.pop();
        }
        Op::Box { at, size, ink } => {
            let mut path = PathBuilder::new();
            path.push_rect(rect(at, size)?);
            surface.set_fill(Some(fill(ink)));
            surface.draw_path(&path.finish()?);
        }
        Op::Picture { at, size, image } => {
            surface.push_transform(&Transform::from_translate(at.0, top + at.1));
            if let Some(size) = Size::from_wh(size.0, size.1) {
                surface.draw_image(image, size);
            }
            surface.pop();
        }
        Op::Tick(at, on) => {
            let mut path = PathBuilder::new();
            path.push_rect(rect(at, (8.0, 8.0))?);
            if on {
                path.move_to(at.0 + 1.7, top + at.1 + 4.2);
                path.line_to(at.0 + 3.4, top + at.1 + 6.0);
                path.line_to(at.0 + 6.4, top + at.1 + 2.0);
            }
            surface.set_fill(None);
            surface.set_stroke(Some(Stroke {
                paint: rgb::Color::new(GREY.0, GREY.1, GREY.2).into(),
                width: 0.9,
                ..Stroke::default()
            }));
            surface.draw_path(&path.finish()?);
            surface.set_stroke(None);
        }
        Op::Link { at, size, to } => {
            let target = Target::Action(LinkAction::new(to).into());
            let link = LinkAnnotation::new(rect(at, size)?, target);
            return Some(Annotation::new_link(link, None));
        }
    }
    None
}

/// `sections` as a PDF file's bytes. A picture not in `pictures` is
/// named in its place.
///
/// # Errors
///
/// Why it couldn't be written.
pub fn write(
    title: &str,
    sections: &[Section],
    fonts: &Fonts,
    pictures: &HashMap<String, Picture>,
) -> Result<Vec<u8>, String> {
    let mut layout = Layout {
        system: FontSystem::new(),
        fonts,
        pictures,
    };
    if layout.system.db().is_empty() {
        return Err("no fonts are installed".into());
    }
    let mut bands = Vec::new();
    for s in sections {
        layout.section(s, &mut bands);
    }
    let system = layout.system;
    let mut loaded = Loaded::default();
    let mut document = krilla::Document::new();
    document.set_metadata(
        Metadata::new()
            .title(title.to_string())
            .creator("Blossom".into()),
    );
    for bands in pages(bands) {
        let settings = PageSettings::from_wh(PAGE.0, PAGE.1).ok_or("no page")?;
        let mut page = document.start_page_with(settings);
        let mut links = Vec::new();
        let mut surface = page.surface();
        let mut top = EDGE;
        for band in bands {
            for op in band.ops {
                links.extend(draw(op, top, &mut surface, &system, &mut loaded));
            }
            top += band.height;
        }
        surface.finish();
        for link in links {
            page.add_annotation(link);
        }
        page.finish();
    }
    document.finish().map_err(|e| format!("{e:?}"))
}

/// The most pixels along a picture's longer side: about 300 per inch.
const PIXELS: u32 = 2000;

/// Reads the picture at `path` for the page.
///
/// # Errors
///
/// Why it can't be read.
pub fn picture(path: &PathBuf) -> Result<Picture, String> {
    let svg = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg") || e.eq_ignore_ascii_case("svgz"));
    if svg { drawing(path) } else { photo(path) }
}

#[allow(clippy::cast_precision_loss)] // pictures are far smaller
fn photo(path: &PathBuf) -> Result<Picture, String> {
    use image::{ImageDecoder as _, ImageFormat};
    let reader = image::ImageReader::open(path)
        .and_then(image::ImageReader::with_guessed_format)
        .map_err(|e| e.to_string())?;
    let jpeg = reader.format() == Some(ImageFormat::Jpeg);
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let turned = decoder.orientation().map_err(|e| e.to_string())?;
    let mut shown = image::DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    shown.apply_orientation(turned);
    let (w, h) = (shown.width(), shown.height());
    if w == 0 || h == 0 {
        return Err("it is empty".into());
    }
    if w.max(h) > PIXELS {
        shown = shown.resize(PIXELS, PIXELS, image::imageops::FilterType::Triangle);
    }
    let image = if jpeg {
        let mut bytes = Vec::new();
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 88);
        shown
            .to_rgb8()
            .write_with_encoder(encoder)
            .map_err(|e| e.to_string())?;
        Image::from_jpeg(bytes.into(), true)?
    } else {
        let (w, h) = (shown.width(), shown.height());
        Image::from_rgba8(shown.into_rgba8().into_raw(), w, h)
    };
    Ok(Picture {
        image,
        // 96 pixels an inch, as on the screen.
        size: (w as f32 * 0.75, h as f32 * 0.75),
    })
}

/// A diagram, drawn by iced as in the note. Not on one of iced's own
/// threads: this waits for a renderer.
#[allow(clippy::cast_precision_loss)] // pictures are far smaller
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // at most PIXELS
fn drawing(path: &PathBuf) -> Result<Picture, String> {
    use iced::advanced::renderer::Headless as _;
    use iced::advanced::svg::{Handle, Renderer as _, Svg};
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut renderer = iced::futures::executor::block_on(iced::Renderer::new(
        iced::Font::DEFAULT,
        iced::Pixels(16.0),
        Some("tiny-skia"),
    ))
    .ok_or("diagrams can't be drawn here")?;
    let handle = Handle::from_memory(bytes);
    let own = renderer.measure_svg(&handle);
    if own.width == 0 || own.height == 0 {
        return Err("it can't be read".into());
    }
    let (w, h) = (own.width as f32, own.height as f32);
    let scale = (PIXELS as f32 / w.max(h)).min(4.0);
    let (wide, high) = ((w * scale).ceil(), (h * scale).ceil());
    let bounds = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(wide, high));
    renderer.draw_svg(Svg::new(handle), bounds, bounds);
    let size = iced::Size::new(wide as u32, high as u32);
    let pixels = renderer.screenshot(size, 1.0, iced::Color::WHITE);
    Ok(Picture {
        image: Image::from_rgba8(pixels, size.width, size.height),
        size: (w * 0.75, h * 0.75),
    })
}

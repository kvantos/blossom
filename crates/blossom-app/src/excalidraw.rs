//! Excalidraw scenes: the source file of a diagram.
//!
//! A diagram is a pair of files side by side: `flow.excalidraw`, the
//! source (Excalidraw's own JSON, so excalidraw.com, Obsidian's Excalidraw
//! plugin or the VS Code extension can open it), and `flow.svg`, generated
//! from it by [`to_svg`], which notes link to so any viewer shows it.
//!
//! Every element keeps its JSON as read; only the fields Blossom
//! understands are parsed, and an element Blossom didn't change is written
//! back exactly as it came, so other tools' data survives. Element types
//! Blossom can't draw (images, frames, embeds) are kept, and shown as a
//! labelled outline. Blossom draws clean shapes rather than Excalidraw's
//! hand-drawn look, and writes new elements with `roughness: 0` so
//! Excalidraw draws them the same way.
//!
//! Arrows bind to shapes as in Excalidraw: the arrow's `startBinding` /
//! `endBinding` name the shape, and the shape lists the arrow in
//! `boundElements`. Blossom aims a bound end at the shape's centre and stops
//! it `gap` outside the outline (`focus` 0), whenever either side moves.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Map, Value, json};

use crate::diagram::Shape;

/// Space around the drawing in a generated SVG.
const MARGIN: f32 = 16.0;

/// The colours offered for new elements: Excalidraw's default stroke
/// colours.
pub const COLORS: [&str; 5] = ["#1e1e1e", "#e03131", "#1971c2", "#2f9e44", "#f08c00"];

/// A point.
pub type Point = [f32; 2];

/// Space between a bound arrow's end and the shape, for new bindings.
const GAP: f32 = 5.0;

/// One end of an arrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// The first point.
    Start,
    /// The last point.
    End,
}

impl End {
    const BOTH: [End; 2] = [End::Start, End::End];

    fn key(self) -> &'static str {
        match self {
            End::Start => "startBinding",
            End::End => "endBinding",
        }
    }
}

/// What an element is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `rectangle`
    Rectangle,
    /// `ellipse`
    Ellipse,
    /// `diamond`
    Diamond,
    /// `line`
    Line,
    /// `arrow`
    Arrow,
    /// `freedraw`
    Freedraw,
    /// `text`
    Text,
    /// Anything else, by its type name: kept, drawn as an outline.
    Other(String),
}

impl Kind {
    fn parse(s: &str) -> Kind {
        match s {
            "rectangle" => Kind::Rectangle,
            "ellipse" => Kind::Ellipse,
            "diamond" => Kind::Diamond,
            "line" => Kind::Line,
            "arrow" => Kind::Arrow,
            "freedraw" => Kind::Freedraw,
            "text" => Kind::Text,
            other => Kind::Other(other.to_string()),
        }
    }

    /// The type name as written.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Kind::Rectangle => "rectangle",
            Kind::Ellipse => "ellipse",
            Kind::Diamond => "diamond",
            Kind::Line => "line",
            Kind::Arrow => "arrow",
            Kind::Freedraw => "freedraw",
            Kind::Text => "text",
            Kind::Other(s) => s,
        }
    }

    /// Whether its geometry is a list of points.
    #[must_use]
    pub fn is_linear(&self) -> bool {
        matches!(self, Kind::Line | Kind::Arrow | Kind::Freedraw)
    }
}

/// One element.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    /// The JSON as read (or as created).
    pub raw: Map<String, Value>,
    /// Blossom changed it: its fields are written back and its version bumped.
    pub changed: bool,
    /// `id`
    pub id: String,
    /// `type`
    pub kind: Kind,
    /// `x`
    pub x: f32,
    /// `y`
    pub y: f32,
    /// `width`
    pub width: f32,
    /// `height`
    pub height: f32,
    /// `angle`, radians, around the centre.
    pub angle: f32,
    /// `strokeColor`
    pub stroke: String,
    /// `backgroundColor` (`transparent` for none).
    pub background: String,
    /// `fillStyle`: `solid`, `hachure`, `cross-hatch`, `zigzag`.
    pub fill_style: String,
    /// `strokeWidth`
    pub stroke_width: f32,
    /// `strokeStyle`: `solid`, `dashed`, `dotted`.
    pub stroke_style: String,
    /// `opacity`, 0 to 100.
    pub opacity: f32,
    /// `roundness.type`, if rounded.
    pub roundness: Option<u64>,
    /// `points`, relative to `(x, y)`, for lines, arrows and freehand.
    pub points: Vec<Point>,
    /// `startArrowhead`
    pub start_arrow: Option<String>,
    /// `endArrowhead`
    pub end_arrow: Option<String>,
    /// `text`
    pub text: String,
    /// `fontSize`
    pub font_size: f32,
    /// `fontFamily`: 3 is monospace; the rest are drawn sans-serif.
    pub font_family: u64,
    /// `textAlign`: `left`, `center`, `right`.
    pub text_align: String,
    /// `lineHeight`
    pub line_height: f32,
    /// `containerId`: the shape a text is the label of.
    pub container: Option<String>,
    /// `isDeleted`: kept in the file, not shown.
    pub deleted: bool,
}

fn f(m: &Map<String, Value>, k: &str, default: f32) -> f32 {
    // Scene coordinates fit f32 comfortably.
    #[allow(clippy::cast_possible_truncation)]
    m.get(k)
        .and_then(Value::as_f64)
        .map_or(default, |v| v as f32)
}

fn s(m: &Map<String, Value>, k: &str, default: &str) -> String {
    m.get(k)
        .and_then(Value::as_str)
        .unwrap_or(default)
        .to_string()
}

/// A number as Excalidraw writes it: integral values without `.0`.
fn num(v: f32) -> Value {
    let rounded = (f64::from(v) * 10_000.0).round() / 10_000.0;
    if rounded.fract() == 0.0 && rounded.abs() < 9.0e15 {
        // Checked integral and in range just above.
        #[allow(clippy::cast_possible_truncation)]
        Value::from(rounded as i64)
    } else {
        Value::from(rounded)
    }
}

/// A fresh random-looking id and seed. Not cryptographic: Excalidraw only
/// needs ids unique within a scene and seeds to vary.
fn fresh() -> (String, u64) {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in nanos
        .to_le_bytes()
        .into_iter()
        .chain(COUNTER.fetch_add(1, Ordering::Relaxed).to_le_bytes())
        .chain(std::process::id().to_le_bytes())
    {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    let alphabet = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let mut x = h;
    let id: String = (0..21)
        .map(|i| {
            x = x
                .rotate_left(7)
                .wrapping_mul(0x9e37_79b9_7f4a_7c15)
                .wrapping_add(i);
            char::from(alphabet[usize::try_from(x % 62).unwrap_or(0)])
        })
        .collect();
    (id, h % 2_147_483_647)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

impl Element {
    /// Reads one element; `None` when it isn't an object with a type.
    #[must_use]
    pub fn from_json(v: &Value) -> Option<Element> {
        let m = v.as_object()?;
        let kind = Kind::parse(m.get("type")?.as_str()?);
        let points = m
            .get("points")
            .and_then(Value::as_array)
            .map_or_else(Vec::new, |ps| {
                ps.iter()
                    .filter_map(|p| {
                        let a = p.as_array()?;
                        // Scene coordinates fit f32.
                        #[allow(clippy::cast_possible_truncation)]
                        Some([a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32])
                    })
                    .collect()
            });
        Some(Element {
            id: s(m, "id", ""),
            x: f(m, "x", 0.0),
            y: f(m, "y", 0.0),
            width: f(m, "width", 0.0),
            height: f(m, "height", 0.0),
            angle: f(m, "angle", 0.0),
            stroke: s(m, "strokeColor", "#1e1e1e"),
            background: s(m, "backgroundColor", "transparent"),
            fill_style: s(m, "fillStyle", "solid"),
            stroke_width: f(m, "strokeWidth", 2.0),
            stroke_style: s(m, "strokeStyle", "solid"),
            opacity: f(m, "opacity", 100.0),
            roundness: m
                .get("roundness")
                .and_then(|r| r.get("type"))
                .and_then(Value::as_u64),
            points,
            start_arrow: m
                .get("startArrowhead")
                .and_then(Value::as_str)
                .map(String::from),
            end_arrow: m
                .get("endArrowhead")
                .and_then(Value::as_str)
                .map(String::from),
            text: s(m, "text", ""),
            font_size: f(m, "fontSize", 20.0),
            font_family: m.get("fontFamily").and_then(Value::as_u64).unwrap_or(1),
            text_align: s(m, "textAlign", "left"),
            line_height: f(m, "lineHeight", 1.25),
            container: m
                .get("containerId")
                .and_then(Value::as_str)
                .map(String::from),
            deleted: m.get("isDeleted").and_then(Value::as_bool).unwrap_or(false),
            kind,
            raw: m.clone(),
            changed: false,
        })
    }

    /// A new element with Excalidraw's defaults (clean, `roughness: 0`).
    #[must_use]
    pub fn new(kind: Kind, x: f32, y: f32, stroke: &str) -> Element {
        let (id, seed) = fresh();
        let (_, nonce) = fresh();
        let mut raw = json!({
            "id": id,
            "type": kind.name(),
            "x": num(x),
            "y": num(y),
            "width": 0,
            "height": 0,
            "angle": 0,
            "strokeColor": stroke,
            "backgroundColor": "transparent",
            "fillStyle": "solid",
            "strokeWidth": 2,
            "strokeStyle": "solid",
            "roughness": 0,
            "opacity": 100,
            "groupIds": [],
            "frameId": null,
            "roundness": null,
            "seed": seed,
            "version": 1,
            "versionNonce": nonce,
            "isDeleted": false,
            "boundElements": null,
            "updated": now_ms(),
            "link": null,
            "locked": false,
        });
        if let Some(m) = raw.as_object_mut() {
            match kind {
                Kind::Rectangle => {
                    m.insert("roundness".into(), json!({"type": 3}));
                }
                Kind::Line | Kind::Arrow => {
                    m.insert("points".into(), json!([]));
                    m.insert("lastCommittedPoint".into(), Value::Null);
                    m.insert("startBinding".into(), Value::Null);
                    m.insert("endBinding".into(), Value::Null);
                    m.insert("startArrowhead".into(), Value::Null);
                    let end = if kind == Kind::Arrow {
                        json!("arrow")
                    } else {
                        Value::Null
                    };
                    m.insert("endArrowhead".into(), end);
                }
                Kind::Freedraw => {
                    m.insert("points".into(), json!([]));
                    m.insert("pressures".into(), json!([]));
                    m.insert("simulatePressure".into(), json!(true));
                    m.insert("lastCommittedPoint".into(), Value::Null);
                }
                Kind::Text => {
                    m.insert("text".into(), json!(""));
                    m.insert("fontSize".into(), json!(20));
                    m.insert("fontFamily".into(), json!(2));
                    m.insert("textAlign".into(), json!("left"));
                    m.insert("verticalAlign".into(), json!("top"));
                    m.insert("containerId".into(), Value::Null);
                    m.insert("originalText".into(), json!(""));
                    m.insert("autoResize".into(), json!(true));
                    m.insert("lineHeight".into(), json!(1.25));
                }
                _ => {}
            }
        }
        let mut e = Element::from_json(&raw).unwrap_or_else(|| unreachable_element(&kind));
        e.kind = kind;
        e.changed = true;
        e
    }

    /// The element as JSON: as read when unchanged, else with Blossom's
    /// fields written back and its version bumped.
    #[must_use]
    pub fn to_json(&self) -> Value {
        if !self.changed {
            return Value::Object(self.raw.clone());
        }
        let mut m = self.raw.clone();
        let mut put = |k: &str, v: Value| {
            m.insert(k.to_string(), v);
        };
        put("x", num(self.x));
        put("y", num(self.y));
        put("width", num(self.width));
        put("height", num(self.height));
        put("strokeColor", json!(self.stroke));
        put("strokeWidth", num(self.stroke_width));
        if self.kind.is_linear() {
            put(
                "points",
                Value::Array(
                    self.points
                        .iter()
                        .map(|[x, y]| json!([num(*x), num(*y)]))
                        .collect(),
                ),
            );
        }
        if self.kind == Kind::Freedraw {
            put("pressures", json!([]));
            put("simulatePressure", json!(true));
        }
        if self.kind == Kind::Text {
            put("fontSize", num(self.font_size));
            put("text", json!(self.text));
            put("originalText", json!(self.text));
        }
        put("isDeleted", json!(self.deleted));
        let version = m.get("version").and_then(Value::as_u64).unwrap_or(0) + 1;
        m.insert("version".into(), json!(version));
        m.insert("versionNonce".into(), json!(fresh().1));
        m.insert("updated".into(), json!(now_ms()));
        Value::Object(m)
    }

    /// The box of its own coordinates, ignoring rotation. A negative width
    /// or height (written by some tools) extends left or up.
    #[must_use]
    pub fn local_bounds(&self) -> (f32, f32, f32, f32) {
        if self.kind.is_linear() && !self.points.is_empty() {
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for [px, py] in &self.points {
                x0 = x0.min(*px);
                y0 = y0.min(*py);
                x1 = x1.max(*px);
                y1 = y1.max(*py);
            }
            return (self.x + x0, self.y + y0, self.x + x1, self.y + y1);
        }
        let (x1, y1) = (self.x + self.width, self.y + self.height);
        (
            self.x.min(x1),
            self.y.min(y1),
            self.x.max(x1),
            self.y.max(y1),
        )
    }

    /// The rotation centre.
    #[must_use]
    pub fn center(&self) -> Point {
        let (x0, y0, x1, y1) = self.local_bounds();
        [f32::midpoint(x0, x1), f32::midpoint(y0, y1)]
    }

    /// The box around it, rotation included.
    #[must_use]
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        let (x0, y0, x1, y1) = self.local_bounds();
        if self.angle == 0.0 {
            return (x0, y0, x1, y1);
        }
        let c = self.center();
        let corners = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|p| rotate(p, c, self.angle));
        corners.iter().fold(
            (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
            |(a, b, cc, d), [x, y]| (a.min(*x), b.min(*y), cc.max(*x), d.max(*y)),
        )
    }

    /// Whether scene point `p` is on it, within `tolerance`.
    #[must_use]
    pub fn hit(&self, p: Point, tolerance: f32) -> bool {
        let p = rotate(p, self.center(), -self.angle);
        let tol = tolerance + self.stroke_width / 2.0;
        match self.kind {
            Kind::Line | Kind::Arrow | Kind::Freedraw => {
                let pts: Vec<Point> = self
                    .points
                    .iter()
                    .map(|[x, y]| [self.x + x, self.y + y])
                    .collect();
                match pts.as_slice() {
                    [] => false,
                    [one] => dist(p, *one, *one) <= tol,
                    _ => pts.windows(2).any(|w| dist(p, w[0], w[1]) <= tol),
                }
            }
            _ => {
                let (x0, y0, x1, y1) = self.local_bounds();
                p[0] >= x0 - tol && p[0] <= x1 + tol && p[1] >= y0 - tol && p[1] <= y1 + tol
            }
        }
    }

    /// Moves it by `(dx, dy)`.
    pub fn shift(&mut self, dx: f32, dy: f32) {
        self.x += dx;
        self.y += dy;
        self.changed = true;
    }

    /// Absolute points of a linear element.
    #[must_use]
    pub fn absolute_points(&self) -> Vec<Point> {
        self.points
            .iter()
            .map(|[x, y]| [self.x + x, self.y + y])
            .collect()
    }

    /// Sets the points of a linear element from absolute ones, keeping
    /// Excalidraw's convention: the first point is `(0, 0)` at `(x, y)`.
    pub fn set_points(&mut self, absolute: &[Point]) {
        let Some(first) = absolute.first().copied() else {
            return;
        };
        self.x = first[0];
        self.y = first[1];
        self.points = absolute
            .iter()
            .map(|[x, y]| [x - first[0], y - first[1]])
            .collect();
        let (x0, y0, x1, y1) = self.local_bounds();
        self.width = x1 - x0;
        self.height = y1 - y0;
        self.changed = true;
    }

    /// Text lines.
    #[must_use]
    pub fn lines(&self) -> Vec<&str> {
        self.text.split('\n').collect()
    }

    /// Sets a text element's text and estimated size.
    pub fn set_text(&mut self, text: &str) {
        self.text = text.to_string();
        // A Markdown block is as large as it is drawn (S15 R7).
        if let Some(lines) = crate::md::parse(text) {
            self.width = lines
                .iter()
                .map(|l| crate::md::line_width(l, self.font_size))
                .fold(0.0, f32::max);
            self.height = lines
                .iter()
                .map(|l| crate::md::line_size(l, self.font_size) * self.line_height)
                .sum();
            self.changed = true;
            return;
        }
        let widest = self
            .lines()
            .iter()
            .map(|l| text_width(l, self.font_size))
            .fold(0.0, f32::max);
        // A handful of lines; precision is irrelevant.
        #[allow(clippy::cast_precision_loss)]
        let n = self.lines().len() as f32;
        self.width = widest;
        self.height = n * self.font_size * self.line_height;
        self.changed = true;
    }

    /// The id of the element this arrow's `end` is bound to, and the gap.
    #[must_use]
    pub fn binding(&self, end: End) -> Option<(String, f32)> {
        let b = self.raw.get(end.key())?.as_object()?;
        let id = b.get("elementId")?.as_str()?.to_string();
        Some((id, f(b, "gap", GAP)))
    }

    /// Binds `end` to element `id` (aimed at its centre), or unbinds it.
    /// Fields of an existing binding to the same element are kept.
    fn set_binding(&mut self, end: End, to: Option<(&str, f32)>) {
        let v = match to {
            None => Value::Null,
            Some((id, gap)) => {
                let mut b = self
                    .raw
                    .get(end.key())
                    .and_then(Value::as_object)
                    .filter(|b| b.get("elementId").and_then(Value::as_str) == Some(id))
                    .cloned()
                    .unwrap_or_default();
                b.insert("elementId".into(), json!(id));
                b.insert("focus".into(), json!(0));
                b.insert("gap".into(), num(gap));
                Value::Object(b)
            }
        };
        if self.raw.get(end.key()).unwrap_or(&Value::Null) != &v {
            self.raw.insert(end.key().into(), v);
            self.changed = true;
        }
    }

    /// The point at `end` of a linear element.
    fn end_point(&self, end: End) -> Option<Point> {
        let p = match end {
            End::Start => self.points.first(),
            End::End => self.points.last(),
        }?;
        Some([self.x + p[0], self.y + p[1]])
    }

    /// Whether `boundElements` lists `id`.
    #[must_use]
    pub fn is_bound(&self, id: &str) -> bool {
        self.raw
            .get("boundElements")
            .and_then(Value::as_array)
            .is_some_and(|a| {
                a.iter()
                    .any(|b| b.get("id").and_then(Value::as_str) == Some(id))
            })
    }

    /// Lists `id` (an arrow) in `boundElements`.
    fn add_bound(&mut self, id: &str) {
        self.add_bound_as(id, "arrow");
    }

    /// Lists `id` in `boundElements` as `kind` (`arrow` or `text`).
    fn add_bound_as(&mut self, id: &str, kind: &str) {
        if self.is_bound(id) {
            return;
        }
        let list = self.raw.entry("boundElements").or_insert_with(|| json!([]));
        if !list.is_array() {
            *list = json!([]);
        }
        if let Some(a) = list.as_array_mut() {
            a.push(json!({"id": id, "type": kind}));
            self.changed = true;
        }
    }

    /// Makes this text the label of shape `container`: centred in it, as
    /// Excalidraw draws labels.
    fn make_label(&mut self, container: &str) {
        self.container = Some(container.to_string());
        self.text_align = "center".into();
        self.raw.insert("containerId".into(), json!(container));
        self.raw.insert("textAlign".into(), json!("center"));
        self.raw.insert("verticalAlign".into(), json!("middle"));
        self.changed = true;
    }

    /// Drops `id` from `boundElements`.
    fn remove_bound(&mut self, id: &str) {
        if !self.is_bound(id) {
            return;
        }
        if let Some(a) = self
            .raw
            .get_mut("boundElements")
            .and_then(Value::as_array_mut)
        {
            a.retain(|b| b.get("id").and_then(Value::as_str) != Some(id));
            self.changed = true;
        }
    }

    /// Whether an arrow can bind to it: a shape, standalone text or an
    /// element Blossom doesn't draw (image, frame, embed).
    #[must_use]
    pub fn bindable(&self) -> bool {
        !self.deleted
            && !self.kind.is_linear()
            && (self.kind != Kind::Text || self.container.is_none())
    }

    /// An elbow arrow, routed at right angles by Excalidraw.
    fn elbowed(&self) -> bool {
        self.raw
            .get("elbowed")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// Where the line from `from` to its centre crosses its outline, moved
    /// `gap` outward.
    #[must_use]
    pub fn outline_point(&self, from: Point, gap: f32) -> Point {
        let c = self.center();
        let p = rotate(from, c, -self.angle);
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        let len = dx.hypot(dy);
        if len < 1e-3 {
            return from;
        }
        let (ux, uy) = (dx / len, dy / len);
        let (x0, y0, x1, y1) = self.local_bounds();
        let (hw, hh) = (((x1 - x0) / 2.0).max(0.5), ((y1 - y0) / 2.0).max(0.5));
        let t = match self.kind {
            Kind::Ellipse => 1.0 / ((ux / hw).powi(2) + (uy / hh).powi(2)).sqrt(),
            Kind::Diamond => 1.0 / (ux.abs() / hw + uy.abs() / hh),
            _ => (hw / ux.abs()).min(hh / uy.abs()),
        };
        rotate(
            [c[0] + ux * (t + gap), c[1] + uy * (t + gap)],
            c,
            self.angle,
        )
    }
}

/// Never reached: [`Element::new`] always builds a valid object.
fn unreachable_element(kind: &Kind) -> Element {
    Element {
        raw: Map::new(),
        changed: true,
        id: String::new(),
        kind: kind.clone(),
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
        angle: 0.0,
        stroke: COLORS[0].into(),
        background: "transparent".into(),
        fill_style: "solid".into(),
        stroke_width: 2.0,
        stroke_style: "solid".into(),
        opacity: 100.0,
        roundness: None,
        points: Vec::new(),
        start_arrow: None,
        end_arrow: None,
        text: String::new(),
        font_size: 20.0,
        font_family: 2,
        text_align: "left".into(),
        line_height: 1.25,
        container: None,
        deleted: false,
    }
}

/// Text width estimate: there is no font measuring outside the renderer.
#[must_use]
pub fn text_width(text: &str, size: f32) -> f32 {
    // Character counts are small; precision loss doesn't matter.
    #[allow(clippy::cast_precision_loss)]
    let n = text.chars().count() as f32;
    n * size * 0.55
}

/// `p` rotated by `angle` radians around `c`.
#[must_use]
pub fn rotate(p: Point, c: Point, angle: f32) -> Point {
    if angle == 0.0 {
        return p;
    }
    let (s, co) = angle.sin_cos();
    let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
    [c[0] + dx * co - dy * s, c[1] + dx * s + dy * co]
}

fn dist(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    };
    (p[0] - (a[0] + t * dx)).hypot(p[1] - (a[1] + t * dy))
}

/// The two strokes of an arrow head at `tip`, coming from `from`.
#[must_use]
pub fn arrow_head(from: Point, tip: Point, width: f32) -> [Point; 2] {
    let angle = (tip[1] - from[1]).atan2(tip[0] - from[0]);
    let len = 12.0 + 2.0 * width;
    let at = |a: f32| [tip[0] - len * a.cos(), tip[1] - len * a.sin()];
    [at(angle - 0.45), at(angle + 0.45)]
}

/// Corner radius of a rounded rectangle, as Excalidraw computes it.
#[must_use]
pub fn corner_radius(e: &Element) -> f32 {
    let side = e.width.abs().min(e.height.abs());
    match e.roundness {
        Some(3) => (side * 0.25).min(32.0),
        Some(_) => side * 0.25,
        None => 0.0,
    }
}

/// The dash pattern of a stroke style.
#[must_use]
pub fn dashes(e: &Element) -> Option<[f32; 2]> {
    match e.stroke_style.as_str() {
        "dashed" => Some([8.0, 8.0 + e.stroke_width]),
        "dotted" => Some([1.5, 6.0 + e.stroke_width]),
        _ => None,
    }
}

/// How opaque the fill is: hatched fills are drawn as a light solid fill.
#[must_use]
pub fn fill_alpha(e: &Element) -> f32 {
    if e.fill_style == "solid" { 1.0 } else { 0.35 }
}

/// A whole `.excalidraw` file.
#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    /// The file's JSON, `elements` aside.
    pub raw: Map<String, Value>,
    /// The elements, bottom first.
    pub elements: Vec<Element>,
    /// Entries of `elements` that aren't elements Blossom can read (no
    /// `type`): kept and written back after the others, never shown.
    pub unread: Vec<Value>,
}

impl Default for Scene {
    fn default() -> Self {
        Scene::new()
    }
}

impl Scene {
    /// An empty scene.
    #[must_use]
    pub fn new() -> Scene {
        let raw = json!({
            "type": "excalidraw",
            "version": 2,
            "source": "blossom",
            "elements": [],
            "appState": {"gridSize": 20, "viewBackgroundColor": "#ffffff"},
            "files": {},
        });
        Scene {
            raw: raw.as_object().cloned().unwrap_or_default(),
            elements: Vec::new(),
            unread: Vec::new(),
        }
    }

    /// Parses a `.excalidraw` file.
    ///
    /// # Errors
    ///
    /// A message when it isn't JSON or not an Excalidraw scene.
    pub fn parse(text: &str) -> Result<Scene, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let mut raw = v.as_object().cloned().ok_or("not an Excalidraw file")?;
        if raw.get("type").and_then(Value::as_str) != Some("excalidraw") {
            return Err("not an Excalidraw file".into());
        }
        let (mut elements, mut unread) = (Vec::new(), Vec::new());
        for v in raw
            .get("elements")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            match Element::from_json(v) {
                Some(e) => elements.push(e),
                None => unread.push(v.clone()),
            }
        }
        raw.insert("elements".into(), json!([]));
        Ok(Scene {
            raw,
            elements,
            unread,
        })
    }

    /// The file text, indented as Excalidraw writes it.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut raw = self.raw.clone();
        raw.insert(
            "elements".into(),
            Value::Array(
                self.elements
                    .iter()
                    .map(Element::to_json)
                    .chain(self.unread.iter().cloned())
                    .collect(),
            ),
        );
        let mut out = serde_json::to_string_pretty(&Value::Object(raw)).unwrap_or_default();
        out.push('\n');
        out
    }

    /// The elements to draw, bottom first.
    pub fn visible(&self) -> impl Iterator<Item = (usize, &Element)> {
        self.elements.iter().enumerate().filter(|(_, e)| !e.deleted)
    }

    /// The background colour.
    #[must_use]
    pub fn background(&self) -> String {
        self.raw
            .get("appState")
            .and_then(|a| a.get("viewBackgroundColor"))
            .and_then(Value::as_str)
            .filter(|c| c.starts_with('#'))
            .unwrap_or("#ffffff")
            .to_string()
    }

    /// The box around every visible element (leaving out any whose size
    /// isn't a finite number, from a damaged file).
    #[must_use]
    pub fn bounds(&self) -> Option<(f32, f32, f32, f32)> {
        self.visible()
            .map(|(_, e)| e.bounds())
            .filter(|b| [b.0, b.1, b.2, b.3].iter().all(|v| v.is_finite()))
            .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
    }

    fn index_of(&self, id: &str) -> Option<usize> {
        if id.is_empty() {
            return None;
        }
        self.elements.iter().position(|e| e.id == id)
    }

    /// Text element `i` gets `text`; a label is centred in its shape again.
    /// Empty text removes the element (S15 R5, R6).
    pub fn set_text(&mut self, i: usize, text: &str) {
        if text.trim().is_empty() {
            self.remove(&[i]);
            return;
        }
        let Some(e) = self.elements.get_mut(i) else {
            return;
        };
        e.set_text(text);
        let container = e.container.clone();
        if let Some(c) = container {
            self.centre_label(i, &c);
        }
    }

    /// A new label `text` for shape `shape` (S15 R6), in `stroke`.
    pub fn add_label(&mut self, shape: usize, text: &str, stroke: &str) {
        let Some(id) = self.elements.get(shape).map(|s| s.id.clone()) else {
            return;
        };
        if text.trim().is_empty() || id.is_empty() {
            return;
        }
        let mut e = Element::new(Kind::Text, 0.0, 0.0, stroke);
        e.set_text(text);
        e.make_label(&id);
        let label = e.id.clone();
        self.elements[shape].add_bound_as(&label, "text");
        self.elements.push(e);
        let i = self.elements.len() - 1;
        self.centre_label(i, &id);
    }

    /// Puts label `i` in the middle of shape `container`.
    fn centre_label(&mut self, i: usize, container: &str) {
        let Some((x0, y0, x1, y1)) = self.index_of(container).map(|k| self.elements[k].bounds())
        else {
            return;
        };
        if let Some(e) = self.elements.get_mut(i) {
            e.x = f32::midpoint(x0, x1) - e.width / 2.0;
            e.y = f32::midpoint(y0, y1) - e.height / 2.0;
            e.changed = true;
        }
    }

    /// Indexes of element `i` and the text labelling it (`containerId`).
    #[must_use]
    pub fn with_labels(&self, i: usize) -> Vec<usize> {
        let Some(id) = self.elements.get(i).map(|e| e.id.as_str()) else {
            return Vec::new();
        };
        std::iter::once(i)
            .chain(
                self.elements
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| !id.is_empty() && e.container.as_deref() == Some(id))
                    .map(|(j, _)| j),
            )
            .collect()
    }

    /// Indexes of what moving element `i` changes: it, its labels, and the
    /// arrows bound to it with their labels.
    #[must_use]
    pub fn affected(&self, i: usize) -> Vec<usize> {
        let mut out = self.with_labels(i);
        let Some(id) = self.elements.get(i).map(|e| e.id.clone()) else {
            return out;
        };
        for (j, e) in self.elements.iter().enumerate() {
            let bound = End::BOTH
                .iter()
                .any(|end| e.binding(*end).is_some_and(|(b, _)| b == id));
            if j != i && bound {
                out.extend(self.with_labels(j));
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The bindable element `end` of arrow `j` is bound to, and the gap.
    fn bound_to(&self, j: usize, end: End) -> Option<(usize, f32)> {
        let (id, gap) = self.elements.get(j)?.binding(end)?;
        let k = self.index_of(&id)?;
        (k != j && self.elements[k].bindable()).then_some((k, gap))
    }

    /// Re-aims the bound ends of arrow `j` at their shapes' centres, moving
    /// its labels along with its middle.
    fn route(&mut self, j: usize) {
        let a = &self.elements[j];
        if a.kind != Kind::Arrow || a.points.len() < 2 || a.elbowed() {
            return;
        }
        let mut pts = a.absolute_points();
        let n = pts.len();
        let (start, end) = (self.bound_to(j, End::Start), self.bound_to(j, End::End));
        let center =
            |b: Option<(usize, f32)>, or: Point| b.map_or(or, |(k, _)| self.elements[k].center());
        // A straight arrow bound at both ends runs centre to centre.
        let (start_from, end_from) = if n == 2 {
            (center(end, pts[1]), center(start, pts[0]))
        } else {
            (pts[1], pts[n - 2])
        };
        if let Some((k, gap)) = start {
            pts[0] = self.elements[k].outline_point(start_from, gap);
        }
        if let Some((k, gap)) = end {
            pts[n - 1] = self.elements[k].outline_point(end_from, gap);
        }
        if pts == a.absolute_points() {
            return;
        }
        let before = a.center();
        let a = &mut self.elements[j];
        a.set_points(&pts);
        for (end, to) in [(End::Start, start), (End::End, end)] {
            if let (Some((id, gap)), Some(_)) = (a.binding(end), to) {
                a.set_binding(end, Some((&id, gap)));
            }
        }
        let after = a.center();
        for l in self.with_labels(j).into_iter().skip(1) {
            self.elements[l].shift(after[0] - before[0], after[1] - before[1]);
        }
    }

    /// Unbinds `end` of arrow `j`, and drops the arrow from the shape's
    /// list unless its other end is bound there too.
    fn unbind(&mut self, j: usize, end: End) {
        let Some((id, _)) = self.elements[j].binding(end) else {
            return;
        };
        self.elements[j].set_binding(end, None);
        let other = match end {
            End::Start => End::End,
            End::End => End::Start,
        };
        let still = self.elements[j]
            .binding(other)
            .is_some_and(|(b, _)| b == id);
        if let (false, Some(k)) = (still, self.index_of(&id)) {
            let arrow = self.elements[j].id.clone();
            self.elements[k].remove_bound(&arrow);
        }
    }

    /// Moves elements `which` by `(dx, dy)`. Arrows bound to them follow; an
    /// arrow moved itself stays bound only where its end is still within
    /// `tolerance` of the shape.
    pub fn move_elements(&mut self, which: &[usize], dx: f32, dy: f32, tolerance: f32) {
        for &j in which {
            if let Some(e) = self.elements.get_mut(j) {
                e.shift(dx, dy);
            }
        }
        let moved: Vec<String> = which
            .iter()
            .filter_map(|j| self.elements.get(*j).map(|e| e.id.clone()))
            .collect();
        for j in 0..self.elements.len() {
            if self.elements[j].kind != Kind::Arrow {
                continue;
            }
            let itself = which.contains(&j);
            for end in End::BOTH {
                let Some((id, gap)) = self.elements[j].binding(end) else {
                    continue;
                };
                let follows = moved.contains(&id);
                if itself && !follows {
                    let p = self.elements[j].end_point(end);
                    let near = self
                        .bound_to(j, end)
                        .zip(p)
                        .is_some_and(|((k, _), p)| self.elements[k].hit(p, gap + tolerance));
                    if !near {
                        self.unbind(j, end);
                    }
                } else if follows && !itself && self.elements[j].elbowed() {
                    // Excalidraw re-routes elbow arrows itself; keep the end on the shape.
                    let mut pts = self.elements[j].absolute_points();
                    let i = if end == End::Start {
                        0
                    } else {
                        pts.len().saturating_sub(1)
                    };
                    if let Some(p) = pts.get_mut(i) {
                        *p = [p[0] + dx, p[1] + dy];
                        self.elements[j].set_points(&pts);
                    }
                }
            }
            let bound = End::BOTH.iter().any(|end| {
                self.elements[j]
                    .binding(*end)
                    .is_some_and(|(b, _)| moved.contains(&b))
            });
            if itself || bound {
                self.route(j);
            }
        }
    }

    /// Adds `e`. An arrow binds each end to the topmost shape within
    /// `tolerance` of it (both ends to one shape are not bound twice).
    pub fn add(&mut self, e: Element, tolerance: f32) {
        self.elements.push(e);
        let j = self.elements.len() - 1;
        if self.elements[j].kind != Kind::Arrow {
            return;
        }
        let arrow = self.elements[j].id.clone();
        let mut taken = None;
        for end in End::BOTH {
            let Some(p) = self.elements[j].end_point(end) else {
                continue;
            };
            let target = self.elements[..j]
                .iter()
                .enumerate()
                .rev()
                .find(|(k, s)| s.bindable() && Some(*k) != taken && s.hit(p, tolerance))
                .map(|(k, _)| k);
            if let Some(k) = target {
                let id = self.elements[k].id.clone();
                self.elements[j].set_binding(end, Some((&id, GAP)));
                self.elements[k].add_bound(&arrow);
                taken = Some(k);
            }
        }
        self.route(j);
    }

    /// Removes elements `which`, clearing bindings to and from them.
    pub fn remove(&mut self, which: &[usize]) {
        let gone: Vec<String> = which
            .iter()
            .filter_map(|j| self.elements.get(*j).map(|e| e.id.clone()))
            .filter(|id| !id.is_empty())
            .collect();
        for e in &mut self.elements {
            for id in &gone {
                e.remove_bound(id);
            }
            for end in End::BOTH {
                if e.binding(end).is_some_and(|(b, _)| gone.contains(&b)) {
                    e.set_binding(end, None);
                }
            }
        }
        let mut which = which.to_vec();
        which.sort_unstable();
        which.dedup();
        for j in which.into_iter().rev() {
            if j < self.elements.len() {
                self.elements.remove(j);
            }
        }
    }

    /// The scene from a Phase 6 SVG's embedded shapes.
    #[must_use]
    pub fn from_shapes(shapes: &[Shape]) -> Scene {
        let mut scene = Scene::new();
        for shape in shapes {
            let e = match shape {
                Shape::Pen {
                    points,
                    color,
                    width,
                } => {
                    let mut e = Element::new(Kind::Freedraw, 0.0, 0.0, color);
                    e.stroke_width = *width;
                    e.set_points(points);
                    e
                }
                Shape::Line {
                    from,
                    to,
                    arrow,
                    color,
                    width,
                } => {
                    let kind = if *arrow { Kind::Arrow } else { Kind::Line };
                    let mut e = Element::new(kind, 0.0, 0.0, color);
                    e.stroke_width = *width;
                    e.set_points(&[*from, *to]);
                    e
                }
                Shape::Rect {
                    x,
                    y,
                    w,
                    h,
                    color,
                    width,
                }
                | Shape::Ellipse {
                    x,
                    y,
                    w,
                    h,
                    color,
                    width,
                } => {
                    let kind = if matches!(shape, Shape::Rect { .. }) {
                        Kind::Rectangle
                    } else {
                        Kind::Ellipse
                    };
                    let mut e = Element::new(kind, *x, *y, color);
                    e.width = *w;
                    e.height = *h;
                    e.stroke_width = *width;
                    e
                }
                Shape::Text {
                    x,
                    y,
                    text,
                    size,
                    color,
                } => {
                    let mut e = Element::new(Kind::Text, *x, *y, color);
                    e.font_size = *size;
                    e.set_text(text);
                    e
                }
            };
            scene.elements.push(e);
        }
        scene
    }
}

// --- SVG ---

/// `s` escaped for XML text, without the characters XML 1.0 forbids
/// (control characters other than tab and line breaks, U+FFFE, U+FFFF),
/// which would make the whole SVG unreadable.
fn xml_text(s: &str) -> String {
    s.chars()
        .filter(|&c| {
            matches!(c, '\t' | '\n' | '\r') || (c >= ' ' && c != '\u{fffe}' && c != '\u{ffff}')
        })
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn xml_attr(s: &str) -> String {
    xml_text(s).replace('"', "&quot;")
}

/// A number for SVG: at most two decimals; `0` for a non-finite one.
fn n(v: f32) -> String {
    let v = if v.is_finite() { v } else { 0.0 };
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

/// The SVG for `scene`: cropped to its elements plus a margin, on its
/// background colour.
#[must_use]
pub fn to_svg(scene: &Scene) -> String {
    let (x0, y0, x1, y1) = scene.bounds().unwrap_or((0.0, 0.0, 120.0, 60.0));
    let (vx, vy) = (x0 - MARGIN, y0 - MARGIN);
    let (w, h) = (
        (x1 - x0 + 2.0 * MARGIN).ceil().max(1.0),
        (y1 - y0 + 2.0 * MARGIN).ceil().max(1.0),
    );
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!-- Generated by Blossom from the .excalidraw file beside it; edit that instead. -->\n\
         <svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"{} {} {w} {h}\">\n\
         <rect x=\"{}\" y=\"{}\" width=\"{w}\" height=\"{h}\" fill=\"{}\"/>\n",
        n(vx),
        n(vy),
        n(vx),
        n(vy),
        xml_attr(&scene.background()),
        w = n(w),
        h = n(h),
    );
    for (_, e) in scene.visible() {
        out.push_str(&element_svg(e));
    }
    out.push_str("</svg>\n");
    out
}

fn element_svg(e: &Element) -> String {
    let mut body = String::new();
    let stroke = {
        let mut a = format!(
            "stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"",
            xml_attr(&e.stroke),
            n(e.stroke_width)
        );
        if let Some([on, off]) = dashes(e) {
            let _ = write!(a, " stroke-dasharray=\"{} {}\"", n(on), n(off));
        }
        a
    };
    let fill = if e.background == "transparent" || e.kind.is_linear() {
        "fill=\"none\"".to_string()
    } else {
        format!(
            "fill=\"{}\" fill-opacity=\"{}\"",
            xml_attr(&e.background),
            n(fill_alpha(e))
        )
    };
    let (x0, y0, x1, y1) = e.local_bounds();
    match &e.kind {
        Kind::Rectangle => {
            let r = corner_radius(e);
            let _ = write!(
                body,
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" {fill} {stroke}/>",
                n(x0),
                n(y0),
                n(x1 - x0),
                n(y1 - y0),
                n(r)
            );
        }
        Kind::Ellipse => {
            let _ = write!(
                body,
                "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" {fill} {stroke}/>",
                n(f32::midpoint(x0, x1)),
                n(f32::midpoint(y0, y1)),
                n((x1 - x0) / 2.0),
                n((y1 - y0) / 2.0)
            );
        }
        Kind::Diamond => {
            let (cx, cy) = (f32::midpoint(x0, x1), f32::midpoint(y0, y1));
            let _ = write!(
                body,
                "<polygon points=\"{},{} {},{} {},{} {},{}\" {fill} {stroke}/>",
                n(cx),
                n(y0),
                n(x1),
                n(cy),
                n(cx),
                n(y1),
                n(x0),
                n(cy)
            );
        }
        Kind::Line | Kind::Arrow | Kind::Freedraw => body.push_str(&linear_svg(e, &stroke)),
        Kind::Text => body.push_str(&text_svg(e)),
        Kind::Other(name) => {
            let _ = write!(
                body,
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"#999999\" stroke-dasharray=\"6 4\"/>\
                 <text x=\"{}\" y=\"{}\" font-family=\"sans-serif\" font-size=\"12\" fill=\"#999999\">{}</text>",
                n(x0),
                n(y0),
                n(x1 - x0),
                n(y1 - y0),
                n(x0 + 4.0),
                n(y0 + 16.0),
                xml_text(name)
            );
        }
    }
    let mut attrs = String::new();
    if e.opacity < 100.0 {
        let _ = write!(attrs, " opacity=\"{}\"", n(e.opacity / 100.0));
    }
    if e.angle != 0.0 {
        let c = e.center();
        let _ = write!(
            attrs,
            " transform=\"rotate({} {} {})\"",
            n(e.angle.to_degrees()),
            n(c[0]),
            n(c[1])
        );
    }
    format!("<g{attrs}>{body}</g>\n")
}

/// A line, arrow or freehand stroke.
fn linear_svg(e: &Element, stroke: &str) -> String {
    let mut body = String::new();
    let pts = e.absolute_points();
    let mut d = String::new();
    for (i, [x, y]) in pts.iter().enumerate() {
        let _ = write!(d, "{}{} {} ", if i == 0 { "M" } else { "L" }, n(*x), n(*y));
    }
    if pts.len() == 1 {
        d.push_str("l 0 0");
    }
    let _ = write!(
        body,
        "<path d=\"{}\" fill=\"none\" {stroke}/>",
        d.trim_end()
    );
    for (head, tip, from) in arrow_ends(e, &pts) {
        let [a, b] = arrow_head(from, tip, e.stroke_width);
        if head == "triangle" {
            let _ = write!(
                body,
                "<polygon points=\"{},{} {},{} {},{}\" fill=\"{}\" {stroke}/>",
                n(a[0]),
                n(a[1]),
                n(tip[0]),
                n(tip[1]),
                n(b[0]),
                n(b[1]),
                xml_attr(&e.stroke)
            );
        } else {
            let _ = write!(
                body,
                "<path d=\"M{} {} L{} {} L{} {}\" fill=\"none\" {stroke}/>",
                n(a[0]),
                n(a[1]),
                n(tip[0]),
                n(tip[1]),
                n(b[0]),
                n(b[1])
            );
        }
    }
    body
}

/// A Markdown block as SVG: a `<text>` per line, `<tspan>`s for the
/// styles (S15 R7). Viewers lay the runs out themselves.
fn md_svg(
    e: &Element,
    lines: &[crate::md::Line],
    anchor: &str,
    tx: f32,
    y0: f32,
    family: &str,
) -> String {
    let mut body = String::new();
    let mut top = y0;
    for line in lines {
        let size = crate::md::line_size(line, e.font_size);
        let step = size * e.line_height;
        let _ = write!(
            body,
            "<text x=\"{}\" y=\"{}\" font-family=\"{family}\" font-size=\"{}\" text-anchor=\"{anchor}\" fill=\"{}\" xml:space=\"preserve\">",
            n(tx),
            n(top + step / 2.0 + size * 0.35),
            n(size),
            xml_attr(&e.stroke),
        );
        for r in &line.runs {
            let mut attrs = String::new();
            if r.bold {
                attrs.push_str(" font-weight=\"bold\"");
            }
            if r.italic {
                attrs.push_str(" font-style=\"italic\"");
            }
            if r.code {
                attrs.push_str(" font-family=\"monospace\"");
            }
            let _ = write!(body, "<tspan{attrs}>{}</tspan>", xml_text(&r.text));
        }
        body.push_str("</text>");
        top += step;
    }
    body
}

/// The lines of a text element.
fn text_svg(e: &Element) -> String {
    let mut body = String::new();
    let (x0, y0, x1, _) = e.local_bounds();
    let (anchor, tx) = match e.text_align.as_str() {
        "center" => ("middle", f32::midpoint(x0, x1)),
        "right" => ("end", x1),
        _ => ("start", x0),
    };
    let family = if e.font_family == 3 {
        "monospace"
    } else {
        "Helvetica, Arial, sans-serif"
    };
    if let Some(lines) = crate::md::parse(&e.text) {
        return md_svg(e, &lines, anchor, tx, y0, family);
    }
    let step = e.font_size * e.line_height;
    for (i, line) in e.lines().iter().enumerate() {
        // A handful of lines.
        #[allow(clippy::cast_precision_loss)]
        let top = y0 + step * i as f32;
        let _ = write!(
            body,
            "<text x=\"{}\" y=\"{}\" font-family=\"{family}\" font-size=\"{}\" text-anchor=\"{anchor}\" fill=\"{}\" xml:space=\"preserve\">{}</text>",
            n(tx),
            n(top + step / 2.0 + e.font_size * 0.35),
            n(e.font_size),
            xml_attr(&e.stroke),
            xml_text(line)
        );
    }
    body
}

/// Arrow heads of a linear element: (kind, tip, the point before it).
#[must_use]
pub fn arrow_ends<'a>(e: &'a Element, pts: &[Point]) -> Vec<(&'a str, Point, Point)> {
    let mut out = Vec::new();
    if pts.len() < 2 || e.kind == Kind::Freedraw {
        return out;
    }
    if let Some(h) = e.start_arrow.as_deref() {
        out.push((h, pts[0], pts[1]));
    }
    if let Some(h) = e.end_arrow.as_deref() {
        out.push((h, pts[pts.len() - 1], pts[pts.len() - 2]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r##"{
  "type": "excalidraw",
  "version": 2,
  "source": "https://excalidraw.com",
  "elements": [
    {"id": "r1", "type": "rectangle", "x": -40, "y": 10, "width": 100, "height": 50, "angle": 0,
     "strokeColor": "#1e1e1e", "backgroundColor": "#ffec99", "fillStyle": "hachure", "strokeWidth": 2,
     "strokeStyle": "dashed", "roughness": 1, "opacity": 100, "roundness": {"type": 3},
     "seed": 1, "version": 3, "versionNonce": 9, "isDeleted": false, "customData": {"keep": true}},
    {"id": "a1", "type": "arrow", "x": 60, "y": 35, "width": 80, "height": 0, "angle": 0,
     "strokeColor": "#e03131", "backgroundColor": "transparent", "strokeWidth": 2, "strokeStyle": "solid",
     "points": [[0, 0], [80, 0]], "startArrowhead": null, "endArrowhead": "arrow", "version": 1},
    {"id": "t1", "type": "text", "x": -30, "y": 20, "width": 60, "height": 25, "angle": 0.5,
     "strokeColor": "#1971c2", "text": "a<b\nline", "fontSize": 20, "fontFamily": 1,
     "textAlign": "center", "lineHeight": 1.25, "containerId": "r1", "version": 1},
    {"id": "i1", "type": "image", "x": 0, "y": 100, "width": 30, "height": 30, "fileId": "f"},
    {"id": "gone", "type": "ellipse", "x": 500, "y": 500, "width": 10, "height": 10, "isDeleted": true}
  ],
  "appState": {"viewBackgroundColor": "#fafafa", "gridSize": null},
  "files": {"f": {"mimeType": "image/png"}}
}"##;

    #[test]
    fn reads_and_keeps_what_it_does_not_change() {
        let scene = Scene::parse(SAMPLE).unwrap();
        assert_eq!(scene.elements.len(), 5);
        let r = &scene.elements[0];
        assert_eq!((r.x, r.width, r.roundness), (-40.0, 100.0, Some(3)));
        assert_eq!(scene.elements[1].end_arrow.as_deref(), Some("arrow"));
        assert_eq!(scene.elements[2].lines(), ["a<b", "line"]);
        assert_eq!(scene.elements[3].kind, Kind::Other("image".into()));
        assert_eq!(scene.visible().count(), 4);
        assert_eq!(scene.background(), "#fafafa");
        // Unchanged: every element comes back exactly, files and appState too.
        let back: Value = serde_json::from_str(&scene.to_json()).unwrap();
        let orig: Value = serde_json::from_str(SAMPLE).unwrap();
        assert_eq!(back, orig);
        // Changed: fields written back, version bumped, unknown fields kept.
        let mut scene = scene;
        scene.elements[0].shift(10.0, 0.5);
        let back: Value = serde_json::from_str(&scene.to_json()).unwrap();
        let r = &back["elements"][0];
        assert_eq!(r["x"], json!(-30));
        assert_eq!(r["y"], json!(10.5));
        assert_eq!(r["version"], json!(4));
        assert_eq!(r["customData"], json!({"keep": true}));
        assert_eq!(back["elements"][1], orig["elements"][1]);
        assert!(Scene::parse("{}").is_err());
        assert!(Scene::parse("nope").is_err());
    }

    fn boxed(x: f32, y: f32) -> Element {
        let mut e = Element::new(Kind::Rectangle, x, y, COLORS[0]);
        (e.width, e.height) = (100.0, 50.0);
        e
    }

    fn arrow(from: Point, to: Point) -> Element {
        let mut a = Element::new(Kind::Arrow, 0.0, 0.0, COLORS[0]);
        a.set_points(&[from, to]);
        a
    }

    fn near(p: Point, q: Point) -> bool {
        (p[0] - q[0]).abs() < 0.01 && (p[1] - q[1]).abs() < 0.01
    }

    #[test]
    #[allow(clippy::many_single_char_names)]
    fn arrows_bind_and_follow_shapes() {
        let mut s = Scene::new();
        s.add(boxed(0.0, 0.0), 2.0);
        s.add(boxed(200.0, 0.0), 2.0);
        let mut label = Element::new(Kind::Text, 140.0, 15.0, COLORS[0]);
        s.add(arrow([50.0, 25.0], [250.0, 25.0]), 2.0);
        let (r, t, a) = (
            s.elements[0].id.clone(),
            s.elements[1].id.clone(),
            s.elements[2].id.clone(),
        );
        label.container = Some(a.clone());
        s.add(label, 2.0);
        // Bound both ends, stopped GAP outside each outline.
        assert_eq!(s.elements[2].binding(End::Start), Some((r.clone(), GAP)));
        assert_eq!(s.elements[2].binding(End::End), Some((t.clone(), GAP)));
        assert!(s.elements[0].is_bound(&a) && s.elements[1].is_bound(&a));
        let ends = |s: &Scene| {
            (
                s.elements[2].end_point(End::Start).unwrap(),
                s.elements[2].end_point(End::End).unwrap(),
            )
        };
        assert!(
            near(ends(&s).0, [105.0, 25.0]) && near(ends(&s).1, [195.0, 25.0]),
            "{:?}",
            ends(&s)
        );
        // Written as Excalidraw does.
        let v: Value = serde_json::from_str(&s.to_json()).unwrap();
        assert_eq!(
            v["elements"][2]["startBinding"],
            json!({"elementId": r, "focus": 0, "gap": 5})
        );
        assert_eq!(
            v["elements"][1]["boundElements"],
            json!([{"id": a, "type": "arrow"}])
        );
        // Moving a shape re-aims the arrow; its label moves with the middle.
        assert_eq!(s.affected(1), vec![1, 2, 3]);
        s.move_elements(&s.with_labels(1), 0.0, 200.0, 2.0);
        let (p, q) = ends(&s);
        assert!(
            p[1] > 25.0 && near(q, s.elements[1].outline_point(s.elements[0].center(), GAP)),
            "{p:?} {q:?}"
        );
        assert!(s.elements[3].y > 15.0);
        // A rotated ellipse: the end lies GAP outside its outline.
        s.elements[1].kind = Kind::Ellipse;
        s.elements[1].angle = 0.7;
        s.move_elements(&[1], 0.0, 0.0, 2.0);
        let q = ends(&s).1;
        let c = s.elements[1].center();
        let l = rotate(q, c, -0.7);
        let (ex, ey) = ((l[0] - c[0]) / (50.0 + GAP), (l[1] - c[1]) / (25.0 + GAP));
        assert!((ex * ex + ey * ey - 1.0).abs() < 0.1, "{q:?}");
        // Dragging the arrow off its shapes unbinds it.
        s.move_elements(&[2], 0.0, 500.0, 2.0);
        assert_eq!(s.elements[2].binding(End::Start), None);
        assert!(!s.elements[0].is_bound(&a) && !s.elements[1].is_bound(&a));
        // Deleting a shape clears the arrow's binding to it.
        s.elements[2].set_binding(End::End, Some((&t, GAP)));
        s.remove(&[1]);
        assert_eq!(s.elements[1].binding(End::End), None);
        // Deleting an arrow clears the shape's list.
        let mut s2 = Scene::new();
        s2.add(boxed(0.0, 0.0), 2.0);
        s2.add(arrow([50.0, 25.0], [300.0, 25.0]), 2.0);
        assert!(s2.elements[1].binding(End::End).is_none());
        s2.remove(&[1]);
        assert!(!s2.elements[0].is_bound(&a) && s2.elements[0].raw["boundElements"] == json!([]));
    }

    #[test]
    fn odd_files_still_make_readable_svg() {
        let text = r#"{"type": "excalidraw", "elements": [
            {"id": "t", "type": "text", "x": 10, "y": 10, "width": -40, "height": -20,
             "text": "nul\u0000 and \u0001 bell\ttab", "fontSize": 20},
            {"id": "big", "type": "rectangle", "x": 0, "y": 0, "width": 1e39, "height": 5},
            {"no": "type"},
            42
        ]}"#;
        let scene = Scene::parse(text).unwrap();
        assert_eq!(scene.elements.len(), 2);
        let svg = to_svg(&scene);
        assert!(!svg.contains('\u{0}') && !svg.contains('\u{1}'));
        assert!(svg.contains("nul and  bell\ttab"));
        assert!(!svg.contains("inf") && !svg.contains("NaN"));
        assert_eq!(
            scene.bounds(),
            Some((-30.0, -10.0, 10.0, 10.0)),
            "the endless box is left out"
        );
        // A negative size extends left and up, for drawing and hit-testing.
        let t = &scene.elements[0];
        assert_eq!(t.local_bounds(), (-30.0, -10.0, 10.0, 10.0));
        assert!(t.hit([0.0, 0.0], 0.0));
        // What Blossom can't read is written back, not dropped.
        let again: Value = serde_json::from_str(&scene.to_json()).unwrap();
        let els = again["elements"].as_array().unwrap();
        assert_eq!(els.len(), 4);
        assert_eq!(els[2], json!({"no": "type"}));
        assert_eq!(els[3], json!(42));
    }

    #[test]
    fn markdown_blocks_become_styled_svg() {
        // S15 R7: only inside |md … |; the source keeps the text as typed.
        let mut scene = Scene::new();
        let mut md = Element::new(Kind::Text, 0.0, 0.0, COLORS[0]);
        md.set_text("|md\n# Plan\n**Server** uses `api`\n|");
        let mut plain = Element::new(Kind::Text, 0.0, 80.0, COLORS[0]);
        plain.set_text("**as typed**");
        scene.elements.push(md);
        scene.elements.push(plain);
        let svg = to_svg(&scene);
        assert!(
            svg.contains("<tspan font-weight=\"bold\">Server</tspan>"),
            "{svg}"
        );
        assert!(
            svg.contains("<tspan font-family=\"monospace\">api</tspan>"),
            "{svg}"
        );
        assert!(
            svg.contains(">Plan</tspan>") && !svg.contains("|md"),
            "{svg}"
        );
        assert!(
            svg.contains("**as typed**"),
            "plain text stays as typed: {svg}"
        );
        let json = scene.elements[0].to_json();
        assert_eq!(json["text"], "|md\n# Plan\n**Server** uses `api`\n|");
    }

    #[test]
    fn renders_svg() {
        let scene = Scene::parse(SAMPLE).unwrap();
        let svg = to_svg(&scene);
        assert!(svg.contains("viewBox=\"-56 "), "{svg}");
        assert!(svg.contains("fill=\"#fafafa\""));
        assert!(svg.contains("rx=\"12.5\""));
        assert!(svg.contains("stroke-dasharray=\"8 10\""));
        assert!(svg.contains("fill-opacity=\"0.35\""));
        assert!(svg.contains(">a&lt;b</text>"));
        assert!(svg.contains("text-anchor=\"middle\""));
        assert!(svg.contains("transform=\"rotate(28.65 "));
        assert!(svg.contains(">image</text>"));
        assert!(!svg.contains("500"));
    }

    #[test]
    fn new_elements_and_legacy_shapes() {
        let mut a = Element::new(Kind::Arrow, 0.0, 0.0, COLORS[1]);
        a.set_points(&[[10.0, 20.0], [50.0, 5.0]]);
        let v = a.to_json();
        assert_eq!(v["type"], "arrow");
        assert_eq!(v["roughness"], 0);
        assert_eq!(v["points"], json!([[0, 0], [40, -15]]));
        assert_eq!(
            (v["x"].clone(), v["width"].clone(), v["height"].clone()),
            (json!(10), json!(40), json!(15))
        );
        assert_eq!(v["endArrowhead"], "arrow");
        assert_eq!(v["id"].as_str().unwrap().len(), 21);
        assert_ne!(
            Element::new(Kind::Text, 0.0, 0.0, "#000").id,
            Element::new(Kind::Text, 0.0, 0.0, "#000").id
        );
        assert!(a.hit([30.0, 12.5], 2.0));
        assert!(!a.hit([30.0, 40.0], 2.0));
        let legacy = vec![
            Shape::Rect {
                x: 1.0,
                y: 2.0,
                w: 30.0,
                h: 40.0,
                color: "#d62f4b".into(),
                width: 3.0,
            },
            Shape::Text {
                x: 5.0,
                y: 6.0,
                text: "hi".into(),
                size: 18.0,
                color: "#000000".into(),
            },
        ];
        let s = Scene::from_shapes(&legacy);
        let v: Value = serde_json::from_str(&s.to_json()).unwrap();
        assert_eq!(v["elements"][0]["strokeWidth"], 3);
        assert_eq!(v["elements"][0]["strokeColor"], "#d62f4b");
        assert_eq!(v["elements"][1]["text"], "hi");
        assert_eq!(v["elements"][1]["fontSize"], 18);
        assert_eq!(Scene::parse(&s.to_json()).unwrap().elements.len(), 2);
    }
}

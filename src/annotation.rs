//! Transient Quick Markup model and drawing primitives (FR-11).
//!
//! Shapes live in decoded-image pixel coordinates. The viewer supplies
//! the display scale when previewing them, while clipboard/file export
//! draws the same geometry at scale 1. Nothing in this module persists
//! annotations or owns window actions.

use gtk4 as gtk;

use gtk::prelude::*;
use gtk::{cairo, glib, graphene};

pub(crate) const MAX_SHAPES: usize = 128;
const MAX_UNDO_OPERATIONS: usize = 256;
const MAX_RETAINED_SHAPES: usize = MAX_SHAPES * 2;
const MAX_PEN_POINTS: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Tool {
    Select,
    #[default]
    Box,
    Arrow,
    Pen,
    Highlight,
    Redact,
    Text,
}

impl Tool {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Select => "SELECT",
            Self::Box => "BOX",
            Self::Arrow => "ARROW",
            Self::Pen => "PEN",
            Self::Highlight => "HIGHLIGHT",
            Self::Redact => "REDACT",
            Self::Text => "TEXT",
        }
    }

    pub(crate) fn palette(self) -> &'static [InkColor] {
        match self {
            Self::Box | Self::Arrow | Self::Pen => &InkColor::DRAW_PALETTE,
            Self::Highlight => &InkColor::HIGHLIGHT_PALETTE,
            Self::Text => &InkColor::TEXT_PALETTE,
            Self::Select | Self::Redact => &[],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum InkColor {
    #[default]
    Red,
    Yellow,
    Green,
    Pink,
    Blue,
    White,
    Ink,
}

impl InkColor {
    pub(crate) const DRAW_PALETTE: [Self; 5] =
        [Self::Red, Self::Yellow, Self::Green, Self::Blue, Self::Ink];
    pub(crate) const HIGHLIGHT_PALETTE: [Self; 4] =
        [Self::Yellow, Self::Green, Self::Pink, Self::Blue];
    pub(crate) const TEXT_PALETTE: [Self; 4] = [Self::Red, Self::Yellow, Self::White, Self::Ink];

    pub(crate) const fn rgb(self) -> (f64, f64, f64) {
        match self {
            Self::Red => (0.937, 0.267, 0.267),    // #ef4444
            Self::Yellow => (0.980, 0.800, 0.082), // #facc15
            Self::Green => (0.133, 0.773, 0.369),  // #22c55e
            Self::Pink => (0.957, 0.447, 0.714),   // #f472b6
            Self::Blue => (0.220, 0.741, 0.973),   // #38bdf8
            Self::White => (1.0, 1.0, 1.0),        // #ffffff
            Self::Ink => (0.059, 0.090, 0.165),    // #0f172a
        }
    }

    pub(crate) const fn css_class(self) -> &'static str {
        match self {
            Self::Red => "swatch-red",
            Self::Yellow => "swatch-yellow",
            Self::Green => "swatch-green",
            Self::Pink => "swatch-pink",
            Self::Blue => "swatch-blue",
            Self::White => "swatch-white",
            Self::Ink => "swatch-ink",
        }
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Pink => "Pink",
            Self::Blue => "Blue",
            Self::White => "White",
            Self::Ink => "Dark ink",
        }
    }

    /// Approximate perceptual luminance in [0, 1] used for pill/halo contrast.
    fn luminance(self) -> f64 {
        let (r, g, b) = self.rgb();
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum StrokeSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl StrokeSize {
    pub(crate) const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    pub(crate) const fn scale_factor(self) -> f64 {
        match self {
            Self::Small => 0.65,
            Self::Medium => 1.0,
            Self::Large => 1.55,
        }
    }

    pub(crate) const fn tooltip(self) -> &'static str {
        match self {
            Self::Small => "Thin stroke",
            Self::Medium => "Medium stroke",
            Self::Large => "Thick stroke",
        }
    }

    pub(crate) fn step(self, delta: i8) -> Self {
        let index = match self {
            Self::Small => 0_i8,
            Self::Medium => 1_i8,
            Self::Large => 2_i8,
        };
        match (index + delta).clamp(0, 2) {
            0 => Self::Small,
            1 => Self::Medium,
            _ => Self::Large,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum BoxStyle {
    #[default]
    Outline,
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum RedactMode {
    Blur,
    Pixel,
    #[default]
    Black,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum RedactStrength {
    Soft,
    #[default]
    Strong,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum TextStyle {
    #[default]
    Pill,
    Plain,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub(crate) const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ShapeKind {
    Box {
        start: Point,
        end: Point,
        style: BoxStyle,
    },
    Arrow {
        start: Point,
        end: Point,
    },
    Pen {
        points: Vec<Point>,
    },
    Highlight {
        points: Vec<Point>,
    },
    Redact {
        start: Point,
        end: Point,
        mode: RedactMode,
        strength: RedactStrength,
    },
    Text {
        anchor: Point,
        text: String,
        style: TextStyle,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Shape {
    pub color: InkColor,
    pub stroke_size: StrokeSize,
    pub kind: ShapeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Status {
    pub tool: Tool,
    pub selected: Option<usize>,
    pub selected_tool: Option<Tool>,
    pub color: InkColor,
    pub highlight_color: InkColor,
    pub text_color: InkColor,
    pub stroke_size: StrokeSize,
    pub box_style: BoxStyle,
    pub redact_mode: RedactMode,
    pub redact_strength: RedactStrength,
    pub text_style: TextStyle,
    pub shape_count: usize,
    pub can_undo: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommitResult {
    Added,
    TooSmall,
}

/// Snapshot of straight-alpha RGBA source pixels used by Blur and Pixel redaction.
/// Stores `glib::Bytes` directly to avoid duplicating the decoded texture buffer.
#[derive(Clone)]
pub(crate) struct SourcePixels {
    width: usize,
    height: usize,
    stride: usize,
    rgba: glib::Bytes,
}

impl SourcePixels {
    pub(crate) fn from_texture(texture: &gtk::gdk::Texture) -> Option<Self> {
        let width = usize::try_from(texture.width()).ok()?;
        let height = usize::try_from(texture.height()).ok()?;
        if width == 0 || height == 0 {
            return None;
        }
        let mut downloader = gtk::gdk::TextureDownloader::new(texture);
        downloader.set_format(gtk::gdk::MemoryFormat::R8g8b8a8);
        let (bytes, stride) = downloader.download_bytes();
        let required = stride.checked_mul(height)?;
        if bytes.len() < required {
            return None;
        }
        Some(Self {
            width,
            height,
            stride,
            rgba: bytes,
        })
    }

    #[cfg(test)]
    fn solid(width: usize, height: usize, color: [u8; 4]) -> Self {
        let mut rgba = Vec::with_capacity(width * height * 4);
        for _ in 0..(width * height) {
            rgba.extend_from_slice(&color);
        }
        Self {
            width,
            height,
            stride: width * 4,
            rgba: glib::Bytes::from_owned(rgba),
        }
    }

    fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        let cx = x.min(self.width - 1);
        let cy = y.min(self.height - 1);
        let idx = cy * self.stride + cx * 4;
        let data: &[u8] = self.rgba.as_ref();
        [data[idx], data[idx + 1], data[idx + 2], data[idx + 3]]
    }
}

/// Bounded Quick Markup editing state for the active image, keeping undo history in memory only.
#[derive(Clone)]
pub(crate) struct Session {
    tool: Tool,
    color: InkColor,
    highlight_color: InkColor,
    text_color: InkColor,
    stroke_size: StrokeSize,
    box_style: BoxStyle,
    redact_mode: RedactMode,
    redact_strength: RedactStrength,
    text_style: TextStyle,
    shapes: Vec<Shape>,
    draft: Option<Shape>,
    undo: Vec<UndoEdit>,
    source_pixels: Option<SourcePixels>,
    selected: Option<usize>,
    move_snapshot: Option<Vec<Shape>>,
    move_start_shape: Option<Shape>,
    preview_text: Option<(Point, String)>,
}

#[derive(Clone)]
enum UndoEdit {
    RemoveLast,
    Restore(Vec<Shape>),
}

impl Default for Session {
    fn default() -> Self {
        Self {
            tool: Tool::Box,
            color: InkColor::Red,
            highlight_color: InkColor::Yellow,
            text_color: InkColor::Red,
            stroke_size: StrokeSize::Medium,
            box_style: BoxStyle::Outline,
            redact_mode: RedactMode::default(),
            redact_strength: RedactStrength::Strong,
            text_style: TextStyle::Pill,
            shapes: Vec::new(),
            draft: None,
            undo: Vec::new(),
            source_pixels: None,
            selected: None,
            move_snapshot: None,
            move_start_shape: None,
            preview_text: None,
        }
    }
}

impl Session {
    pub(crate) fn status(&self) -> Status {
        let selected_shape = self.selected.and_then(|idx| self.shapes.get(idx));
        let selected_tool = selected_shape.map(|shape| shape_tool(&shape.kind));
        let (
            color,
            highlight_color,
            text_color,
            stroke_size,
            box_style,
            redact_mode,
            redact_strength,
            text_style,
        ) = if let Some(shape) = selected_shape {
            (
                shape.color,
                shape.color,
                shape.color,
                shape.stroke_size,
                match shape.kind {
                    ShapeKind::Box { style, .. } => style,
                    _ => self.box_style,
                },
                match shape.kind {
                    ShapeKind::Redact { mode, .. } => mode,
                    _ => self.redact_mode,
                },
                match shape.kind {
                    ShapeKind::Redact { strength, .. } => strength,
                    _ => self.redact_strength,
                },
                match shape.kind {
                    ShapeKind::Text { style, .. } => style,
                    _ => self.text_style,
                },
            )
        } else {
            (
                self.color,
                self.highlight_color,
                self.text_color,
                self.stroke_size,
                self.box_style,
                self.redact_mode,
                self.redact_strength,
                self.text_style,
            )
        };
        Status {
            tool: self.tool,
            selected: self.selected,
            selected_tool,
            color,
            highlight_color,
            text_color,
            stroke_size,
            box_style,
            redact_mode,
            redact_strength,
            text_style,
            shape_count: self.shapes.len(),
            can_undo: self.draft.is_some() || !self.undo.is_empty(),
        }
    }

    pub(crate) fn active_color(&self) -> InkColor {
        match self.tool {
            Tool::Highlight => self.highlight_color,
            Tool::Text => self.text_color,
            Tool::Select | Tool::Box | Tool::Arrow | Tool::Pen | Tool::Redact => self.color,
        }
    }

    pub(crate) fn set_tool(&mut self, tool: Tool) {
        self.end_move();
        self.tool = tool;
        self.draft = None;
        if tool != Tool::Select {
            self.selected = None;
        }
        if tool != Tool::Text {
            self.preview_text = None;
        }
        if tool == Tool::Highlight && self.stroke_size == StrokeSize::Small {
            self.stroke_size = StrokeSize::Medium;
        }
    }

    pub(crate) fn needs_source_pixels(&self) -> bool {
        if self.source_pixels.is_some() {
            return false;
        }
        if self.tool == Tool::Redact && self.redact_mode != RedactMode::Black {
            return true;
        }
        if self.tool == Tool::Select
            && let Some(idx) = self.selected
            && let Some(Shape {
                kind: ShapeKind::Redact { .. },
                ..
            }) = self.shapes.get(idx)
        {
            return true;
        }
        false
    }

    pub(crate) fn set_source_pixels(&mut self, source_pixels: SourcePixels) {
        self.source_pixels = Some(source_pixels);
    }

    pub(crate) fn set_preview_text(&mut self, preview: Option<(Point, String)>) {
        self.preview_text = preview;
    }

    pub(crate) fn set_color(&mut self, color: InkColor) {
        if self.tool == Tool::Select
            && let Some(idx) = self.selected
            && idx < self.shapes.len()
        {
            if self.shapes[idx].color != color {
                self.undo.push(UndoEdit::Restore(self.shapes.clone()));
                self.shapes[idx].color = color;
                self.prune_undo();
            }
            return;
        }
        match self.tool {
            Tool::Highlight => self.highlight_color = color,
            Tool::Text => self.text_color = color,
            Tool::Box | Tool::Arrow | Tool::Pen => self.color = color,
            Tool::Select | Tool::Redact => {}
        }
    }

    pub(crate) fn set_palette_index(&mut self, index: usize) -> bool {
        let palette = if self.tool == Tool::Select {
            self.selected
                .and_then(|idx| self.shapes.get(idx))
                .map(|shape| shape_tool(&shape.kind).palette())
                .unwrap_or(&[])
        } else {
            self.tool.palette()
        };
        let Some(&color) = palette.get(index) else {
            return false;
        };
        self.set_color(color);
        true
    }

    pub(crate) fn set_stroke_size(&mut self, stroke_size: StrokeSize) {
        if self.tool == Tool::Select
            && let Some(idx) = self.selected
            && idx < self.shapes.len()
        {
            if self.shapes[idx].stroke_size != stroke_size {
                self.undo.push(UndoEdit::Restore(self.shapes.clone()));
                self.shapes[idx].stroke_size = stroke_size;
                self.prune_undo();
            }
            return;
        }
        self.stroke_size = stroke_size;
    }

    pub(crate) fn step_stroke_size(&mut self, delta: i8) {
        let current = if self.tool == Tool::Select
            && let Some(idx) = self.selected
            && let Some(shape) = self.shapes.get(idx)
        {
            shape.stroke_size
        } else {
            self.stroke_size
        };
        let next = current.step(delta);
        let active_tool = if self.tool == Tool::Select {
            self.selected
                .and_then(|idx| self.shapes.get(idx))
                .map(|shape| shape_tool(&shape.kind))
                .unwrap_or(Tool::Select)
        } else {
            self.tool
        };
        let clamped = if active_tool == Tool::Highlight && next == StrokeSize::Small {
            StrokeSize::Medium
        } else {
            next
        };
        self.set_stroke_size(clamped);
    }

    pub(crate) fn set_box_style(&mut self, box_style: BoxStyle) {
        if self.tool == Tool::Select
            && let Some(idx) = self.selected
            && let Some(Shape {
                kind: ShapeKind::Box { style, .. },
                ..
            }) = self.shapes.get(idx)
            && *style != box_style
        {
            self.undo.push(UndoEdit::Restore(self.shapes.clone()));
            if let ShapeKind::Box { style, .. } = &mut self.shapes[idx].kind {
                *style = box_style;
            }
            self.prune_undo();
            return;
        }
        self.box_style = box_style;
    }

    pub(crate) fn set_redact_mode(&mut self, mode: RedactMode) {
        if self.tool == Tool::Select
            && let Some(idx) = self.selected
            && let Some(Shape {
                kind: ShapeKind::Redact { mode: cur, .. },
                ..
            }) = self.shapes.get(idx)
            && *cur != mode
        {
            self.undo.push(UndoEdit::Restore(self.shapes.clone()));
            if let ShapeKind::Redact { mode: cur, .. } = &mut self.shapes[idx].kind {
                *cur = mode;
            }
            self.prune_undo();
            return;
        }
        self.redact_mode = mode;
    }

    pub(crate) fn set_redact_strength(&mut self, strength: RedactStrength) {
        if self.tool == Tool::Select
            && let Some(idx) = self.selected
            && let Some(Shape {
                kind: ShapeKind::Redact { strength: cur, .. },
                ..
            }) = self.shapes.get(idx)
            && *cur != strength
        {
            self.undo.push(UndoEdit::Restore(self.shapes.clone()));
            if let ShapeKind::Redact { strength: cur, .. } = &mut self.shapes[idx].kind {
                *cur = strength;
            }
            self.prune_undo();
            return;
        }
        self.redact_strength = strength;
    }

    pub(crate) fn set_text_style(&mut self, style: TextStyle) {
        if self.tool == Tool::Select
            && let Some(idx) = self.selected
            && let Some(Shape {
                kind: ShapeKind::Text { style: cur, .. },
                ..
            }) = self.shapes.get(idx)
            && *cur != style
        {
            self.undo.push(UndoEdit::Restore(self.shapes.clone()));
            if let ShapeKind::Text { style: cur, .. } = &mut self.shapes[idx].kind {
                *cur = style;
            }
            self.prune_undo();
            return;
        }
        self.text_style = style;
    }

    pub(crate) fn hit_test(
        &self,
        point: Point,
        source_size: (f64, f64),
        pad: f64,
    ) -> Option<usize> {
        let pad = pad.max(6.0);
        for (idx, shape) in self.shapes.iter().enumerate().rev() {
            if shape_hit(shape, point, source_size, pad) {
                return Some(idx);
            }
        }
        None
    }

    pub(crate) fn begin_select(&mut self, point: Point, source_size: (f64, f64), pad: f64) -> bool {
        if let Some(idx) = self.hit_test(point, source_size, pad) {
            self.selected = Some(idx);
            self.move_snapshot = Some(self.shapes.clone());
            self.move_start_shape = Some(self.shapes[idx].clone());
            true
        } else {
            self.selected = None;
            self.move_snapshot = None;
            self.move_start_shape = None;
            false
        }
    }

    pub(crate) fn move_selected(&mut self, dx: f64, dy: f64, source_size: (f64, f64)) {
        let (Some(idx), Some(origin)) = (self.selected, self.move_start_shape.as_ref()) else {
            return;
        };
        if idx >= self.shapes.len() {
            return;
        }
        let mut moved = origin.clone();
        translate_shape(&mut moved, dx, dy, source_size);
        self.shapes[idx] = moved;
    }

    pub(crate) fn end_move(&mut self) {
        let snapshot = self.move_snapshot.take();
        let origin = self.move_start_shape.take();
        if let (Some(snapshot), Some(origin), Some(idx)) = (snapshot, origin, self.selected)
            && self.shapes.get(idx).is_some_and(|shape| shape != &origin)
        {
            self.undo.push(UndoEdit::Restore(snapshot));
            self.prune_undo();
        }
    }

    pub(crate) fn delete_selected(&mut self) -> bool {
        let Some(idx) = self.selected.take() else {
            return false;
        };
        if idx >= self.shapes.len() {
            return false;
        }
        self.undo.push(UndoEdit::Restore(self.shapes.clone()));
        self.shapes.remove(idx);
        self.move_snapshot = None;
        self.move_start_shape = None;
        self.prune_undo();
        true
    }

    pub(crate) fn begin(&mut self, point: Point) -> bool {
        if self.shapes.len() >= MAX_SHAPES {
            return false;
        }
        let kind = match self.tool {
            Tool::Box => ShapeKind::Box {
                start: point,
                end: point,
                style: self.box_style,
            },
            Tool::Arrow => ShapeKind::Arrow {
                start: point,
                end: point,
            },
            Tool::Pen => ShapeKind::Pen {
                points: vec![point],
            },
            Tool::Highlight => ShapeKind::Highlight {
                points: vec![point],
            },
            Tool::Redact => ShapeKind::Redact {
                start: point,
                end: point,
                mode: self.redact_mode,
                strength: self.redact_strength,
            },
            Tool::Select | Tool::Text => return false,
        };
        self.draft = Some(Shape {
            color: self.active_color(),
            stroke_size: self.stroke_size,
            kind,
        });
        true
    }

    pub(crate) fn update(&mut self, point: Point) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        match &mut draft.kind {
            ShapeKind::Box { end, .. }
            | ShapeKind::Arrow { end, .. }
            | ShapeKind::Redact { end, .. } => {
                *end = point;
            }
            ShapeKind::Pen { points } | ShapeKind::Highlight { points } => {
                if points.len() >= MAX_PEN_POINTS {
                    return;
                }
                if let Some(last) = points.last()
                    && (point.x - last.x).hypot(point.y - last.y) < 1.2
                {
                    return;
                }
                points.push(point);
            }
            ShapeKind::Text { .. } => {}
        }
    }

    pub(crate) fn commit(&mut self, minimum_distance: f64) -> CommitResult {
        let Some(draft) = self.draft.take() else {
            return CommitResult::TooSmall;
        };
        let min_dist = minimum_distance.max(0.0);
        let valid = match &draft.kind {
            ShapeKind::Box { start, end, .. } | ShapeKind::Arrow { start, end } => {
                (end.x - start.x).hypot(end.y - start.y) >= min_dist
            }
            ShapeKind::Redact { start, end, .. } => {
                let width = (end.x - start.x).abs();
                let height = (end.y - start.y).abs();
                width >= 1.0 && height >= 1.0 && width.hypot(height) >= min_dist
            }
            ShapeKind::Pen { points } | ShapeKind::Highlight { points } => {
                points.len() >= 2
                    && points
                        .windows(2)
                        .map(|pair| (pair[1].x - pair[0].x).hypot(pair[1].y - pair[0].y))
                        .sum::<f64>()
                        >= min_dist
            }
            ShapeKind::Text { text, .. } => !text.trim().is_empty(),
        };
        if !valid {
            return CommitResult::TooSmall;
        }
        self.shapes.push(draft);
        self.undo.push(UndoEdit::RemoveLast);
        self.prune_undo();
        CommitResult::Added
    }

    pub(crate) fn add_text(&mut self, anchor: Point, text: String) -> CommitResult {
        if self.shapes.len() >= MAX_SHAPES {
            return CommitResult::TooSmall;
        }
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return CommitResult::TooSmall;
        }
        self.shapes.push(Shape {
            color: self.text_color,
            stroke_size: self.stroke_size,
            kind: ShapeKind::Text {
                anchor,
                text: trimmed.to_owned(),
                style: self.text_style,
            },
        });
        self.undo.push(UndoEdit::RemoveLast);
        self.prune_undo();
        CommitResult::Added
    }

    pub(crate) fn cancel_draft(&mut self) -> bool {
        self.draft.take().is_some()
    }

    pub(crate) fn has_draft(&self) -> bool {
        self.draft.is_some()
    }

    pub(crate) fn undo(&mut self) -> bool {
        if self.cancel_draft() {
            return true;
        }
        let Some(edit) = self.undo.pop() else {
            return false;
        };
        match edit {
            UndoEdit::RemoveLast => {
                self.shapes.pop();
                if self.selected.is_some_and(|idx| idx >= self.shapes.len()) {
                    self.selected = None;
                }
            }
            UndoEdit::Restore(shapes) => {
                self.shapes = shapes;
                // Restoring a snapshot can reorder or reinsert shapes at old indices.
                self.selected = None;
                self.move_snapshot = None;
                self.move_start_shape = None;
            }
        }
        true
    }

    pub(crate) fn clear(&mut self) -> bool {
        let changed = !self.shapes.is_empty() || self.draft.is_some();
        if !self.shapes.is_empty() {
            self.undo
                .push(UndoEdit::Restore(std::mem::take(&mut self.shapes)));
            self.prune_undo();
        }
        self.draft = None;
        self.selected = None;
        self.move_snapshot = None;
        self.move_start_shape = None;
        self.preview_text = None;
        changed
    }

    fn shapes(&self, include_draft: bool) -> impl Iterator<Item = &Shape> {
        self.shapes
            .iter()
            .chain(self.draft.iter().filter(move |_| include_draft))
    }

    fn prune_undo(&mut self) {
        let retained_shapes = |undo: &[UndoEdit]| {
            undo.iter()
                .map(|edit| match edit {
                    UndoEdit::RemoveLast => 0,
                    UndoEdit::Restore(shapes) => shapes.len(),
                })
                .sum::<usize>()
        };
        while self.undo.len() > MAX_UNDO_OPERATIONS
            || self.shapes.len() + retained_shapes(&self.undo) > MAX_RETAINED_SHAPES
        {
            self.undo.remove(0);
        }
    }
}

/// Append every committed shape and the current draft to `snapshot`.
/// `display_scale` maps one source-image pixel to snapshot coordinates.
pub(crate) fn append(
    snapshot: &gtk::Snapshot,
    session: &Session,
    source_size: (f64, f64),
    display_scale: f64,
    include_draft: bool,
) {
    let (width, height) = source_size;
    if width <= 0.0 || height <= 0.0 || display_scale <= 0.0 {
        return;
    }
    let bounds = graphene::Rect::new(
        0.0,
        0.0,
        (width * display_scale) as f32,
        (height * display_scale) as f32,
    );
    let cr = snapshot.append_cairo(&bounds);
    let source_stroke = (width.min(height) * 0.005).clamp(4.0, 16.0);
    let base_stroke = (source_stroke * display_scale).max(2.0);
    let min_dim = width.min(height);
    let mut prior_black_rects: Vec<(f64, f64, f64, f64)> = Vec::new();
    for shape in session.shapes(include_draft) {
        let stroke = (base_stroke * shape.stroke_size.scale_factor()).max(1.5);
        draw_shape(
            &cr,
            shape,
            display_scale,
            stroke,
            min_dim,
            source_size,
            session.source_pixels.as_ref(),
            &prior_black_rects,
        );
        if let ShapeKind::Redact {
            start,
            end,
            mode: RedactMode::Black,
            ..
        } = &shape.kind
        {
            prior_black_rects.push((
                start.x.min(end.x).max(0.0),
                start.y.min(end.y).max(0.0),
                start.x.max(end.x).max(0.0),
                start.y.max(end.y).max(0.0),
            ));
        }
    }

    if include_draft {
        // Live clamped text preview using the exact same layout function as export.
        if let Some((anchor, text)) = session.preview_text.as_ref()
            && !text.trim().is_empty()
        {
            draw_text(
                &cr,
                *anchor,
                text.trim(),
                session.text_style,
                session.text_color,
                session.stroke_size,
                display_scale,
                min_dim,
                source_size,
            );
        }

        // Dashed selection outline shown only in preview, never in exported pixels.
        if let Some(idx) = session.selected
            && let Some(shape) = session.shapes.get(idx)
        {
            let (x0, y0, x1, y1) = shape_bounds(shape, source_size);
            let pad = 6.0 * display_scale;
            let sx = x0 * display_scale - pad;
            let sy = y0 * display_scale - pad;
            let sw = ((x1 - x0) * display_scale + pad * 2.0).max(12.0);
            let sh = ((y1 - y0) * display_scale + pad * 2.0).max(12.0);

            let _ = cr.save();
            cr.rectangle(sx, sy, sw, sh);
            cr.set_source_rgba(0.06, 0.16, 0.14, 0.65);
            cr.set_line_width(3.0);
            let _ = cr.stroke();

            cr.rectangle(sx, sy, sw, sh);
            cr.set_dash(&[6.0, 4.0], 0.0);
            cr.set_source_rgba(0.718, 0.898, 0.831, 0.98);
            cr.set_line_width(1.6);
            let _ = cr.stroke();
            let _ = cr.restore();
        }
    }
}

fn shape_tool(kind: &ShapeKind) -> Tool {
    match kind {
        ShapeKind::Box { .. } => Tool::Box,
        ShapeKind::Arrow { .. } => Tool::Arrow,
        ShapeKind::Pen { .. } => Tool::Pen,
        ShapeKind::Highlight { .. } => Tool::Highlight,
        ShapeKind::Redact { .. } => Tool::Redact,
        ShapeKind::Text { .. } => Tool::Text,
    }
}

fn measure_text_extents(text: &str, font_px: f64) -> (f64, f64, f64, f64) {
    // Returns (width, height, x_bearing, y_bearing) matching Cairo's bold Sans layout.
    if let Ok(surface) = cairo::ImageSurface::create(cairo::Format::ARgb32, 1, 1)
        && let Ok(cr) = cairo::Context::new(&surface)
    {
        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        cr.set_font_size(font_px);
        if let Ok(extents) = cr.text_extents(text) {
            return (
                extents.width(),
                extents.height(),
                extents.x_bearing(),
                extents.y_bearing(),
            );
        }
    }
    let width = (text.chars().count().max(1) as f64) * font_px * 0.62;
    (width, font_px * 1.15, 0.0, -font_px * 0.9)
}

fn shape_bounds(shape: &Shape, source_size: (f64, f64)) -> (f64, f64, f64, f64) {
    let source_min_dim = source_size.0.min(source_size.1).max(1.0);
    match &shape.kind {
        ShapeKind::Box { start, end, .. }
        | ShapeKind::Arrow { start, end }
        | ShapeKind::Redact { start, end, .. } => (
            start.x.min(end.x),
            start.y.min(end.y),
            start.x.max(end.x),
            start.y.max(end.y),
        ),
        ShapeKind::Pen { points } | ShapeKind::Highlight { points } => {
            let mut min_x = f64::INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for p in points {
                min_x = min_x.min(p.x);
                min_y = min_y.min(p.y);
                max_x = max_x.max(p.x);
                max_y = max_y.max(p.y);
            }
            if !min_x.is_finite() {
                (0.0, 0.0, 0.0, 0.0)
            } else {
                (min_x, min_y, max_x, max_y)
            }
        }
        ShapeKind::Text { anchor, text, .. } => {
            let font_px =
                (source_min_dim * 0.032).clamp(16.0, 56.0) * shape.stroke_size.scale_factor();
            let (tw, th, _, _) = measure_text_extents(text, font_px);
            let pad_x = font_px * 0.45;
            let pad_y = font_px * 0.28;
            let width = tw + pad_x * 2.0;
            let height = th + pad_y * 2.0;
            let max_x = (source_size.0 - width + pad_x).max(pad_x);
            let max_y = (source_size.1 - height + pad_y).max(pad_y);
            let x = anchor.x.clamp(pad_x, max_x) - pad_x;
            let y = anchor.y.clamp(pad_y, max_y) - pad_y;
            (x, y, x + width, y + height)
        }
    }
}

fn dist_to_segment(point: Point, a: Point, b: Point) -> f64 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= f64::EPSILON {
        return (point.x - a.x).hypot(point.y - a.y);
    }
    let t = (((point.x - a.x) * dx + (point.y - a.y) * dy) / len_sq).clamp(0.0, 1.0);
    let proj_x = a.x + t * dx;
    let proj_y = a.y + t * dy;
    (point.x - proj_x).hypot(point.y - proj_y)
}

fn shape_hit(shape: &Shape, point: Point, source_size: (f64, f64), pad: f64) -> bool {
    let source_min_dim = source_size.0.min(source_size.1).max(1.0);
    let base_stroke = (source_min_dim * 0.005).clamp(4.0, 16.0) * shape.stroke_size.scale_factor();
    match &shape.kind {
        ShapeKind::Box { start, end, .. } => {
            let box_pad = pad + base_stroke * 0.5;
            let x0 = start.x.min(end.x) - box_pad;
            let y0 = start.y.min(end.y) - box_pad;
            let x1 = start.x.max(end.x) + box_pad;
            let y1 = start.y.max(end.y) + box_pad;
            point.x >= x0 && point.x <= x1 && point.y >= y0 && point.y <= y1
        }
        ShapeKind::Redact { start, end, .. } => {
            let x0 = start.x.min(end.x) - pad;
            let y0 = start.y.min(end.y) - pad;
            let x1 = start.x.max(end.x) + pad;
            let y1 = start.y.max(end.y) + pad;
            point.x >= x0 && point.x <= x1 && point.y >= y0 && point.y <= y1
        }
        ShapeKind::Arrow { start, end } => {
            let hit_pad = pad + base_stroke * 0.5;
            if dist_to_segment(point, *start, *end) <= hit_pad {
                return true;
            }
            let dx = end.x - start.x;
            let dy = end.y - start.y;
            let length = dx.hypot(dy);
            if length <= f64::EPSILON {
                return false;
            }
            let angle = dy.atan2(dx);
            let head = (base_stroke * 4.5).min(length * 0.45);
            let wing = std::f64::consts::FRAC_PI_6;
            [
                angle + std::f64::consts::PI - wing,
                angle + std::f64::consts::PI + wing,
            ]
            .into_iter()
            .any(|direction| {
                let tip = Point::new(
                    end.x + head * direction.cos(),
                    end.y + head * direction.sin(),
                );
                dist_to_segment(point, *end, tip) <= hit_pad
            })
        }
        ShapeKind::Pen { points } | ShapeKind::Highlight { points } => {
            let hit_pad = match shape.kind {
                ShapeKind::Highlight { .. } => pad + base_stroke * 2.1,
                _ => pad + base_stroke * 0.5 + 4.0,
            };
            points
                .windows(2)
                .any(|pair| dist_to_segment(point, pair[0], pair[1]) <= hit_pad)
        }
        ShapeKind::Text { .. } => {
            let (x0, y0, x1, y1) = shape_bounds(shape, source_size);
            point.x >= x0 - pad && point.x <= x1 + pad && point.y >= y0 - pad && point.y <= y1 + pad
        }
    }
}

fn translate_shape(shape: &mut Shape, dx: f64, dy: f64, source_size: (f64, f64)) {
    let (img_w, img_h) = source_size;
    let (x0, y0, x1, y1) = shape_bounds(shape, source_size);
    let clamped_dx = dx.clamp(-x0, (img_w - x1).max(-x0));
    let clamped_dy = dy.clamp(-y0, (img_h - y1).max(-y0));

    let shift = |p: &mut Point| {
        p.x += clamped_dx;
        p.y += clamped_dy;
    };

    match &mut shape.kind {
        ShapeKind::Box { start, end, .. }
        | ShapeKind::Arrow { start, end }
        | ShapeKind::Redact { start, end, .. } => {
            shift(start);
            shift(end);
        }
        ShapeKind::Pen { points } | ShapeKind::Highlight { points } => {
            for p in points {
                shift(p);
            }
        }
        ShapeKind::Text { anchor, .. } => {
            let source_min_dim = source_size.0.min(source_size.1).max(1.0);
            let font_px =
                (source_min_dim * 0.032).clamp(16.0, 56.0) * shape.stroke_size.scale_factor();
            let pad_x = font_px * 0.45;
            let pad_y = font_px * 0.28;
            // Re-anchor to the clamped origin before shifting so edge labels have no dead zone.
            anchor.x = x0 + pad_x + clamped_dx;
            anchor.y = y0 + pad_y + clamped_dy;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_shape(
    cr: &cairo::Context,
    shape: &Shape,
    scale: f64,
    stroke: f64,
    source_min_dim: f64,
    source_size: (f64, f64),
    source_pixels: Option<&SourcePixels>,
    prior_black_rects: &[(f64, f64, f64, f64)],
) {
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    let (red, green, blue) = shape.color.rgb();

    match &shape.kind {
        ShapeKind::Box { start, end, style } => {
            let x = (start.x.min(end.x)) * scale;
            let y = (start.y.min(end.y)) * scale;
            let w = (end.x - start.x).abs() * scale;
            let h = (end.y - start.y).abs() * scale;

            if *style == BoxStyle::Fill {
                cr.rectangle(x, y, w, h);
                cr.set_source_rgba(red, green, blue, 0.18);
                let _ = cr.fill();
            }

            cr.rectangle(x, y, w, h);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.92);
            cr.set_line_width(stroke + 3.0);
            let _ = cr.stroke();

            cr.rectangle(x, y, w, h);
            cr.set_source_rgb(red, green, blue);
            cr.set_line_width(stroke);
            let _ = cr.stroke();
        }
        ShapeKind::Arrow { start, end } => {
            let draw_arrow_path = |cr: &cairo::Context| {
                let s = Point::new(start.x * scale, start.y * scale);
                let e = Point::new(end.x * scale, end.y * scale);
                cr.move_to(s.x, s.y);
                cr.line_to(e.x, e.y);

                let dx = e.x - s.x;
                let dy = e.y - s.y;
                let length = dx.hypot(dy);
                if length <= f64::EPSILON {
                    return;
                }
                let angle = dy.atan2(dx);
                let head = (stroke * 4.5).min(length * 0.45);
                let wing = std::f64::consts::FRAC_PI_6;
                for direction in [
                    angle + std::f64::consts::PI - wing,
                    angle + std::f64::consts::PI + wing,
                ] {
                    cr.move_to(e.x, e.y);
                    cr.line_to(e.x + head * direction.cos(), e.y + head * direction.sin());
                }
            };

            draw_arrow_path(cr);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.92);
            cr.set_line_width(stroke + 3.0);
            let _ = cr.stroke();

            draw_arrow_path(cr);
            cr.set_source_rgb(red, green, blue);
            cr.set_line_width(stroke);
            let _ = cr.stroke();
        }
        ShapeKind::Pen { points } => {
            if points.len() < 2 {
                return;
            }
            trace_polyline(cr, points, scale);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.90);
            cr.set_line_width(stroke + 2.5);
            let _ = cr.stroke();

            trace_polyline(cr, points, scale);
            cr.set_source_rgb(red, green, blue);
            cr.set_line_width(stroke);
            let _ = cr.stroke();
        }
        ShapeKind::Highlight { points } => {
            if points.len() < 2 {
                return;
            }
            trace_polyline(cr, points, scale);
            cr.set_line_cap(cairo::LineCap::Butt);
            cr.set_line_join(cairo::LineJoin::Round);
            cr.set_source_rgba(red, green, blue, 0.42);
            cr.set_line_width(stroke * 4.2);
            let _ = cr.stroke();
        }
        ShapeKind::Redact {
            start,
            end,
            mode,
            strength,
        } => {
            draw_redact(
                cr,
                *start,
                *end,
                *mode,
                *strength,
                scale,
                source_min_dim,
                source_pixels,
                prior_black_rects,
            );
        }
        ShapeKind::Text {
            anchor,
            text,
            style,
        } => {
            draw_text(
                cr,
                *anchor,
                text,
                *style,
                shape.color,
                shape.stroke_size,
                scale,
                source_min_dim,
                source_size,
            );
        }
    }
}

fn trace_polyline(cr: &cairo::Context, points: &[Point], scale: f64) {
    let Some(first) = points.first() else {
        return;
    };
    cr.move_to(first.x * scale, first.y * scale);
    for point in &points[1..] {
        cr.line_to(point.x * scale, point.y * scale);
    }
}

fn effective_pixel(
    pixels: &SourcePixels,
    x: usize,
    y: usize,
    prior_black_rects: &[(f64, f64, f64, f64)],
) -> [u8; 4] {
    let fx = x as f64 + 0.5;
    let fy = y as f64 + 0.5;
    for &(x0, y0, x1, y1) in prior_black_rects {
        if fx >= x0 && fx <= x1 && fy >= y0 && fy <= y1 {
            return [15, 23, 42, 255];
        }
    }
    pixels.pixel(x, y)
}

fn fill_black_rect(cr: &cairo::Context, x: f64, y: f64, width: f64, height: f64) {
    let _ = cr.save();
    cr.set_operator(cairo::Operator::Source);
    cr.rectangle(x, y, width, height);
    cr.set_source_rgba(0.059, 0.090, 0.165, 1.0);
    let _ = cr.fill();
    let _ = cr.restore();
}

/// Re-stamp any earlier Black redactions inside `(sx0, sy0, sx1, sy1)` so they stay opaque.
fn restore_black_rects(
    cr: &cairo::Context,
    sx0: f64,
    sy0: f64,
    sx1: f64,
    sy1: f64,
    scale: f64,
    prior_black_rects: &[(f64, f64, f64, f64)],
) {
    for &(bx0, by0, bx1, by1) in prior_black_rects {
        let ix0 = bx0.max(sx0);
        let iy0 = by0.max(sy0);
        let ix1 = bx1.min(sx1);
        let iy1 = by1.min(sy1);
        if ix1 > ix0 && iy1 > iy0 {
            fill_black_rect(
                cr,
                ix0 * scale,
                iy0 * scale,
                (ix1 - ix0) * scale,
                (iy1 - iy0) * scale,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_redact(
    cr: &cairo::Context,
    start: Point,
    end: Point,
    mode: RedactMode,
    strength: RedactStrength,
    scale: f64,
    source_min_dim: f64,
    source_pixels: Option<&SourcePixels>,
    prior_black_rects: &[(f64, f64, f64, f64)],
) {
    let sx0 = start.x.min(end.x).max(0.0);
    let sy0 = start.y.min(end.y).max(0.0);
    let sx1 = start.x.max(end.x).max(0.0);
    let sy1 = start.y.max(end.y).max(0.0);
    let sw = sx1 - sx0;
    let sh = sy1 - sy0;
    if sw < 1.0 || sh < 1.0 {
        return;
    }

    let dx = sx0 * scale;
    let dy = sy0 * scale;
    let dw = sw * scale;
    let dh = sh * scale;

    if mode == RedactMode::Black {
        fill_black_rect(cr, dx, dy, dw, dh);
        return;
    }
    let Some(pixels) = source_pixels else {
        // Fail closed: never leave redacted content uncovered.
        fill_black_rect(cr, dx, dy, dw, dh);
        return;
    };

    let x0 = (sx0.floor() as usize).min(pixels.width - 1);
    let y0 = (sy0.floor() as usize).min(pixels.height - 1);
    let x1 = (sx1.ceil() as usize).clamp(x0 + 1, pixels.width);
    let y1 = (sy1.ceil() as usize).clamp(y0 + 1, pixels.height);
    let rw = x1 - x0;
    let rh = y1 - y0;

    match mode {
        RedactMode::Black => unreachable!(),
        RedactMode::Pixel => {
            draw_pixel_redact(
                cr,
                x0,
                y0,
                x1,
                y1,
                scale,
                source_min_dim,
                strength,
                pixels,
                prior_black_rects,
            );
            restore_black_rects(cr, sx0, sy0, sx1, sy1, scale, prior_black_rects);
        }
        RedactMode::Blur => {
            if !draw_blur_redact(
                cr,
                dx,
                dy,
                dw,
                dh,
                x0,
                y0,
                rw,
                rh,
                scale,
                source_min_dim,
                strength,
                pixels,
                prior_black_rects,
            ) {
                fill_black_rect(cr, dx, dy, dw, dh);
            }
            restore_black_rects(cr, sx0, sy0, sx1, sy1, scale, prior_black_rects);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_pixel_redact(
    cr: &cairo::Context,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    scale: f64,
    source_min_dim: f64,
    strength: RedactStrength,
    pixels: &SourcePixels,
    prior_black_rects: &[(f64, f64, f64, f64)],
) {
    let block_frac = match strength {
        RedactStrength::Soft => 0.012,
        RedactStrength::Strong => 0.024,
    };
    let block = (source_min_dim * block_frac).round().clamp(5.0, 28.0) as usize;
    let _ = cr.save();
    cr.set_operator(cairo::Operator::Source);
    let mut by = y0;
    while by < y1 {
        let by_end = (by + block).min(y1);
        let mut bx = x0;
        while bx < x1 {
            let bx_end = (bx + block).min(x1);
            let mut sum_r = 0_u64;
            let mut sum_g = 0_u64;
            let mut sum_b = 0_u64;
            let mut count = 0_u64;
            for py in by..by_end {
                for px in bx..bx_end {
                    let [r, g, b, _] = effective_pixel(pixels, px, py, prior_black_rects);
                    sum_r += u64::from(r);
                    sum_g += u64::from(g);
                    sum_b += u64::from(b);
                    count += 1;
                }
            }
            let count = count.max(1);
            cr.set_source_rgba(
                (sum_r / count) as f64 / 255.0,
                (sum_g / count) as f64 / 255.0,
                (sum_b / count) as f64 / 255.0,
                1.0,
            );
            cr.rectangle(
                bx as f64 * scale,
                by as f64 * scale,
                (bx_end - bx) as f64 * scale + 0.5,
                (by_end - by) as f64 * scale + 0.5,
            );
            let _ = cr.fill();
            bx = bx_end;
        }
        by = by_end;
    }
    let _ = cr.restore();
}

#[allow(clippy::too_many_arguments)]
fn draw_blur_redact(
    cr: &cairo::Context,
    dx: f64,
    dy: f64,
    dw: f64,
    dh: f64,
    x0: usize,
    y0: usize,
    rw: usize,
    rh: usize,
    scale: f64,
    source_min_dim: f64,
    strength: RedactStrength,
    pixels: &SourcePixels,
    prior_black_rects: &[(f64, f64, f64, f64)],
) -> bool {
    let radius_frac = match strength {
        RedactStrength::Soft => 0.010,
        RedactStrength::Strong => 0.022,
    };
    let source_radius = (source_min_dim * radius_frac).round().clamp(4.0, 24.0);
    // Bound the working blur buffer so large 4K/12MP selections stay fast.
    let max_dim = 512.0_f64;
    let downsample = (rw.max(rh) as f64 / max_dim).max(1.0);
    let bw = ((rw as f64 / downsample).round() as usize).clamp(1, rw);
    let bh = ((rh as f64 / downsample).round() as usize).clamp(1, rh);
    let radius = (source_radius / downsample).round().max(2.0) as usize;
    let y1 = y0 + rh;
    let x1 = x0 + rw;

    let mut buf = vec![0_u8; bw * bh * 4];
    for ry in 0..bh {
        let sy = (y0 + ((ry as f64 + 0.5) * rh as f64 / bh as f64).floor() as usize).min(y1 - 1);
        for rx in 0..bw {
            let sx =
                (x0 + ((rx as f64 + 0.5) * rw as f64 / bw as f64).floor() as usize).min(x1 - 1);
            let [r, g, b, _a] = effective_pixel(pixels, sx, sy, prior_black_rects);
            // Store opaque premultiplied BGRA for Cairo ARgb32 so transparent
            // regions cannot leak underlying detail.
            let idx = (ry * bw + rx) * 4;
            buf[idx] = b;
            buf[idx + 1] = g;
            buf[idx + 2] = r;
            buf[idx + 3] = 255;
        }
    }
    box_blur_bgra(&mut buf, bw, bh, radius);
    box_blur_bgra(&mut buf, bw, bh, radius);
    let Ok(stride) = i32::try_from(bw * 4) else {
        return false;
    };
    let Ok(surface) = cairo::ImageSurface::create_for_data(
        buf,
        cairo::Format::ARgb32,
        bw as i32,
        bh as i32,
        stride,
    ) else {
        return false;
    };
    let _ = cr.save();
    cr.set_operator(cairo::Operator::Source);
    cr.rectangle(dx, dy, dw, dh);
    cr.clip();
    cr.translate(x0 as f64 * scale, y0 as f64 * scale);
    cr.scale(
        (rw as f64 / bw as f64) * scale,
        (rh as f64 / bh as f64) * scale,
    );
    let _ = cr.set_source_surface(&surface, 0.0, 0.0);
    // Clamp edge sampling so upscaling never blends transparent border pixels.
    cr.source().set_extend(cairo::Extend::Pad);
    let _ = cr.paint();
    let _ = cr.restore();
    true
}

/// Sliding-window separable box blur in O(width * height) regardless of radius.
fn box_blur_bgra(buf: &mut [u8], width: usize, height: usize, radius: usize) {
    if width == 0 || height == 0 || radius == 0 {
        return;
    }
    let mut temp = vec![0_u8; buf.len()];

    // Horizontal sliding-window pass.
    for y in 0..height {
        let row = y * width;
        let mut sums = [0_u32; 4];
        let mut count = 0_u32;
        let initial_end = radius.min(width - 1);
        for sx in 0..=initial_end {
            let idx = (row + sx) * 4;
            for c in 0..4 {
                sums[c] += u32::from(buf[idx + c]);
            }
            count += 1;
        }
        for x in 0..width {
            let out = (row + x) * 4;
            for c in 0..4 {
                temp[out + c] = (sums[c] / count) as u8;
            }
            let remove_x = x.checked_sub(radius);
            if let Some(rx) = remove_x {
                let idx = (row + rx) * 4;
                for c in 0..4 {
                    sums[c] -= u32::from(buf[idx + c]);
                }
                count -= 1;
            }
            let add_x = x + radius + 1;
            if add_x < width {
                let idx = (row + add_x) * 4;
                for c in 0..4 {
                    sums[c] += u32::from(buf[idx + c]);
                }
                count += 1;
            }
        }
    }

    // Vertical sliding-window pass.
    for x in 0..width {
        let mut sums = [0_u32; 4];
        let mut count = 0_u32;
        let initial_end = radius.min(height - 1);
        for sy in 0..=initial_end {
            let idx = (sy * width + x) * 4;
            for c in 0..4 {
                sums[c] += u32::from(temp[idx + c]);
            }
            count += 1;
        }
        for y in 0..height {
            let out = (y * width + x) * 4;
            for c in 0..4 {
                buf[out + c] = (sums[c] / count) as u8;
            }
            let remove_y = y.checked_sub(radius);
            if let Some(ry) = remove_y {
                let idx = (ry * width + x) * 4;
                for c in 0..4 {
                    sums[c] -= u32::from(temp[idx + c]);
                }
                count -= 1;
            }
            let add_y = y + radius + 1;
            if add_y < height {
                let idx = (add_y * width + x) * 4;
                for c in 0..4 {
                    sums[c] += u32::from(temp[idx + c]);
                }
                count += 1;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text(
    cr: &cairo::Context,
    anchor: Point,
    text: &str,
    style: TextStyle,
    color: InkColor,
    size: StrokeSize,
    scale: f64,
    source_min_dim: f64,
    source_size: (f64, f64),
) {
    let base_font = (source_min_dim * 0.032).clamp(16.0, 56.0) * size.scale_factor();
    let font_px = (base_font * scale).max(11.0);
    let (red, green, blue) = color.rgb();

    cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
    cr.set_font_size(font_px);
    let Ok(extents) = cr.text_extents(text) else {
        return;
    };

    let pad_x = font_px * 0.45;
    let pad_y = font_px * 0.28;
    let box_w = extents.width() + pad_x * 2.0;
    let box_h = extents.height() + pad_y * 2.0;
    let max_x = (source_size.0 * scale - box_w + pad_x).max(pad_x);
    let max_y = (source_size.1 * scale - box_h + pad_y).max(pad_y);
    let x = (anchor.x * scale).clamp(pad_x, max_x);
    let y = (anchor.y * scale).clamp(pad_y, max_y);
    let text_x = x - extents.x_bearing();
    let text_y = y - extents.y_bearing();

    match style {
        TextStyle::Pill => {
            rounded_rect(cr, x - pad_x, y - pad_y, box_w, box_h, font_px * 0.35);
            if color.luminance() > 0.55 {
                cr.set_source_rgba(0.059, 0.090, 0.165, 0.88);
            } else {
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.92);
            }
            let _ = cr.fill();

            cr.move_to(text_x, text_y);
            cr.set_source_rgb(red, green, blue);
            let _ = cr.show_text(text);
        }
        TextStyle::Plain => {
            cr.move_to(text_x, text_y);
            cr.text_path(text);
            if color.luminance() > 0.55 {
                cr.set_source_rgba(0.059, 0.090, 0.165, 0.85);
            } else {
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.90);
            }
            cr.set_line_width((font_px * 0.16).max(2.0));
            let _ = cr.stroke();

            cr.move_to(text_x, text_y);
            cr.set_source_rgb(red, green, blue);
            let _ = cr.show_text(text);
        }
    }
}

fn rounded_rect(cr: &cairo::Context, x: f64, y: f64, width: f64, height: f64, radius: f64) {
    let r = radius.min(width / 2.0).min(height / 2.0).max(0.0);
    let pi = std::f64::consts::PI;
    cr.new_sub_path();
    cr.arc(x + width - r, y + r, r, -pi / 2.0, 0.0);
    cr.arc(x + width - r, y + height - r, r, 0.0, pi / 2.0);
    cr.arc(x + r, y + height - r, r, pi / 2.0, pi);
    cr.arc(x + r, y + r, r, pi, 3.0 * pi / 2.0);
    cr.close_path();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn session_commits_undoes_and_clears_shapes() {
        let mut session = Session::default();
        assert_eq!(session.status().tool, Tool::Box);
        assert!(session.begin(point(10.0, 10.0)));
        session.update(point(40.0, 30.0));
        assert_eq!(session.commit(3.0), CommitResult::Added);
        assert_eq!(session.status().shape_count, 1);

        session.set_tool(Tool::Arrow);
        assert!(session.begin(point(1.0, 2.0)));
        session.update(point(20.0, 22.0));
        assert_eq!(session.commit(3.0), CommitResult::Added);
        assert_eq!(session.status().shape_count, 2);
        assert!(session.undo());
        assert_eq!(session.status().shape_count, 1);
        assert!(session.clear());
        assert_eq!(session.status().shape_count, 0);
        assert!(session.status().can_undo);
        session.begin(point(2.0, 2.0));
        session.update(point(2.5, 2.5));
        assert_eq!(session.commit(3.0), CommitResult::TooSmall);
        assert!(session.undo(), "clear should be reversible");
        assert_eq!(session.status().shape_count, 1);
        assert!(session.clear());
        assert!(!session.clear());
    }

    #[test]
    fn tiny_and_cancelled_drafts_never_enter_history() {
        let mut session = Session::default();
        session.begin(point(5.0, 5.0));
        session.update(point(6.0, 6.0));
        assert_eq!(session.commit(3.0), CommitResult::TooSmall);
        assert_eq!(session.status().shape_count, 0);

        session.begin(point(5.0, 5.0));
        assert!(session.has_draft());
        assert!(session.cancel_draft());
        assert!(!session.has_draft());
        assert!(!session.cancel_draft());
    }

    #[test]
    fn history_is_bounded() {
        let mut session = Session::default();
        for index in 0..MAX_SHAPES {
            assert!(session.begin(point(index as f64, 0.0)));
            session.update(point(index as f64 + 10.0, 0.0));
            assert_eq!(session.commit(1.0), CommitResult::Added);
        }
        assert_eq!(session.status().shape_count, MAX_SHAPES);
        assert!(!session.begin(point(0.0, 0.0)));
    }

    #[test]
    fn all_tools_draw_visible_pixels() {
        let pixels = SourcePixels::solid(64, 64, [200, 100, 50, 255]);
        let shapes = [
            Shape {
                color: InkColor::Blue,
                stroke_size: StrokeSize::Medium,
                kind: ShapeKind::Box {
                    start: point(8.0, 8.0),
                    end: point(54.0, 48.0),
                    style: BoxStyle::Outline,
                },
            },
            Shape {
                color: InkColor::Red,
                stroke_size: StrokeSize::Medium,
                kind: ShapeKind::Arrow {
                    start: point(8.0, 8.0),
                    end: point(54.0, 48.0),
                },
            },
            Shape {
                color: InkColor::Green,
                stroke_size: StrokeSize::Medium,
                kind: ShapeKind::Pen {
                    points: vec![point(8.0, 12.0), point(24.0, 32.0), point(50.0, 18.0)],
                },
            },
            Shape {
                color: InkColor::Yellow,
                stroke_size: StrokeSize::Large,
                kind: ShapeKind::Highlight {
                    points: vec![point(8.0, 32.0), point(52.0, 32.0)],
                },
            },
            Shape {
                color: InkColor::Ink,
                stroke_size: StrokeSize::Medium,
                kind: ShapeKind::Redact {
                    start: point(10.0, 10.0),
                    end: point(46.0, 40.0),
                    mode: RedactMode::Pixel,
                    strength: RedactStrength::Strong,
                },
            },
            Shape {
                color: InkColor::Ink,
                stroke_size: StrokeSize::Medium,
                kind: ShapeKind::Redact {
                    start: point(10.0, 10.0),
                    end: point(46.0, 40.0),
                    mode: RedactMode::Blur,
                    strength: RedactStrength::Soft,
                },
            },
            Shape {
                color: InkColor::White,
                stroke_size: StrokeSize::Medium,
                kind: ShapeKind::Text {
                    anchor: point(12.0, 20.0),
                    text: "Hi".into(),
                    style: TextStyle::Pill,
                },
            },
        ];

        for shape in &shapes {
            let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 64, 64).unwrap();
            let cr = cairo::Context::new(&surface).unwrap();
            draw_shape(&cr, shape, 1.0, 4.0, 64.0, (64.0, 64.0), Some(&pixels), &[]);
            drop(cr);
            surface.flush();
            assert!(
                surface.data().unwrap().iter().any(|byte| *byte != 0),
                "{shape:?} should produce non-transparent pixels"
            );
        }
    }

    #[test]
    fn select_move_restyle_and_delete_are_undoable() {
        let mut session = Session::default();
        assert!(session.begin(point(10.0, 10.0)));
        session.update(point(40.0, 40.0));
        assert_eq!(session.commit(3.0), CommitResult::Added);

        session.set_tool(Tool::Select);
        assert!(session.begin_select(point(25.0, 25.0), (200.0, 200.0), 6.0));
        assert_eq!(session.status().selected, Some(0));

        session.move_selected(20.0, 10.0, (200.0, 200.0));
        session.end_move();
        if let ShapeKind::Box { start, end, .. } = session.shapes[0].kind {
            assert_eq!(start, point(30.0, 20.0));
            assert_eq!(end, point(60.0, 50.0));
        } else {
            panic!("expected Box");
        }

        // Restyle selected shape directly.
        session.set_color(InkColor::Blue);
        assert_eq!(session.shapes[0].color, InkColor::Blue);
        assert!(session.undo());
        assert_eq!(session.shapes[0].color, InkColor::Red);

        // Undo move.
        assert!(session.undo());
        if let ShapeKind::Box { start, .. } = session.shapes[0].kind {
            assert_eq!(start, point(10.0, 10.0));
        }

        // Delete selected and undo delete.
        assert!(session.begin_select(point(20.0, 20.0), (200.0, 200.0), 6.0));
        assert!(session.delete_selected());
        assert_eq!(session.status().shape_count, 0);
        assert_eq!(session.status().selected, None);
        assert!(session.undo());
        assert_eq!(session.status().shape_count, 1);
        assert_eq!(session.status().selected, None);
    }

    #[test]
    fn overlapping_blur_and_pixel_preserve_prior_black_redaction() {
        let pixels = SourcePixels::solid(64, 64, [255, 255, 255, 255]);
        let black_rect = (16.0, 16.0, 40.0, 40.0);
        for mode in [RedactMode::Pixel, RedactMode::Blur] {
            let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 64, 64).unwrap();
            let cr = cairo::Context::new(&surface).unwrap();
            draw_redact(
                &cr,
                point(8.0, 8.0),
                point(56.0, 56.0),
                mode,
                RedactStrength::Strong,
                1.0,
                64.0,
                Some(&pixels),
                &[black_rect],
            );
            drop(cr);
            surface.flush();
            let stride = surface.stride() as usize;
            let data = surface.data().unwrap();
            let idx = 28 * stride + 28 * 4;
            // Inside the prior Black redaction must remain dark (#0f172a -> B=42, G=23, R=15).
            assert!(
                data[idx + 2] < 40 && data[idx + 1] < 40 && data[idx] < 60 && data[idx + 3] == 255,
                "{mode:?} should preserve prior Black redaction instead of exposing source pixels"
            );
        }
    }

    #[test]
    fn missing_source_pixels_fails_closed_for_redact() {
        let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 64, 64).unwrap();
        let cr = cairo::Context::new(&surface).unwrap();
        draw_redact(
            &cr,
            point(8.0, 8.0),
            point(48.0, 48.0),
            RedactMode::Blur,
            RedactStrength::Strong,
            1.0,
            64.0,
            None,
            &[],
        );
        drop(cr);
        surface.flush();
        let stride = surface.stride() as usize;
        let data = surface.data().unwrap();
        let idx = 24 * stride + 24 * 4;
        assert_eq!(
            data[idx + 3],
            255,
            "missing pixels must still paint opaque black"
        );
        assert!(data[idx + 2] < 30 && data[idx + 1] < 30);
    }

    #[test]
    fn highlight_never_stays_on_hidden_small_stroke() {
        let mut session = Session::default();
        session.set_stroke_size(StrokeSize::Small);
        session.set_tool(Tool::Highlight);
        assert_eq!(session.status().stroke_size, StrokeSize::Medium);
        session.step_stroke_size(-1);
        assert_eq!(session.status().stroke_size, StrokeSize::Medium);
    }

    #[test]
    fn redact_defaults_to_black_and_rejects_flat_drags() {
        let mut session = Session::default();
        assert_eq!(session.status().redact_mode, RedactMode::Black);
        session.set_tool(Tool::Redact);
        assert!(session.begin(point(10.0, 10.0)));
        session.update(point(80.0, 10.0));
        assert_eq!(session.commit(3.0), CommitResult::TooSmall);
        assert_eq!(session.status().shape_count, 0);
    }

    #[test]
    fn style_changes_apply_to_new_shapes_only() {
        let mut session = Session::default();
        assert_eq!(session.status().color, InkColor::Red);
        assert_eq!(session.status().stroke_size, StrokeSize::Medium);
        assert_eq!(session.status().box_style, BoxStyle::Outline);

        assert!(session.begin(point(2.0, 2.0)));
        session.update(point(20.0, 20.0));
        assert_eq!(session.commit(3.0), CommitResult::Added);

        session.set_color(InkColor::Green);
        session.set_stroke_size(StrokeSize::Large);
        session.set_box_style(BoxStyle::Fill);
        assert!(session.begin(point(4.0, 4.0)));
        session.update(point(30.0, 30.0));
        assert_eq!(session.commit(3.0), CommitResult::Added);

        let shapes: Vec<_> = session.shapes(false).collect();
        assert_eq!(shapes.len(), 2);
        assert_eq!(shapes[0].color, InkColor::Red);
        assert_eq!(shapes[0].stroke_size, StrokeSize::Medium);
        assert!(matches!(
            shapes[0].kind,
            ShapeKind::Box {
                style: BoxStyle::Outline,
                ..
            }
        ));
        assert_eq!(shapes[1].color, InkColor::Green);
        assert_eq!(shapes[1].stroke_size, StrokeSize::Large);
        assert!(matches!(
            shapes[1].kind,
            ShapeKind::Box {
                style: BoxStyle::Fill,
                ..
            }
        ));
    }

    #[test]
    fn tool_stays_selected_after_commit_for_repeated_use() {
        let mut session = Session::default();
        session.set_tool(Tool::Arrow);
        for offset in [0.0, 20.0] {
            assert!(session.begin(point(offset, offset)));
            session.update(point(offset + 15.0, offset + 15.0));
            assert_eq!(session.commit(3.0), CommitResult::Added);
            assert_eq!(session.status().tool, Tool::Arrow);
        }
        assert_eq!(session.status().shape_count, 2);
    }
}

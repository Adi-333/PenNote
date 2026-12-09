use eframe::egui;
use printpdf::*;
use std::fs::File;
use std::io::BufWriter;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const A4_WIDTH_MM: f32 = 210.0;
const A4_HEIGHT_MM: f32 = 297.0;

const PX_PER_MM: f32 = 3.0;
const PAGE_WIDTH: f32 = A4_WIDTH_MM * PX_PER_MM;
const PAGE_HEIGHT: f32 = A4_HEIGHT_MM * PX_PER_MM;
const PAGE_GAP: f32 = 24.0;
const GRID_SPACING: f32 = 15.0;
const GRID_COLOR: egui::Color32 = egui::Color32::from_rgb(228, 232, 238);

#[derive(Clone)]
struct Stroke {
    points: Vec<egui::Pos2>,
    color: egui::Color32,
    thickness: f32,
}

#[derive(Default)]
struct Page {
    strokes: Vec<Stroke>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct DraftStroke {
    points: Vec<[f32; 2]>,
    color: [u8; 4],
    thickness: f32,
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct DraftPage {
    #[serde(default)]
    strokes: Vec<DraftStroke>,
}

fn default_show_grid() -> bool {
    true
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Draft {
    version: u32,
    pages: Vec<DraftPage>,
    current_color: [u8; 4],
    current_thickness: f32,
    zoom: f32,
    pan_offset: [f32; 2],
    layout_horizontal: bool,
    page_rotation: f32,
    last_written_page: Option<usize>,
    #[serde(default = "default_show_grid")]
    show_grid: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LayoutDirection {
    Vertical,
    Horizontal,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Pen,
    Eraser,
}

struct PenNoteApp {
    pages: Vec<Page>,
    active_page: usize,
    active_stroke: Option<(usize, Stroke)>,
    current_color: egui::Color32,
    current_thickness: f32,
    zoom: f32,
    pan_offset: egui::Vec2,
    canvas_rect: egui::Rect,
    layout_direction: LayoutDirection,
    status_msg: String,
    temp_status: Option<(String, Instant)>,
    zoom_anchor: Option<egui::Pos2>,
    zoom_start_zoom: f32,
    page_rotation: f32,
    confirm_quit: bool,
    allow_close: bool,
    last_written_page: Option<usize>,
    draft_path: Option<std::path::PathBuf>,
    dirty: bool,
    show_grid: bool,
    tool: Tool,
    tool_before_eraser_hold: Option<Tool>,
    pen_eraser_tool_active: bool,
    pen_eraser_active: Arc<AtomicBool>,
}

impl Default for PenNoteApp {
    fn default() -> Self {
        Self {
            pages: vec![Page::default()],
            active_page: 0,
            active_stroke: None,
            current_color: egui::Color32::from_rgb(20, 20, 25),
            current_thickness: 2.0,
            zoom: 1.0,
            pan_offset: egui::Vec2::ZERO,
            canvas_rect: egui::Rect::ZERO,
            layout_direction: LayoutDirection::Vertical,
            status_msg: String::from("Ready"),
            temp_status: None,
            zoom_anchor: None,
            zoom_start_zoom: 1.0,
            page_rotation: 0.0,
            confirm_quit: false,
            allow_close: false,
            last_written_page: None,
            draft_path: None,
            dirty: false,
            show_grid: true,
            tool: Tool::Pen,
            tool_before_eraser_hold: None,
            pen_eraser_tool_active: false,
            pen_eraser_active: Arc::new(AtomicBool::new(false)),
        }
    }
}

fn rotate_vec(v: egui::Vec2, degrees: f32) -> egui::Vec2 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    egui::vec2(cos * v.x - sin * v.y, sin * v.x + cos * v.y)
}

fn rotated_page_size(degrees: f32, zoom: f32) -> egui::Vec2 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    egui::vec2(
        PAGE_WIDTH * cos.abs() + PAGE_HEIGHT * sin.abs(),
        PAGE_WIDTH * sin.abs() + PAGE_HEIGHT * cos.abs(),
    ) * zoom
}

impl PenNoteApp {
    fn erase_at(&mut self, page_idx: usize, pos: egui::Pos2, radius: f32) -> bool {
        let page = &mut self.pages[page_idx];
        let before = page.strokes.len();
        page.strokes.retain(|stroke| {
            let hit_radius = radius + stroke.thickness * 0.5;
            !stroke.points.iter().any(|p| p.distance(pos) <= hit_radius)
        });
        let removed = before != page.strokes.len();
        if removed {
            self.dirty = true;
            self.last_written_page = Some(page_idx);
        }
        removed
    }

    fn export_pdf(&self, path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
        let (doc, page1, layer1) = PdfDocument::new(
            "PenNote Export",
            Mm(A4_WIDTH_MM),
            Mm(A4_HEIGHT_MM),
            "Layer 1",
        );

        let grid_color = Color::Rgb(Rgb::new(
            GRID_COLOR.r() as f32 / 255.0,
            GRID_COLOR.g() as f32 / 255.0,
            GRID_COLOR.b() as f32 / 255.0,
            None,
        ));
        let grid_thickness = (1.0 / PX_PER_MM) * 2.83465;
        let cols = (PAGE_WIDTH / GRID_SPACING).ceil() as usize;
        let rows = (PAGE_HEIGHT / GRID_SPACING).ceil() as usize;

        for (idx, page) in self.pages.iter().enumerate() {
            let current_layer = if idx == 0 {
                doc.get_page(page1).get_layer(layer1)
            } else {
                let (p, l) = doc.add_page(Mm(A4_WIDTH_MM), Mm(A4_HEIGHT_MM), "Layer 1");
                doc.get_page(p).get_layer(l)
            };

            if self.show_grid {
                current_layer.set_outline_color(grid_color.clone());
                current_layer.set_outline_thickness(grid_thickness);

                let bottom_mm = A4_HEIGHT_MM - PAGE_HEIGHT / PX_PER_MM;
                for i in 0..=cols {
                    let x_mm = (i as f32 * GRID_SPACING).min(PAGE_WIDTH) / PX_PER_MM;
                    current_layer.add_line(Line {
                        points: vec![
                            (Point::new(Mm(x_mm), Mm(A4_HEIGHT_MM)), false),
                            (Point::new(Mm(x_mm), Mm(bottom_mm)), false),
                        ],
                        is_closed: false,
                    });
                }
                for j in 0..=rows {
                    let y_mm =
                        A4_HEIGHT_MM - (j as f32 * GRID_SPACING).min(PAGE_HEIGHT) / PX_PER_MM;
                    current_layer.add_line(Line {
                        points: vec![
                            (Point::new(Mm(0.0), Mm(y_mm)), false),
                            (Point::new(Mm(A4_WIDTH_MM), Mm(y_mm)), false),
                        ],
                        is_closed: false,
                    });
                }
            }

            for stroke in &page.strokes {
                if stroke.points.len() < 2 {
                    continue;
                }

                let r = stroke.color.r() as f32 / 255.0;
                let g = stroke.color.g() as f32 / 255.0;
                let b = stroke.color.b() as f32 / 255.0;
                current_layer.set_outline_color(Color::Rgb(Rgb::new(r, g, b, None)));

                let thickness_mm = stroke.thickness / PX_PER_MM;
                current_layer.set_outline_thickness(thickness_mm * 2.83465);

                let pdf_points: Vec<(Point, bool)> = stroke
                    .points
                    .iter()
                    .map(|p| {
                        let x_mm = p.x / PX_PER_MM;
                        let y_mm = A4_HEIGHT_MM - (p.y / PX_PER_MM);
                        (Point::new(Mm(x_mm), Mm(y_mm)), false)
                    })
                    .collect();

                let line = Line {
                    points: pdf_points,
                    is_closed: false,
                };

                current_layer.add_line(line);
            }
        }

        let file = File::create(path)?;
        doc.save(&mut BufWriter::new(file))?;
        Ok(())
    }

    fn save_pdf_dialog(&mut self) -> bool {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Save PDF")
            .set_file_name("pennote_export.pdf")
            .add_filter("PDF", &["pdf"])
            .save_file()
        {
            match self.export_pdf(&path) {
                Ok(_) => {
                    self.status_msg = format!("Saved to {}", path.display());
                    true
                }
                Err(e) => {
                    self.status_msg = format!("Export error: {}", e);
                    false
                }
            }
        } else {
            self.status_msg = "Save canceled".into();
            false
        }
    }

    fn to_draft(&self) -> Draft {
        Draft {
            version: 1,
            pages: self
                .pages
                .iter()
                .map(|page| DraftPage {
                    strokes: page
                        .strokes
                        .iter()
                        .map(|stroke| DraftStroke {
                            points: stroke.points.iter().map(|p| [p.x, p.y]).collect(),
                            color: stroke.color.to_array(),
                            thickness: stroke.thickness,
                        })
                        .collect(),
                })
                .collect(),
            current_color: self.current_color.to_array(),
            current_thickness: self.current_thickness,
            zoom: self.zoom,
            pan_offset: [self.pan_offset.x, self.pan_offset.y],
            layout_horizontal: self.layout_direction == LayoutDirection::Horizontal,
            page_rotation: self.page_rotation,
            last_written_page: self.last_written_page,
            show_grid: self.show_grid,
        }
    }

    fn apply_draft(&mut self, draft: Draft) {
        let mut pages: Vec<Page> = draft
            .pages
            .into_iter()
            .map(|page| Page {
                strokes: page
                    .strokes
                    .into_iter()
                    .map(|stroke| Stroke {
                        points: stroke
                            .points
                            .into_iter()
                            .map(|[x, y]| egui::pos2(x, y))
                            .collect(),
                        color: egui::Color32::from_rgba_premultiplied(
                            stroke.color[0],
                            stroke.color[1],
                            stroke.color[2],
                            stroke.color[3],
                        ),
                        thickness: stroke.thickness,
                    })
                    .collect(),
            })
            .collect();
        if pages.is_empty() {
            pages.push(Page::default());
        }

        self.pages = pages;
        self.current_color = egui::Color32::from_rgba_premultiplied(
            draft.current_color[0],
            draft.current_color[1],
            draft.current_color[2],
            draft.current_color[3],
        );
        self.current_thickness = draft.current_thickness;
        self.zoom = draft.zoom.clamp(0.25, 4.0);
        self.pan_offset = egui::vec2(draft.pan_offset[0], draft.pan_offset[1]);
        self.layout_direction = if draft.layout_horizontal {
            LayoutDirection::Horizontal
        } else {
            LayoutDirection::Vertical
        };
        self.page_rotation = draft.page_rotation;
        self.last_written_page = draft.last_written_page;
        self.show_grid = draft.show_grid;
        self.active_page = self
            .last_written_page
            .unwrap_or(0)
            .min(self.pages.len() - 1);
        self.active_stroke = None;
    }

    fn save_draft_to(&mut self, path: &std::path::Path) -> Result<(), String> {
        let draft = self.to_draft();
        let json = serde_json::to_string_pretty(&draft).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())?;
        self.draft_path = Some(path.to_path_buf());
        self.dirty = false;
        self.status_msg = format!("Draft saved to {}", path.display());
        Ok(())
    }

    fn save_draft(&mut self) -> bool {
        if let Some(path) = self.draft_path.clone() {
            match self.save_draft_to(&path) {
                Ok(()) => return true,
                Err(e) => {
                    self.status_msg = format!("Save error: {}", e);
                    return false;
                }
            }
        }
        self.save_draft_dialog()
    }

    fn save_draft_dialog(&mut self) -> bool {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Save Draft")
            .add_filter("PenNote Draft", &["pennote"]);
        let file_name = self
            .draft_path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("untitled.pennote");
        dialog = dialog.set_file_name(file_name);

        if let Some(path) = dialog.save_file() {
            match self.save_draft_to(&path) {
                Ok(()) => true,
                Err(e) => {
                    self.status_msg = format!("Save error: {}", e);
                    false
                }
            }
        } else {
            self.status_msg = "Save canceled".into();
            false
        }
    }

    fn load_draft_dialog(&mut self) -> bool {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Open Draft")
            .add_filter("PenNote Draft", &["pennote"])
            .pick_file()
        else {
            self.status_msg = "Open canceled".into();
            return false;
        };

        match std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| serde_json::from_str::<Draft>(&text).map_err(|e| e.to_string()))
        {
            Ok(draft) => {
                self.apply_draft(draft);
                self.draft_path = Some(path.clone());
                self.dirty = false;
                let message = format!("Loaded draft from {}", path.display());
                self.status_msg = message.clone();
                self.temp_status = Some((message, Instant::now() + Duration::from_secs(3)));
                true
            }
            Err(e) => {
                self.status_msg = format!("Load error: {}", e);
                false
            }
        }
    }

    fn undo(&mut self) {
        self.active_stroke = None;
        if let Some(last_non_empty) = self.pages.iter_mut().rev().find(|p| !p.strokes.is_empty()) {
            last_non_empty.strokes.pop();
            self.dirty = true;
            self.status_msg = "Undid last stroke".into();
        } else {
            self.status_msg = "Nothing to undo".into();
        }
    }

    fn set_zoom_around(&mut self, new_zoom: f32, anchor_screen: egui::Pos2) {
        let old_zoom = self.zoom.clamp(0.25, 4.0);
        let new_zoom = new_zoom.clamp(0.25, 4.0);
        let delta = (new_zoom - old_zoom).abs();
        let rel = delta / old_zoom.max(0.001);
        if delta < 0.003 && rel < 0.003 {
            return;
        }
        let canvas = if self.canvas_rect.width() > 0.0 && self.canvas_rect.height() > 0.0 {
            self.canvas_rect
        } else {
            self.zoom = new_zoom;
            return;
        };
        let center = canvas.center();
        let layout_origin = match self.layout_direction {
            LayoutDirection::Vertical => egui::vec2(0.0, canvas.top() - center.y),
            LayoutDirection::Horizontal => egui::vec2(canvas.left() - center.x, 0.0),
        };
        let scale = new_zoom / old_zoom;
        let anchor = anchor_screen - center - layout_origin;
        self.pan_offset = anchor * (1.0 - scale) + self.pan_offset * scale;
        self.zoom = new_zoom;
    }

    fn reposition_to_last_written(&mut self) {
        let page_idx = self.last_written_page.unwrap_or(0).min(self.pages.len().saturating_sub(1));
        let Some(canvas) = (self.canvas_rect.width() > 0.0).then_some(self.canvas_rect) else {
            self.status_msg = "Canvas not ready".into();
            return;
        };

        let zoom = self.zoom;
        let gap = PAGE_GAP * zoom;
        let mut cursor = match self.layout_direction {
            LayoutDirection::Vertical => canvas.top() + gap,
            LayoutDirection::Horizontal => canvas.left() + gap,
        };

        let mut target_base_center = None;
        for idx in 0..self.pages.len() {
            let size = rotated_page_size(self.page_rotation, zoom);
            let base_center = match self.layout_direction {
                LayoutDirection::Vertical => egui::pos2(canvas.center().x, cursor),
                LayoutDirection::Horizontal => egui::pos2(cursor, canvas.center().y),
            };
            if idx == page_idx {
                target_base_center = Some(base_center);
                break;
            }
            match self.layout_direction {
                LayoutDirection::Vertical => cursor += size.y + gap,
                LayoutDirection::Horizontal => cursor += size.x + gap,
            }
        }

        if let Some(base_center) = target_base_center {
            self.pan_offset = canvas.center() - base_center;
            self.active_page = page_idx;
            self.status_msg = if self.last_written_page.is_some() {
                format!("Repositioned to Page {}", page_idx + 1)
            } else {
                "Repositioned to Page 1".into()
            };
        } else {
            self.status_msg = "Page not found".into();
        }
    }

    fn show_pages(&mut self, ui: &mut egui::Ui, navigating: bool) {
        let zoom = self.zoom;
        let pan_offset = self.pan_offset;
        let gap = PAGE_GAP * zoom;
        let viewport = ui.available_rect_before_wrap();
        self.canvas_rect = viewport;
        let layout = self.layout_direction;
        let mut cursor = match layout {
            LayoutDirection::Vertical => viewport.top() + gap,
            LayoutDirection::Horizontal => viewport.left() + gap,
        };

        let mut auto_add_page = false;

        for page_idx in 0..self.pages.len() {
            let rotation = self.page_rotation;
            let size = rotated_page_size(rotation, zoom);
            let base_center = match layout {
                LayoutDirection::Vertical => egui::pos2(viewport.center().x, cursor),
                LayoutDirection::Horizontal => egui::pos2(cursor, viewport.center().y),
            };
            let rect = egui::Rect::from_center_size(base_center + pan_offset, size);
            let response = ui.interact(rect, ui.id().with(("page", page_idx)), egui::Sense::drag());
            match layout {
                LayoutDirection::Vertical => cursor += size.y + gap,
                LayoutDirection::Horizontal => cursor += size.x + gap,
            }

            let center = rect.center();
            let page_center = egui::vec2(PAGE_WIDTH * 0.5, PAGE_HEIGHT * 0.5);
            let to_screen = |p: egui::Vec2| center + rotate_vec((p - page_center) * zoom, rotation);
            let to_local = |pos: egui::Pos2| {
                let p = page_center + rotate_vec((pos - center) / zoom, -rotation);
                egui::pos2(p.x, p.y)
            };
            let in_page =
                |p: egui::Pos2| p.x >= 0.0 && p.x <= PAGE_WIDTH && p.y >= 0.0 && p.y <= PAGE_HEIGHT;
            let paint_stroke = |painter: &egui::Painter, stroke: &Stroke| {
                let screen_pts: Vec<egui::Pos2> = stroke
                    .points
                    .iter()
                    .map(|p| to_screen(p.to_vec2()))
                    .collect();
                let Some(first) = screen_pts.first() else {
                    return;
                };
                let width = stroke.thickness * zoom;
                painter.add(egui::Shape::line(
                    screen_pts.clone(),
                    egui::Stroke::new(width, stroke.color),
                ));
                for point in std::iter::once(first).chain(screen_pts.last()) {
                    painter.add(egui::Shape::circle_filled(
                        *point,
                        width * 0.5,
                        stroke.color,
                    ));
                }
            };

            let painter = ui.painter_at(rect);

            let border_color = if page_idx == self.active_page {
                egui::Color32::from_rgb(120, 170, 255)
            } else {
                egui::Color32::from_rgb(180, 180, 180)
            };
            let corners = [
                egui::vec2(0.0, 0.0),
                egui::vec2(PAGE_WIDTH, 0.0),
                egui::vec2(PAGE_WIDTH, PAGE_HEIGHT),
                egui::vec2(0.0, PAGE_HEIGHT),
            ];
            let polygon: Vec<egui::Pos2> =
                corners.iter().map(|&corner| to_screen(corner)).collect();
            painter.add(egui::Shape::convex_polygon(
                polygon,
                egui::Color32::WHITE,
                egui::Stroke::new(1.0, border_color),
            ));

            if self.show_grid {
                let grid_stroke = egui::Stroke::new(1.0, GRID_COLOR);
                let cols = (PAGE_WIDTH / GRID_SPACING).ceil() as usize;
                let rows = (PAGE_HEIGHT / GRID_SPACING).ceil() as usize;
                let mut grid_shapes = Vec::with_capacity(cols + rows + 2);
                for i in 0..=cols {
                    let x = (i as f32 * GRID_SPACING).min(PAGE_WIDTH);
                    grid_shapes.push(egui::Shape::line_segment(
                        [
                            to_screen(egui::vec2(x, 0.0)),
                            to_screen(egui::vec2(x, PAGE_HEIGHT)),
                        ],
                        grid_stroke,
                    ));
                }
                for j in 0..=rows {
                    let y = (j as f32 * GRID_SPACING).min(PAGE_HEIGHT);
                    grid_shapes.push(egui::Shape::line_segment(
                        [
                            to_screen(egui::vec2(0.0, y)),
                            to_screen(egui::vec2(PAGE_WIDTH, y)),
                        ],
                        grid_stroke,
                    ));
                }
                painter.extend(grid_shapes);
            }

            painter.text(
                to_screen(egui::vec2(PAGE_WIDTH - 12.0, PAGE_HEIGHT - 10.0)),
                egui::Align2::RIGHT_BOTTOM,
                format!("Page {}", page_idx + 1),
                egui::FontId::proportional(11.0),
                egui::Color32::from_gray(160),
            );

            let eraser_radius = (self.current_thickness * 2.5).max(6.0);
            if !navigating && response.drag_started() {
                self.active_page = page_idx;
                if let Some(pos) = response.interact_pointer_pos()
                    && let local_pos = to_local(pos)
                    && in_page(local_pos)
                {
                    match self.tool {
                        Tool::Pen => {
                            self.active_stroke = Some((
                                page_idx,
                                Stroke {
                                    points: vec![local_pos],
                                    color: self.current_color,
                                    thickness: self.current_thickness,
                                },
                            ));
                        }
                        Tool::Eraser => {
                            self.erase_at(page_idx, local_pos, eraser_radius);
                        }
                    }
                }
            } else if !navigating
                && response.clicked()
                && self.active_stroke.is_none()
                && let Some(pos) = response.interact_pointer_pos()
                && let local_pos = to_local(pos)
                && in_page(local_pos)
            {
                self.active_page = page_idx;
                match self.tool {
                    Tool::Pen => {
                        let p = local_pos;
                        self.pages[page_idx].strokes.push(Stroke {
                            points: vec![p, egui::pos2(p.x + 0.01, p.y + 0.01)],
                            color: self.current_color,
                            thickness: self.current_thickness,
                        });
                        self.last_written_page = Some(page_idx);
                        self.dirty = true;
                        if page_idx == self.pages.len() - 1 {
                            auto_add_page = true;
                        }
                    }
                    Tool::Eraser => {
                        self.erase_at(page_idx, local_pos, eraser_radius);
                    }
                }
            } else if !navigating
                && response.dragged()
                && let Some(pos) = response.interact_pointer_pos()
            {
                let local_pos = to_local(pos);
                match self.tool {
                    Tool::Pen => {
                        if let Some((active_idx, ref mut stroke)) = self.active_stroke
                            && active_idx == page_idx
                            && in_page(local_pos)
                            && stroke
                                .points
                                .last()
                                .is_none_or(|last| last.distance(local_pos) > 0.5)
                        {
                            stroke.points.push(local_pos);
                        }
                    }
                    Tool::Eraser => {
                        if in_page(local_pos) {
                            self.erase_at(page_idx, local_pos, eraser_radius);
                        }
                    }
                }
            } else if !navigating
                && (response.drag_stopped() || response.clicked())
                && let Some((active_idx, mut stroke)) = self.active_stroke.take()
                && active_idx == page_idx
                && !stroke.points.is_empty()
            {
                if stroke.points.len() == 1 {
                    let p = stroke.points[0];
                    stroke.points.push(egui::pos2(p.x + 0.01, p.y + 0.01));
                }
                self.pages[page_idx].strokes.push(stroke);
                self.last_written_page = Some(page_idx);
                self.dirty = true;
                if page_idx == self.pages.len() - 1 {
                    auto_add_page = true;
                }
            }

            for stroke in &self.pages[page_idx].strokes {
                paint_stroke(&painter, stroke);
            }

            if let Some((active_idx, ref stroke)) = self.active_stroke
                && active_idx == page_idx
            {
                paint_stroke(&painter, stroke);
            }

            if !navigating
                && let Some(pos) = response
                    .hover_pos()
                    .or_else(|| response.interact_pointer_pos())
                && in_page(to_local(pos))
            {
                ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                match self.tool {
                    Tool::Pen => {
                        let radius = (self.current_thickness * zoom * 0.5).max(1.0);
                        painter.circle(
                            pos,
                            radius,
                            egui::Color32::TRANSPARENT,
                            egui::Stroke::new(1.0, self.current_color),
                        );
                    }
                    Tool::Eraser => {
                        let radius = eraser_radius * zoom;
                        painter.circle(
                            pos,
                            radius,
                            egui::Color32::from_rgba_unmultiplied(255, 120, 120, 20),
                            egui::Stroke::new(1.0, egui::Color32::from_rgb(200, 80, 80)),
                        );
                    }
                }
            }
        }

        if auto_add_page {
            self.pages.push(Page::default());
        }
    }
}

impl eframe::App for PenNoteApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some((message, deadline)) = self.temp_status.clone() {
            let now = Instant::now();
            if now >= deadline {
                if self.status_msg == message {
                    self.status_msg.clear();
                }
                self.temp_status = None;
            } else {
                ctx.request_repaint_after(deadline - now);
            }
        }

        let close_requested = ctx.input(|i| i.viewport().close_requested());
        if close_requested && !self.allow_close && self.dirty {
            self.confirm_quit = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }

        let undo_shortcut = ctx.input(|i| {
            let modifiers = i.modifiers;
            (modifiers.ctrl || modifiers.command) && i.key_pressed(egui::Key::Z) && !modifiers.shift
        });
        if undo_shortcut {
            self.undo();
        }

        let save_shortcut = ctx.input(|i| {
            let modifiers = i.modifiers;
            (modifiers.ctrl || modifiers.command) && i.key_pressed(egui::Key::S)
        });
        if save_shortcut {
            self.save_draft();
        }

        let open_shortcut = ctx.input(|i| {
            let modifiers = i.modifiers;
            (modifiers.ctrl || modifiers.command) && i.key_pressed(egui::Key::O)
        });
        if open_shortcut {
            self.load_draft_dialog();
        }

        let eraser_toggle = ctx.input(|i| i.key_pressed(egui::Key::E) && !i.modifiers.ctrl && !i.modifiers.command && !i.modifiers.alt);
        if eraser_toggle {
            self.tool = match self.tool {
                Tool::Pen => {
                    self.status_msg = "Eraser".into();
                    Tool::Eraser
                }
                Tool::Eraser => {
                    self.status_msg = "Pen".into();
                    Tool::Pen
                }
            };
            self.active_stroke = None;
        }

        ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::Space);
        });
        let space_down = ctx.input(|i| i.key_down(egui::Key::Space));
        let ctrl_down = ctx.input(|i| i.modifiers.ctrl || i.modifiers.command);
        let pen_eraser_button_down = ctx.input(|i| {
            i.pointer.button_down(egui::PointerButton::Extra1)
                || i.pointer.button_down(egui::PointerButton::Extra2)
        });
        let pan_button_down =
            ctx.input(|i| i.pointer.middle_down() || i.pointer.secondary_down()) || pen_eraser_button_down;

        // Hardware/tool-type eraser (e.g. Huion BTN_TOOL_RUBBER): detect via evdev watcher.
        let hw_eraser = self.pen_eraser_active.load(Ordering::Relaxed);
        let want_temp_eraser = pen_eraser_button_down || hw_eraser;
        if want_temp_eraser {
            if self.tool_before_eraser_hold.is_none() {
                self.tool_before_eraser_hold = Some(self.tool);
                self.tool = Tool::Eraser;
                self.active_stroke = None;
            }
            self.pen_eraser_tool_active = hw_eraser;
            self.status_msg = if hw_eraser {
                "Eraser (pen tool)".into()
            } else {
                "Eraser (hold)".into()
            };
        } else if self.tool_before_eraser_hold.is_some() && (self.pen_eraser_tool_active || !hw_eraser) {
            // Release temp eraser hold (button or pen tool-type).
            if let Some(prev) = self.tool_before_eraser_hold.take() {
                self.tool = prev;
                self.status_msg = match self.tool {
                    Tool::Pen => "Pen".into(),
                    Tool::Eraser => "Eraser".into(),
                };
            }
            self.pen_eraser_tool_active = false;
        } else {
            self.pen_eraser_tool_active = false;
        }

        let navigating_blocked_by_eraser = want_temp_eraser;
        let zooming = ctrl_down && pan_button_down && !space_down && !navigating_blocked_by_eraser;
        let panning = space_down || (pan_button_down && !ctrl_down && !navigating_blocked_by_eraser);
        let navigating = panning || zooming;
        let pointer_delta = ctx.input(|i| i.pointer.delta());
        let (scroll_delta, pinch_zoom, pointer_pos) = ctx.input(|i| {
            let zoom = i.multi_touch().map(|mt| mt.zoom_delta).unwrap_or(1.0);
            (
                i.smooth_scroll_delta,
                zoom,
                i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()),
            )
        });

        if zooming {
            if self.zoom_anchor.is_none() {
                self.zoom_anchor = ctx
                    .input(|i| i.pointer.latest_pos().or_else(|| i.pointer.press_origin()))
                    .or_else(|| {
                        let c = self.canvas_rect;
                        (c.width() > 0.0).then_some(c.center())
                    });
                self.zoom_start_zoom = self.zoom;
            }
            if let Some(anchor_pos) = self.zoom_anchor {
                let current_pos = ctx.input(|i| i.pointer.latest_pos()).unwrap_or(anchor_pos);
                let drag = current_pos - anchor_pos;
                let dist = if drag.x.abs() > drag.y.abs() {
                    drag.x
                } else {
                    -drag.y
                };
                if dist.abs() < 2.0 {
                    // ignore tiny pointer jitter
                } else {
                    let new_zoom = (self.zoom_start_zoom * (dist * 0.005).exp()).clamp(0.25, 4.0);
                    self.set_zoom_around(new_zoom, anchor_pos);
                }
            }
            self.active_stroke = None;
        } else {
            self.zoom_anchor = None;

            let canvas = if self.canvas_rect.width() > 0.0 {
                self.canvas_rect
            } else {
                ctx.screen_rect()
            };
            let anchor = pointer_pos.unwrap_or_else(|| canvas.center());
            if (pinch_zoom - 1.0).abs() > 0.01 {
                self.set_zoom_around(self.zoom * pinch_zoom, anchor);
                self.active_stroke = None;
            } else if ctrl_down && scroll_delta.y.abs() > 0.2 {
                let factor = (scroll_delta.y * 0.008).exp();
                self.set_zoom_around(self.zoom * factor, anchor);
                self.active_stroke = None;
            } else if !ctrl_down && scroll_delta != egui::Vec2::ZERO {
                self.pan_offset -= scroll_delta;
            }
        }

        if panning {
            self.pan_offset += pointer_delta;
            self.active_stroke = None;
        }

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("PenNote");
                ui.separator();

                let eraser_selected = self.tool == Tool::Eraser;
                let eraser_btn = egui::Button::new("Eraser").fill(if eraser_selected {
                    egui::Color32::from_rgb(200, 80, 80)
                } else {
                    egui::Color32::TRANSPARENT
                });
                if ui.add(eraser_btn).clicked() {
                    self.tool = if eraser_selected {
                        self.status_msg = "Pen".into();
                        Tool::Pen
                    } else {
                        self.status_msg = "Eraser".into();
                        Tool::Eraser
                    };
                    self.active_stroke = None;
                }

                ui.separator();

                let colors = [
                    ("Black", egui::Color32::from_rgb(20, 20, 25)),
                    ("Blue", egui::Color32::from_rgb(25, 90, 210)),
                    ("Red", egui::Color32::from_rgb(210, 45, 45)),
                    ("Green", egui::Color32::from_rgb(30, 150, 70)),
                ];

                for (name, color) in colors {
                    let selected = self.current_color == color;
                    let btn = egui::Button::new(name).fill(if selected {
                        color
                    } else {
                        egui::Color32::TRANSPARENT
                    });
                    if ui.add(btn).clicked() {
                        self.current_color = color;
                        self.tool = Tool::Pen;
                        self.dirty = true;
                    }
                }

                ui.separator();
                ui.label("Size:");
                if ui
                    .add(
                        egui::Slider::new(&mut self.current_thickness, 1.0..=10.0)
                            .show_value(false),
                    )
                    .changed()
                {
                    self.dirty = true;
                }

                ui.separator();
                ui.label("Zoom:");
                let mut zoom_slider = self.zoom;
                if ui
                    .add(
                        egui::Slider::new(&mut zoom_slider, 0.25..=4.0)
                            .suffix("x")
                            .step_by(0.05),
                    )
                    .changed()
                {
                    let canvas = if self.canvas_rect.width() > 0.0 {
                        self.canvas_rect
                    } else {
                        ui.ctx().screen_rect()
                    };
                    self.set_zoom_around(zoom_slider, canvas.center());
                    self.dirty = true;
                }

                ui.separator();
                if ui.checkbox(&mut self.show_grid, "Grid").changed() {
                    self.dirty = true;
                }

                ui.separator();

                if ui.button("+ Add Page").clicked() {
                    self.pages.push(Page::default());
                    self.dirty = true;
                    self.status_msg = format!("Added Page {}", self.pages.len());
                }

                if ui.button("Reposition").clicked() {
                    self.reposition_to_last_written();
                }

                if ui.button("Undo").clicked() {
                    self.undo();
                }

                if ui.button("Clear Page").clicked() {
                    self.pages[self.active_page].strokes.clear();
                    self.active_stroke = None;
                    self.dirty = true;
                    self.status_msg = format!("Cleared Page {}", self.active_page + 1);
                }

                ui.separator();
                if ui
                    .selectable_label(
                        self.layout_direction == LayoutDirection::Vertical,
                        "Vertical Tiles",
                    )
                    .clicked()
                {
                    self.layout_direction = LayoutDirection::Vertical;
                    self.dirty = true;
                }
                if ui
                    .selectable_label(
                        self.layout_direction == LayoutDirection::Horizontal,
                        "Horizontal Tiles",
                    )
                    .clicked()
                {
                    self.layout_direction = LayoutDirection::Horizontal;
                    self.dirty = true;
                }

                ui.separator();
                ui.label("Tilt:");
                if ui
                    .add(
                        egui::Slider::new(&mut self.page_rotation, -180.0..=180.0)
                            .smart_aim(false)
                            .suffix("°"),
                    )
                    .changed()
                {
                    self.dirty = true;
                }

                ui.separator();

                if ui.button("Clear All").clicked() {
                    self.pages = vec![Page::default()];
                    self.active_page = 0;
                    self.active_stroke = None;
                    self.dirty = true;
                    self.status_msg = "Cleared canvas".into();
                }

                ui.separator();

                if ui.button("Open Draft").clicked() {
                    self.load_draft_dialog();
                }

                if ui.button("Save Draft").clicked() {
                    self.save_draft();
                }

                if ui.button("Export PDF").clicked() {
                    self.save_pdf_dialog();
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(&self.status_msg);
                });
            });
        });

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(egui::Color32::from_rgb(40, 42, 48)))
            .show(ctx, |ui| self.show_pages(ui, navigating));

        if self.confirm_quit {
            let mut quit_without_save = false;
            let mut cancel_quit = false;
            let mut save_and_quit = false;

            egui::Window::new("Quit PenNote?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label("Are you sure you want to quit?");
                    if let Some(path) = &self.draft_path {
                        ui.label(format!(
                            "Your unsaved changes will be lost unless you save the draft to \"{}\".",
                            path.file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("your draft")
                        ));
                    } else {
                        ui.label("Your unsaved changes will be lost unless you save a draft.");
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Quit without saving").clicked() {
                            quit_without_save = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel_quit = true;
                        }
                        if ui.button("Save draft and quit").clicked() {
                            save_and_quit = true;
                        }
                    });
                });

            if quit_without_save {
                self.confirm_quit = false;
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if cancel_quit {
                self.confirm_quit = false;
            } else if save_and_quit && self.save_draft() {
                self.confirm_quit = false;
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}


#[cfg(target_os = "linux")]
fn spawn_pen_eraser_watcher(eraser_active: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        use std::io::Read;
        use std::os::unix::fs::OpenOptionsExt;

        #[repr(C)]
        #[derive(Clone, Copy)]
        struct InputEvent {
            tv_sec: i64,
            tv_usec: i64,
            type_: u16,
            code: u16,
            value: i32,
        }

        const EV_KEY: u16 = 1;
        const BTN_TOOL_PEN: u16 = 320;
        const BTN_TOOL_RUBBER: u16 = 321;
        const O_NONBLOCK: i32 = 0o4000;

        let mut files: Vec<(String, File)> = Vec::new();
        let mut last_scan = std::time::Instant::now() - Duration::from_secs(10);
        let mut buf = [0u8; std::mem::size_of::<InputEvent>() * 64];

        loop {
            if last_scan.elapsed() > Duration::from_secs(2) {
                last_scan = std::time::Instant::now();
                if let Ok(entries) = std::fs::read_dir("/dev/input") {
                    for entry in entries.flatten() {
                        let path = entry.path();
                        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
                        if !name.starts_with("event") {
                            continue;
                        }
                        let path_s = path.to_string_lossy().to_string();
                        if files.iter().any(|(p, _)| p == &path_s) {
                            continue;
                        }
                        if let Ok(f) = std::fs::OpenOptions::new()
                            .read(true)
                            .custom_flags(O_NONBLOCK)
                            .open(&path)
                        {
                            files.push((path_s, f));
                        }
                    }
                }
            }

            let mut saw_rubber: Option<bool> = None;
            for (path, f) in &mut files {
                loop {
                    match f.read(&mut buf) {
                        Ok(n) if n >= std::mem::size_of::<InputEvent>() => {
                            let count = n / std::mem::size_of::<InputEvent>();
                            for i in 0..count {
                                let off = i * std::mem::size_of::<InputEvent>();
                                let ev = unsafe {
                                    std::ptr::read_unaligned(buf[off..].as_ptr() as *const InputEvent)
                                };
                                if ev.type_ != EV_KEY {
                                    continue;
                                }
                                let is_tool = matches!(ev.code, BTN_TOOL_PEN | BTN_TOOL_RUBBER);
                                if is_tool {
                                    let active = ev.value != 0;
                                    if ev.code == BTN_TOOL_RUBBER {
                                        saw_rubber = Some(active);
                                    }
                                    let _ = (&path, active, ev.code, ev.value);
                                }
                            }
                        }
                        _ => break,
                    }
                }
            }

            if let Some(active) = saw_rubber {
                eraser_active.store(active, Ordering::Relaxed);
            }

            std::thread::sleep(Duration::from_millis(8));
        }
    });
}

#[cfg(not(target_os = "linux"))]
fn spawn_pen_eraser_watcher(_eraser_active: Arc<AtomicBool>) {}

fn main() -> eframe::Result<()> {
    #[cfg(target_os = "linux")]
    let use_x11 =
        std::env::var_os("DISPLAY").is_some() && std::env::var_os("WAYLAND_DISPLAY").is_some();

    let pen_eraser_active = Arc::new(AtomicBool::new(false));
    spawn_pen_eraser_watcher(pen_eraser_active.clone());

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([900.0, 950.0])
            .with_title("PenNote"),
        #[cfg(target_os = "linux")]
        event_loop_builder: use_x11.then(|| {
            Box::new(
                |builder: &mut eframe::EventLoopBuilder<eframe::UserEvent>| {
                    use winit::platform::x11::EventLoopBuilderExtX11;
                    builder.with_x11();
                },
            ) as eframe::EventLoopBuilderHook
        }),
        ..Default::default()
    };

    eframe::run_native(
        "PenNote",
        options,
        Box::new(move |_cc| {
            Ok(Box::new(PenNoteApp {
                pen_eraser_active,
                ..PenNoteApp::default()
            }))
        }),
    )
}

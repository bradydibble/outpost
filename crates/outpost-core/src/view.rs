use crate::{Point, Rect, WorkspaceId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrameId {
    pub workspace: WorkspaceId,
    pub revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewMode {
    Work,
    Overview,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub frame: FrameId,
    pub mode: ViewMode,
    pub viewport: Rect,
    pub source: Rect,
}

impl View {
    pub fn output_to_workspace(self, point: Point) -> Option<Point> {
        if !self.viewport.contains(point) || self.viewport.is_empty() || self.source.is_empty() {
            return None;
        }
        Some(Point::new(
            f64::from(self.source.x)
                + (point.x - f64::from(self.viewport.x)) * f64::from(self.source.width)
                    / f64::from(self.viewport.width),
            f64::from(self.source.y)
                + (point.y - f64::from(self.viewport.y)) * f64::from(self.source.height)
                    / f64::from(self.viewport.height),
        ))
    }
}

pub fn overview_viewports(area: Rect, count: usize) -> Vec<Rect> {
    if count == 0 || area.width <= 0 || area.height <= 0 {
        return Vec::new();
    }
    let margin_x = (area.width * 82 / 1280).max(1);
    let preferred_gap_x = (area.width * 60 / 1280).max(1);
    let top = area.y + area.height * 96 / 800;
    // The footer takes 84 pixels and a caption 28 under its card, on small outputs too.
    let bottom_reserved = (area.height * 128 / 800).max(112);
    let preferred_row_gap = (area.height * 32 / 800).max(32);
    let content_height = (area.height - (top - area.y) - bottom_reserved).max(1);

    let mut best = None;
    for columns in 1..=count {
        let rows = count.div_ceil(columns);
        let columns_i32 = columns as i32;
        let rows_i32 = rows as i32;
        let gap_x = if columns == 1 {
            0
        } else {
            preferred_gap_x
                .min(((area.width - margin_x * 2 - columns_i32) / (columns_i32 - 1)).max(0))
        };
        let row_gap = if rows == 1 {
            0
        } else {
            preferred_row_gap.min(((content_height - rows_i32) / (rows_i32 - 1)).max(0))
        };
        let width_limit =
            ((area.width - margin_x * 2 - gap_x * (columns_i32 - 1)) / columns_i32).max(1);
        let height_limit = ((content_height - row_gap * (rows_i32 - 1)) / rows_i32).max(1);
        let width_limit = width_limit.min(height_limit * 16 / 10);
        let width = if width_limit >= 16 {
            width_limit / 16 * 16
        } else {
            width_limit
        };
        let height = (width * 10 / 16).max(1);
        let area_score = i64::from(width) * i64::from(height);
        let empty_slots = columns * rows - count;
        let replace = best.is_none_or(|(_, _, _, _, _, _, best_area, best_empty)| {
            area_score > best_area || (area_score == best_area && empty_slots < best_empty)
        });
        if replace {
            best = Some((
                columns,
                rows,
                gap_x,
                row_gap,
                width,
                height,
                area_score,
                empty_slots,
            ));
        }
    }

    let (columns, rows, gap_x, row_gap, width, height, _, _) = best.expect("positive grid");
    let grid_height = rows as i32 * height + (rows as i32 - 1) * row_gap;
    let grid_y = top + (content_height - grid_height) / 2;
    (0..count)
        .map(|index| {
            let column = index % columns;
            let row = index / columns;
            let row_items = columns.min(count - row * columns);
            let row_width = row_items as i32 * width + (row_items as i32 - 1) * gap_x;
            let row_x = area.x + (area.width - row_width) / 2;
            Rect::new(
                row_x + column as i32 * (width + gap_x),
                grid_y + row as i32 * (height + row_gap),
                width,
                height,
            )
        })
        .collect()
}

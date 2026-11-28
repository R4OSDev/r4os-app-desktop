//! Desktop-folder pixels and drag grid read the same bounded item model used
//! by selection and saved positions. Icons only borrow cached pixels.
use super::{
    desktop_items::{self as items, Grid, Item, Items, LaunchKind},
    style as s,
};
use crate::{
    input::event::Target,
    render::{
        geometry::{Rect, work_area},
        icons,
        primitive_assets::Result,
        scene::intersect,
        text::{cache::Fonts, layout},
        ui::Ui,
    },
};
pub trait Icons {
    fn item<F: Fonts>(
        &mut self,
        ui: &mut Ui<'_, '_, F>,
        item: &Item,
        x: i32,
        y: i32,
    ) -> Result<bool>;
}
impl Icons for icons::Paint<'_> {
    fn item<F: Fonts>(
        &mut self,
        ui: &mut Ui<'_, '_, F>,
        item: &Item,
        x: i32,
        y: i32,
    ) -> Result<bool> {
        self.desktop(ui, item, x, y)
    }
}
pub fn item_rect(item: &Item) -> Rect {
    Rect::new(item.x, item.y, items::ICON_W, items::ICON_H)
}
pub fn paint(
    ui: &mut Ui<'_, '_, impl Fonts>,
    items: &Items,
    icons: &mut impl Icons,
    selected: usize,
    hover: Target,
    pressed: Target,
    background: u32,
    text: u32,
) -> Result<()> {
    for i in 0..items.entries().len() {
        paint_item(
            ui, items, icons, i, selected, hover, pressed, background, text,
        )?;
    }
    Ok(())
}
pub fn paint_item(
    ui: &mut Ui<'_, '_, impl Fonts>,
    items: &Items,
    icons: &mut impl Icons,
    i: usize,
    selected: usize,
    hover: Target,
    pressed: Target,
    background: u32,
    text: u32,
) -> Result<()> {
    if let Some(e) = items.entries().get(i) {
        let target = items.target(i);
        let active = selected == i || hover == target || pressed == target;
        let (fg, bg) = if active {
            (s::TITLE_TEXT, s::SELECT_BG)
        } else {
            (text & 0xffffff, background & 0xffffff)
        };
        let offset = i32::from(pressed == target);
        if active {
            ui.rect(e.x + 2, e.y + 42, items::ICON_W - 4, 25, bg)?;
            if pressed == target {
                ui.bevel(Rect::new(e.x, e.y, items::ICON_W, items::ICON_H), true)?;
            }
        }
        let (x, y) = (e.x + (items::ICON_W - 32) / 2 + offset, e.y + 6 + offset);
        if !icons.item(ui, e, x, y)? {
            builtin(ui, x, y, e.launch_kind)?;
        }
        if hover == target && pressed != target {
            ui.outline(
                Rect::new(e.x + 2, e.y + 2, items::ICON_W - 4, items::ICON_H - 4),
                s::TEXT,
            )?;
        }
        let mut title = e.title();
        const COLUMNS: usize = (items::ICON_W as usize - 4) / layout::CELL;
        // Titles contain at most 31 bytes. Three lines fit the complete name,
        // including unbroken filenames. Never split an encoded scalar.
        for row in 0..3 {
            if title.is_empty() {
                break;
            }
            let mut end = 0;
            let mut columns = 0;
            let mut word = None;
            while end < title.len() && columns < COLUMNS {
                if title[end] == b' ' && end > 0 && title.len() - end - 1 <= (2 - row) * COLUMNS {
                    word = Some((end, columns));
                }
                end += layout::decode(&title[end..]).1;
                columns += 1;
            }
            if end < title.len() && title[end] != b' ' {
                if let Some(split) = word {
                    (end, columns) = split;
                }
            }
            let x = e.x + (items::ICON_W - (columns * layout::CELL) as i32) / 2;
            ui.text(x, e.y + 43 + row as i32 * 8, &title[..end], fg, bg)?;
            title = title[end..].trim_ascii_start();
        }
    }
    Ok(())
}
fn builtin(ui: &mut Ui<'_, '_, impl Fonts>, x: i32, y: i32, kind: LaunchKind) -> Result<()> {
    let accent = match kind {
        LaunchKind::Directory => 0xf0c040,
        LaunchKind::Program => s::TITLE_ACTIVE,
        LaunchKind::File => s::WINDOW_BG,
    };
    for (dx, dy, w, h, c) in [
        (5, 0, 24, 4, s::TASKBAR_LIGHT),
        (1, 4, 32, 26, s::WINDOW_BG),
        (3, 6, 28, 22, accent),
        (6, 10, 22, 2, s::TASKBAR_LIGHT),
        (6, 15, 18, 2, s::TASKBAR_LIGHT),
        (6, 20, 14, 2, s::TASKBAR_LIGHT),
        (0, 30, 34, 2, s::SHADOW),
    ] {
        ui.rect(x + dx, y + dy, w, h, c)?;
    }
    Ok(())
}
pub fn grid(
    ui: &mut Ui<'_, '_, impl Fonts>,
    width: i32,
    height: i32,
    items: &Items,
    drag_index: usize,
) -> Result<()> {
    let Some(clip) = intersect(ui.painter.clip(), work_area(width, height, s::TASKBAR_H)) else {
        return Ok(());
    };
    let Some(preview) = items.snap_preview(drag_index, width, height, s::TASKBAR_H) else {
        return Ok(());
    };
    let grid = Grid::new(width, height, s::TASKBAR_H);
    // Draw each shared edge once. Even a full-screen overlay only needs one
    // primitive per grid line, and later moves only paint the damaged spans.
    for column in 0..=grid.x.count {
        let x = grid.x.edge(column).min(width - 1);
        if (clip.x..clip.right()).contains(&x) {
            ui.rect(x, clip.y, 1, clip.h, 0x20a0a0)?;
        }
    }
    for row in 0..=grid.y.count {
        let y = grid.y.edge(row).min(height - s::TASKBAR_H - 1);
        if (clip.y..clip.bottom()).contains(&y) {
            ui.rect(clip.x, y, clip.w, 1, 0x20a0a0)?;
        }
    }
    ui.outline(grid.cell_bounds(preview), 0xf0c040)
}

//! Workspace Atlas model & scrollable-column strip layout for `hyprlume-comp`.
//!
//! Unlike a fixed 2D grid, `hyprlume-comp` (niri-based) arranges tiled windows
//! into columns along a horizontal ribbon per workspace plus optional floating
//! windows. `AtlasState` projects those columns into normalized `[0.0..1.0]`
//! rectangles for miniature workspace maps and handles keyboard navigation.

#![cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]

use hyprlume_comp_client::{CompState, Window, Workspace};

/// Normalized rectangle in `[0.0, 1.0]` inside a workspace map viewport.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowTileLayout {
    pub window_id: u64,
    pub app: String,
    pub title: String,
    pub is_focused: bool,
    pub is_floating: bool,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Pre-computed miniature map for one workspace.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceCardLayout {
    pub workspace_id: u64,
    pub idx: u8,
    pub label: String,
    pub is_focused: bool,
    pub is_selected: bool,
    pub window_count: usize,
    pub tiles: Vec<WindowTileLayout>,
}

/// Interactive Workspace Atlas state (keyboard & pointer selection).
#[derive(Debug, Clone, Default)]
pub struct AtlasState {
    pub open: bool,
    pub selected_index: usize,
    pub show_window_list: bool,
}

impl AtlasState {
    pub fn open_for(&mut self, comp: &CompState) {
        self.open = true;
        self.selected_index = comp
            .workspaces
            .iter()
            .position(|ws| ws.is_focused || ws.is_active)
            .unwrap_or(0);
    }

    pub fn close(&mut self) {
        self.open = false;
        self.show_window_list = false;
    }

    pub fn toggle(&mut self, comp: &CompState) {
        if self.open {
            self.close();
        } else {
            self.open_for(comp);
        }
    }

    pub fn move_selection(&mut self, delta: isize, total: usize) {
        if total == 0 {
            self.selected_index = 0;
            return;
        }
        let next = (self.selected_index as isize + delta).clamp(0, (total - 1) as isize);
        self.selected_index = next as usize;
    }

    pub fn select_first(&mut self) {
        self.selected_index = 0;
    }

    pub fn select_last(&mut self, total: usize) {
        self.selected_index = total.saturating_sub(1);
    }

    pub fn selected_workspace<'a>(&self, comp: &'a CompState) -> Option<&'a Workspace> {
        comp.workspaces.get(self.selected_index)
    }

    /// Build normalized workspace cards for every workspace in `comp`.
    pub fn cards(&self, comp: &CompState) -> Vec<WorkspaceCardLayout> {
        comp.workspaces
            .iter()
            .enumerate()
            .map(|(index, ws)| {
                let windows = comp.windows_on(ws.id);
                let tiles = layout_workspace_windows(&windows);
                WorkspaceCardLayout {
                    workspace_id: ws.id,
                    idx: ws.idx,
                    label: ws.display_label(),
                    is_focused: ws.is_focused || ws.is_active,
                    is_selected: index == self.selected_index,
                    window_count: windows.len(),
                    tiles,
                }
            })
            .collect()
    }
}

/// Project `hyprlume-comp` scrollable columns and floating windows into `[0.0..1.0]` rects.
pub fn layout_workspace_windows(windows: &[&Window]) -> Vec<WindowTileLayout> {
    if windows.is_empty() {
        return Vec::new();
    }

    let mut tiled: Vec<&Window> = windows.iter().copied().filter(|w| !w.is_floating).collect();
    let floating: Vec<&Window> = windows.iter().copied().filter(|w| w.is_floating).collect();

    // Group tiled windows by scrolling column index (1-based in niri; fallback to sequential columns).
    tiled.sort_by_key(|w| w.layout.pos_in_scrolling_layout.unwrap_or((usize::MAX, 0)));

    let mut columns: Vec<Vec<&Window>> = Vec::new();
    let mut last_col: Option<usize> = None;
    for win in tiled {
        let col_idx = win
            .layout
            .pos_in_scrolling_layout
            .map(|(c, _)| c)
            .unwrap_or(columns.len() + 1);
        if last_col == Some(col_idx) {
            if let Some(col) = columns.last_mut() {
                col.push(win);
            }
        } else {
            columns.push(vec![win]);
            last_col = Some(col_idx);
        }
    }

    let mut out = Vec::with_capacity(windows.len());
    let gap = 0.03_f32;

    if !columns.is_empty() {
        let col_weights: Vec<f32> = columns
            .iter()
            .map(|col| {
                col.iter()
                    .map(|w| w.layout.tile_size.0 as f32)
                    .fold(0.0_f32, f32::max)
                    .max(400.0)
            })
            .collect();
        let total_weight: f32 = col_weights.iter().sum();
        let usable_w = (1.0 - gap * (columns.len().saturating_sub(1) as f32)).max(0.2);

        let mut cursor_x = 0.0_f32;
        for (col, weight) in columns.iter().zip(col_weights.iter()) {
            let col_w = usable_w * (*weight / total_weight);
            let rows = col.len().max(1);
            let usable_h = (1.0 - gap * (rows.saturating_sub(1) as f32)).max(0.2);
            let row_h = usable_h / rows as f32;

            for (row_idx, win) in col.iter().enumerate() {
                out.push(WindowTileLayout {
                    window_id: win.id,
                    app: win.display_app().to_owned(),
                    title: win.display_title().to_owned(),
                    is_focused: win.is_focused,
                    is_floating: false,
                    x: cursor_x.clamp(0.0, 1.0),
                    y: (row_idx as f32 * (row_h + gap)).clamp(0.0, 1.0),
                    w: col_w.clamp(0.08, 1.0),
                    h: row_h.clamp(0.12, 1.0),
                });
            }
            cursor_x += col_w + gap;
        }
    }

    // Floating windows render above tiled strips in a staggered inset position.
    for (idx, win) in floating.iter().enumerate() {
        let offset = (idx as f32 * 0.06).min(0.24);
        out.push(WindowTileLayout {
            window_id: win.id,
            app: win.display_app().to_owned(),
            title: win.display_title().to_owned(),
            is_focused: win.is_focused,
            is_floating: true,
            x: (0.28 + offset).min(0.56),
            y: (0.24 + offset).min(0.52),
            w: 0.42,
            h: 0.44,
        });
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_scrolling_columns_into_normalized_workspace_cards() {
        let comp = CompState::sample();
        let mut atlas = AtlasState::default();
        atlas.open_for(&comp);
        assert!(atlas.open);
        assert_eq!(atlas.selected_index, 0);

        let cards = atlas.cards(&comp);
        assert_eq!(cards.len(), 3);
        assert_eq!(cards[0].label, "Development");
        assert_eq!(cards[0].tiles.len(), 2);
        // Column 1 (Zed, width 1180) sits left of Column 2 (Ghostty, width 700)
        assert!(cards[0].tiles[0].x < cards[0].tiles[1].x);
        assert!(cards[0].tiles[0].w > cards[0].tiles[1].w);

        atlas.move_selection(1, cards.len());
        assert_eq!(atlas.selected_workspace(&comp).unwrap().id, 2);

        atlas.select_last(cards.len());
        assert_eq!(atlas.selected_workspace(&comp).unwrap().id, 3);

        atlas.select_first();
        assert_eq!(atlas.selected_workspace(&comp).unwrap().id, 1);
    }
}

use eframe::egui;

use crate::board::*;

use super::opening::{OpeningRule, CENTER, PRO_MIN_DISTANCE};
use super::{GameMode, GomokuApp};

impl GomokuApp {
    pub(super) fn draw_board(&mut self, ui: &mut egui::Ui) {
        let board_size = 600.0;
        let padding = 30.0;
        let cell_size = (board_size - 2.0 * padding) / (BOARD_SIZE as f32 - 1.0);

        let (response, painter) = ui.allocate_painter(
            egui::Vec2::new(board_size, board_size),
            egui::Sense::click(),
        );
        let rect = response.rect;

        self.draw_background(&painter, rect, board_size, padding, cell_size);
        self.draw_pro_zone(&painter, rect, padding, cell_size);
        self.draw_suggestion(&painter, rect, padding, cell_size);
        self.draw_stones(&painter, rect, padding, cell_size);
        self.handle_click(&response, rect, padding, cell_size);
    }

    fn draw_background(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        board_size: f32,
        padding: f32,
        cell_size: f32,
    ) {
        // Background
        painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(193, 154, 107));

        // Coordinate labels
        let label_color = egui::Color32::from_rgb(80, 40, 0);
        let font = egui::FontId::proportional(10.0);
        for i in 0..BOARD_SIZE {
            let col_char = {
                let c = if i >= 8 { i + 1 } else { i };
                (b'A' + c as u8) as char
            };
            let col_x = rect.min.x + padding + i as f32 * cell_size;
            painter.text(
                egui::Pos2::new(col_x, rect.min.y + padding - 15.0),
                egui::Align2::CENTER_CENTER,
                col_char.to_string(),
                font.clone(),
                label_color,
            );

            let row_y = rect.min.y + padding + i as f32 * cell_size;
            painter.text(
                egui::Pos2::new(rect.min.x + padding - 18.0, row_y),
                egui::Align2::CENTER_CENTER,
                (BOARD_SIZE - i).to_string(),
                font.clone(),
                label_color,
            );
        }

        // Grid lines
        let line_color = egui::Color32::from_rgb(51, 25, 0);
        for i in 0..BOARD_SIZE {
            let pos = rect.min.x + padding + i as f32 * cell_size;
            painter.line_segment(
                [
                    egui::Pos2::new(pos, rect.min.y + padding),
                    egui::Pos2::new(pos, rect.min.y + board_size - padding),
                ],
                egui::Stroke::new(1.0_f32, line_color),
            );
            painter.line_segment(
                [
                    egui::Pos2::new(
                        rect.min.x + padding,
                        rect.min.y + padding + i as f32 * cell_size,
                    ),
                    egui::Pos2::new(
                        rect.min.x + board_size - padding,
                        rect.min.y + padding + i as f32 * cell_size,
                    ),
                ],
                egui::Stroke::new(1.0_f32, line_color),
            );
        }

        // Star points (hoshi)
        let star_points = [
            (3, 3),
            (3, 9),
            (3, 15),
            (9, 3),
            (9, 9),
            (9, 15),
            (15, 3),
            (15, 9),
            (15, 15),
        ];
        for &(sx, sy) in &star_points {
            let cx = rect.min.x + padding + sx as f32 * cell_size;
            let cy = rect.min.y + padding + sy as f32 * cell_size;
            painter.circle_filled(egui::Pos2::new(cx, cy), 3.0, line_color);
        }
    }

    /// Pro rule: outline the forbidden central square for Black's 2nd stone.
    fn draw_pro_zone(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        padding: f32,
        cell_size: f32,
    ) {
        if self.game.rule() != OpeningRule::Pro || self.game.board.move_count != 2 {
            return;
        }
        let lo = (CENTER - (PRO_MIN_DISTANCE - 1)) as f32 - 0.5;
        let hi = (CENTER + (PRO_MIN_DISTANCE - 1)) as f32 + 0.5;
        let to_pos = |c: f32| rect.min.x + padding + c * cell_size;
        let to_pos_y = |c: f32| rect.min.y + padding + c * cell_size;
        let zone = egui::Rect::from_min_max(
            egui::pos2(to_pos(lo), to_pos_y(lo)),
            egui::pos2(to_pos(hi), to_pos_y(hi)),
        );
        painter.rect_filled(
            zone,
            2.0,
            egui::Color32::from_rgba_unmultiplied(200, 40, 40, 40),
        );
    }

    fn draw_suggestion(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        padding: f32,
        cell_size: f32,
    ) {
        let Some((sx, sy)) = self.suggested_move else {
            return;
        };
        if self.mode != GameMode::HumanVsHuman || self.game.is_over() {
            return;
        }

        let cx = rect.min.x + padding + sx as f32 * cell_size;
        let cy = rect.min.y + padding + sy as f32 * cell_size;
        let suggest_color = match self.game.board.turn {
            Cell::Black => egui::Color32::from_rgba_premultiplied(20, 20, 20, 80),
            Cell::White => egui::Color32::from_rgba_premultiplied(200, 200, 200, 80),
            _ => egui::Color32::TRANSPARENT,
        };
        painter.circle_filled(egui::Pos2::new(cx, cy), cell_size * 0.35, suggest_color);
        painter.text(
            egui::Pos2::new(cx, cy),
            egui::Align2::CENTER_CENTER,
            "?",
            egui::FontId::proportional(12.0),
            egui::Color32::from_rgb(0, 120, 255),
        );
    }

    fn draw_stones(&self, painter: &egui::Painter, rect: egui::Rect, padding: f32, cell_size: f32) {
        let stone_radius = cell_size * 0.42;
        for y in 0..BOARD_SIZE {
            for x in 0..BOARD_SIZE {
                let cell = self.game.board.cells[y][x];
                if cell == Cell::Empty {
                    continue;
                }
                let cx = rect.min.x + padding + x as f32 * cell_size;
                let cy = rect.min.y + padding + y as f32 * cell_size;

                let (fill, stroke_color) = match cell {
                    Cell::Black => (
                        egui::Color32::from_rgb(20, 20, 20),
                        egui::Color32::from_rgb(0, 0, 0),
                    ),
                    Cell::White => (
                        egui::Color32::from_rgb(240, 240, 240),
                        egui::Color32::from_rgb(180, 180, 180),
                    ),
                    _ => continue,
                };

                painter.circle(
                    egui::Pos2::new(cx, cy),
                    stone_radius,
                    fill,
                    egui::Stroke::new(1.5_f32, stroke_color),
                );

                // Last move highlight
                if self.game.board.last_move == Some((x, y)) {
                    let highlight = match cell {
                        Cell::Black => egui::Color32::from_rgb(255, 80, 80),
                        Cell::White => egui::Color32::from_rgb(255, 0, 0),
                        _ => egui::Color32::RED,
                    };
                    painter.circle_filled(egui::Pos2::new(cx, cy), 4.0, highlight);
                }
            }
        }
    }

    fn handle_click(
        &mut self,
        response: &egui::Response,
        rect: egui::Rect,
        padding: f32,
        cell_size: f32,
    ) {
        // Clicks are ignored while the AI is to move / searching, and while
        // a swap colour choice is pending (made with the sidebar buttons).
        if !response.clicked()
            || self.game.is_over()
            || self.should_ai_play()
            || self.ai_thinking()
            || self.game.opening.is_choosing()
        {
            return;
        }
        let Some(pointer) = response.interact_pointer_pos() else {
            return;
        };

        let fx = (pointer.x - rect.min.x - padding + cell_size / 2.0) / cell_size;
        let fy = (pointer.y - rect.min.y - padding + cell_size / 2.0) / cell_size;
        let bx = fx.floor() as i32;
        let by = fy.floor() as i32;

        if bx >= 0 && bx < BOARD_SIZE as i32 && by >= 0 && by < BOARD_SIZE as i32 {
            let bx = bx as usize;
            let by = by as usize;
            if self.game.board.cells[by][bx] == Cell::Empty {
                self.play_move(bx, by);
            }
        }
    }
}

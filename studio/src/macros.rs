//! The Macros screen: folders, the macros in one, and the steps of one.
use egui::{pos2, vec2, Color32, CornerRadius, Margin, Rect, Sense, Stroke, TextEdit, Ui, WidgetInfo, Role};
use thumbpad_format::{MAX_FOLDERS, MAX_MACROS, MAX_NAME, MAX_STEPS};
use thumbpad_macrofile::OwnedStep;

use crate::model::{self, caps, describe, Folder, Macro};
use crate::theme::*;
use crate::widgets::*;
use crate::{Studio, Tab, Target};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    All,
    Folder(u64),
    Unfiled,
}

/// What is dragged from the list onto a folder.
struct DragMacro(u64);

impl Studio {
    /// Macros the list shows: the open folder, or every match of the search.
    fn visible(&self) -> Vec<u64> {
        let q = self.search.trim().to_lowercase();
        self.doc
            .draft
            .macros
            .iter()
            .filter(|m| {
                if !q.is_empty() {
                    return m.name.to_lowercase().contains(&q) || describe(&m.steps, false).to_lowercase().contains(&q);
                }
                match self.view {
                    View::All => true,
                    View::Folder(f) => m.folder == Some(f),
                    View::Unfiled => m.folder.is_none(),
                }
            })
            .map(|m| m.id)
            .collect()
    }

    pub fn macros_screen(&mut self, ui: &mut Ui) {
        egui::Panel::left("folders")
            .resizable(false)
            .exact_size(200.0)
            .frame(egui::Frame::new().fill(SIDE).inner_margin(Margin::symmetric(10, 12)))
            .show(ui, |ui| self.sidebar(ui));
        egui::Panel::left("list")
            .resizable(false)
            .exact_size(260.0)
            .frame(egui::Frame::new().fill(Color32::WHITE))
            .show(ui, |ui| self.list(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::WHITE).inner_margin(Margin { left: 34, right: 34, top: 22, bottom: 16 }))
            .show(ui, |ui| self.editor(ui));
    }

    // -------------------------------------------------------- folders

    fn sidebar(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(bold("Folders").size(11.0).color(MUTE));
        });
        ui.add_space(4.0);
        let total = self.doc.draft.macros.len();
        self.folder_row(ui, View::All, "All macros", Color32::from_gray(0x8E), total);
        for f in self.doc.draft.folders.clone() {
            if self.renaming.as_ref().is_some_and(|r| r.0 == f.id) {
                self.rename_row(ui);
                continue;
            }
            let n = self.doc.draft.macros.iter().filter(|m| m.folder == Some(f.id)).count();
            self.folder_row(ui, View::Folder(f.id), &f.name, FOLDERS[f.color as usize % FOLDERS.len()], n);
        }
        let loose = self.doc.draft.macros.iter().filter(|m| m.folder.is_none()).count();
        if loose > 0 && !self.doc.draft.folders.is_empty() {
            self.folder_row(ui, View::Unfiled, "No folder", Color32::from_gray(0xC4), loose);
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if self.doc.draft.folders.len() < MAX_FOLDERS && link(ui, "+ New folder").clicked() {
                let id = self.doc.id();
                let color = (self.doc.draft.folders.len() % FOLDERS.len()) as u8;
                self.doc.draft.folders.push(Folder { id, name: "New folder".into(), color });
                self.view = View::Folder(id);
                self.search.clear();
                self.renaming = Some((id, "New folder".into(), true));
            }
        });
    }

    fn folder_row(&mut self, ui: &mut Ui, view: View, name: &str, color: Color32, count: usize) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let resp = ui.interact(r, ui.scope_id().with(("folder", format!("{view:?}"))), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Folder {name}")));
        let on = self.view == view && self.search.trim().is_empty();
        let target = view != View::All && resp.dnd_hover_payload::<DragMacro>().is_some();
        let p = ui.painter();
        if on {
            p.rect_filled(r, CornerRadius::same(6), BLUE);
        }
        if target {
            p.rect(r, CornerRadius::same(6), PALE_BLUE, Stroke::new(2.0, BLUE), egui::StrokeKind::Inside);
        }
        let on = on && !target;
        let ink = if on { Color32::WHITE } else { INK };
        p.circle_filled(pos2(r.left() + 12.5, r.center().y), 4.5, if on { Color32::WHITE } else { color });
        let y = r.center().y - 8.0;
        line(ui, pos2(r.left() + 24.0, y), name, egui::FontId::proportional(13.0), ink, r.width() - 60.0);
        let dim = if on { PALE_BLUE } else { MUTE };
        ui.painter().text(pos2(r.right() - 8.0, r.center().y), egui::Align2::RIGHT_CENTER, count, egui::FontId::proportional(13.0), dim);

        if resp.clicked() {
            self.open_view(view);
        }
        if view != View::All {
            if let Some(d) = resp.dnd_release_payload::<DragMacro>() {
                let to = if let View::Folder(f) = view { Some(f) } else { None };
                if let Some(m) = self.doc.draft.get_mut(d.0) {
                    m.folder = to;
                }
            }
        }
        if let View::Folder(id) = view {
            if resp.double_clicked() {
                self.renaming = Some((id, name.to_string(), true));
            }
            resp.context_menu(|ui| self.folder_menu(ui, id));
        }
    }

    fn open_view(&mut self, view: View) {
        self.view = view;
        self.search.clear();
        let v = self.visible();
        if self.selected.is_none_or(|s| !v.contains(&s)) {
            self.select(v.first().copied());
        }
    }

    fn rename_row(&mut self, ui: &mut Ui) {
        let Some((id, name, fresh)) = &mut self.renaming else { return };
        let r = ui.add(TextEdit::singleline(name).char_limit(MAX_NAME).desired_width(f32::INFINITY));
        if *fresh {
            r.request_focus();
            select_all(ui, r.id, name.len());
            *fresh = false;
        } else if r.lost_focus() || !r.has_focus() {
            let (id, name) = (*id, name.trim().to_string());
            if !ui.input(|i| i.key_pressed(egui::Key::Escape)) && !name.is_empty() {
                if let Some(f) = self.doc.draft.folders.iter_mut().find(|f| f.id == id) {
                    f.name = name;
                }
            }
            self.renaming = None;
        }
    }

    fn folder_menu(&mut self, ui: &mut Ui, id: u64) {
        let Some(at) = self.doc.draft.folders.iter().position(|f| f.id == id) else { return };
        if ui.button("Rename").clicked() {
            self.renaming = Some((id, self.doc.draft.folders[at].name.clone(), true));
            ui.close();
        }
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            for (i, c) in FOLDERS.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(18.0, 22.0), Sense::click());
                resp.widget_info(|| {
                    WidgetInfo::labeled(Role::Button, true, format!("Color {}", thumbpad_macrofile::COLORS[i]))
                });
                ui.painter().circle_filled(r.center(), 7.0, *c);
                if self.doc.draft.folders[at].color as usize == i {
                    ui.painter().circle_stroke(r.center(), 8.5, Stroke::new(1.5, INK));
                }
                if resp.clicked() {
                    self.doc.draft.folders[at].color = i as u8;
                }
            }
        });
        if ui.add_enabled(at > 0, egui::Button::new("Move up")).clicked() {
            self.doc.draft.folders.swap(at, at - 1);
            ui.close();
        }
        if ui.add_enabled(at + 1 < self.doc.draft.folders.len(), egui::Button::new("Move down")).clicked() {
            self.doc.draft.folders.swap(at, at + 1);
            ui.close();
        }
        ui.separator();
        if ui.button("Delete folder").on_hover_text("Its macros are kept").clicked() {
            let name = self.doc.draft.folders[at].name.clone();
            self.remember(format!("Deleted the folder “{name}”. Its macros are in “No folder”."));
            self.doc.draft.delete_folder(id);
            self.open_view(View::All);
            ui.close();
        }
    }

    // ----------------------------------------------------------- list

    fn list(&mut self, ui: &mut Ui) {
        let title = match self.view {
            _ if !self.search.trim().is_empty() => "Search".to_string(),
            View::All => "All macros".into(),
            View::Unfiled => "No folder".into(),
            View::Folder(f) => self.doc.draft.folder(f).map(|f| f.name.clone()).unwrap_or_default(),
        };
        egui::Frame::new().inner_margin(Margin { left: 14, right: 14, top: 14, bottom: 8 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(140.0, 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(bold(title).size(15.0)).truncate());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let room = self.doc.draft.macros.len() < MAX_MACROS;
                    let add = button(ui, room, "+");
                    add.widget_info(|| WidgetInfo::labeled(Role::Button, room, "New macro"));
                    if add.on_hover_text("New macro").clicked() {
                        self.new_macro();
                    }
                    if let View::Folder(f) = self.view {
                        ui.menu_button(text("Folder"), |ui| self.folder_menu(ui, f));
                    }
                });
            });
            ui.add_space(4.0);
            ui.add(
                TextEdit::singleline(&mut self.search)
                    .hint_text("Search all folders")
                    .margin(Margin::symmetric(8, 5))
                    .desired_width(f32::INFINITY),
            );
        });
        let visible = self.visible();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for id in &visible {
                self.macro_row(ui, *id, &visible);
            }
            if visible.is_empty() {
                ui.add_space(24.0);
                ui.vertical_centered(|ui| {
                    let msg = if !self.search.trim().is_empty() {
                        "Nothing matches"
                    } else if self.view == View::All {
                        "No macros yet. Press + to make one."
                    } else {
                        "Drag macros here, or press +"
                    };
                    ui.label(text(msg).color(MUTE));
                });
            }
        });
    }

    fn new_macro(&mut self) {
        let id = self.doc.id();
        let folder = if let View::Folder(f) = self.view { Some(f) } else { None };
        self.doc.draft.macros.push(Macro { id, name: "New macro".into(), folder, steps: vec![] });
        self.search.clear();
        self.select(Some(id));
        self.focus_name = true;
    }

    fn macro_row(&mut self, ui: &mut Ui, id: u64, visible: &[u64]) {
        let Some(m) = self.doc.draft.get(id).cloned() else { return };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 51.0), Sense::hover());
        let resp = ui.interact(r, ui.scope_id().with(("macro", id)), Sense::click_and_drag());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Macro {}", m.name)));
        let on = self.selected == Some(id);
        let (ink, dim) = if on { (Color32::WHITE, PALE_BLUE) } else { (INK, MUTE) };
        if on {
            ui.painter().rect_filled(r, 0.0, BLUE);
        } else {
            if resp.hovered() {
                ui.painter().rect_filled(r, 0.0, BAR);
            }
            ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, SOFT));
        }
        let w = r.width() - 44.0;
        let t = line(ui, r.min + vec2(14.0, 9.0), &m.name, medium_font(13.0), ink, w);
        line(ui, r.min + vec2(14.0, 27.0), &describe(&m.steps, false), egui::FontId::proportional(12.0), dim, w + 14.0);
        let mark = pos2(t.right() + 9.0, t.center().y + 1.0);
        if model::macro_problem(&m).is_some() {
            ui.painter().circle_filled(mark, 3.0, if on { Color32::WHITE } else { RED });
        } else if self.doc.macro_changed(id) {
            ui.painter().circle_filled(mark, 3.0, if on { Color32::WHITE } else { AMBER });
        }
        if resp.clicked() {
            self.select(Some(id));
        }
        resp.dnd_set_drag_payload(DragMacro(id));
        if resp.dragged() {
            if let Some(p) = ui.ctx().pointer_interact_pos() {
                let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, resp.id));
                let g = painter.layout_no_wrap(m.name.clone(), medium_font(13.0), Color32::WHITE);
                let chip = Rect::from_min_size(p + vec2(12.0, 4.0), g.size() + vec2(16.0, 8.0));
                painter.rect_filled(chip, CornerRadius::same(6), BLUE);
                painter.galley(chip.min + vec2(8.0, 4.0), g, Color32::WHITE);
            }
        }
        resp.context_menu(|ui| self.macro_menu(ui, id, visible));
    }

    fn macro_menu(&mut self, ui: &mut Ui, id: u64, visible: &[u64]) {
        let at = visible.iter().position(|v| *v == id);
        if ui.add_enabled(self.doc.draft.macros.len() < MAX_MACROS, egui::Button::new("Duplicate")).clicked() {
            let new = self.doc.id();
            if let Some(i) = self.doc.draft.macros.iter().position(|m| m.id == id) {
                let mut copy = self.doc.draft.macros[i].clone();
                copy.id = new;
                copy.name = copy.name.chars().take(MAX_NAME - 5).collect::<String>() + " copy";
                self.doc.draft.macros.insert(i + 1, copy);
                self.select(Some(new));
            }
            ui.close();
        }
        if ui.add_enabled(at.is_some_and(|i| i > 0), egui::Button::new("Move up")).clicked() {
            self.doc.draft.shift_macro(id, visible, false);
            ui.close();
        }
        if ui.add_enabled(at.is_some_and(|i| i + 1 < visible.len()), egui::Button::new("Move down")).clicked() {
            self.doc.draft.shift_macro(id, visible, true);
            ui.close();
        }
        ui.separator();
        if ui.button("Delete macro").clicked() {
            let name = self.doc.draft.get(id).map(|m| m.name.clone()).unwrap_or_default();
            self.remember(format!("Deleted “{name}”."));
            let next = at.and_then(|i| visible.get(i + 1).or(i.checked_sub(1).and_then(|i| visible.get(i))));
            self.doc.draft.delete_macro(id);
            if self.selected == Some(id) {
                self.select(next.copied());
            }
            ui.close();
        }
    }

    // --------------------------------------------------------- editor

    pub fn select(&mut self, id: Option<u64>) {
        if self.selected != id {
            self.recording = false;
        }
        self.selected = id;
    }

    fn editor(&mut self, ui: &mut Ui) {
        let Some(id) = self.selected.filter(|id| self.doc.draft.get(*id).is_some()) else {
            ui.add_space(120.0);
            ui.vertical_centered(|ui| ui.label(text("Choose a macro, or press + to make one.").color(MUTE)));
            return;
        };
        let visible = self.visible();
        let folders: Vec<(Option<u64>, String, Color32)> = std::iter::once((None, "No folder".to_string(), Color32::from_gray(0xC4)))
            .chain(self.doc.draft.folders.iter().map(|f| (Some(f.id), f.name.clone(), FOLDERS[f.color as usize % FOLDERS.len()])))
            .collect();

        ui.horizontal(|ui| {
            let w = ui.available_width() - 80.0;
            let m = self.doc.draft.get_mut(id).expect("checked");
            let len = m.name.len();
            let r = ui.add(
                TextEdit::singleline(&mut m.name)
                    .font(bold_font(22.0))
                    .char_limit(MAX_NAME)
                    .frame(egui::Frame::NONE)
                    .desired_width(w),
            );
            r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Macro name"));
            if std::mem::take(&mut self.focus_name) {
                r.request_focus();
                select_all(ui, r.id, len);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button(text("More"), |ui| self.macro_menu(ui, id, &visible));
            });
        });
        let Some(m) = self.doc.draft.get(id).cloned() else { return };
        ui.horizontal(|ui| {
            let (_, name, color) = folders.iter().find(|f| f.0 == m.folder).unwrap_or(&folders[0]).clone();
            dot(ui, color, 9.0);
            let mut to = m.folder;
            named(egui::ComboBox::from_id_salt("folder-of").selected_text(text(name)).show_ui(ui, |ui| {
                for (f, name, _) in &folders {
                    ui.selectable_value(&mut to, *f, name.as_str());
                }
            }), "Folder of this macro");
            if to != m.folder {
                self.doc.draft.get_mut(id).expect("checked").folder = to;
                self.view = to.map_or(View::All, View::Folder);
            }
            if let Some(p) = model::macro_problem(&m) {
                let p = p[..1].to_uppercase() + &p[1..];
                ui.label(text(p).color(RED));
            }
        });
        ui.add_space(10.0);

        let footer = 100.0;
        egui::ScrollArea::vertical()
            .id_salt("steps")
            .auto_shrink([false, true])
            .max_height(ui.available_height() - footer)
            .stick_to_bottom(self.recording)
            .show(ui, |ui| self.steps(ui, id));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let room = m.steps.len() < MAX_STEPS;
            let label = if self.recording { "■ Stop" } else { "● Record" };
            let rec = if self.recording {
                egui::Button::new(medium(label).color(Color32::WHITE)).fill(RED).stroke(Stroke::NONE)
            } else {
                egui::Button::new(text(label).color(RED))
            };
            if ui.add_enabled(room || self.recording, rec).clicked() {
                self.recording = !self.recording;
            }
            if button(ui, room, "Paste text…").clicked() {
                self.recording = false;
                self.paste = Some(String::new());
            }
            ui.add_enabled_ui(room, |ui| {
                ui.menu_button(text("+ Step"), |ui| {
                    if ui.button("Press a key or shortcut").clicked() {
                        self.push_step(id, OwnedStep::Keys(0, 0));
                        self.open_shortcut(Target::Step(id, m.steps.len()), 0, 0);
                        ui.close();
                    }
                    if ui.button("Type text").clicked() {
                        self.push_step(id, OwnedStep::Text(String::new()));
                        self.focus_step = Some(m.steps.len());
                        ui.close();
                    }
                    if ui.button("Wait").clicked() {
                        self.push_step(id, OwnedStep::Wait(300));
                        ui.close();
                    }
                });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, true, "Try in Preview").clicked() {
                    self.tab = Tab::Preview;
                }
            });
        });
        if self.recording {
            ui.add_space(6.0);
            ui.label(
                text(if cfg!(target_os = "macos") {
                    "Recording: type, or press shortcuts. The system keeps a few for itself (such as ⌘ Space and ⌘ Tab); add those with + Step."
                } else {
                    "Recording: type, or press shortcuts. The system keeps a few for itself (such as Win L and Alt Tab); add those with + Step."
                })
                    .color(RED),
            );
        }
    }

    fn push_step(&mut self, id: u64, s: OwnedStep) {
        if let Some(m) = self.doc.draft.get_mut(id) {
            m.steps.push(s);
        }
    }

    fn steps(&mut self, ui: &mut Ui, id: u64) {
        let was = self.doc.base.get(id).map(|m| m.steps.clone());
        let focus = self.focus_step.take();
        let mut open = None;
        let mut action: Option<(usize, i32)> = None;
        let Some(m) = self.doc.draft.get_mut(id) else { return };
        let n = m.steps.len();
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, step) in m.steps.iter_mut().enumerate() {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
            let hover = ui.rect_contains_pointer(row);
            ui.painter().hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0, SOFT));
            let mut ui = ui.new_child(
                egui::UiBuilder::new().id_salt(("step", i)).max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            let ui = &mut ui;
            ui.allocate_ui_with_layout(vec2(20.0, 40.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.set_min_width(20.0);
                ui.label(text(format!("{}", i + 1)).color(MUTE));
            });
            ui.add_space(6.0);
            let kind = match step {
                OwnedStep::Keys(..) => "Press",
                OwnedStep::Text(_) => "Type",
                OwnedStep::Wait(_) => "Wait",
            };
            ui.allocate_ui_with_layout(vec2(86.0, 40.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_width(86.0);
                ui.label(text(kind).color(MUTE));
            });
            let left = (row.right() - ui.cursor().left() - 96.0).max(60.0);
            match step {
                OwnedStep::Keys(mods, key) => {
                    if shortcut_button(ui, &caps(*mods, *key), &format!("Step {} shortcut", i + 1)).clicked() {
                        open = Some((i, *mods, *key));
                    }
                }
                OwnedStep::Wait(ms) => {
                    ui.add(egui::DragValue::new(ms).suffix(" ms").speed(10.0));
                }
                OwnedStep::Text(t) => {
                    let r = ui.add(
                        TextEdit::singleline(t)
                            .hint_text("Text to type")
                            .char_limit(model::MAX_TEXT)
                            .margin(Margin::symmetric(8, 5))
                            .desired_width(left),
                    );
                    if focus == Some(i) {
                        r.request_focus();
                    }
                }
            }
            if was.as_ref().is_some_and(|w| w.get(i) != Some(step)) {
                dot(ui, AMBER, 6.0);
            }
            if hover {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if glyph(ui, true, "×", "Remove step").clicked() {
                        action = Some((i, 0));
                    }
                    if glyph(ui, i + 1 < n, "↓", "Move step down").clicked() {
                        action = Some((i, 1));
                    }
                    if glyph(ui, i > 0, "↑", "Move step up").clicked() {
                        action = Some((i, -1));
                    }
                });
            }
        }
        match action {
            Some((i, 0)) => {
                m.steps.remove(i);
            }
            Some((i, by)) => m.steps.swap(i, (i as i32 + by) as usize),
            None => {}
        }
        if n == 0 {
            ui.add_space(10.0);
            ui.label(text("No steps yet. Record keys, paste text, or add a step.").color(MUTE));
        }
        if let Some((i, mods, key)) = open {
            self.open_shortcut(Target::Step(id, i), mods, key);
        }
    }
}

fn select_all(ui: &Ui, id: egui::Id, len: usize) {
    use egui::text::{CCursor, CCursorRange};
    let mut st = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
    st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(len))));
    st.store(ui.ctx(), id);
}

//! Local selections never enqueue an account skin change or a shared look edit.
use super::{Hover, cards, panels::CurrentLook};
use crate::{app::ArcticApp, art::icons::Icon, t, tf, theme, toasts::Kind};
use arctic_core::skins::{capes, local::LocalLook};
use eframe::egui;
use std::io::Read;

#[derive(Default)]
pub(super) struct LocalPage {
    pub active: bool,
    pub selected: LocalLook,
    pub error: Option<String>,
    picker: Option<std::sync::mpsc::Receiver<Result<Option<Vec<u8>>, String>>>,
}

fn pick_cape() -> Result<Option<Vec<u8>>, String> {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("PNG", &["png"])
        .pick_file()
    else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    const LIMIT: u64 = 8 * 1024 * 1024;
    std::fs::File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT
        || !arctic_core::cosmetics::is_cape_png(&bytes)
        || image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).is_err()
    {
        return Err(t!("skins.not_a_valid_cape_png").to_owned());
    }
    Ok(Some(bytes))
}

impl ArcticApp {
    pub(super) fn local_preview(&self) -> CurrentLook {
        let look = &self.skins.local.selected;
        let skin = self
            .skins
            .library
            .skins
            .iter()
            .find(|s| Some(&s.id) == look.skin.as_ref());
        CurrentLook {
            skin_key: skin.map(|s| format!("lib:{}", s.id)),
            variant: skin.map(|s| s.variant),
            cape_key: look
                .cape
                .as_ref()
                .filter(|h| self.skins.own_capes.contains(h))
                .map(|h| format!("localcape:{h}")),
            arctic_skin: false,
        }
    }

    fn save_local(&mut self, change: impl FnOnce(&mut LocalLook)) {
        let mut next = self.skins.local.selected.clone();
        change(&mut next);
        match next.save(self.dirs.profile_root()) {
            Ok(()) => self.skins.local.selected = next,
            Err(e) => self
                .toasts
                .push(Kind::Error, t!("skins.local_save_error"), e.to_string()),
        }
    }

    pub(super) fn local_page(&mut self, ui: &mut egui::Ui) {
        if let Some(error) = &self.skins.local.error {
            ui.label(error.as_str());
            return;
        }
        let ctx = ui.ctx().clone();
        let p = self.palette();
        if let Some(rx) = &self.skins.local.picker {
            use std::sync::mpsc::TryRecvError;
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.skins.local.picker = None,
                Ok(result) => {
                    self.skins.local.picker = None;
                    match result {
                        Ok(Some(bytes)) => match capes::save(&self.own_capes_dir(), &bytes) {
                            Ok(hash) => {
                                self.skins.own_capes.retain(|h| h != &hash);
                                self.skins.own_capes.insert(0, hash.clone());
                                self.save_local(|l| l.cape = Some(hash));
                            }
                            Err(e) => self.toasts.push(
                                Kind::Error,
                                t!("skins.local_save_error"),
                                e.to_string(),
                            ),
                        },
                        Ok(None) => {}
                        Err(e) => self
                            .toasts
                            .push(Kind::Error, t!("skins.could_not_read_file"), e),
                    }
                }
            }
        }
        ui.label(t!("skins.local_help"));
        ui.add_space(8.0);
        let hover = self.skins.hover.take();
        ui.horizontal_top(|ui| {
            theme::card(p).show(ui, |ui| {
                ui.set_width(super::panels::PREVIEW_W);
                egui::ScrollArea::vertical()
                    .id_salt("local_preview")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            self.preview_panel(ui, hover.as_ref());
                            ui.horizontal_wrapped(|ui| {
                                if ui.button(t!("skins.local_reset_skin")).clicked() {
                                    self.save_local(|l| l.skin = None);
                                }
                                if ui.button(t!("skins.local_reset_cape")).clicked() {
                                    self.save_local(|l| l.cape = None);
                                }
                            });
                        });
                    });
            });
            egui::ScrollArea::vertical()
                .id_salt("local_library")
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.heading(t!("skins.skins"));
                            if ui.button(t!("skins.add_skin")).clicked() {
                                self.tasks.pick_skin_file();
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            for s in self.skins.library.skins.clone() {
                                let selected =
                                    self.skins.local.selected.skin.as_ref() == Some(&s.id);
                                if self
                                    .skin_tile(
                                        ui,
                                        &format!("lib:{}", s.id),
                                        &s.name,
                                        Some(s.variant),
                                        selected,
                                    )
                                    .clicked()
                                {
                                    self.save_local(|l| l.skin = Some(s.id));
                                }
                            }
                        });
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.heading(t!("skins.capes"));
                            if ui
                                .add_enabled(
                                    self.skins.local.picker.is_none(),
                                    egui::Button::new(t!("skins.local_add_cape")),
                                )
                                .clicked()
                            {
                                let (tx, rx) = std::sync::mpsc::channel();
                                self.skins.local.picker = Some(rx);
                                let repaint = ctx.clone();
                                std::thread::spawn(move || {
                                    let _ = tx.send(pick_cape());
                                    repaint.request_repaint();
                                });
                            }
                        });
                        let now = ui.input(|i| i.time);
                        ui.horizontal_wrapped(|ui| {
                            let own = self.skins.own_capes.clone();
                            for (i, hash) in own.iter().enumerate() {
                                let key = format!("localcape:{hash}");
                                let tex = self.cape_card_texture(&ctx, &key, None, now);
                                let selected =
                                    self.skins.local.selected.cape.as_ref() == Some(hash);
                                let r = cards::cape_card(
                                    ui,
                                    p,
                                    tex,
                                    Icon::Close,
                                    &tf!("skins.your_cape", i = own.len() - i),
                                    None,
                                    selected,
                                );
                                if r.hovered() {
                                    self.skins.hover = Some(Hover::Cape(Some(key)));
                                }
                                if r.clicked() {
                                    self.save_local(|l| l.cape = Some(hash.clone()));
                                }
                            }
                        });
                    });
                });
        });
    }
}

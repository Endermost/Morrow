use arctic_core::local_looks::LocalLook;
use eframe::egui::{self, RichText};
use crate::app::{AddAccount, ArcticApp};
use crate::{theme, widgets};
use crate::toasts::Kind;

impl ArcticApp {
    pub(super) fn ensure_local_catalog(&mut self) {
        if self.skins.cosmetic_catalog.catalog.is_some() { return; }
        self.skins.cosmetic_catalog.catalog = Some(crate::skin_tasks::CosmeticCatalog { items: Vec::new(), textures: Vec::new(), meshes: Vec::new() });
    }
    pub(super) fn refresh_local_selection(&mut self) {
        let Some(account) = self.accounts.active() else {
            self.skins.local_selection = None;
            return;
        };
        let root = self.dirs.profile_root().to_path_buf();
        let id = account.id.clone();
        let stamp = std::fs::metadata(arctic_core::local_looks::path(&root, &id)).ok().and_then(|m| m.modified().ok());
        if self.skins.local_selection.as_ref().is_some_and(|(p, a, _)| *p == root && *a == id) && self.skins.local_selection_stamp == stamp { return; }
        self.skins.local_selection_stamp = stamp;
        self.clear_local_preview_cache();
        self.skins.local_selection = match LocalLook::load(&root, &id) {
            Ok(look) => Some((root, id, look)),
            Err(e) => { self.toasts.push(Kind::Error, "Could not read local cosmetics", e.to_string()); None }
        };
    }

    fn clear_local_preview_cache(&mut self) {
        for key in ["askin:local", "acape:local"] {
            self.skins.textures.remove(key);
            self.skins.failed.remove(key);
        }
    }

    pub(super) fn edit_local_look(&mut self, change: impl FnOnce(&mut LocalLook) -> arctic_core::Result<()>) {
        self.refresh_local_selection();
        let Some((root, id, mut look)) = self.skins.local_selection.clone() else { return; };
        match change(&mut look).and_then(|_| look.save(&root, &id)) {
            Ok(()) => {
                self.clear_local_preview_cache();
                self.skins.local_selection_stamp = std::fs::metadata(arctic_core::local_looks::path(&root, &id)).ok().and_then(|m| m.modified().ok());
                self.skins.local_selection = Some((root, id, look));
            }
            Err(e) => self.toasts.push(Kind::Error, "Could not save local cosmetics", e.to_string()),
        }
    }

    pub(super) fn local_cosmetics_page(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        widgets::page_header(ui, p, "Cosmetics", "Your look is stored only on this device.");
        if self.accounts.active().is_none() {
            if ui.button("Add offline account").clicked() { self.add_account = AddAccount::Choose; }
            return;
        }
        let hover = self.skins.hover.take();
        ui.horizontal_top(|ui| {
            theme::card(p).show(ui, |ui| {
                ui.vertical(|ui| {
                    self.preview_panel(ui, hover.as_ref());
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Reset skin").clicked() { self.stop_wearing_skin(); }
                        if ui.button("Remove cape").clicked() { self.edit_local_look(|look| look.set_cape(None)); }
                    });
                });
            });
            egui::ScrollArea::vertical().id_salt("local_cosmetics").show(ui, |ui| {
                ui.heading("Skins");
                if ui.button("Import skin").clicked() { self.tasks.pick_skin_file(); }
                let entries = self.skins.library.skins.clone();
                ui.horizontal_wrapped(|ui| {
                    for entry in entries {
                        let response = self.skin_tile(ui, &format!("lib:{}", entry.id), &entry.name, Some(entry.variant), false);
                        if response.clicked() { self.wear_skin(&entry); }
                    }
                });
                ui.separator();
                ui.heading("Capes");
                if ui.button("Import cape (PNG or GIF)").clicked() {
                    self.tasks.pick_cape_file(ui.ctx().input(|i| i.max_texture_side));
                }
                for (i, hash) in self.skins.own_capes.clone().iter().enumerate() {
                    if ui.button(format!("Cape {}", i + 1)).clicked() { self.wear_own_cape(hash); }
                }
                ui.label(RichText::new("Private on-device appearance").small().color(p.muted));
                ui.add_space(10.0);
            });
        });
    }
}
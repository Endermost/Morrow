//! Per-local-profile cosmetic preferences. Never uses an HTTP client or account credentials.
use std::path::{Path, PathBuf};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use crate::{Error, Result};
use crate::skins::{self, Variant};

const MAX_CAPE_BYTES: usize = 2 * 1024 * 1024;
const MAX_LOOK_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalLook {
    pub skin_png: Option<String>,
    pub slim: bool,
    pub cape_png: Option<String>,
    pub cosmetics: Vec<String>,
}

fn error(message: &str) -> Error { Error::Other(message.to_owned()) }

/// Separate per-account store with no user-controlled file path components.
pub fn path(profile: &Path, account_id: &str) -> PathBuf {
    let key = hex::encode(Sha256::digest(account_id.as_bytes()));
    profile.join("local-looks").join(key).join("look.json")
}

fn check_cape(png: &[u8]) -> Result<()> {
    if png.len() > MAX_CAPE_BYTES || !crate::cosmetics::is_cape_png(png) {
        return Err(error("Invalid cape image"));
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|_| error("Invalid cape PNG"))?;
    let size = reader.output_buffer_size().ok_or_else(|| error("Cape image too large"))?;
    if size > 64 * 1024 * 1024 { return Err(error("Cape image too large")); }
    let mut bytes = vec![0; size];
    reader.next_frame(&mut bytes).map_err(|_| error("Invalid cape PNG"))?;
    Ok(())
}

impl LocalLook {
    pub fn skin_bytes(&self) -> Option<Vec<u8>> { STANDARD.decode(self.skin_png.as_ref()?).ok() }
    pub fn cape_bytes(&self) -> Option<Vec<u8>> { STANDARD.decode(self.cape_png.as_ref()?).ok() }
    pub fn load(profile: &Path, account_id: &str) -> Result<Self> {
        let p = path(profile, account_id);
        if std::fs::metadata(&p).is_ok_and(|meta| meta.len() > MAX_LOOK_BYTES) {
            return Err(error("Local look file too large"));
        }
        let mut look: Self = crate::storage::load_json(&p)?.unwrap_or_default();
        // Legacy accessory selections are intentionally ignored in the skins-and-capes alpha.
        look.cosmetics.clear();
        look.validate()?;
        Ok(look)
    }

    pub fn save(&self, profile: &Path, account_id: &str) -> Result<()> {
        self.validate()?;
        let mut selection = self.clone(); selection.cosmetics.clear();
        crate::storage::save_json(&path(profile, account_id), &selection)
    }

    pub fn set_skin(&mut self, png: Option<&[u8]>, variant: Variant) -> Result<()> {
        if let Some(bytes) = png {
            skins::decode(bytes)?;
        }
        self.skin_png = png.map(|bytes| STANDARD.encode(bytes));
        self.slim = png.is_some() && variant == Variant::Slim;
        Ok(())
    }

    pub fn set_cape(&mut self, png: Option<&[u8]>) -> Result<()> {
        if let Some(bytes) = png { check_cape(bytes)?; }
        self.cape_png = png.map(|bytes| STANDARD.encode(bytes));
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        if let Some(skin) = &self.skin_png {
            if skin.len() > (skins::MAX_SKIN_BYTES * 4 / 3 + 4) {
                return Err(error("Skin file too large"));
            }
            let bytes = STANDARD.decode(skin).map_err(|_| error("Invalid skin data"))?;
            skins::decode(&bytes)?;
        }
        if let Some(cape) = &self.cape_png {
            if cape.len() > (MAX_CAPE_BYTES * 4 / 3 + 4) {
                return Err(error("Cape file too large"));
            }
            let bytes = STANDARD.decode(cape).map_err(|_| error("Invalid cape data"))?;
            check_cape(&bytes)?;
        }
        if self.cosmetics.len() > 8 || self.cosmetics.iter().any(|id| {
            id.is_empty() || id.len() > 32 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        }) {
            return Err(error("Invalid local cosmetic identifier"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut bytes, w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&vec![255; (w*h*4) as usize]).unwrap();
        }
        bytes
    }
    #[test]
    fn local_look_is_private_per_account_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let mut look = LocalLook::default();
        look.set_skin(Some(&png(64, 64)), Variant::Slim).unwrap();
        look.set_cape(Some(&png(64, 32))).unwrap();
        look.save(dir.path(), "../account/one").unwrap();
        assert_eq!(LocalLook::load(dir.path(), "../account/one").unwrap(), look);
        assert_eq!(LocalLook::load(dir.path(), "account-two").unwrap(), LocalLook::default());
        assert!(path(dir.path(), "../account/one").starts_with(dir.path().join("local-looks")));
        look.set_skin(None, Variant::Classic).unwrap();
        look.set_cape(None).unwrap();
        look.save(dir.path(), "../account/one").unwrap();
        assert_eq!(LocalLook::load(dir.path(), "../account/one").unwrap(), LocalLook::default());
    }
    #[test]
    fn malformed_images_and_path_like_items_are_rejected() {
        let mut look = LocalLook::default();
        assert!(look.set_skin(Some(b"bad"), Variant::Classic).is_err());
        assert!(look.set_cape(Some(b"bad")).is_err());
        assert!(look.set_skin(Some(&png(32, 32)), Variant::Classic).is_err());
        look.cosmetics = vec!["../private".to_owned()];
        assert!(look.validate().is_err());
    }
}
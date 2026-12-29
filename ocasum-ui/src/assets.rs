use gpui::{AssetSource, Result, SharedString};
use gpui_kit_assets::AllAssets;
use std::borrow::Cow;

const OCASUM_PNG: &[u8] = include_bytes!("../../assets/ocasum.png");

pub struct OcasumAssets;

impl AssetSource for OcasumAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == "ocasum.png" {
            return Ok(Some(Cow::Borrowed(OCASUM_PNG)));
        }
        AllAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut items = AllAssets.list(path)?;
        if path.is_empty() {
            items.push(SharedString::from("ocasum.png"));
        }
        Ok(items)
    }
}

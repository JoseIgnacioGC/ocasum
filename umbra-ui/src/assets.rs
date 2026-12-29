use gpui::{AssetSource, Result, SharedString};
use gpui_kit_assets::AllAssets;
use std::borrow::Cow;

const UMBRA_PNG: &[u8] = include_bytes!("../../assets/umbra.png");

pub struct UmbraAssets;

impl AssetSource for UmbraAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == "umbra.png" {
            return Ok(Some(Cow::Borrowed(UMBRA_PNG)));
        }
        AllAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut items = AllAssets.list(path)?;
        if path.is_empty() {
            items.push(SharedString::from("umbra.png"));
        }
        Ok(items)
    }
}

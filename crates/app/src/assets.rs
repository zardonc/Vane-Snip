use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

gpui_kit::assets::icon_assets!(
    ExtraIcons,
    [
        Save,
        ChevronUp,
        ChevronDown,
        Trash,
        Pencil,
        Pin,
        X,
        ArrowLeftRight
    ]
);

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(icon) = ExtraIcons.load(path)? {
            return Ok(Some(icon));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut icons = gpui_kit::assets::Assets.list(path)?;
        icons.extend(ExtraIcons.list(path)?);
        icons.sort();
        icons.dedup();
        Ok(icons)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_and_default_copy_icons_are_bundled() {
        for name in [
            gpui_kit::assets::IconName::Save,
            gpui_kit::assets::IconName::Copy,
            gpui_kit::assets::IconName::ChevronUp,
            gpui_kit::assets::IconName::ChevronDown,
            gpui_kit::assets::IconName::Trash,
            gpui_kit::assets::IconName::Pencil,
            gpui_kit::assets::IconName::Pin,
            gpui_kit::assets::IconName::X,
            gpui_kit::assets::IconName::ArrowLeftRight,
            gpui_kit::assets::IconName::ArrowLeft,
            gpui_kit::assets::IconName::Settings,
        ] {
            let path = name.path();
            assert!(AppAssets.load(&path).unwrap().is_some());
            assert!(AppAssets.list("icons/").unwrap().contains(&path));
        }
    }
}

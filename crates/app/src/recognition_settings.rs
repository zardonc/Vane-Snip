//! User-editable recognition prompts, defaults and image upload limits.
use crate::shell::{Shell, pill};
use gpui::{Context, Window, div, prelude::*, px, rgb};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};
use std::collections::HashMap;
use vane_core::{
    i18n::{Catalog, Locale},
    recognition::{CustomPreset, DefaultRecognition, RecognitionSettings, RecognizedType},
};

fn localized(catalog: &Catalog, locale: Locale, key: &'static str) -> String {
    catalog.text(locale, key).into()
}

fn current(view: &Shell) -> RecognitionSettings {
    view.settings.current().recognition
}

fn update(
    view: &mut Shell,
    change: impl FnOnce(&mut RecognitionSettings),
    cx: &mut Context<Shell>,
) {
    let mut settings = current(view);
    change(&mut settings);
    let result = view.settings.save_recognition(settings);
    let ok = result.is_ok();
    view.recognition_notice = result
        .err()
        .map(|e| Catalog::global().configuration_error(view.locale(), &e.to_string()));
    if ok {
        crate::recognition::notify_settings_changed(cx);
    }
    cx.notify();
}

pub(crate) fn delete_custom_preset(
    settings: &mut RecognitionSettings,
    drafts: &mut HashMap<u64, String>,
    id: u64,
) -> bool {
    drafts.remove(&id);
    if let Some(i) = settings.custom.iter().position(|p| p.id == id) {
        settings.custom.remove(i);
        if settings.default_action == DefaultRecognition::Custom(id) {
            settings.default_action = DefaultRecognition::Auto;
        }
        if settings.last_used == Some(DefaultRecognition::Custom(id)) {
            settings.last_used = None;
        }
        true
    } else {
        false
    }
}

pub(crate) fn next_custom_preset_id(
    settings: &RecognitionSettings,
    drafts: &HashMap<u64, String>,
    last_assigned: u64,
) -> u64 {
    let max_used = settings
        .custom
        .iter()
        .map(|p| p.id)
        .chain(drafts.keys().copied())
        .chain(std::iter::once(last_assigned))
        .max()
        .unwrap_or(0);
    max_used.checked_add(1).unwrap_or_else(|| {
        (1..u64::MAX)
            .find(|id| !settings.custom.iter().any(|p| p.id == *id) && !drafts.contains_key(id))
            .unwrap_or(u64::MAX)
    })
}

pub(crate) fn parse_image_setting(
    dimension: bool,
    raw: &str,
    catalog: &Catalog,
    locale: Locale,
) -> Result<u32, String> {
    let trimmed = raw.trim();
    if dimension {
        match trimmed.parse::<u32>() {
            Ok(n) if (1..=16384).contains(&n) => Ok(n),
            _ => Err(localized(catalog, locale, "recognition_invalid_dimension")),
        }
    } else {
        match trimmed.parse::<u32>() {
            Ok(n) if (1..=100).contains(&n) => Ok(n),
            _ => Err(localized(
                catalog,
                locale,
                "recognition_invalid_jpeg_quality",
            )),
        }
    }
}

fn key(action: &DefaultRecognition) -> String {
    match action {
        DefaultRecognition::Auto => "auto".into(),
        DefaultRecognition::OfflineText => "offline".into(),
        DefaultRecognition::LastUsed => "last".into(),
        DefaultRecognition::Builtin(kind) => format!("builtin:{kind:?}"),
        DefaultRecognition::Custom(id) => format!("custom:{id}"),
    }
}

pub(crate) fn page(view: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> SettingPage {
    let locale = view.locale();
    let catalog = Catalog::global();
    let palette = vane_core::theme::Palette::for_appearance(view.appearance(window));
    let settings = current(view);
    let kinds = [
        (RecognizedType::Text, "preset_text"),
        (RecognizedType::Table, "preset_table"),
        (RecognizedType::Formula, "preset_formula"),
        (RecognizedType::Code, "preset_code"),
        (RecognizedType::List, "preset_list"),
        (RecognizedType::Qr, "preset_qr"),
        (RecognizedType::Question, "preset_question"),
    ];
    let mut options = vec![
        (
            "offline".into(),
            localized(catalog, locale, "extract_text").into(),
        ),
        (
            "auto".into(),
            localized(catalog, locale, "recognition_auto").into(),
        ),
        (
            "last".into(),
            localized(catalog, locale, "recognition_last_used").into(),
        ),
    ];
    options.extend(kinds.iter().map(|(kind, text_key)| {
        (
            key(&DefaultRecognition::Builtin(*kind)).into(),
            localized(catalog, locale, text_key).into(),
        )
    }));
    options.extend(settings.custom.iter().map(|p| {
        (
            key(&DefaultRecognition::Custom(p.id)).into(),
            p.name.clone().into(),
        )
    }));
    let get = cx.weak_entity();
    let set = cx.weak_entity();
    let default = SettingItem::new(
        localized(catalog, locale, "recognition_default_action"),
        SettingField::dropdown(
            options,
            move |cx| {
                get.read_with(cx, |view, _| key(&current(view).default_action).into())
                    .unwrap_or_else(|_| "auto".into())
            },
            move |value: gpui::SharedString, cx| {
                let _ = set.update(cx, |view, cx| {
                    update(
                        view,
                        |settings| {
                            let choice = if value == "auto" {
                                Some(DefaultRecognition::Auto)
                            } else if value == "offline" {
                                Some(DefaultRecognition::OfflineText)
                            } else if value == "last" {
                                Some(DefaultRecognition::LastUsed)
                            } else {
                                kinds
                                    .iter()
                                    .map(|(kind, _)| DefaultRecognition::Builtin(*kind))
                                    .chain(
                                        settings
                                            .custom
                                            .iter()
                                            .map(|p| DefaultRecognition::Custom(p.id)),
                                    )
                                    .find(|action| key(action) == value.as_str())
                            };
                            if let Some(choice) = choice {
                                settings.default_action = choice;
                            }
                        },
                        cx,
                    )
                });
            },
        ),
    )
    .id("recognition-default");

    let restore_label = localized(catalog, locale, "recognition_restore_default");
    let mut builtins = Vec::new();
    for (index, (kind, text_key)) in kinds
        .into_iter()
        .filter(|(kind, _)| *kind != RecognizedType::Qr)
        .enumerate()
    {
        let get = cx.weak_entity();
        let set = cx.weak_entity();
        builtins.push(
            SettingItem::new(
                localized(catalog, locale, text_key),
                SettingField::input(
                    move |cx| {
                        get.read_with(cx, |view, _| current(view).prompt(kind).to_owned().into())
                            .unwrap_or_else(|_| "".into())
                    },
                    move |value: gpui::SharedString, cx| {
                        let _ = set.update(cx, |view, cx| {
                            update(
                                view,
                                |settings| settings.set_prompt(kind, value.to_string()),
                                cx,
                            )
                        });
                    },
                ),
            )
            .id(format!("recognition-prompt-{index}")),
        );
        let weak = cx.weak_entity();
        let restore_label = restore_label.clone();
        builtins.push(
            SettingItem::render(move |_, _, _cx| {
                let weak = weak.clone();
                div().child(
                    Button::new(("restore-prompt", index))
                        .rounded_full()
                        .label(restore_label.clone())
                        .on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |view, cx| {
                                update(view, |settings| settings.restore_prompt(kind), cx)
                            });
                        }),
                )
            })
            .id(format!("recognition-restore-{index}")),
        );
    }
    let name_label = localized(catalog, locale, "recognition_prompt_name");
    let body_label = localized(catalog, locale, "recognition_prompt_body");
    let move_up_label = localized(catalog, locale, "recognition_move_up");
    let move_down_label = localized(catalog, locale, "recognition_move_down");
    let delete_label = localized(catalog, locale, "recognition_delete");
    let mut custom = Vec::new();
    for (index, preset) in settings.custom.iter().enumerate() {
        let id = preset.id;
        for (is_name, field_label) in [(true, name_label.clone()), (false, body_label.clone())] {
            let get = cx.weak_entity();
            let set = cx.weak_entity();
            custom.push(
                SettingItem::new(
                    field_label,
                    SettingField::input(
                        move |cx| {
                            get.read_with(cx, |view, _| {
                                if is_name
                                    && let Some(draft) = view.recognition_name_drafts.get(&id)
                                {
                                    return draft.clone().into();
                                }
                                current(view)
                                    .custom
                                    .iter()
                                    .find(|p| p.id == id)
                                    .map(|p| {
                                        if is_name {
                                            p.name.clone()
                                        } else {
                                            p.prompt.clone()
                                        }
                                    })
                                    .unwrap_or_default()
                                    .into()
                            })
                            .unwrap_or_else(|_| "".into())
                        },
                        move |value: gpui::SharedString, cx| {
                            let _ = set.update(cx, |view, cx| {
                                if is_name && value.trim().is_empty() {
                                    view.recognition_name_drafts.insert(id, value.to_string());
                                    cx.notify();
                                    return;
                                }
                                if is_name {
                                    view.recognition_name_drafts.remove(&id);
                                }
                                update(
                                    view,
                                    |settings| {
                                        if let Some(p) =
                                            settings.custom.iter_mut().find(|p| p.id == id)
                                        {
                                            if is_name {
                                                p.name = value.to_string();
                                            } else {
                                                p.prompt = value.to_string();
                                            }
                                        }
                                    },
                                    cx,
                                )
                            });
                        },
                    ),
                )
                .id(format!("custom-prompt-{id}-{is_name}")),
            );
        }
        let weak = cx.weak_entity();
        let move_up_label = move_up_label.clone();
        let move_down_label = move_down_label.clone();
        let delete_label = delete_label.clone();
        custom.push(
            SettingItem::render(move |_, _, _cx| {
                let mut row = div().flex().gap_2();
                for (operation, icon, tooltip) in [
                    ("up", IconName::ChevronUp, move_up_label.clone()),
                    ("down", IconName::ChevronDown, move_down_label.clone()),
                    ("delete", IconName::Trash, delete_label.clone()),
                ] {
                    let weak = weak.clone();
                    row = row.child(
                        Button::new((operation, index))
                            .rounded_full()
                            .icon(icon)
                            .accessibility_label(tooltip.clone())
                            .tooltip(tooltip)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    if operation == "delete" {
                                        let mut drafts =
                                            std::mem::take(&mut view.recognition_name_drafts);
                                        update(
                                            view,
                                            |settings| {
                                                delete_custom_preset(settings, &mut drafts, id);
                                            },
                                            cx,
                                        );
                                        view.recognition_name_drafts = drafts;
                                        return;
                                    }
                                    update(
                                        view,
                                        |settings| {
                                            if let Some(i) =
                                                settings.custom.iter().position(|p| p.id == id)
                                            {
                                                match operation {
                                                    "up" if i > 0 => settings.custom.swap(i, i - 1),
                                                    "down" if i + 1 < settings.custom.len() => {
                                                        settings.custom.swap(i, i + 1)
                                                    }
                                                    _ => {}
                                                }
                                            }
                                        },
                                        cx,
                                    )
                                });
                            }),
                    );
                }
                row
            })
            .id(format!("custom-actions-{id}")),
        );
    }
    let weak = cx.weak_entity();
    let add_label = localized(catalog, locale, "recognition_add_prompt");
    let new_prompt_name = localized(catalog, locale, "recognition_new_prompt");
    custom.push(
        SettingItem::render(move |_, _, cx| {
            let weak = weak.clone();
            let new_prompt_name = new_prompt_name.clone();
            div().child(
                pill("add-prompt", add_label.clone(), false, palette, cx).on_click(
                    move |_, _, cx| {
                        let new_prompt_name = new_prompt_name.clone();
                        let _ = weak.update(cx, |view, cx| {
                            let drafts = view.recognition_name_drafts.clone();
                            let last = view.last_recognition_preset_id;
                            let mut assigned = last;
                            update(
                                view,
                                |settings| {
                                    let id = next_custom_preset_id(settings, &drafts, last);
                                    assigned = id;
                                    settings.custom.push(CustomPreset {
                                        id,
                                        name: new_prompt_name.clone(),
                                        prompt: String::new(),
                                    });
                                },
                                cx,
                            );
                            if view.recognition_notice.is_none() {
                                view.last_recognition_preset_id = assigned;
                            }
                        });
                    },
                ),
            )
        })
        .id("add-custom-prompt"),
    );

    let mut image_fields = Vec::new();
    for (dimension, text_key) in [
        (true, "recognition_max_dimension"),
        (false, "recognition_jpeg_quality"),
    ] {
        let get = cx.weak_entity();
        let set = cx.weak_entity();
        image_fields.push(
            SettingItem::new(
                localized(catalog, locale, text_key),
                SettingField::input(
                    move |cx| {
                        get.read_with(cx, |view, _| {
                            let image = current(view).image;
                            if dimension {
                                image.max_dimension.to_string()
                            } else {
                                image.jpeg_quality.to_string()
                            }
                            .into()
                        })
                        .unwrap_or_else(|_| "".into())
                    },
                    move |value: gpui::SharedString, cx| {
                        let _ = set.update(cx, |view, cx| {
                            let catalog = Catalog::global();
                            match parse_image_setting(
                                dimension,
                                value.as_str(),
                                catalog,
                                view.locale(),
                            ) {
                                Ok(number) => {
                                    update(
                                        view,
                                        |settings| {
                                            if dimension {
                                                settings.image.max_dimension = number;
                                            } else {
                                                settings.image.jpeg_quality = number as u8;
                                            }
                                        },
                                        cx,
                                    );
                                }
                                Err(error) => {
                                    view.recognition_notice = Some(error);
                                    cx.notify();
                                }
                            }
                        });
                    },
                ),
            )
            .id(format!("recognition-image-{dimension}")),
        );
    }
    let mut page = SettingPage::new(localized(catalog, locale, "recognition_settings"))
        .group(
            SettingGroup::new()
                .title(localized(catalog, locale, "recognition_default_group"))
                .item(default),
        )
        .group(
            SettingGroup::new()
                .title(localized(catalog, locale, "recognition_builtin_group"))
                .items(builtins),
        )
        .group(
            SettingGroup::new()
                .title(localized(catalog, locale, "recognition_custom_group"))
                .items(custom),
        )
        .group(
            SettingGroup::new()
                .title(localized(catalog, locale, "recognition_image_group"))
                .items(image_fields),
        );
    if let Some(notice) = view.recognition_notice.clone() {
        page = page.group(
            SettingGroup::new().item(SettingItem::render(move |_, _, _| {
                div()
                    .rounded(px(16.))
                    .p_3()
                    .bg(rgb(palette.peach))
                    .text_color(rgb(palette.peach_ink))
                    .child(notice.clone())
            })),
        );
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deleting_custom_preset_clears_draft_and_avoids_reusing_stale_id() {
        let mut settings = RecognitionSettings::default();
        settings.custom.push(CustomPreset {
            id: 1,
            name: "First".into(),
            prompt: "Do something".into(),
        });
        settings.default_action = DefaultRecognition::Custom(1);
        settings.last_used = Some(DefaultRecognition::Custom(1));
        let mut drafts = HashMap::new();
        drafts.insert(1, "".into());

        assert!(delete_custom_preset(&mut settings, &mut drafts, 1));
        assert!(settings.custom.is_empty());
        assert!(!drafts.contains_key(&1));
        assert_eq!(settings.default_action, DefaultRecognition::Auto);
        assert_eq!(settings.last_used, None);

        let next = next_custom_preset_id(&settings, &drafts, 1);
        assert_ne!(next, 1);
        assert_eq!(next, 2);
    }

    #[test]
    fn image_settings_validation_rejects_non_numeric_and_out_of_range() {
        let catalog = Catalog::bundled();
        assert_eq!(
            parse_image_setting(true, "2048", &catalog, Locale::English),
            Ok(2048)
        );
        assert_eq!(
            parse_image_setting(false, "85", &catalog, Locale::English),
            Ok(85)
        );
        for bad in ["", "abc", "0", "-5", "16385"] {
            assert_eq!(
                parse_image_setting(true, bad, &catalog, Locale::English),
                Err(catalog
                    .text(Locale::English, "recognition_invalid_dimension")
                    .to_owned())
            );
            assert_eq!(
                parse_image_setting(true, bad, &catalog, Locale::Chinese),
                Err(catalog
                    .text(Locale::Chinese, "recognition_invalid_dimension")
                    .to_owned())
            );
        }
        for bad in ["", "xyz", "0", "101", "999"] {
            assert_eq!(
                parse_image_setting(false, bad, &catalog, Locale::English),
                Err(catalog
                    .text(Locale::English, "recognition_invalid_jpeg_quality")
                    .to_owned())
            );
            assert_eq!(
                parse_image_setting(false, bad, &catalog, Locale::Chinese),
                Err(catalog
                    .text(Locale::Chinese, "recognition_invalid_jpeg_quality")
                    .to_owned())
            );
        }
    }
}

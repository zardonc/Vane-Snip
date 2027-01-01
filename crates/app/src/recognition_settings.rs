//! User-editable recognition prompts, defaults and image upload limits.
use crate::shell::{Shell, pill};
use gpui::{Context, Window, div, prelude::*};
use gpui_kit::component::button::Button;
use gpui_kit::component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};
use vane_core::{
    i18n::Locale,
    recognition::{CustomPreset, DefaultRecognition, RecognitionSettings, RecognizedType},
};

fn label(locale: Locale, zh: &'static str, en: &'static str) -> &'static str {
    if locale == Locale::Chinese { zh } else { en }
}

fn current(view: &Shell) -> RecognitionSettings {
    view.settings
        .database()
        .load_application()
        .map(|s| s.recognition)
        .unwrap_or_default()
}

fn update(
    view: &mut Shell,
    change: impl FnOnce(&mut RecognitionSettings),
    cx: &mut Context<Shell>,
) {
    let mut settings = current(view);
    change(&mut settings);
    view.model_notice = view
        .settings
        .save_recognition(settings)
        .err()
        .map(|e| e.to_string());
    cx.notify();
}

fn key(action: &DefaultRecognition) -> String {
    match action {
        DefaultRecognition::Auto => "auto".into(),
        DefaultRecognition::LastUsed => "last".into(),
        DefaultRecognition::Builtin(kind) => format!("builtin:{kind:?}"),
        DefaultRecognition::Custom(id) => format!("custom:{id}"),
    }
}

pub(crate) fn page(view: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> SettingPage {
    let locale = view.locale();
    let palette = vane_core::theme::Palette::for_appearance(view.appearance(window));
    let settings = current(view);
    let kinds = [
        (RecognizedType::Text, "普通文字", "Text"),
        (RecognizedType::Table, "表格", "Table"),
        (RecognizedType::Formula, "公式", "Formula"),
        (RecognizedType::Code, "代码", "Code"),
        (RecognizedType::List, "列表 / 日程", "List / schedule"),
        (RecognizedType::Qr, "二维码", "QR code"),
        (RecognizedType::Question, "图片问答", "Image question"),
    ];
    let mut options = vec![
        (
            "auto".into(),
            label(locale, "自动判断内容", "Detect content automatically").into(),
        ),
        ("last".into(), label(locale, "上次使用", "Last used").into()),
    ];
    options.extend(kinds.iter().map(|(kind, zh, en)| {
        (
            key(&DefaultRecognition::Builtin(*kind)).into(),
            label(locale, zh, en).into(),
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
        label(locale, "默认识别动作", "Default recognition action"),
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
                            } else if value == "last" {
                                Some(DefaultRecognition::LastUsed)
                            } else {
                                kinds
                                    .iter()
                                    .map(|(kind, _, _)| DefaultRecognition::Builtin(*kind))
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

    let mut builtins = Vec::new();
    for (index, (kind, zh, en)) in kinds.into_iter().enumerate() {
        let get = cx.weak_entity();
        let set = cx.weak_entity();
        builtins.push(
            SettingItem::new(
                label(locale, zh, en),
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
        builtins.push(
            SettingItem::render(move |_, _, _cx| {
                let weak = weak.clone();
                div().child(
                    Button::new(("restore-prompt", index))
                        .label(label(locale, "恢复默认", "Restore default"))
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
    let mut custom = Vec::new();
    for (index, preset) in settings.custom.iter().enumerate() {
        let id = preset.id;
        for (is_name, zh, en) in [(true, "名称", "Name"), (false, "提示词", "Prompt")] {
            let get = cx.weak_entity();
            let set = cx.weak_entity();
            custom.push(
                SettingItem::new(
                    label(locale, zh, en),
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
        custom.push(
            SettingItem::render(move |_, _, _cx| {
                let mut row = div().flex().gap_2();
                for (operation, zh, en) in [
                    ("up", "上移", "Move up"),
                    ("down", "下移", "Move down"),
                    ("delete", "删除", "Delete"),
                ] {
                    let weak = weak.clone();
                    row = row.child(
                        Button::new((operation, index))
                            .label(label(locale, zh, en))
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| {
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
                                                    "delete" => {
                                                        settings.custom.remove(i);
                                                        if settings.default_action
                                                            == DefaultRecognition::Custom(id)
                                                        {
                                                            settings.default_action =
                                                                DefaultRecognition::Auto;
                                                        }
                                                        if settings.last_used
                                                            == Some(DefaultRecognition::Custom(id))
                                                        {
                                                            settings.last_used = None;
                                                        }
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
    custom.push(
        SettingItem::render(move |_, _, cx| {
            let weak = weak.clone();
            div().child(
                pill(
                    "add-prompt",
                    label(locale, "新增提示词", "Add prompt"),
                    false,
                    palette,
                    cx,
                )
                .on_click(move |_, _, cx| {
                    let _ = weak.update(cx, |view, cx| {
                        update(
                            view,
                            |settings| {
                                let id = settings
                                    .custom
                                    .iter()
                                    .map(|p| p.id)
                                    .max()
                                    .and_then(|id| id.checked_add(1))
                                    .unwrap_or_else(|| {
                                        (1..u64::MAX)
                                            .find(|id| !settings.custom.iter().any(|p| p.id == *id))
                                            .unwrap_or(u64::MAX)
                                    });
                                settings.custom.push(CustomPreset {
                                    id,
                                    name: label(locale, "新提示词", "New prompt").into(),
                                    prompt: String::new(),
                                });
                            },
                            cx,
                        )
                    });
                }),
            )
        })
        .id("add-custom-prompt"),
    );

    let mut image_fields = Vec::new();
    for (dimension, zh, en) in [
        (true, "图像最大边长", "Maximum image dimension"),
        (false, "JPEG 质量（1–100）", "JPEG quality (1–100)"),
    ] {
        let get = cx.weak_entity();
        let set = cx.weak_entity();
        image_fields.push(
            SettingItem::new(
                label(locale, zh, en),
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
                            if let Ok(number) = value.parse::<u32>() {
                                update(
                                    view,
                                    |settings| {
                                        if dimension {
                                            settings.image.max_dimension = number;
                                        } else {
                                            settings.image.jpeg_quality =
                                                u8::try_from(number).unwrap_or(0);
                                        }
                                    },
                                    cx,
                                );
                            }
                        });
                    },
                ),
            )
            .id(format!("recognition-image-{dimension}")),
        );
    }
    let mut page = SettingPage::new(label(locale, "识别与提示词", "Recognition & prompts"))
        .group(
            SettingGroup::new()
                .title(label(locale, "默认动作", "Default action"))
                .item(default),
        )
        .group(
            SettingGroup::new()
                .title(label(locale, "内置提示词", "Built-in prompts"))
                .items(builtins),
        )
        .group(
            SettingGroup::new()
                .title(label(locale, "自定义提示词", "Custom prompts"))
                .items(custom),
        )
        .group(
            SettingGroup::new()
                .title(label(locale, "上传图像", "Uploaded images"))
                .items(image_fields),
        );
    if let Some(notice) = view.model_notice.clone() {
        page = page.group(
            SettingGroup::new().item(SettingItem::render(move |_, _, _| {
                div().child(notice.clone())
            })),
        );
    }
    page
}

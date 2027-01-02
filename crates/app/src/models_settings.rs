//! Model profiles and task routes in the settings center.
use crate::shell::{Shell, pill};
use gpui::{Context, Window, div, prelude::*, rgb};
use gpui_kit::component::{
    button::Button,
    setting::{SettingField, SettingGroup, SettingItem, SettingPage},
};
use vane_core::{
    config::{ModelProfile, ModelProtocol, ModelRoute},
    credentials::{CredentialStatus, WindowsCredentials},
    i18n::Locale,
    llm::{
        probe,
        service::{ModelService, TaskSlot},
    },
};

fn label(locale: Locale, zh: &'static str, en: &'static str) -> &'static str {
    if locale == Locale::Chinese { zh } else { en }
}

fn change_protocol(profile: &mut ModelProfile, protocol: ModelProtocol) {
    if profile.protocol == protocol {
        return;
    }
    profile.base_url = match protocol {
        ModelProtocol::OpenAi => "https://api.openai.com/v1",
        ModelProtocol::Anthropic => "https://api.anthropic.com",
        ModelProtocol::Gemini => "https://generativelanguage.googleapis.com",
        ModelProtocol::OpenAiCompatible => "",
    }
    .into();
    profile.protocol = protocol;
}

fn cancel_probe(view: &mut Shell) {
    if let Some(cancel) = view.model_probe_cancel.take() {
        cancel.cancel();
    }
    view.model_probe_generation = view.model_probe_generation.wrapping_add(1);
    view.model_probe_notice = None;
}

fn credentials(view: &Shell) -> Result<WindowsCredentials, String> {
    WindowsCredentials::new(view.settings.database().directory())
}

pub(crate) fn key_input(
    _window: &mut Window,
    cx: &mut Context<Shell>,
) -> gpui::Entity<crate::secret_input::SecretInput> {
    let input = cx.new(crate::secret_input::SecretInput::new);
    cx.subscribe(
        &input,
        |view, input, _: &crate::secret_input::Change, cx| {
            if input == view.model_key_input {
                cancel_probe(view);
                cx.notify();
            }
        },
    )
    .detach();
    input
}

pub(crate) fn reset_key_input(view: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    view.model_key_input
        .update(cx, |input, cx| input.clear(window, cx));
}

fn spawn_probe_completion(
    view: &mut Shell,
    rx: async_channel::Receiver<Result<probe::ProbeResult, vane_core::llm::LlmError>>,
    vision: bool,
    locale: Locale,
    generation: u64,
    cx: &mut Context<Shell>,
) {
    view.model_probe_notice = Some(label(locale, "测试中…", "Testing…").into());
    cx.spawn(async move |this, cx| {
        if let Ok(result) = rx.recv().await {
            let _ = this.update(cx, |view, cx| {
                if view.model_probe_generation == generation {
                    view.model_probe_cancel = None;
                    view.model_probe_notice = Some(match result {
                        Ok(result) => format!(
                            "{} · {} ms · {}",
                            if result.passed && vision {
                                label(
                                    locale,
                                    "视觉探测通过（并非能力保证）",
                                    "Vision check passed (not proof of capability)",
                                )
                            } else if result.passed {
                                "OK"
                            } else {
                                label(locale, "未通过", "Failed")
                            },
                            result.elapsed.as_millis(),
                            result.response
                        ),
                        Err(error) => error.to_string(),
                    });
                    cx.notify();
                }
            });
        }
    })
    .detach();
}
pub(crate) fn page(view: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> SettingPage {
    let locale = view.locale();
    let palette = vane_core::theme::Palette::for_appearance(view.appearance(window));
    let profiles = view
        .settings
        .database()
        .model_profiles()
        .unwrap_or_default();
    let mut entries = Vec::new();
    for (index, profile) in profiles.iter().cloned().enumerate() {
        let id = profile.id.clone();
        let name = profile.name.clone();
        let status = credentials(view)
            .map(|store| store.status(&id))
            .unwrap_or(CredentialStatus::Unreadable);
        let credential_label = match status {
            CredentialStatus::Configured => label(locale, "密钥已配置", "Key configured"),
            CredentialStatus::Missing => label(locale, "密钥缺失", "Key missing"),
            CredentialStatus::Unreadable => label(locale, "密钥不可读取", "Key unreadable"),
        };
        let caption = format!(
            "{} · {} · {}",
            profile.default_model, profile.base_url, credential_label
        );
        let local = vane_core::llm::openai_compatible::is_loopback_base_url(&profile.base_url);
        let weak = cx.weak_entity();
        entries.push(SettingItem::render(move |_, _, _cx| {
            let edit = weak.clone();
            let delete = weak.clone();
            let profile = profile.clone();
            let id = id.clone();
            div()
                .flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_2()
                .p_3()
                .rounded_xl()
                .bg(rgb(palette.canvas))
                .border_1()
                .border_color(rgb(palette.border))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(name.clone())
                        .child(caption.clone()),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .rounded_full()
                                .px_2()
                                .bg(rgb(palette.peach))
                                .text_color(rgb(palette.peach_ink))
                                .child(if local {
                                    label(locale, "DPAPI 加密 · 本机", "DPAPI encrypted · Local")
                                } else {
                                    label(locale, "DPAPI 加密 · 远程", "DPAPI encrypted · Remote")
                                }),
                        )
                        .child(
                            Button::new(("model-edit", index))
                                .label(label(locale, "编辑", "Edit"))
                                .on_click(move |_, window, cx| {
                                    let profile = profile.clone();
                                    let _ = edit.update(cx, |view, cx| {
                                        cancel_probe(view);
                                        view.model_timeout_text =
                                            profile.timeout_seconds.to_string();
                                        view.model_temperature_text = profile
                                            .temperature
                                            .map(|v| v.to_string())
                                            .unwrap_or_default();
                                        view.model_draft = Some(profile);
                                        view.model_notice = None;
                                        reset_key_input(view, window, cx);
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new(("model-delete", index))
                                .label(label(locale, "删除", "Delete"))
                                .on_click(move |_, window, cx| {
                                    let _ = delete.update(cx, |view, cx| {
                                        if view.model_draft.as_ref().is_some_and(|p| p.id == id) {
                                            cancel_probe(view);
                                            reset_key_input(view, window, cx);
                                        }
                                        let result = view
                                            .settings
                                            .database()
                                            .delete_model_profile(&id)
                                            .map_err(|e| e.to_string())
                                            .and_then(|_| credentials(view)?.clear(&id));
                                        let ok = result.is_ok();
                                        view.model_notice = Some(match result {
                                            Ok(()) => label(locale, "已删除", "Deleted").into(),
                                            Err(error) => error,
                                        });
                                        if ok {
                                            crate::recognition::notify_settings_changed(cx);
                                        }
                                        if view.model_draft.as_ref().is_some_and(|p| p.id == id) {
                                            view.model_draft = None;
                                        }
                                        cx.notify();
                                    });
                                }),
                        ),
                )
        }));
    }
    let weak = cx.weak_entity();
    entries.push(SettingItem::render(move |_, _, cx| {
        let weak = weak.clone();
        pill(
            "add-model",
            label(locale, "添加模型", "Add model"),
            true,
            palette,
            cx,
        )
        .on_click(move |_, window, cx| {
            let _ = weak.update(cx, |view, cx| {
                cancel_probe(view);
                let nonce = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                view.model_draft = Some(ModelProfile {
                    id: format!("model-{nonce}"),
                    name: String::new(),
                    protocol: ModelProtocol::OpenAi,
                    base_url: "https://api.openai.com/v1".into(),
                    default_model: String::new(),
                    timeout_seconds: 30,
                    temperature: None,
                });
                view.model_timeout_text = "30".into();
                view.model_temperature_text.clear();
                reset_key_input(view, window, cx);
                view.model_notice = None;
                cx.notify();
            });
        })
    }));

    let mut groups = Vec::new();
    let get_alternate = cx.weak_entity();
    let set_alternate = cx.weak_entity();
    let alternate_options = ["zh-CN", "zh-TW", "en", "ja", "ko", "fr", "de", "es", "ru"]
        .into_iter()
        .map(|s| (s.into(), s.into()))
        .collect();
    groups.push(
        SettingGroup::new()
            .title(label(locale, "翻译", "Translation"))
            .item(SettingItem::new(
                label(locale, "第二常用目标语种", "Alternate target language"),
                SettingField::dropdown(
                    alternate_options,
                    move |cx| {
                        get_alternate
                            .read_with(cx, |view, _| {
                                view.settings
                                    .current()
                                    .translation
                                    .alternate_target
                                    .clone()
                                    .into()
                            })
                            .unwrap_or_else(|_| "en".into())
                    },
                    move |value: gpui::SharedString, cx| {
                        let _ = set_alternate.update(cx, |view, cx| {
                            let mut settings = view.settings.current().translation.clone();
                            settings.alternate_target = value.to_string();
                            view.model_notice = view
                                .settings
                                .save_translation(settings)
                                .err()
                                .map(|e| e.to_string());
                            cx.notify();
                        });
                    },
                ),
            )),
    );
    let get_mode = cx.weak_entity();
    let set_mode = cx.weak_entity();
    groups.push(SettingGroup::new().item(SettingItem::new(
        label(locale, "截图翻译模式", "Screenshot translation mode"),
        SettingField::dropdown(
            vec![
                (
                    "ocr".into(),
                    label(locale, "OCR 后翻译", "OCR then translate").into(),
                ),
                (
                    "vision".into(),
                    label(locale, "视觉模型直译", "Vision model").into(),
                ),
            ],
            move |cx| {
                get_mode
                    .read_with(cx, |view, _| {
                        match view.settings.current().translation.screenshot_mode {
                            vane_core::settings::ScreenshotTranslationMode::Ocr => "ocr".into(),
                            vane_core::settings::ScreenshotTranslationMode::Vision => {
                                "vision".into()
                            }
                        }
                    })
                    .unwrap_or_else(|_| "ocr".into())
            },
            move |value: gpui::SharedString, cx| {
                let _ = set_mode.update(cx, |view, cx| {
                    let mut settings = view.settings.current().translation.clone();
                    settings.screenshot_mode = if value.as_ref() == "vision" {
                        vane_core::settings::ScreenshotTranslationMode::Vision
                    } else {
                        vane_core::settings::ScreenshotTranslationMode::Ocr
                    };
                    view.model_notice = view
                        .settings
                        .save_translation(settings)
                        .err()
                        .map(|e| e.to_string());
                    cx.notify();
                });
            },
        ),
    )));
    let deepl_status =
        vane_core::translation::deepl_credentials(view.settings.database().directory())
            .map(|store| store.status("deepl"))
            .unwrap_or(CredentialStatus::Unreadable);
    let deepl_input = view.deepl_key_input.clone();
    let weak_deepl = cx.weak_entity();
    groups.push(
        SettingGroup::new()
            .title("DeepL")
            .items(vec![SettingItem::render(move |_, _, cx| {
                let save = weak_deepl.clone();
                let clear = weak_deepl.clone();
                let status = match deepl_status {
                    CredentialStatus::Configured => label(locale, "密钥已配置", "Key configured"),
                    CredentialStatus::Missing => label(locale, "密钥缺失", "Key missing"),
                    CredentialStatus::Unreadable => label(locale, "密钥不可读取", "Key unreadable"),
                };
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(status)
                    .child(
                        gpui_kit::component::input::Input::new(&deepl_input)
                            .aria_label("DeepL API key"),
                    )
                    .child(
                        pill(
                            "save-deepl",
                            label(locale, "保存", "Save"),
                            true,
                            palette,
                            cx,
                        )
                        .on_click(move |_, window, cx| {
                            let _ = save.update(cx, |view, cx| {
                                let secret = zeroize::Zeroizing::new(
                                    view.deepl_key_input.read(cx).value().to_string(),
                                );
                                let result = vane_core::translation::deepl_credentials(
                                    view.settings.database().directory(),
                                )
                                .and_then(|store| store.write("deepl", secret.as_bytes()));
                                view.model_notice = Some(match result {
                                    Ok(()) => label(locale, "密钥已保存", "Key saved").into(),
                                    Err(error) => error,
                                });
                                view.deepl_key_input
                                    .update(cx, |v, cx| v.set_value("", window, cx));
                                cx.notify();
                            });
                        }),
                    )
                    .child(
                        pill(
                            "clear-deepl",
                            label(locale, "清除", "Clear"),
                            false,
                            palette,
                            cx,
                        )
                        .on_click(move |_, _, cx| {
                            let _ = clear.update(cx, |view, cx| {
                                let result = vane_core::translation::deepl_credentials(
                                    view.settings.database().directory(),
                                )
                                .and_then(|store| store.clear("deepl"));
                                view.model_notice = Some(match result {
                                    Ok(()) => label(locale, "密钥已清除", "Key cleared").into(),
                                    Err(error) => error,
                                });
                                cx.notify();
                            });
                        }),
                    )
            })]),
    );
    let mut routes = Vec::new();
    for (slot, zh, en, index) in [
        (TaskSlot::Translation, "文本翻译", "Text translation", 0),
        (
            TaskSlot::Recognition,
            "视觉内容识别",
            "Visual recognition",
            1,
        ),
        (
            TaskSlot::Question,
            "图片问答与自定义提示词",
            "Image questions and custom prompts",
            2,
        ),
    ] {
        let mut options: Vec<(gpui::SharedString, gpui::SharedString)> = vec![(
            "".into(),
            label(
                locale,
                if index == 2 {
                    "跟随识别"
                } else {
                    "未配置"
                },
                if index == 2 {
                    "Follow recognition"
                } else {
                    "Not configured"
                },
            )
            .into(),
        )];
        options.extend(
            profiles
                .iter()
                .map(|p| (p.id.clone().into(), p.name.clone().into())),
        );
        let get = cx.weak_entity();
        let set = cx.weak_entity();
        routes.push(
            SettingItem::new(
                label(locale, zh, en),
                SettingField::dropdown(
                    options,
                    move |cx| {
                        get.read_with(cx, |view, _| {
                            let routes =
                                view.settings.database().model_routes().unwrap_or_default();
                            let route = match slot {
                                TaskSlot::Translation => routes.translation,
                                TaskSlot::Recognition => routes.recognition,
                                TaskSlot::Question => routes.question,
                            };
                            route.map(|r| r.profile_id).unwrap_or_default().into()
                        })
                        .unwrap_or_else(|_| "".into())
                    },
                    move |value: gpui::SharedString, cx| {
                        let _ =
                            set.update(cx, |view, cx| {
                                let result = view.settings.database().model_routes().and_then(
                                    |mut routes| {
                                        let target = match slot {
                                            TaskSlot::Translation => &mut routes.translation,
                                            TaskSlot::Recognition => &mut routes.recognition,
                                            TaskSlot::Question => &mut routes.question,
                                        };
                                        *target = if value.is_empty() {
                                            None
                                        } else {
                                            Some(ModelRoute {
                                                profile_id: value.to_string(),
                                                model_override: None,
                                            })
                                        };
                                        view.settings.database().save_model_routes(&routes)
                                    },
                                );
                                view.model_notice = result.err().map(|e| e.to_string());
                                cx.notify();
                            });
                    },
                ),
            )
            .id(format!("model-route-{index}")),
        );
        let get = cx.weak_entity();
        let set = cx.weak_entity();
        routes.push(
            SettingItem::new(
                label(locale, "模型覆盖（可留空）", "Model override (optional)"),
                SettingField::input(
                    move |cx| {
                        get.read_with(cx, |view, _| {
                            let routes =
                                view.settings.database().model_routes().unwrap_or_default();
                            let route = match slot {
                                TaskSlot::Translation => routes.translation,
                                TaskSlot::Recognition => routes.recognition,
                                TaskSlot::Question => routes.question,
                            };
                            route
                                .and_then(|r| r.model_override)
                                .unwrap_or_default()
                                .into()
                        })
                        .unwrap_or_else(|_| "".into())
                    },
                    move |value: gpui::SharedString, cx| {
                        let _ =
                            set.update(cx, |view, cx| {
                                let result = view.settings.database().model_routes().and_then(
                                    |mut routes| {
                                        let target = match slot {
                                            TaskSlot::Translation => &mut routes.translation,
                                            TaskSlot::Recognition => &mut routes.recognition,
                                            TaskSlot::Question => &mut routes.question,
                                        };
                                        if let Some(route) = target {
                                            route.model_override = if value.trim().is_empty() {
                                                None
                                            } else {
                                                Some(value.to_string())
                                            };
                                        }
                                        view.settings.database().save_model_routes(&routes)
                                    },
                                );
                                view.model_notice = result.err().map(|e| e.to_string());
                                cx.notify();
                            });
                    },
                ),
            )
            .id(format!("model-override-{index}")),
        );
    }
    groups.push(
        SettingGroup::new()
            .title(label(locale, "任务路由", "Task routing"))
            .bg(rgb(palette.surface))
            .rounded_xl()
            .p_4()
            .items(routes),
    );
    groups.push(
        SettingGroup::new()
            .title(label(locale, "模型档案", "Model profiles"))
            .bg(rgb(palette.surface))
            .rounded_xl()
            .p_4()
            .items(entries),
    );
    if view.model_draft.is_some() {
        let mut fields = Vec::new();
        let local = view.model_draft.as_ref().is_some_and(|profile| {
            vane_core::llm::openai_compatible::is_loopback_base_url(&profile.base_url)
        });
        fields.push(SettingItem::render(move |_, _, _| {
            div().child(
                div()
                    .bg(rgb(palette.peach))
                    .text_color(rgb(palette.peach_ink))
                    .rounded_md()
                    .px_2()
                    .child(if local {
                        label(locale, "DPAPI 加密 · 本机", "DPAPI encrypted · Local")
                    } else {
                        label(locale, "DPAPI 加密 · 远程", "DPAPI encrypted · Remote")
                    }),
            )
        }));
        for (field, zh, en) in [
            ("name", "名称", "Name"),
            ("base", "服务地址", "Base URL"),
            ("model", "默认模型", "Default model"),
            ("timeout", "超时秒数", "Timeout in seconds"),
            (
                "temperature",
                "Temperature（可留空）",
                "Temperature (optional)",
            ),
        ] {
            let get = cx.weak_entity();
            let set = cx.weak_entity();
            fields.push(
                SettingItem::new(
                    label(locale, zh, en),
                    SettingField::input(
                        move |cx| {
                            get.read_with(cx, |view, _| {
                                view.model_draft
                                    .as_ref()
                                    .map(|p| match field {
                                        "name" => p.name.clone(),
                                        "base" => p.base_url.clone(),
                                        "model" => p.default_model.clone(),
                                        "timeout" => view.model_timeout_text.clone(),
                                        _ => view.model_temperature_text.clone(),
                                    })
                                    .unwrap_or_default()
                                    .into()
                            })
                            .unwrap_or_else(|_| "".into())
                        },
                        move |value: gpui::SharedString, cx| {
                            let _ = set.update(cx, |view, cx| {
                                cancel_probe(view);
                                view.model_notice = None;
                                if let Some(p) = &mut view.model_draft {
                                    match field {
                                        "name" => p.name = value.to_string(),
                                        "base" => p.base_url = value.to_string(),
                                        "model" => p.default_model = value.to_string(),
                                        "timeout" => view.model_timeout_text = value.to_string(),
                                        _ => view.model_temperature_text = value.to_string(),
                                    }
                                }
                                cx.notify();
                            });
                        },
                    ),
                )
                .id(format!("model-field-{field}")),
            );
        }
        let get = cx.weak_entity();
        let set = cx.weak_entity();
        fields.push(
            SettingItem::new(
                label(locale, "协议", "Protocol"),
                SettingField::dropdown(
                    vec![
                        ("openai".into(), "OpenAI".into()),
                        ("anthropic".into(), "Anthropic".into()),
                        ("gemini".into(), "Gemini".into()),
                        (
                            "compatible".into(),
                            label(locale, "OpenAI 兼容", "OpenAI compatible").into(),
                        ),
                    ],
                    move |cx| {
                        get.read_with(cx, |view, _| {
                            match view.model_draft.as_ref().map(|p| &p.protocol) {
                                Some(ModelProtocol::Anthropic) => "anthropic",
                                Some(ModelProtocol::Gemini) => "gemini",
                                Some(ModelProtocol::OpenAiCompatible) => "compatible",
                                _ => "openai",
                            }
                            .into()
                        })
                        .unwrap_or_else(|_| "openai".into())
                    },
                    move |value: gpui::SharedString, cx| {
                        let _ = set.update(cx, |view, cx| {
                            cancel_probe(view);
                            view.model_notice = None;
                            if let Some(p) = &mut view.model_draft {
                                let protocol = match value.as_str() {
                                    "anthropic" => ModelProtocol::Anthropic,
                                    "gemini" => ModelProtocol::Gemini,
                                    "compatible" => ModelProtocol::OpenAiCompatible,
                                    _ => ModelProtocol::OpenAi,
                                };
                                change_protocol(p, protocol);
                            }
                            cx.notify();
                        });
                    },
                ),
            )
            .id("model-protocol"),
        );
        let key_label = label(locale, "API 密钥", "API key");
        view.model_key_input
            .update(cx, |input, _| input.set_aria_label(key_label));
        let key_input = view.model_key_input.clone();
        let weak = cx.weak_entity();
        fields.push(SettingItem::render(move |_, _, cx| {
            let weak = weak.clone();
            let key_input = key_input.clone();
            div()
                .flex()
                .w_full()
                .gap_2()
                .child(key_input.clone())
                .child(
                    pill(
                        "save-model-key",
                        label(locale, "更新密钥", "Update key"),
                        false,
                        palette,
                        cx,
                    )
                    .on_click(move |_, window, cx| {
                        let _ = weak.update(cx, |view, cx| {
                            cancel_probe(view);
                            let result = view
                                .model_draft
                                .as_ref()
                                .ok_or_else(|| "No profile".to_string())
                                .and_then(|p| {
                                    let saved = view.settings.database().model_profiles().map_err(|e| e.to_string())?
                                        .into_iter().find(|saved| saved.id == p.id);
                                    if !saved.as_ref().is_some_and(|saved| saved.protocol == p.protocol) {
                                        return Err(label(locale, "请先保存当前协议的档案", "Save the profile with this protocol before updating its key").into());
                                    }
                                    credentials(view)?.write(
                                        &p.id,
                                        view.model_key_input.read(cx).value().as_bytes(),
                                    )
                                });
                            reset_key_input(view, window, cx);
                            view.model_notice = Some(result.err().unwrap_or_else(|| {
                                label(locale, "密钥已更新", "Key updated").into()
                            }));
                            cx.notify();
                        });
                    }),
                )
        }));
        let weak = cx.weak_entity();
        fields.push(SettingItem::render(move |_, _, cx| {
            let save = weak.clone();
            let clear = weak.clone();
            div()
                .flex()
                .gap_2()
                .child(
                    pill(
                        "save-model",
                        label(locale, "保存档案", "Save profile"),
                        true,
                        palette,
                        cx,
                    )
                    .on_click(move |_, _, cx| {
                        let _ = save.update(cx, |view, cx| {
                            let result = (|| {
                                let mut profile = view
                                    .model_draft
                                    .clone()
                                    .ok_or_else(|| "No profile".to_string())?;
                                let saved = view
                                    .settings
                                    .database()
                                    .model_profiles()
                                    .map_err(|e| e.to_string())?
                                    .into_iter()
                                    .find(|saved| saved.id == profile.id);
                                if saved
                                    .as_ref()
                                    .is_some_and(|saved| saved.protocol != profile.protocol)
                                    && credentials(view)?.status(&profile.id)
                                        != CredentialStatus::Missing
                                {
                                    return Err(label(
                                        locale,
                                        "更换协议前请先清除旧密钥",
                                        "Clear the old key before changing protocol",
                                    )
                                    .into());
                                }
                                profile.timeout_seconds = view
                                    .model_timeout_text
                                    .parse()
                                    .map_err(|_| "Invalid timeout".to_string())?;
                                profile.temperature =
                                    if view.model_temperature_text.trim().is_empty() {
                                        None
                                    } else {
                                        Some(
                                            view.model_temperature_text
                                                .parse()
                                                .map_err(|_| "Invalid temperature".to_string())?,
                                        )
                                    };
                                view.settings
                                    .database()
                                    .save_model_profile(&profile)
                                    .map_err(|e| e.to_string())?;
                                view.model_draft = Some(profile);
                                Ok::<(), String>(())
                            })();
                            let ok = result.is_ok();
                            view.model_notice = Some(result.err().unwrap_or_else(|| {
                                label(locale, "档案已保存", "Profile saved").into()
                            }));
                            if ok {
                                crate::recognition::notify_settings_changed(cx);
                            }
                            cx.notify();
                        });
                    }),
                )
                .child(
                    pill(
                        "clear-model-key",
                        label(locale, "清除密钥", "Clear key"),
                        false,
                        palette,
                        cx,
                    )
                    .on_click(move |_, window, cx| {
                        let _ = clear.update(cx, |view, cx| {
                            cancel_probe(view);
                            reset_key_input(view, window, cx);
                            let result = view
                                .model_draft
                                .as_ref()
                                .ok_or_else(|| "No profile".to_string())
                                .and_then(|p| credentials(view)?.clear(&p.id));
                            view.model_notice = Some(result.err().unwrap_or_else(|| {
                                label(locale, "密钥已清除", "Key cleared").into()
                            }));
                            cx.notify();
                        });
                    }),
                )
        }));
        let weak = cx.weak_entity();
        fields.push(SettingItem::render(move |_, _, cx| {
            let mut row = div().flex().gap_2();
            for (vision, id, zh, en) in [
                (false, "model-test-text", "文本连通性测试", "Test text"),
                (true, "model-test-vision", "视觉能力测试", "Test vision"),
            ] {
                let weak = weak.clone();
                row = row.child(
                    pill(id, label(locale, zh, en), false, palette, cx).on_click(
                        move |_, _, cx| {
                            let _ = weak.update(cx, |view, cx| {
                                cancel_probe(view);
                                view.model_notice = None;
                                let generation = view.model_probe_generation;
                                let resolved = (|| {
                                    let draft = view.model_draft.as_ref().ok_or("No profile")?;
                                    let saved = view.settings.database().model_profiles().map_err(|_| "Profile unavailable")?
                                        .into_iter().find(|p| p.id == draft.id).ok_or(label(locale, "请先保存档案", "Save the profile before testing"))?;
                                    let timeout = view.model_timeout_text.parse::<u64>().ok();
                                    let temperature = if view.model_temperature_text.trim().is_empty() { Some(None) } else { view.model_temperature_text.parse::<f32>().ok().map(Some) };
                                    if &saved != draft || timeout != Some(saved.timeout_seconds) || temperature != Some(saved.temperature) || !view.model_key_input.read(cx).value().is_empty() {
                                        return Err(label(locale, "请先保存档案并更新或清除输入的密钥", "Save the profile and update or clear the entered key before testing"));
                                    }
                                    let store =
                                        credentials(view).map_err(|_| "Credentials unavailable")?;
                                    ModelService::new(view.settings.database(), &store)
                                        .resolve_profile(&draft.id, None)
                                        .map_err(|_| "Profile or credential unavailable")
                                })();
                                match resolved {
                                    Ok(resolved) => {
                                        let cancel = tokio_util::sync::CancellationToken::new();
                                        view.model_probe_cancel = Some(cancel.clone());
                                        let rx = view.background.dispatch(async move {
                                            probe::run(
                                                &*resolved.provider,
                                                &resolved.model,
                                                vision,
                                                cancel,
                                            )
                                            .await
                                        });
                                        spawn_probe_completion(
                                            view,
                                            rx,
                                            vision,
                                            locale,
                                            generation,
                                            cx,
                                        );
                                    }
                                    Err(error) => view.model_notice = Some(error.into()),
                                }
                                cx.notify();
                            });
                        },
                    ),
                );
            }
            row
        }));
        groups.push(
            SettingGroup::new()
                .title(label(locale, "编辑模型", "Edit model"))
                .items(fields),
        );
    }
    if let Some(notice) = view
        .model_notice
        .clone()
        .or_else(|| view.model_probe_notice.clone())
    {
        groups.push(
            SettingGroup::new().item(SettingItem::render(move |_, _, _| {
                div().child(notice.clone())
            })),
        );
    }
    SettingPage::new(label(locale, "模型与服务", "Models and services")).groups(groups)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, px};
    use vane_core::{
        config::{Preferences, SettingsDatabase},
        i18n::LocalePreference,
        settings::SettingsService,
    };

    #[gpui::test]
    fn model_page_can_create_and_persist_a_profile(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_kit::init);
        let root = tempfile::tempdir().unwrap();
        let database = SettingsDatabase::open(root.path()).unwrap();
        let settings = SettingsService::new(database).unwrap();
        let (tray, events) = crate::desktop::DesktopTray::new(Locale::English).unwrap();
        let services = crate::shell::ShellServices {
            background: std::rc::Rc::new(vane_core::runtime::Background::new().unwrap()),
            settings,
            preferences: Preferences {
                language: LocalePreference::English,
                ..Default::default()
            },
            tray,
            events,
        };
        let (view, cx) = cx.add_window_view(move |window, cx| Shell::new(services, window, cx));
        cx.simulate_resize(gpui::size(px(1200.), px(1800.)));
        cx.run_until_parked();
        let page = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Models and services"))
                .expect("model settings page")
        });
        cx.simulate_click(page.bounds().center(), Modifiers::default());
        cx.run_until_parked();
        let add = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Add model"))
                .expect("add model")
        });
        cx.simulate_click(add.bounds().center(), Modifiers::default());
        cx.run_until_parked();
        for (field, value) in [
            ("model-field-name", "Test profile"),
            ("model-field-model", "vision-model"),
        ] {
            let input = cx.update(|window, _| {
                gpui_kit::base::test_support::snapshots(window)
                    .into_iter()
                    .filter(|element| element.path().contains(&field.into()))
                    .max_by_key(|element| element.path().len())
                    .expect("profile input")
            });
            cx.simulate_click(input.bounds().center(), Modifiers::default());
            cx.simulate_keystrokes("ctrl-a");
            cx.simulate_input(value);
            cx.run_until_parked();
        }
        let save = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Save profile"))
                .expect("save profile")
        });
        cx.simulate_click(save.bounds().center(), Modifiers::default());
        cx.run_until_parked();
        let profiles = SettingsDatabase::open(root.path())
            .unwrap()
            .model_profiles()
            .unwrap();
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "Test profile");
        assert_eq!(profiles[0].default_model, "vision-model");
        let key = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("API key"))
                .expect("masked key input")
        });
        cx.simulate_click(key.bounds().center(), Modifiers::default());
        cx.simulate_input("fixture-key");
        cx.run_until_parked();
        let update = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Update key"))
                .expect("update key")
        });
        cx.simulate_click(update.bounds().center(), Modifiers::default());
        cx.run_until_parked();
        assert!(cx.update(|_, cx| view.read(cx).model_key_input.read(cx).value().is_empty()));
        let store = WindowsCredentials::new(root.path()).unwrap();
        assert_eq!(store.status(&profiles[0].id), CredentialStatus::Configured);
        assert!(
            !std::fs::read(root.path().join("settings.sqlite3"))
                .unwrap()
                .windows("fixture-key".len())
                .any(|v| v == b"fixture-key")
        );

        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                change_protocol(view.model_draft.as_mut().unwrap(), ModelProtocol::Anthropic);
                cx.notify();
            })
        });
        cx.run_until_parked();
        let save = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Save profile"))
                .unwrap()
        });
        cx.simulate_click(save.bounds().center(), Modifiers::default());
        cx.run_until_parked();
        assert!(cx.update(|_, cx| {
            view.read(cx)
                .model_notice
                .as_deref()
                .unwrap()
                .contains("Clear the old key")
        }));
        assert_eq!(
            SettingsDatabase::open(root.path())
                .unwrap()
                .model_profiles()
                .unwrap()[0]
                .protocol,
            ModelProtocol::OpenAi
        );
        assert_eq!(store.status(&profiles[0].id), CredentialStatus::Configured);
        let edit = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Edit"))
                .unwrap()
        });
        cx.simulate_click(edit.bounds().center(), Modifiers::default());
        cx.run_until_parked();

        let model = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .filter(|element| element.path().contains(&"model-field-model".into()))
                .max_by_key(|element| element.path().len())
                .unwrap()
        });
        cx.simulate_click(model.bounds().center(), Modifiers::default());
        cx.simulate_keystrokes("ctrl-a");
        cx.simulate_input("unsaved-model");
        cx.run_until_parked();
        let test = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Test text"))
                .unwrap()
        });
        cx.simulate_click(test.bounds().center(), Modifiers::default());
        cx.run_until_parked();
        assert!(cx.update(|_, cx| {
            view.read(cx)
                .model_notice
                .as_deref()
                .unwrap()
                .contains("Save the profile")
        }));
        assert!(cx.update(|_, cx| view.read(cx).model_probe_cancel.is_none()));

        let key = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("API key"))
                .unwrap()
        });
        cx.simulate_click(key.bounds().center(), Modifiers::default());
        let pending = tokio_util::sync::CancellationToken::new();
        let generation = cx.update(|_, cx| {
            view.update(cx, |view, _| {
                view.model_probe_cancel = Some(pending.clone());
                view.model_notice = None;
                view.model_probe_notice = Some("Testing…".into());
                view.model_probe_generation
            })
        });
        cx.simulate_input("unsaved-secret");
        cx.run_until_parked();
        assert!(pending.is_cancelled());
        assert!(cx.update(|_, cx| view.read(cx).model_probe_generation > generation));
        assert!(cx.update(|_, cx| view.read(cx).model_probe_notice.is_none()));
        cx.update(|_, cx| {
            view.update(cx, |view, _| {
                view.model_notice = Some("Profile saved".into())
            })
        });
        cx.simulate_input("x");
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| view.read(cx).model_notice.clone())
                .as_deref(),
            Some("Profile saved")
        );
        cx.update(|_, cx| view.update(cx, |view, _| view.model_probe_notice = Some("OK".into())));
        cx.simulate_input("x");
        cx.run_until_parked();
        assert!(cx.update(|_, cx| view.read(cx).model_probe_notice.is_none()));
        let token = tokio_util::sync::CancellationToken::new();
        let retained = cx.update(|_, cx| {
            view.update(cx, |view, _| {
                view.model_probe_cancel = Some(token.clone());
                (view.model_probe_generation, view.model_key_input.clone())
            })
        });
        let add = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Add model"))
                .unwrap()
        });
        cx.simulate_click(add.bounds().center(), Modifiers::default());
        cx.run_until_parked();
        assert!(token.is_cancelled());
        assert!(cx.update(|_, cx| view.read(cx).model_probe_generation > retained.0));
        assert!(cx.update(|_, cx| retained.1.read(cx).value().is_empty()));
        let edit = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Edit"))
                .unwrap()
        });
        cx.simulate_click(edit.bounds().center(), Modifiers::default());
        cx.run_until_parked();

        let key = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("API key"))
                .unwrap()
        });
        cx.simulate_click(key.bounds().center(), Modifiers::default());
        cx.simulate_input("unsaved-secret");
        cx.run_until_parked();
        let test = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Test text"))
                .unwrap()
        });
        cx.simulate_click(test.bounds().center(), Modifiers::default());
        cx.run_until_parked();
        assert!(cx.update(|_, cx| {
            view.read(cx)
                .model_notice
                .as_deref()
                .unwrap()
                .contains("update or clear")
        }));
        assert!(cx.update(|_, cx| view.read(cx).model_probe_cancel.is_none()));

        let token = tokio_util::sync::CancellationToken::new();
        let retained = cx.update(|_, cx| {
            view.update(cx, |view, _| {
                view.model_probe_cancel = Some(token.clone());
                (view.model_probe_generation, view.model_key_input.clone())
            })
        });
        let delete = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Delete"))
                .unwrap()
        });
        cx.simulate_click(delete.bounds().center(), Modifiers::default());
        cx.run_until_parked();
        assert!(token.is_cancelled());
        assert!(cx.update(|_, cx| view.read(cx).model_probe_generation > retained.0));
        assert!(cx.update(|_, cx| retained.1.read(cx).value().is_empty()));
        assert!(cx.update(|_, cx| view.read(cx).model_draft.is_none()));
    }

    fn test_shell(
        cx: &mut gpui::TestAppContext,
    ) -> (
        tempfile::TempDir,
        gpui::Entity<Shell>,
        &mut gpui::VisualTestContext,
    ) {
        cx.update(gpui_kit::init);
        let root = tempfile::tempdir().unwrap();
        let database = SettingsDatabase::open(root.path()).unwrap();
        let settings = SettingsService::new(database).unwrap();
        let (tray, events) = crate::desktop::DesktopTray::new(Locale::English).unwrap();
        let services = crate::shell::ShellServices {
            background: std::rc::Rc::new(vane_core::runtime::Background::new().unwrap()),
            settings,
            preferences: Preferences {
                language: LocalePreference::English,
                ..Default::default()
            },
            tray,
            events,
        };
        let (view, cx) = cx.add_window_view(move |window, cx| Shell::new(services, window, cx));
        cx.simulate_resize(gpui::size(px(1200.), px(1800.)));
        cx.run_until_parked();
        (root, view, cx)
    }

    fn open_models_page(cx: &mut gpui::VisualTestContext) {
        let page = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Models and services"))
                .expect("model settings page")
        });
        cx.simulate_click(page.bounds().center(), Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn secret_key_input_clears_on_page_exit_and_window_hide(cx: &mut gpui::TestAppContext) {
        let (_root, view, cx) = test_shell(cx);
        open_models_page(cx);
        let add = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Add model"))
                .expect("add model")
        });
        cx.simulate_click(add.bounds().center(), Modifiers::default());
        cx.run_until_parked();

        let key = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| {
                    element.role() == Some(gpui::Role::PasswordInput)
                        && element.label() == Some("API key")
                })
                .expect("password input")
        });
        assert_eq!(key.label(), Some("API key"));
        cx.simulate_click(key.bounds().center(), Modifiers::default());
        cx.simulate_input("secret-before-page-exit");
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| view.read(cx).model_key_input.read(cx).value().to_string()),
            "secret-before-page-exit"
        );

        // Leaving Models settings page clears the secret buffer.
        let capture = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Capture"))
                .expect("capture settings page")
        });
        cx.simulate_click(capture.bounds().center(), Modifiers::default());
        cx.run_until_parked();
        assert!(cx.update(|_, cx| view.read(cx).model_key_input.read(cx).value().is_empty()));

        // Re-enter Models page, enter a secret, and verify window close/hide clears it.
        open_models_page(cx);
        let key = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.role() == Some(gpui::Role::PasswordInput))
                .expect("password input")
        });
        cx.simulate_click(key.bounds().center(), Modifiers::default());
        cx.simulate_input("secret-before-hide");
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| view.read(cx).model_key_input.read(cx).value().to_string()),
            "secret-before-hide"
        );
        // Simulate window close (which hides to tray instead of quitting).
        assert!(!cx.simulate_close());
        cx.run_until_parked();
        assert!(cx.update(|_, cx| view.read(cx).model_key_input.read(cx).value().is_empty()));
    }

    #[gpui::test]
    fn late_probe_response_after_credential_or_profile_edit_is_ignored(
        cx: &mut gpui::TestAppContext,
    ) {
        let (_root, view, cx) = test_shell(cx);
        open_models_page(cx);
        let add = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Add model"))
                .expect("add model")
        });
        cx.simulate_click(add.bounds().center(), Modifiers::default());
        cx.run_until_parked();

        let ok = || {
            Ok(probe::ProbeResult {
                elapsed: std::time::Duration::from_millis(25),
                response: "LATE_OK".into(),
                passed: true,
            })
        };

        // 1. Late Ok response after credential input edit must not overwrite state.
        let (tx1, rx1) = async_channel::bounded(1);
        let token1 = tokio_util::sync::CancellationToken::new();
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                cancel_probe(view);
                view.model_notice = Some("Profile saved".into());
                view.model_probe_cancel = Some(token1.clone());
                let generation = view.model_probe_generation;
                spawn_probe_completion(view, rx1, false, Locale::English, generation, cx);
            });
        });
        let key = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.role() == Some(gpui::Role::PasswordInput))
                .expect("password input")
        });
        cx.simulate_click(key.bounds().center(), Modifiers::default());
        cx.simulate_input("new-secret");
        cx.run_until_parked();
        assert!(token1.is_cancelled());
        assert!(cx.update(|_, cx| view.read(cx).model_probe_notice.is_none()));
        tx1.try_send(ok()).unwrap();
        cx.run_until_parked();
        assert!(cx.update(|_, cx| view.read(cx).model_probe_notice.is_none()));
        assert_eq!(
            cx.update(|_, cx| view.read(cx).model_notice.clone())
                .as_deref(),
            Some("Profile saved")
        );

        // 2. Late Ok response after profile switch (Add model) must not overwrite state.
        let (tx2, rx2) = async_channel::bounded(1);
        let token2 = tokio_util::sync::CancellationToken::new();
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                cancel_probe(view);
                view.model_probe_cancel = Some(token2.clone());
                let generation = view.model_probe_generation;
                spawn_probe_completion(view, rx2, false, Locale::English, generation, cx);
            });
        });
        let add = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Add model"))
                .expect("add model")
        });
        cx.simulate_click(add.bounds().center(), Modifiers::default());
        cx.run_until_parked();
        assert!(token2.is_cancelled());
        tx2.try_send(ok()).unwrap();
        cx.run_until_parked();
        assert!(cx.update(|_, cx| view.read(cx).model_probe_notice.is_none()));

        // 3. Late Ok response from an older probe must not overwrite a newer active probe.
        let (tx_old, rx_old) = async_channel::bounded(1);
        let (tx_new, rx_new) = async_channel::bounded(1);
        let token_old = tokio_util::sync::CancellationToken::new();
        let token_new = tokio_util::sync::CancellationToken::new();
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                cancel_probe(view);
                view.model_probe_cancel = Some(token_old.clone());
                let gen_old = view.model_probe_generation;
                spawn_probe_completion(view, rx_old, false, Locale::English, gen_old, cx);

                cancel_probe(view);
                view.model_probe_cancel = Some(token_new.clone());
                let gen_new = view.model_probe_generation;
                spawn_probe_completion(view, rx_new, false, Locale::English, gen_new, cx);
            });
        });
        assert!(token_old.is_cancelled());
        assert!(!token_new.is_cancelled());
        tx_old.try_send(ok()).unwrap();
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| view.read(cx).model_probe_notice.clone())
                .as_deref(),
            Some("Testing…")
        );
        assert!(cx.update(|_, cx| view.read(cx).model_probe_cancel.is_some()));

        // 4. Current-generation response updates model_probe_notice normally.
        tx_new
            .try_send(Ok(probe::ProbeResult {
                elapsed: std::time::Duration::from_millis(12),
                response: "OK".into(),
                passed: true,
            }))
            .unwrap();
        cx.run_until_parked();
        assert!(cx.update(|_, cx| view.read(cx).model_probe_cancel.is_none()));
        assert!(cx.update(|_, cx| {
            view.read(cx)
                .model_probe_notice
                .as_deref()
                .is_some_and(|n| n.starts_with("OK · ") && n.ends_with(" · OK"))
        }));
    }

    #[gpui::test]
    fn real_delayed_http_probe_cannot_overwrite_after_credential_edit(
        cx: &mut gpui::TestAppContext,
    ) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let (root, view, cx) = test_shell(cx);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let listener = rt
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let (arrived_tx, arrived_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();

        let server = std::thread::spawn(move || {
            rt.block_on(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut req = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let n = socket.read(&mut buf).await.unwrap();
                    if n == 0 {
                        break;
                    }
                    req.extend_from_slice(&buf[..n]);
                    if let Some(end) = req.windows(4).position(|x| x == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&req[..end]);
                        let len: usize = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length: ")
                                    .and_then(|v| v.parse().ok())
                            })
                            .unwrap_or(0);
                        if req.len() >= end + 4 + len {
                            break;
                        }
                    }
                }
                let _ = arrived_tx.send(());
                let _ = release_rx.await;
                let body = "data: {\"choices\":[{\"delta\":{\"content\":\"OK\"}}]}\n\ndata: [DONE]\n\n";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            });
        });

        let profile = ModelProfile {
            id: "delayed-probe-profile".into(),
            name: "Delayed".into(),
            protocol: ModelProtocol::OpenAiCompatible,
            base_url,
            default_model: "local-model".into(),
            timeout_seconds: 10,
            temperature: None,
        };
        let db = SettingsDatabase::open(root.path()).unwrap();
        db.save_model_profile(&profile).unwrap();
        let store = WindowsCredentials::new(root.path()).unwrap();
        let resolved = ModelService::new(&db, &store)
            .resolve_profile(&profile.id, None)
            .unwrap();

        open_models_page(cx);
        let edit = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Edit"))
                .expect("edit profile")
        });
        cx.simulate_click(edit.bounds().center(), Modifiers::default());
        cx.run_until_parked();

        // Register the UI probe completion task and run a real HTTP probe on a worker thread.
        let (tx, rx) = async_channel::bounded(1);
        let ui_cancel = tokio_util::sync::CancellationToken::new();
        let generation = cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                cancel_probe(view);
                view.model_notice = Some("Profile saved".into());
                view.model_probe_cancel = Some(ui_cancel.clone());
                let generation = view.model_probe_generation;
                spawn_probe_completion(view, rx, false, Locale::English, generation, cx);
                generation
            })
        });
        assert_eq!(
            cx.update(|_, cx| view.read(cx).model_probe_notice.clone())
                .as_deref(),
            Some("Testing…")
        );

        // Run the real provider probe with a separate token to simulate a response completing
        // right as the user edits the credential (losing the cancellation race).
        let (result_tx, result_rx) = std::sync::mpsc::channel();
        let probe_worker = std::thread::spawn(move || {
            let probe_rt = tokio::runtime::Runtime::new().unwrap();
            let result = probe_rt.block_on(probe::run(
                &*resolved.provider,
                &resolved.model,
                false,
                tokio_util::sync::CancellationToken::new(),
            ));
            let _ = result_tx.send(result);
        });

        // Wait until the real HTTP request reaches the loopback server.
        arrived_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("probe request reached loopback server");

        // Now edit the API key while the real probe is in flight.
        let key = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.role() == Some(gpui::Role::PasswordInput))
                .expect("password input")
        });
        cx.simulate_click(key.bounds().center(), Modifiers::default());
        cx.simulate_input("edited-mid-flight");
        cx.run_until_parked();
        assert!(ui_cancel.is_cancelled());
        assert!(cx.update(|_, cx| view.read(cx).model_probe_generation > generation));
        assert!(cx.update(|_, cx| view.read(cx).model_probe_notice.is_none()));
        assert!(cx.update(|_, cx| view.read(cx).model_probe_cancel.is_none()));

        // Release the delayed 200 OK SSE response, collect the real Ok(ProbeResult),
        // and deliver it to the UI task on the test thread (respecting GPUI's TestScheduler).
        let _ = release_tx.send(());
        let late_result = result_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("real probe returned");
        assert!(
            late_result
                .as_ref()
                .is_ok_and(|r| r.passed && r.response == "OK")
        );
        server.join().unwrap();
        probe_worker.join().unwrap();

        tx.try_send(late_result).unwrap();
        cx.run_until_parked();
        assert!(cx.update(|_, cx| view.read(cx).model_probe_notice.is_none()));
        assert!(cx.update(|_, cx| view.read(cx).model_probe_cancel.is_none()));
        assert_eq!(
            cx.update(|_, cx| view.read(cx).model_notice.clone())
                .as_deref(),
            Some("Profile saved")
        );
    }
}

#[cfg(test)]
mod protocol_regression_tests {
    use super::*;

    #[test]
    fn changing_protocol_never_reuses_a_previous_endpoint() {
        let mut profile = ModelProfile {
            id: "test".into(),
            name: "Test".into(),
            protocol: ModelProtocol::OpenAi,
            base_url: "https://api.openai.com/v1".into(),
            default_model: "model".into(),
            timeout_seconds: 30,
            temperature: None,
        };
        change_protocol(&mut profile, ModelProtocol::Anthropic);
        assert_eq!(profile.base_url, "https://api.anthropic.com");
        profile.base_url = "https://custom.example/v1".into();
        change_protocol(&mut profile, ModelProtocol::Gemini);
        assert_eq!(
            profile.base_url,
            "https://generativelanguage.googleapis.com"
        );
        change_protocol(&mut profile, ModelProtocol::OpenAiCompatible);
        assert!(profile.base_url.is_empty());
    }
}

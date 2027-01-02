//! Model profiles and task routes in the settings center.
use crate::shell::{Shell, pill};
use crate::windows_credentials::WindowsCredentials;
use gpui::{Context, Window, div, prelude::*, rgb};
use gpui_kit::component::{
    button::Button,
    setting::{SettingField, SettingGroup, SettingItem, SettingPage},
};
use vane_core::{
    config::{ModelProfile, ModelProtocol, ModelRoute},
    credentials::CredentialStatus,
    i18n::Locale,
    llm::{
        probe,
        service::{ModelService, TaskSlot},
    },
};

pub(crate) struct ModelSettingsState {
    pub(crate) model_draft: Option<vane_core::config::ModelProfile>,
    pub(crate) model_timeout_text: String,
    pub(crate) model_temperature_text: String,
    pub(crate) model_key_input: gpui::Entity<crate::secret_input::SecretInput>,
    pub(crate) deepl_key_input: gpui::Entity<crate::secret_input::SecretInput>,
    pub(crate) model_notice: Option<String>,
    pub(crate) model_notice_is_error: bool,
    pub(crate) model_probe_notice: Option<String>,
    pub(crate) model_probe_failed: bool,
    pub(crate) model_probe_generation: u64,
    pub(crate) model_probe_cancel: Option<tokio_util::sync::CancellationToken>,
}

fn label(locale: Locale, key: &str) -> String {
    vane_core::i18n::Catalog::global().text(locale, key).into()
}

impl ProfileField {
    fn key(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Endpoint => "base",
            Self::Model => "model",
            Self::Timeout => "timeout",
            Self::Temperature => "temperature",
        }
    }
}
#[derive(Clone, Copy, Debug)]
enum ProfileField {
    Name,
    Endpoint,
    Model,
    Timeout,
    Temperature,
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
    if let Some(cancel) = view.models.model_probe_cancel.take() {
        cancel.cancel();
    }
    view.models.model_probe_generation = view.models.model_probe_generation.wrapping_add(1);
    view.models.model_probe_notice = None;
    view.models.model_probe_failed = false;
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
            if input == view.models.model_key_input {
                cancel_probe(view);
                cx.notify();
            }
        },
    )
    .detach();
    input
}

pub(crate) fn reset_key_input(view: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    view.models
        .model_key_input
        .update(cx, |input, cx| input.clear(window, cx));
}

pub(crate) fn reset_all_key_inputs(view: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    reset_key_input(view, window, cx);
    view.models
        .deepl_key_input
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
    view.models.model_probe_notice = Some(label(locale, "models_testing"));
    view.models.model_probe_failed = false;
    cx.spawn(async move |this, cx| {
        if let Ok(result) = rx.recv().await {
            let _ = this.update(cx, |view, cx| {
                if view.models.model_probe_generation == generation {
                    view.models.model_probe_cancel = None;
                    let (text, failed) = match result {
                        Ok(result) => (
                            format!(
                                "{} · {} ms · {}",
                                if result.passed && vision {
                                    label(
                                        locale,
                                        "models_vision_check_passed_not_proof_of_capability",
                                    )
                                } else if result.passed {
                                    "OK".into()
                                } else {
                                    label(locale, "models_failed")
                                },
                                result.elapsed.as_millis(),
                                result.response
                            ),
                            !result.passed,
                        ),
                        Err(error) => (
                            crate::recognition::model_error_message(&error, locale),
                            true,
                        ),
                    };
                    view.models.model_probe_notice = Some(text);
                    view.models.model_probe_failed = failed;
                    cx.notify();
                }
            });
        }
    })
    .detach();
}
pub(crate) fn page(view: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> SettingPage {
    let profiles = view.settings.model_profiles().unwrap_or_default();
    let entries = profile_entries(view, window, cx, &profiles);
    let mut groups = translation_groups(view, window, cx);
    groups.push(routing_group(view, window, cx, &profiles));
    groups.push(
        SettingGroup::new()
            .title(label(view.locale(), "models_model_profiles"))
            .items(entries),
    );
    groups.extend(draft_groups(view, window, cx));
    SettingPage::new(label(view.locale(), "models_models_and_services")).groups(groups)
}
fn profile_entries(
    view: &mut Shell,
    window: &mut Window,
    cx: &mut Context<Shell>,
    profiles: &[ModelProfile],
) -> Vec<SettingItem> {
    let locale = view.locale();
    let palette = vane_core::theme::Palette::for_appearance(view.appearance(window));
    let mut entries = Vec::new();
    for (index, profile) in profiles.iter().cloned().enumerate() {
        let id = profile.id.clone();
        let name = profile.name.clone();
        let status = credentials(view)
            .map(|store| store.status(&id))
            .unwrap_or(CredentialStatus::Unreadable);
        let local = profile.protocol == ModelProtocol::OpenAiCompatible
            && vane_core::llm::openai_compatible::is_loopback_base_url(&profile.base_url);
        let credential_label = if local && status == CredentialStatus::Missing {
            label(locale, "local_keyless")
        } else {
            match status {
                CredentialStatus::Configured => label(locale, "models_key_configured"),
                CredentialStatus::Missing => label(locale, "models_key_missing"),
                CredentialStatus::Unreadable => label(locale, "models_key_unreadable"),
            }
        };
        let caption = format!(
            "{} · {} · {}",
            profile.default_model, profile.base_url, credential_label
        );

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
                        .child({
                            let unreadable = status == CredentialStatus::Unreadable;
                            let use_sage = local && !unreadable;
                            div()
                                .rounded_full()
                                .px_2()
                                .bg(rgb(if use_sage {
                                    palette.sage
                                } else {
                                    palette.peach
                                }))
                                .text_color(rgb(if use_sage {
                                    palette.sage_ink
                                } else {
                                    palette.peach_ink
                                }))
                                .child(if unreadable {
                                    label(locale, "models_key_unreadable")
                                } else if local {
                                    label(
                                        locale,
                                        if status == CredentialStatus::Missing {
                                            "local_keyless"
                                        } else {
                                            "models_dpapi_encrypted_local"
                                        },
                                    )
                                } else {
                                    label(locale, "models_dpapi_encrypted_remote")
                                })
                        })
                        .child(
                            Button::new(("model-edit", index))
                                .rounded_full()
                                .icon(gpui_kit::assets::IconName::Pencil)
                                .accessibility_label(label(locale, "models_edit"))
                                .tooltip(label(locale, "models_edit"))
                                .on_click(move |_, window, cx| {
                                    let profile = profile.clone();
                                    let _ = edit.update(cx, |view, cx| {
                                        cancel_probe(view);
                                        view.models.model_timeout_text =
                                            profile.timeout_seconds.to_string();
                                        view.models.model_temperature_text = profile
                                            .temperature
                                            .map(|v| v.to_string())
                                            .unwrap_or_default();
                                        view.models.model_draft = Some(profile);
                                        view.models.model_notice = None;
                                        view.models.model_notice_is_error = false;
                                        reset_key_input(view, window, cx);
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new(("model-delete", index))
                                .rounded_full()
                                .icon(gpui_kit::assets::IconName::Trash)
                                .accessibility_label(label(locale, "editor_delete"))
                                .tooltip(label(locale, "editor_delete"))
                                .on_click(move |_, window, cx| {
                                    let _ = delete.update(cx, |view, cx| {
                                        if view
                                            .models
                                            .model_draft
                                            .as_ref()
                                            .is_some_and(|p| p.id == id)
                                        {
                                            cancel_probe(view);
                                            reset_key_input(view, window, cx);
                                        }
                                        let result = view
                                            .settings
                                            .delete_model_profile(&id)
                                            .map_err(|e| e.to_string())
                                            .and_then(|_| credentials(view)?.clear(&id));
                                        let ok = result.is_ok();
                                        view.models.model_notice_is_error = !ok;
                                        view.models.model_notice = Some(match result {
                                            Ok(()) => label(locale, "models_deleted"),
                                            Err(error) => vane_core::i18n::Catalog::global()
                                                .configuration_error(locale, &error),
                                        });
                                        if ok {
                                            crate::recognition::notify_settings_changed(cx);
                                        }
                                        if view
                                            .models
                                            .model_draft
                                            .as_ref()
                                            .is_some_and(|p| p.id == id)
                                        {
                                            view.models.model_draft = None;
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
            label(locale, "models_add_model"),
            false,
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
                view.models.model_draft = Some(ModelProfile {
                    id: format!("model-{nonce}"),
                    name: String::new(),
                    protocol: ModelProtocol::OpenAi,
                    base_url: "https://api.openai.com/v1".into(),
                    default_model: String::new(),
                    timeout_seconds: 30,
                    temperature: None,
                });
                view.models.model_timeout_text = "30".into();
                view.models.model_temperature_text.clear();
                reset_key_input(view, window, cx);
                view.models.model_notice = None;
                view.models.model_notice_is_error = false;
                cx.notify();
            });
        })
    }));

    entries
}
fn translation_groups(
    view: &mut Shell,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Vec<SettingGroup> {
    let locale = view.locale();
    let palette = vane_core::theme::Palette::for_appearance(view.appearance(window));
    let mut groups = Vec::new();
    let get_alternate = cx.weak_entity();
    let set_alternate = cx.weak_entity();
    let alternate_options = ["zh-CN", "zh-TW", "en", "ja", "ko", "fr", "de", "es", "ru"]
        .into_iter()
        .map(|s| {
            (
                s.into(),
                vane_core::i18n::Catalog::global()
                    .language_name(locale, s)
                    .to_owned()
                    .into(),
            )
        })
        .collect();
    groups.push(
        SettingGroup::new()
            .title(label(locale, "models_translation"))
            .item(SettingItem::new(
                label(locale, "models_alternate_target_language"),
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
                            let err = view.settings.save_translation(settings).err().map(|e| {
                                vane_core::i18n::Catalog::global()
                                    .configuration_error(locale, &e.to_string())
                            });
                            view.models.model_notice_is_error = err.is_some();
                            view.models.model_notice = err;
                            cx.notify();
                        });
                    },
                ),
            )),
    );
    let get_mode = cx.weak_entity();
    let set_mode = cx.weak_entity();
    groups.push(SettingGroup::new().item(SettingItem::new(
        label(locale, "models_screenshot_translation_mode"),
        SettingField::dropdown(
            vec![
                (
                    "ocr".into(),
                    label(locale, "models_ocr_then_translate").into(),
                ),
                ("vision".into(), label(locale, "models_vision_model").into()),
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
                    let err = view.settings.save_translation(settings).err().map(|e| {
                        vane_core::i18n::Catalog::global()
                            .configuration_error(locale, &e.to_string())
                    });
                    view.models.model_notice_is_error = err.is_some();
                    view.models.model_notice = err;
                    cx.notify();
                });
            },
        ),
    )));
    let deepl_status =
        crate::configured_translation::deepl_credentials(view.settings.database().directory())
            .map(|store| store.status("deepl"))
            .unwrap_or(CredentialStatus::Unreadable);
    view.models.deepl_key_input.update(cx, |input, _| {
        input.set_aria_label(label(locale, "deepl_key"))
    });
    let deepl_input = view.models.deepl_key_input.clone();
    let weak_deepl = cx.weak_entity();
    groups.push(
        SettingGroup::new()
            .title("DeepL")
            .items(vec![SettingItem::render(move |_, _, cx| {
                let save = weak_deepl.clone();
                let clear = weak_deepl.clone();
                let status = match deepl_status {
                    CredentialStatus::Configured => label(locale, "models_key_configured"),
                    CredentialStatus::Missing => label(locale, "models_key_missing"),
                    CredentialStatus::Unreadable => label(locale, "models_key_unreadable"),
                };
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(status)
                    .child(deepl_input.clone())
                    .child(
                        crate::shell::icon_pill(
                            "save-deepl",
                            gpui_kit::assets::IconName::Save,
                            label(locale, "save"),
                            palette,
                            cx,
                        )
                        .on_click(move |_, window, cx| {
                            let _ = save.update(cx, |view, cx| {
                                let mut secret = zeroize::Zeroizing::new(String::new());
                                secret.push_str(view.models.deepl_key_input.read(cx).value());
                                let result = crate::configured_translation::deepl_credentials(
                                    view.settings.database().directory(),
                                )
                                .and_then(|store| store.write("deepl", secret.as_bytes()));
                                view.models.model_notice_is_error = result.is_err();
                                view.models.model_notice = Some(match result {
                                    Ok(()) => label(locale, "models_key_saved"),
                                    Err(error) => vane_core::i18n::Catalog::global()
                                        .configuration_error(locale, &error),
                                });
                                view.models
                                    .deepl_key_input
                                    .update(cx, |v, cx| v.clear(window, cx));
                                cx.notify();
                            });
                        }),
                    )
                    .child(
                        pill("clear-deepl", label(locale, "clear"), false, palette, cx).on_click(
                            move |_, window, cx| {
                                let _ = clear.update(cx, |view, cx| {
                                    view.models
                                        .deepl_key_input
                                        .update(cx, |input, cx| input.clear(window, cx));
                                    let result = crate::configured_translation::deepl_credentials(
                                        view.settings.database().directory(),
                                    )
                                    .and_then(|store| store.clear("deepl"));
                                    view.models.model_notice_is_error = result.is_err();
                                    view.models.model_notice = Some(match result {
                                        Ok(()) => label(locale, "models_key_cleared"),
                                        Err(error) => vane_core::i18n::Catalog::global()
                                            .configuration_error(locale, &error),
                                    });
                                    cx.notify();
                                });
                            },
                        ),
                    )
            })]),
    );
    groups
}
fn routing_group(
    view: &mut Shell,
    window: &mut Window,
    cx: &mut Context<Shell>,
    profiles: &[ModelProfile],
) -> SettingGroup {
    let locale = view.locale();
    let palette = vane_core::theme::Palette::for_appearance(view.appearance(window));
    let mut routes = Vec::new();
    for (slot, title_key, index) in [
        (TaskSlot::Translation, "models_text_translation", 0),
        (TaskSlot::Recognition, "models_visual_recognition", 1),
        (
            TaskSlot::Question,
            "models_image_questions_and_custom_prompts",
            2,
        ),
    ] {
        let mut options: Vec<(gpui::SharedString, gpui::SharedString)> = vec![(
            "".into(),
            label(
                locale,
                if index == 2 {
                    "models_follow_recognition"
                } else {
                    "models_not_configured"
                },
            )
            .into(),
        )];
        options.extend(
            profiles
                .iter()
                .map(|p| (p.id.clone().into(), p.name.clone().into())),
        );
        if slot == TaskSlot::Translation {
            options = [
                ("@Google", "Google"),
                ("@Microsoft", "Microsoft"),
                ("@DeepLFree", "DeepL Free"),
                ("@DeepLPro", "DeepL Pro"),
            ]
            .into_iter()
            .map(|(key, name)| {
                (
                    key.into(),
                    match name {
                        "DeepL Free" => label(locale, "provider_deepl_free"),
                        "DeepL Pro" => label(locale, "provider_deepl_pro"),
                        _ => name.into(),
                    }
                    .into(),
                )
            })
            .chain(options.into_iter().skip(1))
            .collect();
        }
        let get = cx.weak_entity();
        let set = cx.weak_entity();
        routes.push(
            SettingItem::new(
                label(locale, title_key),
                SettingField::dropdown(
                    options,
                    move |cx| {
                        get.read_with(cx, |view, _| {
                            if slot == TaskSlot::Translation {
                                use vane_core::settings::TranslationChannel;
                                let channel = view.settings.current().translation.channel;
                                if channel != TranslationChannel::Model {
                                    return format!("@{channel:?}").into();
                                }
                            }
                            let routes = view.settings.model_routes().unwrap_or_default();
                            let route = routes.route(slot).cloned();
                            route.map(|r| r.profile_id).unwrap_or_default().into()
                        })
                        .unwrap_or_else(|_| "".into())
                    },
                    move |value: gpui::SharedString, cx| {
                        let _ = set.update(cx, |view, cx| {
                            let result = view.settings.model_routes().and_then(|mut routes| {
                                if slot == TaskSlot::Translation {
                                    use vane_core::settings::TranslationChannel;
                                    let channel = match value.as_ref() {
                                        "@Google" => TranslationChannel::Google,
                                        "@Microsoft" => TranslationChannel::Microsoft,
                                        "@DeepLFree" => TranslationChannel::DeepLFree,
                                        "@DeepLPro" => TranslationChannel::DeepLPro,
                                        _ => TranslationChannel::Model,
                                    };
                                    return view.settings.select_translation_route(
                                        channel,
                                        (!value.starts_with('@')).then_some(value.as_ref()),
                                    );
                                }
                                let target = routes.route_mut(slot);
                                *target = if value.is_empty() {
                                    None
                                } else {
                                    Some(ModelRoute {
                                        profile_id: value.to_string(),
                                        model_override: None,
                                    })
                                };
                                view.settings.save_model_routes(&routes)
                            });
                            let err = result.err().map(|e| {
                                vane_core::i18n::Catalog::global()
                                    .configuration_error(locale, &e.to_string())
                            });
                            view.models.model_notice_is_error = err.is_some();
                            view.models.model_notice = err;
                            cx.notify();
                        });
                    },
                ),
            )
            .id(format!("model-route-{index}")),
        );
        if slot == TaskSlot::Translation
            && (view.settings.current().translation.channel
                != vane_core::settings::TranslationChannel::Model
                || view
                    .settings
                    .model_routes()
                    .ok()
                    .and_then(|routes| routes.translation)
                    .is_none())
        {
            continue;
        }
        let get = cx.weak_entity();
        let set = cx.weak_entity();
        routes.push(
            SettingItem::new(
                label(locale, "models_model_override_optional"),
                SettingField::input(
                    move |cx| {
                        get.read_with(cx, |view, _| {
                            let routes = view.settings.model_routes().unwrap_or_default();
                            let route = routes.route(slot).cloned();
                            route
                                .and_then(|r| r.model_override)
                                .unwrap_or_default()
                                .into()
                        })
                        .unwrap_or_else(|_| "".into())
                    },
                    move |value: gpui::SharedString, cx| {
                        let _ = set.update(cx, |view, cx| {
                            let result = view.settings.model_routes().and_then(|mut routes| {
                                let target = routes.route_mut(slot);
                                if let Some(route) = target {
                                    route.model_override = if value.trim().is_empty() {
                                        None
                                    } else {
                                        Some(value.to_string())
                                    };
                                }
                                view.settings.save_model_routes(&routes)
                            });
                            let err = result.err().map(|e| {
                                vane_core::i18n::Catalog::global()
                                    .configuration_error(locale, &e.to_string())
                            });
                            view.models.model_notice_is_error = err.is_some();
                            view.models.model_notice = err;
                            cx.notify();
                        });
                    },
                ),
            )
            .id(format!("model-override-{index}")),
        );
    }
    SettingGroup::new()
        .title(label(locale, "models_task_routing"))
        .bg(rgb(palette.surface))
        .rounded_xl()
        .p_4()
        .items(routes)
}
fn draft_groups(
    view: &mut Shell,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Vec<SettingGroup> {
    let locale = view.locale();
    let palette = vane_core::theme::Palette::for_appearance(view.appearance(window));
    let mut groups = Vec::new();
    if view.models.model_draft.is_some() {
        let mut fields = Vec::new();
        let (is_local, status) =
            view.models
                .model_draft
                .as_ref()
                .map_or((false, CredentialStatus::Missing), |p| {
                    let local = p.protocol == vane_core::config::ModelProtocol::OpenAiCompatible
                        && vane_core::llm::openai_compatible::is_loopback_base_url(&p.base_url);
                    let status = credentials(view)
                        .map(|s| s.status(&p.id))
                        .unwrap_or(CredentialStatus::Unreadable);
                    (local, status)
                });
        fields.push(SettingItem::render(move |_, _, _| {
            let unreadable = status == CredentialStatus::Unreadable;
            let use_sage = is_local && !unreadable;
            div().child(
                div()
                    .bg(rgb(if use_sage {
                        palette.sage
                    } else {
                        palette.peach
                    }))
                    .text_color(rgb(if use_sage {
                        palette.sage_ink
                    } else {
                        palette.peach_ink
                    }))
                    .rounded_full()
                    .px_2()
                    .child(if unreadable {
                        label(locale, "models_key_unreadable")
                    } else if is_local {
                        label(
                            locale,
                            if status == CredentialStatus::Missing {
                                "local_keyless"
                            } else {
                                "models_dpapi_encrypted_local"
                            },
                        )
                    } else {
                        label(locale, "models_dpapi_encrypted_remote")
                    }),
            )
        }));
        for (field, title_key) in [
            (ProfileField::Name, "recognition_prompt_name"),
            (ProfileField::Endpoint, "models_base_url"),
            (ProfileField::Model, "default_model"),
            (ProfileField::Timeout, "models_timeout_in_seconds"),
            (ProfileField::Temperature, "models_temperature_optional"),
        ] {
            let get = cx.weak_entity();
            let set = cx.weak_entity();
            fields.push(
                SettingItem::new(
                    label(locale, title_key),
                    SettingField::input(
                        move |cx| {
                            get.read_with(cx, |view, _| {
                                view.models
                                    .model_draft
                                    .as_ref()
                                    .map(|p| match field {
                                        ProfileField::Name => p.name.clone(),
                                        ProfileField::Endpoint => p.base_url.clone(),
                                        ProfileField::Model => p.default_model.clone(),
                                        ProfileField::Timeout => {
                                            view.models.model_timeout_text.clone()
                                        }
                                        ProfileField::Temperature => {
                                            view.models.model_temperature_text.clone()
                                        }
                                    })
                                    .unwrap_or_default()
                                    .into()
                            })
                            .unwrap_or_else(|_| "".into())
                        },
                        move |value: gpui::SharedString, cx| {
                            let _ = set.update(cx, |view, cx| {
                                cancel_probe(view);
                                view.models.model_notice = None;
                                view.models.model_notice_is_error = false;
                                if let Some(p) = &mut view.models.model_draft {
                                    match field {
                                        ProfileField::Name => p.name = value.to_string(),
                                        ProfileField::Endpoint => p.base_url = value.to_string(),
                                        ProfileField::Model => p.default_model = value.to_string(),
                                        ProfileField::Timeout => {
                                            view.models.model_timeout_text = value.to_string()
                                        }
                                        ProfileField::Temperature => {
                                            view.models.model_temperature_text = value.to_string()
                                        }
                                    }
                                }
                                cx.notify();
                            });
                        },
                    ),
                )
                .id(format!("model-field-{}", field.key())),
            );
        }
        let get = cx.weak_entity();
        let set = cx.weak_entity();
        fields.push(
            SettingItem::new(
                label(locale, "models_protocol"),
                SettingField::dropdown(
                    vec![
                        ("openai".into(), "OpenAI".into()),
                        ("anthropic".into(), "Anthropic".into()),
                        ("gemini".into(), "Gemini".into()),
                        (
                            "compatible".into(),
                            label(locale, "models_openai_compatible").into(),
                        ),
                    ],
                    move |cx| {
                        get.read_with(cx, |view, _| {
                            match view.models.model_draft.as_ref().map(|p| &p.protocol) {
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
                            view.models.model_notice = None;
                            if let Some(p) = &mut view.models.model_draft {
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
        let key_label = label(locale, "models_api_key");
        view.models
            .model_key_input
            .update(cx, |input, _| input.set_aria_label(key_label));
        let key_input = view.models.model_key_input.clone();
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
                        label(locale, "models_update_key"),
                        false,
                        palette,
                        cx,
                    )
                    .on_click(move |_, window, cx| {
                        let _ = weak.update(cx, |view, cx| {
                            cancel_probe(view);
                            let result = view
                                .models.model_draft
                                .as_ref()
                                .ok_or_else(|| label(locale, "models_no_profile"))
                                .and_then(|p| {
                                    let saved = view.settings.model_profiles().map_err(|e| e.to_string())?
                                        .into_iter().find(|saved| saved.id == p.id);
                                    if !saved.as_ref().is_some_and(|saved| saved.protocol == p.protocol) {
                                        return Err(label(locale, "models_save_the_profile_with_this_protocol_before_updating_its_key"));
                                    }
                                    credentials(view)?.write(
                                        &p.id,
                                        view.models.model_key_input.read(cx).value().as_bytes(),
                                    )
                                });
                            reset_key_input(view, window, cx);
                            view.models.model_notice_is_error = result.is_err();
                            view.models.model_notice = Some(result.err().map(|e| vane_core::i18n::Catalog::global().configuration_error(locale, &e)).unwrap_or_else(|| {
                                label(locale, "models_key_updated")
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
                        label(locale, "models_save_profile"),
                        true,
                        palette,
                        cx,
                    )
                    .on_click(move |_, _, cx| {
                        let _ = save.update(cx, |view, cx| {
                            let result = (|| {
                                let mut profile = view
                                    .models
                                    .model_draft
                                    .clone()
                                    .ok_or_else(|| label(locale, "models_no_profile"))?;
                                let saved = view
                                    .settings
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
                                        "models_clear_the_old_key_before_changing_protocol",
                                    ));
                                }
                                profile.timeout_seconds = view
                                    .models
                                    .model_timeout_text
                                    .parse()
                                    .map_err(|_| label(locale, "models_invalid_timeout"))?;
                                profile.temperature =
                                    if view.models.model_temperature_text.trim().is_empty() {
                                        None
                                    } else {
                                        Some(view.models.model_temperature_text.parse().map_err(
                                            |_| label(locale, "models_invalid_temperature"),
                                        )?)
                                    };
                                view.settings
                                    .save_model_profile(&profile)
                                    .map_err(|e| e.to_string())?;
                                view.models.model_draft = Some(profile);
                                Ok::<(), String>(())
                            })();
                            let ok = result.is_ok();
                            view.models.model_notice_is_error = !ok;
                            view.models.model_notice = Some(
                                result
                                    .err()
                                    .map(|e| {
                                        vane_core::i18n::Catalog::global()
                                            .configuration_error(locale, &e)
                                    })
                                    .unwrap_or_else(|| label(locale, "models_profile_saved")),
                            );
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
                        label(locale, "models_clear_key"),
                        false,
                        palette,
                        cx,
                    )
                    .on_click(move |_, window, cx| {
                        let _ = clear.update(cx, |view, cx| {
                            cancel_probe(view);
                            reset_key_input(view, window, cx);
                            let result = view
                                .models
                                .model_draft
                                .as_ref()
                                .ok_or_else(|| label(locale, "models_no_profile"))
                                .and_then(|p| {
                                    credentials(view)
                                        .and_then(|s| s.clear(&p.id))
                                        .map_err(|_| label(locale, "models_clear_key_failed"))
                                });
                            view.models.model_notice_is_error = result.is_err();
                            view.models.model_notice = Some(
                                result
                                    .err()
                                    .unwrap_or_else(|| label(locale, "models_key_cleared")),
                            );
                            cx.notify();
                        });
                    }),
                )
        }));
        let weak = cx.weak_entity();
        fields.push(SettingItem::render(move |_, _, cx| {
            let mut row = div().flex().gap_2();
            for (vision, id, title_key) in [
                (false, "model-test-text", "models_test_text"),
                (true, "model-test-vision", "models_test_vision"),
            ] {
                let weak = weak.clone();
                row = row.child(
                    pill(id, label(locale, title_key), false, palette, cx).on_click(
                        move |_, _, cx| {
                            let _ = weak.update(cx, |view, cx| {
                                cancel_probe(view);
                                view.models.model_notice = None;
                                view.models.model_notice_is_error = false;
                                let generation = view.models.model_probe_generation;
                                let resolved = (|| -> anyhow::Result<_> {
                                    let draft = view.models.model_draft.as_ref().ok_or(vane_core::llm::LlmError::Unconfigured)?;
                                    let saved = view.settings.model_profiles()?
                                        .into_iter().find(|p| p.id == draft.id).ok_or_else(|| anyhow::anyhow!(label(locale, "models_save_the_profile_before_testing")))?;
                                    let timeout = view.models.model_timeout_text.parse::<u64>().ok();
                                    let temperature = if view.models.model_temperature_text.trim().is_empty() { Some(None) } else { view.models.model_temperature_text.parse::<f32>().ok().map(Some) };
                                    if &saved != draft || timeout != Some(saved.timeout_seconds) || temperature != Some(saved.temperature) || !view.models.model_key_input.read(cx).value().is_empty() {
                                        anyhow::bail!(label(locale, "models_save_the_profile_and_update_or_clear_the_entered_key_before_testing"));
                                    }
                                    let store =
                                        credentials(view).map_err(|_| vane_core::llm::LlmError::CredentialUnreadable)?;
                                    Ok(ModelService::new(view.settings.database(), &store)
                                        .resolve_profile(&draft.id, None)?)
                                })();
                                match resolved {
                                    Ok(resolved) => {
                                        let cancel = tokio_util::sync::CancellationToken::new();
                                        view.models.model_probe_cancel = Some(cancel.clone());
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
                                    Err(error) => {
                                        view.models.model_notice_is_error = true;
                                        view.models.model_notice = Some(
                                            if let Some(error) =
                                                error.downcast_ref::<vane_core::llm::LlmError>()
                                            {
                                                crate::recognition::model_error_message(
                                                    error, locale,
                                                )
                                            } else {
                                                vane_core::i18n::Catalog::global()
                                                    .configuration_error(locale, &error.to_string())
                                            },
                                        );
                                    }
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
                .title(label(locale, "models_edit_model"))
                .items(fields),
        );
    }
    let is_error = if view.models.model_notice.is_some() {
        view.models.model_notice_is_error
    } else {
        view.models.model_probe_failed
    };
    if let Some(notice) = view
        .models
        .model_notice
        .clone()
        .or_else(|| view.models.model_probe_notice.clone())
    {
        groups.push(
            SettingGroup::new().item(SettingItem::render(move |_, _, _| {
                div()
                    .p_3()
                    .rounded_xl()
                    .bg(rgb(if is_error { palette.peach } else { palette.ice }))
                    .text_color(rgb(if is_error {
                        palette.peach_ink
                    } else {
                        palette.ink
                    }))
                    .child(if is_error {
                        notice.clone()
                    } else {
                        format!("ⓘ {notice}")
                    })
            })),
        );
    }
    groups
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
        let key = find_model_api_key_input(cx);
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
        assert!(cx.update(|_, cx| {
            view.read(cx)
                .models
                .model_key_input
                .read(cx)
                .value()
                .is_empty()
        }));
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
                change_protocol(
                    view.models.model_draft.as_mut().unwrap(),
                    ModelProtocol::Anthropic,
                );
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
                .models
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
                .models
                .model_notice
                .as_deref()
                .unwrap()
                .contains("Save the profile")
        }));
        assert!(cx.update(|_, cx| view.read(cx).models.model_probe_cancel.is_none()));

        let key = find_model_api_key_input(cx);
        cx.simulate_click(key.bounds().center(), Modifiers::default());
        let pending = tokio_util::sync::CancellationToken::new();
        let generation = cx.update(|_, cx| {
            view.update(cx, |view, _| {
                view.models.model_probe_cancel = Some(pending.clone());
                view.models.model_notice = None;
                view.models.model_probe_notice = Some("Testing…".into());
                view.models.model_probe_generation
            })
        });
        cx.simulate_input("unsaved-secret");
        cx.run_until_parked();
        assert!(pending.is_cancelled());
        assert!(cx.update(|_, cx| view.read(cx).models.model_probe_generation > generation));
        assert!(cx.update(|_, cx| view.read(cx).models.model_probe_notice.is_none()));
        cx.update(|_, cx| {
            view.update(cx, |view, _| {
                view.models.model_notice = Some("Profile saved".into())
            })
        });
        cx.simulate_input("x");
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| view.read(cx).models.model_notice.clone())
                .as_deref(),
            Some("Profile saved")
        );
        cx.update(|_, cx| {
            view.update(cx, |view, _| {
                view.models.model_probe_notice = Some("OK".into())
            })
        });
        cx.simulate_input("x");
        cx.run_until_parked();
        assert!(cx.update(|_, cx| view.read(cx).models.model_probe_notice.is_none()));
        let token = tokio_util::sync::CancellationToken::new();
        let retained = cx.update(|_, cx| {
            view.update(cx, |view, _| {
                view.models.model_probe_cancel = Some(token.clone());
                (
                    view.models.model_probe_generation,
                    view.models.model_key_input.clone(),
                )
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
        assert!(cx.update(|_, cx| view.read(cx).models.model_probe_generation > retained.0));
        assert!(cx.update(|_, cx| retained.1.read(cx).value().is_empty()));
        let edit = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|element| element.label() == Some("Edit"))
                .unwrap()
        });
        cx.simulate_click(edit.bounds().center(), Modifiers::default());
        cx.run_until_parked();

        let key = find_model_api_key_input(cx);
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
                .models
                .model_notice
                .as_deref()
                .unwrap()
                .contains("update or clear")
        }));
        assert!(cx.update(|_, cx| view.read(cx).models.model_probe_cancel.is_none()));

        let token = tokio_util::sync::CancellationToken::new();
        let retained = cx.update(|_, cx| {
            view.update(cx, |view, _| {
                view.models.model_probe_cancel = Some(token.clone());
                (
                    view.models.model_probe_generation,
                    view.models.model_key_input.clone(),
                )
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
        assert!(cx.update(|_, cx| view.read(cx).models.model_probe_generation > retained.0));
        assert!(cx.update(|_, cx| retained.1.read(cx).value().is_empty()));
        assert!(cx.update(|_, cx| view.read(cx).models.model_draft.is_none()));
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

    fn find_model_api_key_input(
        cx: &mut gpui::VisualTestContext,
    ) -> gpui_kit::base::test_support::ElementSnapshot {
        let mut matches: Vec<_> = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .filter(|element| {
                    element.role() == Some(gpui::Role::PasswordInput)
                        && element.label() == Some("API key")
                })
                .collect()
        });
        assert_eq!(
            matches.len(),
            1,
            "expected exactly one model API key PasswordInput, found: {:?}",
            matches
                .iter()
                .map(|element| (element.label(), element.path()))
                .collect::<Vec<_>>()
        );
        matches.pop().unwrap()
    }

    #[gpui::test]
    fn review_deepl_secret_clears_on_page_exit_hide_and_clear(cx: &mut gpui::TestAppContext) {
        let (_root, view, cx) = test_shell(cx);
        for action in ["Capture", "hide", "Clear"] {
            open_models_page(cx);
            let key = cx.update(|window, _| {
                gpui_kit::base::test_support::snapshots(window)
                    .into_iter()
                    .find(|element| {
                        element.role() == Some(gpui::Role::PasswordInput)
                            && element.label() == Some("DeepL API key")
                    })
                    .expect("DeepL key")
            });
            cx.simulate_click(key.bounds().center(), Modifiers::default());
            cx.simulate_input("unsaved-deepl-fixture");
            cx.run_until_parked();
            assert!(!cx.update(|_, cx| {
                view.read(cx)
                    .models
                    .deepl_key_input
                    .read(cx)
                    .value()
                    .is_empty()
            }));
            if action == "hide" {
                assert!(!cx.simulate_close());
            } else {
                let target = cx.update(|window, _| {
                    gpui_kit::base::test_support::snapshots(window)
                        .into_iter()
                        .find(|element| element.label() == Some(action))
                        .expect("lifecycle action")
                });
                cx.simulate_click(target.bounds().center(), Modifiers::default());
            }
            cx.run_until_parked();
            assert!(
                cx.update(|_, cx| view
                    .read(cx)
                    .models
                    .deepl_key_input
                    .read(cx)
                    .value()
                    .is_empty()),
                "DeepL plaintext survived {action}"
            );
        }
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

        let key = find_model_api_key_input(cx);
        assert_eq!(key.label(), Some("API key"));
        // Both masked inputs coexist on the Models page, so selectors must disambiguate by label.
        let deepl_count = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .filter(|element| {
                    element.role() == Some(gpui::Role::PasswordInput)
                        && element.label() == Some("DeepL API key")
                })
                .count()
        });
        assert_eq!(deepl_count, 1);
        cx.simulate_click(key.bounds().center(), Modifiers::default());
        cx.simulate_input("secret-before-page-exit");
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| view
                .read(cx)
                .models
                .model_key_input
                .read(cx)
                .value()
                .to_string()),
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
        assert!(cx.update(|_, cx| {
            view.read(cx)
                .models
                .model_key_input
                .read(cx)
                .value()
                .is_empty()
        }));

        // Re-enter Models page, enter a secret, and verify window close/hide clears it.
        open_models_page(cx);
        let key = find_model_api_key_input(cx);
        cx.simulate_click(key.bounds().center(), Modifiers::default());
        cx.simulate_input("secret-before-hide");
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| view
                .read(cx)
                .models
                .model_key_input
                .read(cx)
                .value()
                .to_string()),
            "secret-before-hide"
        );
        // Simulate window close (which hides to tray instead of quitting).
        assert!(!cx.simulate_close());
        cx.run_until_parked();
        assert!(cx.update(|_, cx| {
            view.read(cx)
                .models
                .model_key_input
                .read(cx)
                .value()
                .is_empty()
        }));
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
                view.models.model_notice = Some("Profile saved".into());
                view.models.model_probe_cancel = Some(token1.clone());
                let generation = view.models.model_probe_generation;
                spawn_probe_completion(view, rx1, false, Locale::English, generation, cx);
            });
        });
        let key = find_model_api_key_input(cx);
        cx.simulate_click(key.bounds().center(), Modifiers::default());
        cx.simulate_input("new-secret");
        cx.run_until_parked();
        assert!(token1.is_cancelled());
        assert!(cx.update(|_, cx| view.read(cx).models.model_probe_notice.is_none()));
        tx1.try_send(ok()).unwrap();
        cx.run_until_parked();
        assert!(cx.update(|_, cx| view.read(cx).models.model_probe_notice.is_none()));
        assert_eq!(
            cx.update(|_, cx| view.read(cx).models.model_notice.clone())
                .as_deref(),
            Some("Profile saved")
        );

        // 2. Late Ok response after profile switch (Add model) must not overwrite state.
        let (tx2, rx2) = async_channel::bounded(1);
        let token2 = tokio_util::sync::CancellationToken::new();
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                cancel_probe(view);
                view.models.model_probe_cancel = Some(token2.clone());
                let generation = view.models.model_probe_generation;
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
        assert!(cx.update(|_, cx| view.read(cx).models.model_probe_notice.is_none()));

        // 3. Late Ok response from an older probe must not overwrite a newer active probe.
        let (tx_old, rx_old) = async_channel::bounded(1);
        let (tx_new, rx_new) = async_channel::bounded(1);
        let token_old = tokio_util::sync::CancellationToken::new();
        let token_new = tokio_util::sync::CancellationToken::new();
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                cancel_probe(view);
                view.models.model_probe_cancel = Some(token_old.clone());
                let gen_old = view.models.model_probe_generation;
                spawn_probe_completion(view, rx_old, false, Locale::English, gen_old, cx);

                cancel_probe(view);
                view.models.model_probe_cancel = Some(token_new.clone());
                let gen_new = view.models.model_probe_generation;
                spawn_probe_completion(view, rx_new, false, Locale::English, gen_new, cx);
            });
        });
        assert!(token_old.is_cancelled());
        assert!(!token_new.is_cancelled());
        tx_old.try_send(ok()).unwrap();
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| view.read(cx).models.model_probe_notice.clone())
                .as_deref(),
            Some("Testing…")
        );
        assert!(cx.update(|_, cx| view.read(cx).models.model_probe_cancel.is_some()));

        // 4. Current-generation response updates model_probe_notice normally.
        tx_new
            .try_send(Ok(probe::ProbeResult {
                elapsed: std::time::Duration::from_millis(12),
                response: "OK".into(),
                passed: true,
            }))
            .unwrap();
        cx.run_until_parked();
        assert!(cx.update(|_, cx| view.read(cx).models.model_probe_cancel.is_none()));
        assert!(cx.update(|_, cx| {
            view.read(cx)
                .models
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
                view.models.model_notice = Some("Profile saved".into());
                view.models.model_probe_cancel = Some(ui_cancel.clone());
                let generation = view.models.model_probe_generation;
                spawn_probe_completion(view, rx, false, Locale::English, generation, cx);
                generation
            })
        });
        assert_eq!(
            cx.update(|_, cx| view.read(cx).models.model_probe_notice.clone())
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
        let key = find_model_api_key_input(cx);
        cx.simulate_click(key.bounds().center(), Modifiers::default());
        cx.simulate_input("edited-mid-flight");
        cx.run_until_parked();
        assert!(ui_cancel.is_cancelled());
        assert!(cx.update(|_, cx| view.read(cx).models.model_probe_generation > generation));
        assert!(cx.update(|_, cx| view.read(cx).models.model_probe_notice.is_none()));
        assert!(cx.update(|_, cx| view.read(cx).models.model_probe_cancel.is_none()));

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
        assert!(cx.update(|_, cx| view.read(cx).models.model_probe_notice.is_none()));
        assert!(cx.update(|_, cx| view.read(cx).models.model_probe_cancel.is_none()));
        assert_eq!(
            cx.update(|_, cx| view.read(cx).models.model_notice.clone())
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

//! Settings pages use the kit's layout and fields; callbacks enter the persistent facade.
use crate::{
    output,
    shell::{self, Shell, pill},
    window_capture,
};
use gpui::{Context, Window, div, prelude::*, px, rgb};
use gpui_kit::component::button::DropdownButton;
use gpui_kit::component::{
    group_box::GroupBoxVariant,
    setting::{SettingField, SettingGroup, SettingItem, SettingPage, Settings},
};
use vane_core::{
    capture_service::{CaptureMode, FullscreenScope},
    hotkeys::{Shortcut, ShortcutAction},
    i18n::{Catalog, LocalePreference},
    settings::FullscreenOutput,
    theme::{Palette, ThemePreference},
};
gpui::actions!(
    settings_capture,
    [RegionCapture, FullscreenCapture, WindowCapture]
);

impl Shell {
    pub(crate) fn change_binding(
        &mut self,
        action: ShortcutAction,
        key: Option<Shortcut>,
        cx: &mut Context<Self>,
    ) {
        let result = self
            .settings
            .change_binding(&mut self.tray.registry, action, key);
        self.tray.conflicts.retain(|(other, _)| *other != action);
        if let Err(error) = result {
            self.tray
                .conflicts
                .push((action, std::sync::Arc::new(error)));
        }
        self.tray.refresh_bindings();
        cx.notify();
    }
    pub(crate) fn record_binding(
        &mut self,
        action: ShortcutAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.recording == Some(action) {
            self.stop_recording(cx);
            return;
        }
        self.recording = Some(action);
        self.tray.set_recording(true);
        window.focus(&self.focus, cx);
        self.tray.conflicts.retain(|(other, _)| *other != action);
        let mut baseline = window_capture::pressed_keys();
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(20))
                    .await;
                let visible = handle
                    .update(cx, |_, window, _| crate::native::is_visible(window))
                    .unwrap_or(false);
                let keep = this
                    .update(cx, |view, cx| {
                        if view.recording != Some(action) {
                            return false;
                        }
                        if !visible {
                            view.stop_recording(cx);
                            return false;
                        }
                        let pressed = window_capture::pressed_keys();
                        let next = pressed.iter().find(|key| !baseline.contains(key)).copied();
                        baseline = pressed;
                        if let Some(key) = next {
                            let (key, modifiers) = window_capture::recorded_key(key);
                            if key != "Escape" || modifiers != Default::default() {
                                match Shortcut::record(&key, modifiers, action) {
                                    Ok(key) => view.change_binding(action, Some(key), cx),
                                    Err(error) => view
                                        .tray
                                        .conflicts
                                        .push((action, std::sync::Arc::new(error))),
                                }
                            }
                            view.stop_recording(cx);
                            return false;
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }
    pub(crate) fn stop_recording(&mut self, cx: &mut Context<Self>) {
        self.recording = None;
        self.tray.set_recording(false);
        cx.notify();
    }
}

pub(crate) const MODELS_PAGE_IX: usize = 2;

/// The input worker can supply open/paste actions without replacing the settings pages.
pub fn render_with_actions(
    view: &mut Shell,
    window: &mut Window,
    cx: &mut Context<Shell>,
    mut input_actions: Vec<gpui::AnyElement>,
) -> gpui::AnyElement {
    let locale = view.locale();
    let text = move |key| Catalog::bundled().text(locale, key).to_string();
    let p = Palette::for_appearance(view.appearance(window));
    let weak = cx.weak_entity();
    let theme_weak = weak.clone();
    let theme_item = SettingItem::render(move |_, _, cx| {
        let mut row = div()
            .flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap_2()
            .child(text("theme"));
        let current = theme_weak.read_with(cx, |v, _| v.theme).unwrap_or_default();
        let mut buttons = div().flex().gap_2();
        for (id, key, preference) in [
            ("setting-light", "light", ThemePreference::Light),
            ("setting-dark", "dark", ThemePreference::Dark),
            ("setting-system", "system", ThemePreference::System),
        ] {
            let weak = theme_weak.clone();
            buttons = buttons.child(div().debug_selector(move || id.into()).child(
                pill(id, text(key), preference == current, p, cx).on_click(move |_, window, cx| {
                    let _ = weak.update(cx, |v, cx| v.set_theme(preference, window, cx));
                }),
            ));
        }
        row = row.child(buttons);
        row
    })
    .id("appearance");
    let language_weak = weak.clone();
    let language_item = SettingItem::render(move |_, _, cx| {
        let current = language_weak
            .read_with(cx, |v, _| v.language)
            .unwrap_or_default();
        let mut buttons = div().flex().gap_2();
        for (id, key, preference) in [
            ("setting-chinese", "chinese", LocalePreference::Chinese),
            ("setting-english", "english", LocalePreference::English),
            (
                "setting-language-system",
                "system",
                LocalePreference::System,
            ),
        ] {
            let weak = language_weak.clone();
            buttons = buttons.child(pill(id, text(key), preference == current, p, cx).on_click(
                move |_, _, cx| {
                    let _ = weak.update(cx, |v, cx| v.set_language(preference, cx));
                },
            ));
        }
        div()
            .flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap_2()
            .child(text("language"))
            .child(buttons)
    })
    .id("language");
    let scope_get = weak.clone();
    let scope_set = weak.clone();
    let scope_item = SettingItem::new(
        text("fullscreen_scope"),
        SettingField::dropdown(
            vec![
                ("cursor".into(), text("cursor_monitor").into()),
                ("all".into(), text("all_monitors").into()),
            ],
            move |cx| {
                scope_get
                    .read_with(cx, |v, _| {
                        if v.settings.current().fullscreen_scope == FullscreenScope::CursorMonitor {
                            "cursor"
                        } else {
                            "all"
                        }
                        .into()
                    })
                    .unwrap_or_else(|_| "cursor".into())
            },
            move |value: gpui::SharedString, cx| {
                let _ = scope_set.update(cx, |v, cx| {
                    let scope = if value.as_ref() == "all" {
                        FullscreenScope::VirtualDesktop
                    } else {
                        FullscreenScope::CursorMonitor
                    };
                    if let Err(error) = v
                        .settings
                        .save_capture(scope, v.settings.current().fullscreen_output)
                    {
                        v.error = Some(v.catalog_error(&error));
                    }
                    cx.notify();
                });
            },
        ),
    )
    .id("fullscreen-scope");
    let output_get = weak.clone();
    let output_set = weak.clone();
    let output_item = SettingItem::new(
        text("fullscreen_output"),
        SettingField::dropdown(
            vec![
                ("menu".into(), text("show_menu").into()),
                ("copy".into(), text("silent_copy").into()),
                ("save".into(), text("silent_save").into()),
            ],
            move |cx| {
                output_get
                    .read_with(cx, |v, _| {
                        match v.settings.current().fullscreen_output {
                            FullscreenOutput::Menu => "menu",
                            FullscreenOutput::Copy => "copy",
                            FullscreenOutput::Save => "save",
                        }
                        .into()
                    })
                    .unwrap_or_else(|_| "menu".into())
            },
            move |value: gpui::SharedString, cx| {
                let _ = output_set.update(cx, |v, cx| {
                    let output = match value.as_ref() {
                        "copy" => FullscreenOutput::Copy,
                        "save" => FullscreenOutput::Save,
                        _ => FullscreenOutput::Menu,
                    };
                    if let Err(error) = v
                        .settings
                        .save_capture(v.settings.current().fullscreen_scope, output)
                    {
                        v.error = Some(error.to_string());
                    }
                    cx.notify();
                });
            },
        ),
    )
    .description(text("fullscreen_feedback"))
    .id("fullscreen-output");
    let path_get = weak.clone();
    let path_set = weak.clone();
    let directory_item = SettingItem::new(
        text("save_directory"),
        SettingField::input(
            move |cx| {
                path_get
                    .read_with(cx, |v, _| {
                        v.settings
                            .current()
                            .save_directory
                            .clone()
                            .unwrap_or_else(output::default_save_directory)
                            .to_string_lossy()
                            .into_owned()
                            .into()
                    })
                    .unwrap_or_else(|_| "".into())
            },
            move |value: gpui::SharedString, cx| {
                let _ = path_set.update(cx, |v, cx| {
                    let directory = if value.is_empty() {
                        output::default_save_directory()
                    } else {
                        std::path::PathBuf::from(value.as_str())
                    };
                    v.directory_error = v.settings.save_directory(directory).err();
                    cx.notify();
                });
            },
        ),
    )
    .id("save-directory");
    let make_shortcut = |action: ShortcutAction| {
        let weak = weak.clone();
        SettingItem::render(move |_, _, cx| {
            let (binding, recording, error) = weak
                .read_with(cx, |v, _| {
                    (
                        v.settings.current().binding(action),
                        v.recording == Some(action),
                        v.tray
                            .conflicts
                            .iter()
                            .find(|(a, _)| *a == action)
                            .map(|(_, e)| v.catalog_error(e)),
                    )
                })
                .unwrap_or_default();
            let action_label = Catalog::bundled().shortcut_label(locale, action).to_owned();
            let record = weak.clone();
            let restore = weak.clone();
            let clear = weak.clone();
            let record_label = if recording {
                text("recording_keys")
            } else {
                binding.map_or_else(|| text("unbound"), |key| key.to_string())
            };
            let controls = div()
                .flex()
                .gap_2()
                .child(
                    div()
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(if error.is_some() {
                            p.peach_ink
                        } else {
                            p.border
                        }))
                        .child(pill("record-key", record_label, false, p, cx).on_click(
                            move |_, window, cx| {
                                let _ =
                                    record.update(cx, |v, cx| v.record_binding(action, window, cx));
                            },
                        )),
                )
                .child(
                    pill("restore-key", text("restore_default"), false, p, cx).on_click(
                        move |_, _, cx| {
                            let _ = restore.update(cx, |v, cx| {
                                v.stop_recording(cx);
                                v.change_binding(action, action.default_binding(), cx);
                            });
                        },
                    ),
                )
                .child(
                    pill("clear-key", text("clear"), false, p, cx).on_click(move |_, _, cx| {
                        let _ = clear.update(cx, |v, cx| {
                            v.stop_recording(cx);
                            v.change_binding(action, None, cx);
                        });
                    }),
                );
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(action_label)
                        .child(controls),
                )
                .when_some(error, |row, error| {
                    row.child(shortcut_conflict(
                        format!("{}: {error}", text("key_conflict")),
                        p,
                    ))
                })
        })
    };
    let pages = vec![
        SettingPage::new(text("general_settings"))
            .default_open(true)
            .group(
                SettingGroup::new()
                    .title(text("appearance_settings"))
                    .items(vec![theme_item, language_item]),
            ),
        SettingPage::new(text("capture_settings")).group(
            SettingGroup::new()
                .title(text("fullscreen_settings"))
                .items(vec![scope_item, output_item, directory_item]),
        ),
        crate::models_settings::page(view, window, cx),
        crate::recognition_settings::page(view, window, cx),
        SettingPage::new(text("hotkey_settings")).groups(vec![
            SettingGroup::new().title(text("global_keys")).items(
                ShortcutAction::GLOBAL
                    .into_iter()
                    .map(make_shortcut)
                    .collect::<Vec<_>>(),
            ),
            SettingGroup::new().title(text("capture_keys")).items(
                ShortcutAction::LOCAL
                    .into_iter()
                    .map(make_shortcut)
                    .collect::<Vec<_>>(),
            ),
        ]),
    ];
    let sidebar_style = div().bg(rgb(p.canvas)).pt_16().style().clone();
    let settings = Settings::new("vane-settings")
        .state(&view.settings_state)
        .searchable(false)
        .sidebar_width(px(220.))
        .sidebar_size_range(px(220.)..px(220.))
        .sidebar_style(&sidebar_style)
        .with_group_variant(GroupBoxVariant::Outline)
        .pages(pages);
    let pin = pill(
        "pin-settings",
        view.text(if view.settings_pinned {
            "settings_pinned"
        } else {
            "pin_settings"
        }),
        false,
        p,
        cx,
    )
    .on_click(cx.listener(|v, _, _, cx| {
        v.settings_pinned = !v.settings_pinned;
        cx.notify();
    }));
    input_actions.push(
        div()
            .debug_selector(|| "pin-settings-action".into())
            .child(pin)
            .into_any_element(),
    );
    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(p.canvas))
        .text_color(rgb(p.ink))
        .track_focus(&view.focus)
        .on_action(
            cx.listener(|v, _: &shell::LightTheme, w, cx| {
                v.set_theme(ThemePreference::Light, w, cx)
            }),
        )
        .on_action(
            cx.listener(|v, _: &shell::DarkTheme, w, cx| v.set_theme(ThemePreference::Dark, w, cx)),
        )
        .on_action(cx.listener(|v, _: &shell::SystemTheme, w, cx| {
            v.set_theme(ThemePreference::System, w, cx)
        }))
        .on_action(cx.listener(|v, _: &shell::ChineseLanguage, _, cx| {
            v.set_language(LocalePreference::Chinese, cx)
        }))
        .on_action(cx.listener(|v, _: &shell::EnglishLanguage, _, cx| {
            v.set_language(LocalePreference::English, cx)
        }))
        .on_action(cx.listener(|v, _: &shell::SystemLanguage, _, cx| {
            v.set_language(LocalePreference::System, cx)
        }))
        .on_action(cx.listener(|v, _: &RegionCapture, w, cx| {
            v.request_capture_mode(CaptureMode::Region, w, cx)
        }))
        .on_action(cx.listener(|v, _: &FullscreenCapture, w, cx| {
            v.request_capture_mode(CaptureMode::Fullscreen, w, cx)
        }))
        .on_action(cx.listener(|v, _: &WindowCapture, w, cx| {
            v.request_capture_mode(CaptureMode::Window, w, cx)
        }))
        .child(shell::top_bar(input_actions, p))
        .when_some(view.error.clone(), |root, error| {
            root.child(div().px_6().py_2().bg(rgb(p.peach)).child(error))
        })
        .when_some(
            view.directory_error
                .as_ref()
                .map(|error| view.catalog_error(error)),
            |root, error| root.child(div().px_6().py_2().bg(rgb(p.peach)).child(error)),
        )
        .child(
            div().flex_1().relative().child(settings).child(
                div()
                    .absolute()
                    .left(px(16.))
                    .top(px(16.))
                    .w(px(188.))
                    .child(
                        DropdownButton::new("settings-capture-menu")
                            .button(
                                pill("settings-capture", text("start"), true, p, cx).on_click(
                                    cx.listener(|v, _, window, cx| {
                                        v.request_capture_mode(CaptureMode::Region, window, cx)
                                    }),
                                ),
                            )
                            .dropdown_menu_with_anchor(gpui::Anchor::TopLeft, move |menu, _, _| {
                                menu.menu(text("key_fullscreen"), Box::new(FullscreenCapture))
                                    .menu(text("key_window"), Box::new(WindowCapture))
                            }),
                    ),
            ),
        )
        .into_any_element()
}

fn shortcut_conflict(message: String, palette: Palette) -> gpui::Div {
    div()
        .text_sm()
        .text_color(rgb(palette.peach_ink))
        .child(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent};
    #[gpui::test]
    fn shortcut_conflict_text_is_aa_readable_in_light_and_dark(cx: &mut gpui::TestAppContext) {
        use std::{cell::Cell, rc::Rc};
        use vane_core::theme::{Appearance, ColorContrast};
        struct ConflictHarness(Rc<Cell<Option<gpui::Hsla>>>);
        impl gpui::Render for ConflictHarness {
            fn render(
                &mut self,
                window: &mut Window,
                cx: &mut Context<Self>,
            ) -> impl gpui::IntoElement {
                let p = crate::appearance::palette(window, cx);
                let observed = self.0.clone();
                div().bg(rgb(p.canvas)).child(
                    shortcut_conflict("Shortcut conflict".into(), p).child(
                        gpui::canvas(
                            |_, _, _| (),
                            move |_, _, window, _| observed.set(Some(window.text_style().color)),
                        )
                        .size(px(1.)),
                    ),
                )
            }
        }
        cx.update(gpui_kit::init);
        let observed = Rc::new(Cell::new(None));
        let capture = observed.clone();
        let (_, cx) = cx.add_window_view(move |_, _| ConflictHarness(capture));
        for (preference, appearance) in [
            (ThemePreference::Light, Appearance::Light),
            (ThemePreference::Dark, Appearance::Dark),
        ] {
            cx.update(|window, cx| {
                cx.set_global(crate::appearance::LiveTheme(preference));
                window.draw(cx).clear(cx);
            });
            let color = observed
                .get()
                .expect("Conflict detail was painted")
                .to_rgb();
            let actual = ((color.r * 255.).round() as u32) << 16
                | ((color.g * 255.).round() as u32) << 8
                | (color.b * 255.).round() as u32;
            assert_eq!(color.a, 1.);
            assert!(
                actual.contrast(Palette::for_appearance(appearance).canvas) >= 4.5,
                "{appearance:?}: #{actual:06x}"
            );
        }
    }
    #[gpui::test]
    fn save_directory_input_localizes_validation_and_preserves_settings(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(gpui_kit::init);
        for language in [LocalePreference::Chinese, LocalePreference::English] {
            let root = tempfile::tempdir().unwrap();
            let database = vane_core::config::SettingsDatabase::open(root.path()).unwrap();
            let mut settings = vane_core::settings::SettingsService::new(database).unwrap();
            let directory = root.path().join("screenshots");
            settings.save_directory(directory.clone()).unwrap();
            let preferences = vane_core::config::SettingsDatabase::open(root.path())
                .unwrap()
                .load()
                .unwrap();
            let (tray, events) = crate::desktop::DesktopTray::new(language.resolve("en")).unwrap();
            let services = crate::shell::ShellServices {
                background: std::rc::Rc::new(vane_core::runtime::Background::new().unwrap()),
                settings,
                preferences,
                tray,
                events,
            };
            let (view, cx) = cx.add_window_view(move |window, cx| Shell::new(services, window, cx));
            cx.simulate_resize(gpui::size(px(1100.), px(800.)));
            cx.update(|_, cx| {
                view.update(cx, |view, cx| view.set_language(language, cx));
            });
            cx.run_until_parked();
            let capture_page = cx.update(|window, _| {
                gpui_kit::base::test_support::snapshots(window)
                    .into_iter()
                    .find(|element| {
                        element.label()
                            == Some(
                                Catalog::bundled().text(language.resolve("en"), "capture_settings"),
                            )
                    })
                    .expect("the capture Settings navigation is visible")
            });
            cx.simulate_click(capture_page.bounds().center(), Modifiers::default());
            cx.run_until_parked();
            let editor = cx.update(|window, _| {
                gpui_kit::base::test_support::snapshots(window)
                    .into_iter()
                    .filter(|element| element.path().contains(&"save-directory".into()))
                    .max_by_key(|element| element.path().len())
                    .expect("the actual Settings directory input is visible")
            });
            cx.simulate_click(editor.bounds().center(), Modifiers::default());
            cx.simulate_keystrokes("ctrl-a");
            cx.simulate_input("r");
            cx.run_until_parked();
            assert_eq!(
                cx.update(|_, cx| view
                    .read(cx)
                    .directory_error
                    .as_ref()
                    .map(|error| view.read(cx).catalog_error(error))),
                Some(
                    Catalog::bundled()
                        .text(language.resolve("en"), "error_absolute_directory")
                        .into()
                )
            );
            assert_eq!(
                cx.update(|_, cx| view.read(cx).settings.current().save_directory.clone()),
                Some(directory.clone())
            );
            assert_eq!(
                vane_core::settings::SettingsService::new(
                    vane_core::config::SettingsDatabase::open(root.path()).unwrap()
                )
                .unwrap()
                .current()
                .save_directory
                .clone(),
                Some(directory)
            );
            let other = match language {
                LocalePreference::Chinese => LocalePreference::English,
                _ => LocalePreference::Chinese,
            };
            cx.update(|_, cx| view.update(cx, |view, cx| view.set_language(other, cx)));
            assert_eq!(
                cx.update(|_, cx| view
                    .read(cx)
                    .directory_error
                    .as_ref()
                    .map(|error| view.read(cx).catalog_error(error))),
                Some(
                    Catalog::bundled()
                        .text(other.resolve("en"), "error_absolute_directory")
                        .into()
                )
            );
            cx.simulate_input("x");
            cx.run_until_parked();
            assert!(cx.update(|_, cx| view.read(cx).directory_error.is_none()));
            cx.update(|window, _| window.remove_window());
            drop(view);
        }
    }
    #[gpui::test]
    fn changing_theme_through_settings_controls_persists_after_reopen(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(gpui_kit::init);
        let root = tempfile::tempdir().unwrap();
        let database = vane_core::config::SettingsDatabase::open(root.path()).unwrap();
        let preferences = database.load().unwrap();
        let settings = vane_core::settings::SettingsService::new(database).unwrap();
        let (tray, events) =
            crate::desktop::DesktopTray::new(vane_core::i18n::Locale::English).unwrap();
        let services = crate::shell::ShellServices {
            background: std::rc::Rc::new(vane_core::runtime::Background::new().unwrap()),
            settings,
            preferences,
            tray,
            events,
        };
        let (view, cx) = cx.add_window_view(move |window, cx| Shell::new(services, window, cx));
        let open = cx
            .debug_bounds("open-local-image-action")
            .expect("Open is in the Settings header");
        let paste = cx
            .debug_bounds("paste-image-action")
            .expect("Paste is in the Settings header");
        let pin = cx
            .debug_bounds("pin-settings-action")
            .expect("Pin is in the Settings header");
        assert!(open.right() <= paste.left() && paste.right() <= pin.left());
        assert!(pin.bottom() <= px(vane_core::theme::TOP_BAR_HEIGHT));
        cx.simulate_click(pin.center(), Modifiers::default());
        assert!(cx.update(|_, cx| view.read(cx).settings_pinned));
        cx.update(|_, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string("plain text".into()))
        });
        cx.simulate_click(paste.center(), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| view.read(cx).error.clone()),
            Some(cx.update(|_, cx| view.read(cx).text("clipboard_no_image")))
        );
        let bounds = cx
            .debug_bounds("setting-dark")
            .expect("Dark theme control is visible in Settings");
        let position = bounds.center();
        cx.simulate_mouse_move(position, None, Modifiers::default());
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::default(),
            click_count: 1,
        });
        assert_eq!(
            vane_core::config::SettingsDatabase::open(root.path())
                .unwrap()
                .load()
                .unwrap()
                .theme,
            ThemePreference::Dark
        );
        assert_eq!(
            cx.update(|_, cx| cx.global::<crate::appearance::LiveTheme>().0),
            ThemePreference::Dark
        );
        cx.update(|window, _| window.remove_window());
        drop(view);
    }
}

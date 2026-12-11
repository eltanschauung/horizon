//! Home's head in the glass look (the mockup's `HomeView`, `launcher-views.tsx`): the instance's
//! edition, its icon and name, how long it was played, then Play with its menu, the version, the
//! instance's mods and its folders. Dark appearance only.
use super::*;
use crate::glass_ui::{self as ui, white};
use gpui::deferred;
use crate::classic::{self, radius};
use horizon_theme::glass::{fill, ink};
use std::time::Instant;

/// Play, the version and the big icons are this tall (`h-14`).
const TALL: f32 = 56.;
/// The window width from which Home's head is laid out as the mockup's `xl` (1280 px); under it
/// Play and the version are narrower. The
/// account page and the theme editor also put their two columns side by side from it.
pub(super) const WIDE: f32 = 1280.;
/// The window width from which pages put their head and cards side by side (Overview, Mods,
/// Versions, Settings' About); under it they stack, and Home's tabs drop their icons.
pub(super) const SIDE_BY_SIDE: f32 = 1200.;
/// Under this window width Settings' sections go above the page.
pub(super) const COMPACT: f32 = 1180.;

/// The Version menu's state (Home's picker).
#[derive(Default)]
pub(super) struct PickerState {
    /// The menu is open (the old look's; the glass look keeps versions in instance settings).
    pub(super) open: bool,
}

/// Which of Home's menus is open.
#[derive(Clone, Copy, PartialEq, Default)]
pub(super) enum HomeMenu {
    #[default]
    None,
    Play,
}

impl Launcher {
    /// The head: what Home shows above its tabs. `tag`: the Horizon version it plays (empty for a
    /// Java instance); `prepared`: whether that version's files are ready.
    pub(super) fn glass_home_head(
        &mut self,
        tag: &str,
        prepared: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let java = self.selected_instance().and_then(|i| i.java.clone());
        // How long this game has run, for "Playing for 5 min now".
        match (&self.client, self.client_since) {
            (Some(_), None) => self.client_since = Some(Instant::now()),
            (None, Some(_)) => self.client_since = None,
            _ => {}
        }
        let actions = div()
            .mt(px(32.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(self.play_group(tag, prepared || java.is_some(), cx))
            .children(self.folder_button());
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .pt(px(64. - crate::glass::CONTENT_INSET))
            .child(motion::enter(
                ElementId::named_usize("home-title", self.switches),
                1,
                self.home_title(cx),
            ))
            .child(motion::enter(
                ElementId::named_usize("home-status", self.switches),
                2,
                self.played_text(cx),
            ))
            .child(motion::enter(
                ElementId::named_usize("home-actions", self.switches),
                3,
                actions,
            ))
            .children(self.server_sync_error().map(|error| {
                div()
                    .mt(px(12.))
                    .text_color(self.theme.danger)
                    .child(error.to_owned())
            }))
    }

    /// The instance's icon and its name in Bricolage, 64 px at this width
    /// (`clamp(2.75rem, 5vw, 4rem)`). Clickable to open the edit dialog (fixes #8689).
    fn home_title(&mut self, cx: &mut Context<Self>) -> Div {
        let Some(instance) = self.selected_instance().cloned() else {
            return div();
        };
        let edit = instance.clone();
        let cut = ui::cut(
            cx,
            &self.rooms,
            "home-title",
            &instance.name,
            crate::classic::FONT,
            44.,
            FontWeight::SEMIBOLD,
        );
        let version = self.version_chip(cx);
        let whats_new = self.whats_new_link(cx);
        div()
            .mt(px(16.))
            .flex()
            .items_center()
            .gap(px(16.))
            .min_w_0()
            .child(
                div()
                    .id("home-instance-icon")
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.85))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.open_instance_sheet(edit.clone(), glass_sheet::SheetTab::General);
                        cx.notify();
                    }))
                    .child(self.glass_instance_icon(&instance, 56.)),
            )
            .child(
                div()
                    .id("home-title")
                    .relative()
                    .min_w_0()
                    .truncate()
                    .font_family(crate::classic::FONT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(44.))
                    .line_height(px(48.))
                    .text_color(white(ink::FULL))
                    // A long name is cut at the header's width: the whole of it on hover.
                    .when(cut, |d| d.tooltip(ui::tip(instance.name.clone())))
                    .child(ui::room(&self.rooms, "home-title".into()))
                    .child(instance.name),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .children(version)
                    .children(whats_new),
            )
    }

    /// "You've played for 41 h 06 min! Last played today.", or how long it has run now; then
    /// the players counts the launcher knows (not in the mockup).
    fn played_text(&self, cx: &mut Context<Self>) -> Div {
        let line = match (self.client_since, self.selected_instance()) {
            (Some(since), _) => trf(
                "Playing for {time} now. Have fun!",
                &[("time", &instances::play_time(since.elapsed()))],
            ),
            (None, Some(i)) => match i.last_played {
                Some(when) => trf(
                    "You've played for {time}! Last played {when}.",
                    &[
                        ("time", &played_for(i.played)),
                        ("when", &last_played(when)),
                    ],
                ),
                // Signed out, the button says "Sign in to play": the line says the same.
                None if i
                    .java
                    .as_ref()
                    .map_or_else(|| self.horizon_preparation_access(), |_| self.owner)
                    == Some(false)
                    && !horizon_launcher::developer_offline::selected() =>
                {
                    tr("You haven't played this one yet. Sign in to start.").into()
                }
                None => tr("You haven't played this one yet. Press Play to start.").into(),
            },
            (None, None) => String::new(),
        };
        let link = |id: &'static str, label: String| {
            div()
                .id(id)
                .cursor_pointer()
                .hover(|s| s.text_color(white(ink::FULL)))
                .child(label)
        };
        let playing = self.playing.map(|count| {
            let label = format!(
                "· {}",
                trf("{count} playing now", &[("count", &thousands(count))])
            );
            let url = telemetry::stats_url(&self.links.website);
            link("playing-now", label).on_click(move |_: &ClickEvent, _, cx| {
                if let Some(url) = &url {
                    cx.open_url(url);
                }
            })
        });
        let official = self.official_players.map(|count| {
            link(
                "official-players",
                format!(
                    "· {}",
                    trf(
                        "{count} on the official SMP",
                        &[("count", &thousands(count))]
                    )
                ),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.go(Page::Servers);
                cx.notify();
            }))
        });
        // A local unsigned developer base is said as such, with its trust warning.
        let developer = self
            .selected_instance()
            .and_then(|i| self.version_of(i))
            .and_then(|tag| {
                horizon_launcher::developer_install::instance_status(tag, backend::is_prepared(tag))
            });
        // A soft dark scrim keeps the line readable over the brightest sky (a low sun, snow).
        ui::text(15., FontWeight::NORMAL, ink::STRONG)
            .mt(px(10.))
            .ml(px(-10.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(radius::CONTROL))
            .bg(gpui::black().opacity(0.28))
            .self_start()
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .child(line)
            .children(playing)
            .children(official)
            .children(developer.map(|status| div().w_full().text_color(ui::warn()).child(status)))
    }

    /// Play and its ⋯ menu (`PlayGroup`): Stop while the game runs, Update when the launcher's
    /// version has a newer one, the progress while preparing, updating or starting.
    fn play_group(&mut self, tag: &str, ready: bool, cx: &mut Context<Self>) -> Div {
        if let Some(status) = self.server_sync_status() {
            return div().child(
                div()
                    .id("play-sync")
                    .h(px(TALL))
                    .min_w(px(300.))
                    .px(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(radius::CONTROL))
                    .bg(white(fill::ACTIVE))
                    .text_color(white(ink::OFF))
                    .cursor_default()
                    .child(status),
            );
        }
        let t = self.theme;
        let accent = ui::color(self.look.accent);
        let running = self.client.is_some();
        let follows = self
            .selected_instance()
            .is_some_and(|i| i.follows_horizon());
        let stable = self
            .selected_instance()
            .is_some_and(|i| i.channel == horizon_launcher::instances::Channel::Stable);
        // A Stable instance follows the newest stable build, not each Nightly.
        let stable_update = self.stable_update(tag);
        let managed = self
            .selected_instance()
            .is_some_and(horizon_launcher::server_sync::manages_instance);
        let update = if managed {
            None
        } else if stable {
            stable_update.as_ref().map(|r| r.tag.clone())
        } else {
            self.updates
                .horizon
                .as_ref()
                .filter(|_| follows && !tag.is_empty())
                .map(|r| r.tag.clone())
        };
        let installing = update
            .as_ref()
            .and_then(|u| self.installing.as_ref().filter(|(t, _)| t == u))
            .map(|(_, p)| *p);
        // The version this instance keeps, downloading since it was made or edited to play it.
        let own = self
            .selected_instance()
            .and_then(|i| i.version.as_ref())
            .and_then(|v| {
                let queued = self.install_next.as_ref().is_some_and(|r| r.tag == *v);
                let running = self.installing.as_ref().filter(|(t, _)| t == v);
                running.map(|(_, p)| Some(*p)).or(queued.then_some(None))
            });
        let mine = self
            .selected_instance()
            .is_some_and(|i| self.native_for.as_deref() == Some(i.id.as_str()));
        let building = mine && self.native_step.is_some();
        // Native mods that changed since the last build: Play builds them first, one button.
        let needs_build = !managed
            && !building
            && self
                .selected_instance()
                .filter(|i| i.java.is_none())
                .is_some_and(|i| {
                    matches!(
                        self.native_state_of(i),
                        native_status::State::NotBuilt | native_status::State::Outdated
                    )
                });
        let busy: Option<(SharedString, Option<f32>)> =
            match (installing, self.preparing, &self.starting_client) {
                (Some(p), _, _) => Some((tr("Updating").into(), Some(p))),
                (_, _, _) if own.is_some() => Some((tr("Installing").into(), own.flatten())),
                // A Stable update never replaces another download: it waits, and says so.
                _ if stable && update.is_some() && self.stable_update_waits() => {
                    Some((tr("Waiting for another download").into(), None))
                }
                (_, true, _) => Some((
                    tr("Preparing").into(),
                    horizon_launcher::mojang::progress().map(|(d, n)| d as f32 / n.max(1) as f32),
                )),
                (_, _, Some(_)) => Some((
                    self.play_step
                        .now()
                        .unwrap_or(tr("Starting"))
                        .to_owned()
                        .into(),
                    None,
                )),
                // This instance's mods building (Build and play): the build's overall progress,
                // the same figure as its card.
                _ if building => Some((
                    tr("Building mods").into(),
                    self.native_progress
                        .map(|p| build_mode::percent(Some(p)) as f32 / 100.),
                )),
                // One build at a time: another instance's build first, and this one says whose.
                _ if needs_build && self.native_step.is_some() => Some((
                    trf(
                        "Waiting for {instance}",
                        &[(
                            "instance",
                            self.native_for
                                .as_deref()
                                .and_then(|id| self.instances.list.iter().find(|i| i.id == id))
                                .map_or("", |i| i.name.as_str()),
                        )],
                    )
                    .into(),
                    None,
                )),
                _ => None,
            };
        let open = self.home_menu == HomeMenu::Play;
        // Stop sits on a quiet fill, progress on the accent and Play on a silver button.
        let on_accent = ui::color(self.look.on_accent);
        let glyph = if busy.is_some() {
            on_accent
        } else if running {
            white(ink::FULL)
        } else {
            ui::color(classic::BUTTON_INK)
        };
        let more = div()
            .id("play-more")
            .occlude()
            .absolute()
            .right(px(8.))
            .flex()
            .items_center()
            .justify_center()
            .size(px(40.))
            .rounded(px(radius::CONTROL))
            .cursor_pointer()
            .when(open, |d| d.bg(gpui::black().opacity(0.2)))
            .when(!open, |d| {
                d.child(ui::back_tint(radius::CONTROL, gpui::black().opacity(0.2)))
            })
            .child(ui::icon("more-horizontal", 20., glyph).relative())
            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if !this.closed_by_this_press(event) {
                    this.home_menu = match this.home_menu {
                        HomeMenu::Play => HomeMenu::None,
                        _ => HomeMenu::Play,
                    };
                }
                cx.notify();
            }));
        // A build under way, or a start's pre-launch command, is stopped from the button it was
        // started from.
        let more = if building || self.pre_launch_stoppable() {
            div()
                .id("play-cancel")
                .occlude()
                .absolute()
                .right(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .size(px(40.))
                .rounded(px(radius::CONTROL))
                .cursor_pointer()
                .hover(|s| s.bg(gpui::black().opacity(0.2)))
                .child(ui::icon("stop", 18., glyph))
                .tooltip(ui::tip(if building {
                    tr("Stop the build")
                } else {
                    tr("Stop")
                }))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    if building {
                        this.stop_native_build();
                    } else {
                        this.stop_pre_launch();
                    }
                    cx.notify();
                }))
        } else {
            more
        };
        let base = div()
            .id("play-group")
            .group("play-glyph")
            .relative()
            .flex()
            .items_center()
            .flex_none()
            // At least the mockup's width, wider when the label needs it ("Prepare & play",
            // "Sign in to play", a long translation).
            .min_w(px(if self.window_width >= WIDE {
                200.
            } else {
                160.
            }))
            .h(px(TALL))
            .overflow_hidden()
            .border_1()
            .rounded(px(radius::LARGE));
        let body = |label: SharedString, icon: &'static str| {
            div()
                .flex()
                .flex_1()
                .h_full()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .pl(px(20.))
                .pr(px(52.))
                .whitespace_nowrap()
                .font_family(crate::classic::FONT)
                .text_size(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                // The glyph leans into the press while the pointer is on Play.
                .child(
                    ui::icon(icon, 20., glyph)
                        .group_hover("play-glyph", |s| s.ml(px(3.)).mr(px(-3.))),
                )
                .child(label)
        };
        let busy_none = busy.is_none();
        let group = match busy {
            Some((label, progress)) => base
                .bg(accent.opacity(0.35))
                .border_color(accent.opacity(0.5))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .h_full()
                        .w(gpui::relative(progress.unwrap_or(0.).clamp(0., 1.)))
                        .bg(accent),
                )
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_1()
                        .justify_center()
                        .pl(px(16.))
                        .pr(px(48.))
                        .whitespace_nowrap()
                        .text_color(on_accent)
                        .font_family(crate::classic::FONT)
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(match progress {
                            Some(p) => format!("{label} {:.0}%", p * 100.),
                            None => format!("{label}…"),
                        }),
                ),
            None if running => base
                .bg(white(0.14))
                .border_color(white(ui::edge::HOVER))
                .child(
                    body(tr("Stop").into(), "stop")
                        .id("play")
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            if let Some(client) = &this.client {
                                client.kill();
                            }
                            cx.notify();
                        })),
                ),
            None => {
                let owner = if horizon_launcher::developer_offline::selected() {
                    Some(true)
                } else {
                    self.horizon_preparation_access()
                };
                // `HORIZON_LAUNCHER_PREVIEW_OWNER=1`: Play as for an owner with the game's files
                // ready, to drive Build and play in debug builds without a sign-in.
                let preview = cfg!(debug_assertions)
                    && std::env::var_os("HORIZON_LAUNCHER_PREVIEW_OWNER").is_some_and(|v| v == "1");
                let (ready, owner) = if preview {
                    (true, Some(true))
                } else {
                    (ready, owner)
                };
                let press = play_press(ready || (managed && owner == Some(true)), owner, false);
                let build_first =
                    needs_build && update.is_none() && matches!(press, PlayPress::Play);
                let (label, icon) = match &update {
                    Some(_) => (tr("Update"), "download-04"),
                    None if build_first => (tr("Build and play"), "hammer"),
                    None => (tr(play_label(press, owner)), "play"),
                };
                let main = crate::track_hover(
                    body(label.into(), icon).id("play").cursor_pointer(),
                    SharedString::from("play"),
                );
                let main = match (&update, press) {
                    (None, PlayPress::Play) if build_first => {
                        main.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.play_after_build = this.selected_instance().map(|i| i.id.clone());
                            if this.settings.native_mods_allowed() {
                                this.build_native();
                            } else {
                                this.request_native_build_consent();
                            }
                            cx.notify();
                        }))
                    }
                    (Some(_), _) if stable => {
                        let release = stable_update.clone();
                        main.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if let Some(release) = release.clone() {
                                this.install_stable_update(release);
                            }
                            cx.notify();
                        }))
                    }
                    (Some(_), _) => main.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.install_update();
                        cx.notify();
                    })),
                    (None, PlayPress::Play) => {
                        main.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.picker.open = false;
                            this.play();
                            cx.notify();
                        }))
                    }
                    (None, PlayPress::PrepareThenPlay) => {
                        main.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.picker.open = false;
                            this.play_when_prepared = this
                                .selected()
                                .cloned()
                                .zip(this.selected_instance().map(|i| i.id.clone()));
                            this.prepare(backend::MinecraftFrom::Install);
                            cx.notify();
                        }))
                    }
                    // The button offers Microsoft sign-in when no account is ready.
                    (None, PlayPress::Nothing) if owner == Some(false) => {
                        main.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.picker.open = false;
                            this.sign_in_to_play();
                            cx.notify();
                        }))
                    }
                    (None, PlayPress::Nothing) => main.opacity(0.5).cursor_default(),
                };
                ui::raised(base).child(main)
            }
        };
        let mut wrap = div().relative().child(keyboard(group, &t).child(more));
        if open {
            let locked = running || !busy_none;
            let mut items: Vec<(&'static str, SharedString, String, bool, PlayItem)> = Vec::new();
            if !tag.is_empty() {
                let version = backend::game_version(tag);
                items.push((
                    "play-prepare",
                    tr(if backend::is_prepared(tag) {
                        "Prepare again"
                    } else {
                        "Prepare"
                    })
                    .into(),
                    trf(
                        "Read {version}'s files from your own copy",
                        &[("version", &version)],
                    ),
                    locked,
                    PlayItem::Prepare,
                ));
            }
            if update.is_some() {
                items.push((
                    "play-skip",
                    tr("Play without updating").into(),
                    trf(
                        "Stay on {version}",
                        &[("version", &self.version_label(tag))],
                    ),
                    locked || !ready,
                    PlayItem::Play,
                ));
            }
            let id = self
                .selected_instance()
                .map(|i| (i.id.clone(), i.name.clone()));
            if let Some((id, _)) = &id {
                let has = self.has_shortcut(id);
                items.push((
                    "play-shortcut",
                    tr(if has {
                        "Remove the desktop shortcut"
                    } else {
                        "Create a desktop shortcut"
                    })
                    .into(),
                    tr("Starts this instance in one click").into(),
                    false,
                    PlayItem::Shortcut,
                ));
                items.push((
                    "play-command",
                    tr("Copy the launch command").into(),
                    launch_command(id),
                    false,
                    PlayItem::Command,
                ));
            }
            let mut menu = ui::popover(290.)
                .id("play-menu")
                .occlude()
                .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.home_menu = HomeMenu::None;
                    this.menu_closed_at = Some(event.position);
                    cx.notify();
                }));
            for (key, label, note, locked, what) in items {
                let id = id.clone();
                let item = ui::menu_item(key, label, note, locked, &t);
                menu = menu.child(if locked {
                    item
                } else {
                    item.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.home_menu = HomeMenu::None;
                        match what {
                            PlayItem::Prepare => this.prepare(backend::MinecraftFrom::Install),
                            PlayItem::Play => this.play(),
                            PlayItem::Shortcut => {
                                if let Some((id, name)) = id.clone() {
                                    this.toggle_shortcut(id, name);
                                }
                            }
                            PlayItem::Command => {
                                if let Some((id, _)) = &id {
                                    copy_to_clipboard(
                                        cx,
                                        gpui::ClipboardItem::new_string(launch_command(id)),
                                    );
                                }
                            }
                        }
                        cx.notify();
                    }))
                });
            }
            wrap = wrap.child(
                deferred(div().absolute().top(px(TALL + 8.)).left_0().child(menu)).with_priority(1),
            );
        }
        wrap
    }

    /// "What's new" beside the version button: the Versions page with the played build's notes
    /// open.
    fn whats_new_link(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let tag = self.whats_new_tag()?;
        Some(
            hero_button("home-whats-new", "sparkles", tr("What's new").into()).on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.whats_new_open = Some(std::iter::once(tag.clone()).collect());
                    this.go(Page::Versions);
                    cx.notify();
                }),
            ),
        )
    }

    /// What the instance plays, at the title's right: "Latest version", "Nov 11 update",
    /// "26.3 · Fabric 0.17". Its versions are in instance settings, which a click opens on
    /// Installation.
    fn version_chip(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let instance = self.selected_instance()?.clone();
        let label = self.sheet_version(&instance);
        Some(
            hero_button("home-version", "package-01", label.into())
                .tooltip(ui::tip(tr("Change the version in instance settings")))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.open_instance_sheet(instance.clone(), glass_sheet::SheetTab::Installation);
                    cx.notify();
                })),
        )
    }

    fn folder_button(&self) -> Option<Stateful<Div>> {
        let home = self.selected_instance()?.home.clone();
        Some(ui::big_icon("home-folder", "folder-01", &self.theme)
            .tooltip(ui::tip(tr("Open this instance's folder")))
            .on_click(move |_, _, cx| {
                let _ = std::fs::create_dir_all(&home);
                crate::glass_toast::open(cx, &home);
            }))
    }
}

/// A version or release-notes button at the right of the hero title.
fn hero_button(id: &'static str, icon: &'static str, label: SharedString) -> Stateful<Div> {
    ui::raised(div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .h(px(40.))
        .pl(px(14.))
        .pr(px(16.))
        .cursor_pointer()
        .font_family(classic::FONT)
        .text_size(px(14.))
        .line_height(px(20.))
        .font_weight(FontWeight::MEDIUM)
        .child(ui::icon(icon, 18., ui::color(classic::BUTTON_INK)))
        .child(label))
}

/// How long an instance was played, as the mockup writes it: "41 hours", "1 hour", "25 min".
fn played_for(played: Duration) -> String {
    match played.as_secs() / 60 {
        0 => tr("under a minute").into(),
        m @ 1..=59 => trf("{count} min", &[("count", &m.to_string())]),
        60..=119 => tr("1 hour").into(),
        m => trf("{count} hours", &[("count", &(m / 60).to_string())]),
    }
}

/// When something was last played, as the mockup writes it: "just now", "25 min ago", "2 hours
/// ago" within a day, then "yesterday", then the day ("Oct 31").
pub(super) fn last_played(when: std::time::SystemTime) -> String {
    let local: chrono::DateTime<chrono::Local> = when.into();
    since(
        std::time::SystemTime::now()
            .duration_since(when)
            .unwrap_or_default(),
        (chrono::Local::now().date_naive() - local.date_naive()).num_days(),
        &local.format("%Y-%m-%d").to_string(),
    )
}

/// [`last_played`] from how long ago it was, how many calendar days back, and its date.
fn since(ago: Duration, days: i64, date: &str) -> String {
    match ago.as_secs() / 60 {
        0 => tr("just now").into(),
        m @ 1..=59 => trf("{count} min ago", &[("count", &m.to_string())]),
        60..=119 => tr("1 hour ago").into(),
        m if m < 24 * 60 => trf("{count} hours ago", &[("count", &(m / 60).to_string())]),
        _ if days <= 1 => tr("yesterday").into(),
        _ => glass_versions::published(date, ""),
    }
}

/// What a Play menu row does.
#[derive(Clone, Copy)]
enum PlayItem {
    Prepare,
    Play,
    Shortcut,
    Command,
}

/// The command that plays instance `id` without the window, as its desktop shortcut runs it.
fn launch_command(id: &str) -> String {
    format!("horizon-launcher play --instance {id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn played_time_reads_as_the_mockup_writes_it() {
        let h = |s: u64| played_for(Duration::from_secs(s));
        assert_eq!(h(148_000), "41 hours");
        assert_eq!(h(5_400), "1 hour");
        assert_eq!(h(1_500), "25 min");
    }

    #[test]
    fn last_played_counts_hours_within_a_day_then_days() {
        let m = |min: u64| Duration::from_secs(min * 60);
        assert_eq!(since(m(0), 0, "2026-11-03"), "just now");
        assert_eq!(since(m(25), 0, "2026-11-03"), "25 min ago");
        assert_eq!(since(m(130), 0, "2026-11-03"), "2 hours ago");
        // Under 24 hours, even across midnight.
        assert_eq!(since(m(20 * 60), 1, "2026-11-02"), "20 hours ago");
        assert_eq!(since(m(30 * 60), 1, "2026-11-02"), "yesterday");
        assert_eq!(since(m(3 * 24 * 60), 3, "2026-10-31"), "Oct 31");
    }
}

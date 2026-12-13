//! The selected instance's tabs under Home's hero (docs/design-system.md, "Night"; plan R0, screen
//! 5): News and the instance's other views, one at a time under the hero.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum HomeTab {
    News,
    #[default]
    Overview,
    Mods,
    Worlds,
    Multiplayer,
    /// Resource packs.
    Packs,
    Shaders,
    Screenshots,
    Console,
}

impl HomeTab {
    pub(super) fn label(self) -> &'static str {
        tr(match self {
            Self::News => "News",
            Self::Overview => "Overview",
            Self::Mods => "Mods",
            Self::Worlds => "Worlds",
            Self::Multiplayer => "Servers",
            Self::Packs => "Resource packs",
            Self::Shaders => "Shaders",
            Self::Screenshots => "Screenshots",
            Self::Console => "Log",
        })
    }

    /// `HORIZON_LAUNCHER_PAGE=news` (or `worlds`, `instance-mods`, `multiplayer`, `packs`, `screenshots`,
    /// `console`) opens Home on that tab, for screenshots.
    pub(super) fn from_env() -> Self {
        match std::env::var("HORIZON_LAUNCHER_PAGE").as_deref() {
            Ok("news" | "changelog") => HomeTab::News,
            Ok("instance-mods") => HomeTab::Mods,
            Ok(page) if page.starts_with("mod-") => HomeTab::Mods,
            Ok("worlds") => HomeTab::Worlds,
            Ok("multiplayer") => HomeTab::Multiplayer,
            Ok("packs") => HomeTab::Packs,
            Ok("shader-packs") => HomeTab::Shaders,
            Ok("screenshots") => HomeTab::Screenshots,
            Ok("console") => HomeTab::Console,
            _ => HomeTab::Overview,
        }
    }
}

impl Launcher {
    /// The tabs the selected instance has now, with how many things each holds (None: not known
    /// yet, or nothing to count). The blocky look only shows Screenshots when there are some.
    /// The Log is reserved for the explicit screenshot preview.
    pub(super) fn home_tab_list(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Vec<(HomeTab, Option<usize>)> {
        let mut tabs = vec![(HomeTab::News, None), (HomeTab::Overview, None)];
        if self.selected_instance().is_none() {
            return tabs;
        }
        if self.has_mods_tab() {
            tabs.push((HomeTab::Mods, self.instance_mods_count(cx)));
        }
        tabs.push((HomeTab::Worlds, self.worlds_count(cx)));
        tabs.push((HomeTab::Multiplayer, Some(self.servers_count())));
        let (resource, shader) = self.pack_counts();
        tabs.push((HomeTab::Packs, Some(resource)));
        tabs.push((HomeTab::Shaders, Some(shader)));
        let every = self.theme.glass;
        let shots = self.screenshots_count();
        if every || shots > 0 {
            tabs.push((HomeTab::Screenshots, Some(shots)));
        }
        if HomeTab::from_env() == HomeTab::Console {
            tabs.push((HomeTab::Console, None));
        }
        tabs
    }

    /// The tab strip and the open tab's content; `overview` is what Play needs (Home's rows).
    pub(super) fn home_tabs(&mut self, overview: Div, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let tabs = self.home_tab_list(cx);
        // A tab that went away (no screenshots left, another instance) falls back to Overview.
        let open = tabs
            .iter()
            .map(|(tab, _)| *tab)
            .find(|tab| *tab == self.home_tab)
            .unwrap_or(HomeTab::Overview);
        let strip = div()
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .children(tabs.into_iter().map(|(tab, count)| {
                let name = tab.label();
                let label = match count {
                    Some(n) if n > 0 => format!("{name} {n}"),
                    _ => name.to_string(),
                };
                shell::tab(format!("home-tab-{tab:?}"), &label, tab == open, &t).on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.home_tab = tab;
                        cx.notify();
                    }),
                )
            }));
        // The open tab's own buttons sit at the strip's end, as a list's header would.
        let (actions, body) = match open {
            HomeTab::News => (None, Some(self.news(cx))),
            HomeTab::Overview => (None, Some(overview.into_any_element())),
            HomeTab::Mods => {
                let (actions, body) = split(self.instance_mods_tab(cx));
                (Some(actions), Some(body))
            }
            HomeTab::Worlds => (
                None,
                self.worlds_section(cx).map(IntoElement::into_any_element),
            ),
            HomeTab::Multiplayer => self.multiplayer_section(cx).map(split).unzip(),
            HomeTab::Packs | HomeTab::Shaders => self.packs_section(cx).map(split).unzip(),
            HomeTab::Screenshots => self.screenshots_section(cx).map(split).unzip(),
            HomeTab::Console => self.console_section(cx).map(split).unzip(),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(strip)
                    .children(actions.flatten()),
            )
            .children(body)
    }
}

/// A tab's buttons and content, as the strip and the page take them.
fn split(tab: (Div, impl IntoElement)) -> (Option<Div>, AnyElement) {
    (Some(tab.0), tab.1.into_any_element())
}

impl Launcher {
    pub(super) fn news(&self, cx: &mut Context<Self>) -> AnyElement {
        let label = if self.changelog_open {
            "Hide Changelog"
        } else {
            "Show Changelog"
        };
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .px(px(8.))
            .text_size(px(15.))
            .child(
                div()
                    .text_size(px(26.))
                    .font_weight(FontWeight::BOLD)
                    .child("Whalecraft News"),
            )
            .child("Welcome to Whalecraft! This project is still alive. Current status: working on website, streamlining launcher, migrating from a Horizon fork to using upstream. Stay tuned for server revival after sufficient gameplay additions are complete.")
            .child("What is Whalecraft anyway? This is a Touhou modpack and multiplayer server for the open source Minecraft decompilation called Horizon.")
            .child(div().flex().child(
                button("toggle-changelog", label, Kind::Secondary, &self.theme)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.changelog_open = !this.changelog_open;
                        cx.notify();
                    })),
            ))
            .children(self.changelog_open.then(changelog))
            .into_any_element()
    }
}

fn changelog() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(changelog_entry(
            "12/12/2026 - Horizon Mods - 8c0f2e2f2a",
            &[
                "Bug fixes, quality of life changes for Magic Brooms, restored missing sounds for Touhou mob attacks and projectile collisions",
                "Added an Advertisements mod for useful server information printouts in chat",
                "Add mod settings for the Classic Music mod, allowing clients to enable/disable any song",
            ],
        ))
        .child(changelog_entry(
            "11/12/2026 - Horizon - 1d61cda287",
            &["Add news area, collapsed changelog and project status explanation"],
        ))
        .child(changelog_entry(
            "11/12/2026 - Horizon - 038ec8c347",
            &[
                "Reworked launcher appearance to match Minecraft's old launcher",
                "Removed unused launcher functions and menus for streamlining",
            ],
        ))
}

fn changelog_entry(heading: &'static str, changes: &[&'static str]) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(heading),
        )
        .children(changes.iter().copied().map(|change| {
            div()
                .flex()
                .gap(px(8.))
                .pl(px(8.))
                .child("•")
                .child(div().flex_1().min_w_0().child(change))
        }))
}

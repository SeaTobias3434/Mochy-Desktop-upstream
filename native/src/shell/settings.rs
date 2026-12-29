// the settings modal, a rounded card over a dim scrim with a category sidebar and live search on the left and card groups on the right, and on a phone a full screen page under the tabs

use super::devices;
use super::settings_integrations::{self, IntegrationsUi};
use super::settings_prefs::{
    animated_covers_enabled, animations_enabled, apply_eq_preset, autoplay_enabled, background_restriction_enabled,
    blur_enabled, blur_quality, build_eq_settings, canvas_background_enabled, canvas_high_quality,
    clear_saved_eq_selection, delete_eq_preset, element_blur_enabled, eq_gains, high_bloom_enabled, pref_bool,
    pref_f32, pref_str, romanize_enabled, save_eq_preset, saved_eq_presets, search_matches, set_eq_gains,
    set_pref, square_player, yt_video_enabled, Category, EQ_FREQS, EQ_LABELS, EQ_PRESETS, EQ_USER_PRESET_PREFIX,
    CROSSFADE_SECS, CROSSMIX_ALWAYS, CROSSMIX_LENGTH, CROSSMIX_STUNTS, CROSSMIX_STYLE, CROSSMIX_TEMPO,
    KEEP_GAPLESS_ALBUMS, MAX_CROSSFADE_SECS, TRANSITION_MODE,
};
use super::transition_picture;
use super::Shell;
use crate::audio::eq::curve_db;
use crate::audio::{EIGHT_D_DEFAULT_DEPTH, EIGHT_D_DEFAULT_SPEED, EIGHT_D_MAX_SPEED, EIGHT_D_MIN_SPEED};
use crate::backend::format_bytes;
use crate::gfx::{BlurQuality, Color, Fill, ImageId, Rect, Scene, TextSystem};
use crate::i18n::tr;
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY};
use crate::ui::{col, div, icon, id, id_at, paint, row, text, El, Id, Painter, Ui};
use crate::widgets::{bounce, hover, slider, text_field, toggle_switch, TextFieldOpts};
use mochy_core::library::AppSettings;
use serde_json::json;
use std::borrow::Cow;

// the modal's colours
const MODAL_BG: Color = Color::hex(0x151515);
const CARD_BG: Color = Color::hex(0x1f1f1f);
const BADGE_BG: Color = Color::hex(0xe8e8ea);
const BADGE_INK: Color = Color::hex(0x111111);
const CLOSE_BG: Color = Color::hex(0x4e4e4e);
const DANGER: Color = Color::hex(0xff8a80);
const GREEN: Color = Color::hex(0x4ade80);

pub(crate) struct SettingsUi {
    pub open: bool,
    pub category: Category,
    pub search: String,
    pub audio_lab_sub: Option<&'static str>,
    visible_page: Option<crate::ui::Id>,
    page_entered_at: f32,
    page_selected_at: f32,
    eq_preset_name: String,
    crossmix_styles_open: bool,
    pub devices: devices::DevicesUi,
    pub integrations: IntegrationsUi,
    // typing saves a moment after the last key, so each letter isn't a write to disk
    save_at: Option<f32>,
    save_receipt: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    // on a phone the list of categories shows first and a tap opens one, and once settings cover the screen the page under them rests
    pub phone_page: bool,
    pub phone_covers: bool,
}

impl Default for SettingsUi {
    fn default() -> Self {
        Self {
            open: false,
            category: Category::AudioLab,
            search: String::new(),
            audio_lab_sub: None,
            visible_page: None,
            page_entered_at: 0.0,
            page_selected_at: 0.0,
            eq_preset_name: String::new(),
            crossmix_styles_open: false,
            devices: devices::DevicesUi::default(),
            integrations: IntegrationsUi::default(),
            save_at: None,
            save_receipt: None,
            phone_page: false,
            phone_covers: false,
        }
    }
}

impl SettingsUi {
    pub(crate) fn open_at(&mut self, cat: Option<Category>, backend: &crate::backend::Backend) {
        self.open = true;
        self.reset_navigation(cat);
        backend.storage_stats();
        backend.link_state();
    }

    fn reset_navigation(&mut self, cat: Option<Category>) {
        self.visible_page = None;
        self.category = cat.unwrap_or(Category::AudioLab);
        self.phone_page = cat.is_some();
        self.search.clear();
        self.audio_lab_sub = None;
        self.eq_preset_name.clear();
        self.crossmix_styles_open = false;
        self.devices.reset_sub();
        self.integrations.reset();
    }

    pub(crate) fn close(&mut self, backend: &crate::backend::Backend) {
        if self.devices.is_pairing() {
            backend.link_close_pairing();
        }
        self.open = false;
        self.devices.reset_sub();
        self.integrations.reset();
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    // handle scrim / close clicks from previous frame before computing open animation
    if shell.settings_ui.open && (ui.clicked(id("sp-close")) || ui.clicked(id("sp-scrim"))) {
        shell.settings_ui.close(&shell.backend);
        ui.blur();
    }

    if ui.clicked(id("sp-phone-back")) {
        shell.settings_ui.visible_page = None;
        shell.settings_ui.phone_page = false;
    }
    save_if_due(shell, ui);

    let anim = animations_enabled(&shell.settings);
    let dur = if !anim {
        0.0
    } else if shell.settings_ui.open {
        0.48
    } else {
        0.32
    };
    let open = ui.flag(id("settings-modal"), shell.settings_ui.open, dur);
    if open <= 0.001 {
        shell.settings_ui.phone_covers = false;
        return;
    }
    nav_clicks(shell, ui);
    if shell.phone {
        draw_phone(shell, ui, scene, text_system, w, h, open);
        return;
    }

    let full = Rect::new(0.0, 0.0, w, h);
    scene.fill(full, 0.0, Color::BLACK.with_alpha(0.60 * open));
    // scrim captures pointer clicks outside the card
    ui.render(scene, text_system, div().id(id("sp-scrim")).w_full().h_full(), full);

    let card_w = (w - 48.0).min(980.0).max(580.0);
    let card_h = (h - 56.0).min(720.0).max(460.0);
    let card_rect = Rect::new((w - card_w) * 0.5, (h - card_h) * 0.5, card_w, card_h);

    let mut dirty_settings = false;
    let mut reset_defaults = false;
    let show_category = shell.settings_ui.phone_page;
    let sidebar_w = if show_category { (card_w * 0.30).clamp(240.0, 306.0) } else { card_w };
    let sidebar = build_sidebar(shell, ui, sidebar_w, (44.0, 16.0, 0.0, 22.0));
    let right = show_category.then(|| build_right_pane(shell, ui, &mut dirty_settings, &mut reset_defaults, (64.0, 44.0, 48.0, 40.0), card_w - sidebar_w, None));
    apply_changes(shell, ui, dirty_settings, reset_defaults);

    let close_id = id("sp-close");
    let ch = hover(ui, close_id);
    let cs = bounce(ui, close_id, 1.06, 0.90);
    let close_btn = row()
        .id(close_id)
        .size(42.0, 42.0)
        .radius(21.0)
        .center()
        .bg(Color::rgba(CLOSE_BG.r + 0.08 * ch, CLOSE_BG.g + 0.08 * ch, CLOSE_BG.b + 0.08 * ch, 0.95))
        .scale(cs)
        .child(icon("close", 15.0, Color::WHITE))
        .absolute(Some(22.0), Some(24.0), None, None);

    // the card takes its own clicks, so a press on its background never reaches the dim behind it and closes everything
    let card = row()
        .id(id("sp-card"))
        .w_full()
        .h_full()
        .radius(44.0)
        .bg(MODAL_BG)
        .stroke(1.0, Color::WHITE.with_alpha(0.08))
        .shadow(28.0, 90.0, Color::BLACK.with_alpha(0.55 * open))
        .clip()
        .opacity(open)
        .scale(0.96 + 0.04 * open)
        .offset(0.0, 18.0 * (1.0 - open))
        .child(sidebar)
        .child_if(show_category, || div().w(1.0).h_full().no_shrink().bg(Color::WHITE.with_alpha(0.11)))
        .children(right)
        .child(close_btn);

    ui.render(scene, text_system, card, card_rect);
}

#[cfg(test)]
mod navigation_tests {
    use super::*;

    #[test]
    fn reopening_settings_returns_to_the_unfiltered_index() {
        let mut settings = SettingsUi::default();
        settings.reset_navigation(Some(Category::AudioLab));
        assert!(settings.phone_page);
        settings.audio_lab_sub = Some("eq");
        settings.search.push_str("equalizer");
        settings.reset_navigation(None);
        assert!(!settings.phone_page);
        assert!(settings.search.is_empty());
        assert!(settings.audio_lab_sub.is_none());
        settings.reset_navigation(Some(Category::Devices));
        assert!(settings.phone_page);
        assert!(settings.category == Category::Devices);
    }
}

// a change still waiting to be saved goes to disk once its moment has passed or the settings close, before anything can return early
impl Shell {
    pub(crate) fn flush_settings_on_exit(&mut self) {
        if self.settings_ui.save_at.take().is_some() {
            self.settings_ui.save_receipt = Some(self.backend.save_settings_with_receipt(self.settings.clone()));
        }
        if let Some(receipt) = self.settings_ui.save_receipt.take() {
            match receipt.recv_timeout(std::time::Duration::from_secs(5)) {
                Ok(Ok(())) => {}
                Ok(Err(err)) => crate::diag::log(&format!("Could not save settings on exit: {err}")),
                Err(err) => crate::diag::log(&format!("Settings save was not confirmed on exit: {err}")),
            }
        }
    }
}

fn save_if_due(shell: &mut Shell, ui: &mut Ui) {
    let now = ui.time();
    if shell.settings_ui.save_at.is_some_and(|at| now >= at || !shell.settings_ui.open) {
        shell.settings_ui.save_at = None;
        shell.settings_ui.save_receipt = Some(shell.backend.save_settings_with_receipt(shell.settings.clone()));
    } else if shell.settings_ui.save_at.is_some() {
        ui.keep_moving();
    }
}

// a category or a search result picked in the sidebar, which on a phone also opens its page
fn nav_clicks(shell: &mut Shell, ui: &mut Ui) {
    if !shell.settings_ui.open {
        return;
    }
    let prev_cat = shell.settings_ui.category;
    for (idx, cat) in Category::ALL.iter().enumerate() {
        if ui.clicked(id_at("sp-cat", idx)) {
            if prev_cat == Category::Devices && *cat != Category::Devices && shell.settings_ui.devices.is_pairing() {
                shell.backend.link_close_pairing();
            }
            shell.settings_ui.category = *cat;
            shell.settings_ui.phone_page = true;
            shell.settings_ui.audio_lab_sub = None;
            shell.settings_ui.devices.reset_sub();
            shell.settings_ui.integrations.reset();
            if *cat == Category::Storage {
                shell.backend.storage_stats();
            } else if *cat == Category::Devices {
                shell.backend.link_state();
            }
        }
    }
    // search result clicks jump straight into the matching category/subpage
    let hits = search_matches(&shell.settings_ui.search);
    for (idx, hit) in hits.iter().enumerate() {
        if ui.clicked(id_at("sp-hit", idx)) {
            shell.settings_ui.category = hit.cat;
            shell.settings_ui.phone_page = true;
            shell.settings_ui.audio_lab_sub = hit.sub.filter(|_| hit.cat == Category::AudioLab);
            shell.settings_ui.integrations.reset();
            shell.settings_ui.integrations.sub = hit.sub.filter(|_| hit.cat == Category::Integrations);
            shell.settings_ui.search.clear();
            ui.blur();
        }
    }
}

// changes apply at once and reach the disk a moment after the last one, and a reset puts every setting back first
fn apply_changes(shell: &mut Shell, ui: &Ui, mut dirty: bool, reset: bool) {
    if reset {
        #[cfg(target_os = "linux")]
        let was_top_bar = crate::shell::settings_prefs::top_bar_controls_enabled(&shell.settings);
        shell.settings = AppSettings::default();
        #[cfg(target_os = "linux")]
        if was_top_bar {
            shell.set_top_bar_controls(false);
        }
        dirty = true;
        shell.toast("All settings reset to default.".into());
    }
    if dirty {
        shell.apply_settings();
        shell.settings_ui.save_at = Some(ui.time() + 0.6);
    }
}

// on a phone settings fill the screen under the tabs, the categories first and a category's page after a tap
fn draw_phone(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, open: f32) {
    let (mut dirty, mut reset) = (false, false);
    let top = shell.insets.top + 10.0;
    let body = if shell.settings_ui.phone_page {
        let back = back_button(ui, id("sp-phone-back"), "Settings");
        build_right_pane(shell, ui, &mut dirty, &mut reset, (top, 18.0, 40.0, 18.0), w, Some(back))
    } else {
        build_sidebar(shell, ui, w, (top + 6.0, 18.0, 0.0, 18.0))
    };
    apply_changes(shell, ui, dirty, reset);
    let page = col().id(id("sp-card")).w_full().h_full().bg(Color::BLACK).opacity(open).offset(0.0, 24.0 * (1.0 - open)).child(body);
    ui.render(scene, text_system, page, Rect::new(0.0, 0.0, w, h));
    shell.settings_ui.phone_covers = open >= 0.999;
}

fn build_sidebar<'a>(shell: &mut Shell, ui: &mut Ui, width: f32, pad: (f32, f32, f32, f32)) -> El<'a> {
    let (search_el, _, _) = text_field(
        ui,
        id("sp-search"),
        &mut shell.settings_ui.search,
        TextFieldOpts {
            placeholder: "Search settings",
            max_len: 48,
            icon: Some("search"),
            clearable: true,
            height: 38.0,
            radius: 19.0,
            font_size: 13.0,
            ..TextFieldOpts::default()
        },
    );

    let mut list = col().scroll_y(id("sp-list-scroll")).grow(1.0).min_h(0.0).gap(4.0).pad(12.0, 0.0, 22.0, 0.0);
    let query = shell.settings_ui.search.trim();
    if !query.is_empty() {
        let hits = search_matches(query);
        if hits.is_empty() {
            list = list.child(text("No settings match that.", font(13.0, TEXT_SECONDARY)).margin(10.0, 0.0, 0.0, 10.0));
        } else {
            for (idx, hit) in hits.into_iter().enumerate() {
                let me = id_at("sp-hit", idx);
                let h = hover(ui, me);
                list = list.child(
                    col()
                        .id(me)
                        .w_full()
                        .pad(10.0, 14.0, 10.0, 14.0)
                        .radius(16.0)
                        .gap(2.0)
                        .bg(Color::WHITE.with_alpha(0.06 + 0.08 * h))
                        .child(text(hit.title, bold(13.5, TEXT).lines(1)))
                        .child(text(hit.cat.label(), font(11.5, TEXT_SECONDARY).lines(1))),
                );
            }
        }
    } else {
        for (idx, cat) in Category::ALL.iter().enumerate() {
            let me = id_at("sp-cat", idx);
            // a phone's list only leads somewhere, so nothing in it stays lit
            let active = shell.settings_ui.phone_page && !shell.phone && shell.settings_ui.category == *cat;
            let h = hover(ui, me);
            let bg = if active {
                Color::WHITE.with_alpha(0.16)
            } else {
                Color::WHITE.with_alpha(0.07 * h)
            };
            let badge = row()
                .size(34.0, 34.0)
                .radius(17.0)
                .center()
                .no_shrink()
                .bg(Color::WHITE.with_alpha(if active { 0.16 } else { 0.08 }))
                .child(icon(cat.icon(), 16.0, Color::WHITE.with_alpha(if active { 1.0 } else { 0.82 })));
            let mut item = row()
                .id(me)
                .w_full()
                .min_h(52.0)
                .px(12.0)
                .py(8.0)
                .gap(12.0)
                .radius(20.0)
                .bg(bg)
                .child(badge)
                .child(text(cat.label(), bold(14.5, Color::WHITE.with_alpha(if active { 1.0 } else { 0.88 })).lines(1)).grow(1.0).min_w(0.0))
                .child_if(shell.phone, || icon("chevron", 12.0, Color::WHITE.with_alpha(0.4)));
            // the gap before storage
            if *cat == Category::Storage {
                item = item.margin(14.0, 0.0, 0.0, 0.0);
            }
            list = list.child(item);
        }
    }

    col()
        .w(width)
        .h_full()
        .no_shrink()
        .pad(pad.0, pad.1, pad.2, pad.3)
        .child(text("Settings", bold(34.0, TEXT).tracking(-0.03)).margin(0.0, 0.0, 16.0, 6.0))
        .child(search_el)
        .child(list)
}

fn build_right_pane<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool, reset_defaults: &mut bool, pad: (f32, f32, f32, f32), width: f32, head: Option<El<'a>>) -> El<'a> {
    let scroll_id = id_at("sp-pane", shell.settings_ui.category as usize);
    let body = match shell.settings_ui.category {
        Category::AudioLab => render_audio_lab(shell, ui, dirty),
        Category::Playback => render_playback(shell, ui, dirty),
        Category::NowPlaying => render_now_playing(shell, ui, dirty),
        Category::Behavior => render_behavior(shell, ui, dirty),
        Category::Appearance => render_appearance(shell, ui, dirty),
        Category::Storage => render_storage(shell, ui),
        Category::Devices => devices::render(shell, ui, dirty),
        Category::Integrations => settings_integrations::render(shell, ui, dirty),
        Category::Modules => super::settings_modules::render(shell, ui),
        Category::Profiles => super::profiles::settings_page(shell, ui),
        Category::Local => render_local(shell, ui, dirty),
        Category::Advanced => render_advanced(shell, ui, dirty, reset_defaults),
        Category::Experimental => render_experimental(shell, ui),
    };
    // while a phone is steered, these same settings win on it too, so a line up top says so
    let body = match shell.steering_remote_name().filter(|_| shell.steer.is_some()) {
        Some(phone) => col()
            .w_full()
            .child(text(crate::i18n::tr(format!("While you control {phone}, the settings you change here change there too.").into()), font(13.0, TEXT_SECONDARY).line_height(1.4)).margin(0.0, 0.0, 14.0, 6.0))
            .child(body),
        None => body,
    };
    let scroll_id = if shell.settings_ui.category == Category::Modules {
        shell.modules.theme_page.as_ref().map_or(scroll_id, |(module, page)| crate::ui::sub(id(module), id(page)))
    } else {
        scroll_id
    };
    let page = match shell.settings_ui.category {
        Category::AudioLab => shell.settings_ui.audio_lab_sub.map(id),
        Category::Integrations => shell.settings_ui.integrations.sub.map(id),
        Category::Devices => match &shell.settings_ui.devices.sub {
            devices::DevicesSub::Main => None,
            devices::DevicesSub::Add => Some(id("add")),
            devices::DevicesSub::Detail(device) => Some(id(device)),
        },
        _ => None,
    };
    let page = crate::ui::sub(scroll_id, page.unwrap_or(0));
    const ENTRY_DURATION: f32 = 0.150;
    if shell.settings_ui.visible_page != Some(page) {
        // A new selection takes over the moving pane at its current position.
        if shell.settings_ui.visible_page.is_none() || ui.time() - shell.settings_ui.page_selected_at >= ENTRY_DURATION {
            shell.settings_ui.page_entered_at = ui.time();
        }
        shell.settings_ui.page_selected_at = ui.time();
        shell.settings_ui.visible_page = Some(page);
    }
    let progress = ((ui.time() - shell.settings_ui.page_entered_at) / ENTRY_DURATION).clamp(0.0, 1.0);
    let offset = if animations_enabled(&shell.settings) && progress < 1.0 {
        ui.keep_moving();
        let remaining = 1.0 - progress;
        width * remaining.powi(2) * (1.4 - 2.4 * remaining)
    } else {
        0.0
    };
    col().clip().grow(1.0).min_w(0.0).h_full().child(
        col().scroll_y(scroll_id).w_full().h_full().offset(offset, 0.0)
            .pad(pad.0, pad.1, pad.2, pad.3).child_opt(head).child(body),
    )
}

// shared helpers for section titles, card groups and rows
pub(super) fn section_title<'a>(label: &'static str) -> El<'a> {
    text(label, bold(12.5, TEXT_SECONDARY).tracking(0.01)).margin(18.0, 0.0, 8.0, 8.0)
}

pub(super) fn page_title<'a>(label: &'static str) -> El<'a> {
    text(label, bold(26.0, TEXT).tracking(-0.025)).margin(0.0, 0.0, 14.0, 4.0)
}

pub(super) fn card_group<'a>() -> El<'a> {
    col().w_full().radius(26.0).bg(CARD_BG).pad(6.0, 6.0, 6.0, 6.0).gap(2.0)
}

pub(super) fn row_divider<'a>() -> El<'a> {
    div().w_full().h(1.0).px(16.0).child(div().w_full().h(1.0).bg(Color::WHITE.with_alpha(0.05)))
}

pub(super) fn light_badge<'a>(icon_name: &'static str) -> El<'a> {
    row()
        .size(34.0, 34.0)
        .radius(17.0)
        .center()
        .no_shrink()
        .bg(BADGE_BG)
        .child(icon(icon_name, 16.0, BADGE_INK))
}

pub(super) fn back_button<'a>(ui: &mut Ui, me: Id, label: &'static str) -> El<'a> {
    let h = hover(ui, me);
    row()
        .id(me)
        .self_start()
        .gap(6.0)
        .px(12.0)
        .py(7.0)
        .radius(999.0)
        .bg(Color::WHITE.with_alpha(0.07 + 0.08 * h))
        .margin(0.0, 0.0, 14.0, 0.0)
        .child(icon("arrowLeft", 14.0, TEXT))
        .child(text(label, bold(13.0, TEXT)))
}

pub(super) fn toggle_row<'a>(
    ui: &mut Ui,
    me: Id,
    icon_name: Option<&'static str>,
    title: impl Into<Cow<'static, str>>,
    on: bool,
) -> (El<'a>, bool) {
    toggle_row_inner(ui, me, icon_name, title, None, on)
}

pub(super) fn toggle_row_note<'a>(
    ui: &mut Ui,
    me: Id,
    icon_name: Option<&'static str>,
    title: &'static str,
    note: (&'static str, Color),
    on: bool,
) -> (El<'a>, bool) {
    toggle_row_inner(ui, me, icon_name, title, Some(note), on)
}

fn toggle_row_inner<'a>(
    ui: &mut Ui,
    me: Id,
    icon_name: Option<&'static str>,
    title: impl Into<Cow<'static, str>>,
    note: Option<(&'static str, Color)>,
    on: bool,
) -> (El<'a>, bool) {
    let flipped = ui.clicked(me);
    let h = hover(ui, me);
    let title_cow = tr(title.into());
    let copy = match note {
        Some((msg, color)) => col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(text(title_cow.clone(), bold(14.0, TEXT)))
            .child(text(msg, font(11.5, color).lines(2))),
        None => col().grow(1.0).min_w(0.0).child(text(title_cow, bold(14.0, TEXT))),
    };
    let mut r = row()
        .id(me)
        .w_full()
        .min_h(52.0)
        .px(14.0)
        .py(10.0)
        .gap(13.0)
        .radius(20.0)
        .bg(Color::WHITE.with_alpha(0.05 * h));
    if let Some(ic) = icon_name {
        r = r.child(light_badge(ic));
    }
    r = r.child(copy).child(toggle_switch(ui, me, on));
    (r, flipped)
}

pub(super) fn action_pill<'a>(ui: &mut Ui, me: Id, label: impl crate::ui::IntoText<'a>, danger: bool, solid: bool) -> El<'a> {
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.02, 0.96);
    let (bg, fg) = if solid {
        (Color::WHITE.with_alpha(0.92 + 0.08 * h), Color::BLACK)
    } else if danger {
        (Color::rgba(1.0, 0.35, 0.35, 0.14 + 0.08 * h), DANGER)
    } else {
        (Color::WHITE.with_alpha(0.09 + 0.08 * h), TEXT)
    };
    row()
        .id(me)
        .px(16.0)
        .py(10.0)
        .radius(14.0)
        .center()
        .bg(bg)
        .scale(s)
        .child(text(label, bold(13.0, fg)))
}

pub(super) fn slider_row<'a>(
    ui: &mut Ui,
    me: Id,
    title: impl crate::ui::IntoText<'a>,
    val_label: String,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
) -> (El<'a>, Option<f32>) {
    let (sl, changed) = slider(ui, me, value, min, max, step);
    let head = row()
        .w_full()
        .justify_between()
        .align_center()
        .child(text(title, bold(14.0, TEXT)))
        .child(
            row()
                .px(10.0)
                .py(3.0)
                .radius(999.0)
                .bg(Color::WHITE.with_alpha(0.09))
                .child(text(val_label, bold(12.0, TEXT))),
        );
    let block = col().w_full().px(14.0).py(10.0).gap(6.0).child(head).child(sl);
    (block, changed)
}

fn render_audio_lab<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    if ui.clicked(id("alab-back")) {
        shell.settings_ui.audio_lab_sub = None;
        shell.settings_ui.eq_preset_name.clear();
        ui.blur();
    }
    if ui.clicked(id("alab-open-eq")) {
        shell.settings_ui.audio_lab_sub = Some("eq");
    }
    if ui.clicked(id("alab-open-quality")) {
        shell.settings_ui.audio_lab_sub = Some("quality");
    }
    if ui.clicked(id("alab-open-transition")) {
        shell.settings_ui.audio_lab_sub = Some("transition");
    }
    if ui.clicked(id("alab-open-effects")) {
        shell.settings_ui.audio_lab_sub = Some("effects");
    }

    match shell.settings_ui.audio_lab_sub {
        Some("eq") => render_equalizer(shell, ui, dirty),
        Some("effects") => render_audio_effects(shell, ui, dirty),
        Some("quality") => render_audio_quality(shell, ui, dirty),
        Some("transition") => render_transition_page(shell, ui, dirty),
        _ => {
            let eq = build_eq_settings(&shell.settings);
            let eq_on = eq.enabled;
            let quality_label = match shell.settings.audio_quality.as_str() {
                "high" => "High",
                "low" => "Low",
                _ => crate::i18n::quality_auto(),
            };
            let t_mode = pref_str(&shell.settings, TRANSITION_MODE, "gapless");
            let t_secs = super::settings_prefs::crossfade_secs(&shell.settings);
            let t_cross = t_secs > 0.0;
            let t_label = match t_mode {
                "crossmix" => "CrossMix".to_string(),
                "autoCrossfade" => "Automatic crossfade".to_string(),
                "crossfade" => format!("Crossfade · {}s", t_secs.round() as i32),
                _ => "Gapless".to_string(),
            };
            let t_overlap = if t_cross { 0.18 + 0.62 * (t_secs - 1.0) / (MAX_CROSSFADE_SECS - 1.0) } else { 0.04 };

            let animate = animations_enabled(&shell.settings);
            let preview_id = id("alab-trans-pic");
            let trans_preview = if t_mode == "crossmix" {
                transition_picture::crossmix(ui, preview_id, 0.63, true, animate, shell.player.theme_audio()[0])
            } else {
                transition_picture::picture(ui, preview_id, t_overlap, t_cross && animate)
            }.w(78.0).h(34.0).no_shrink();
            let eq_card = lab_hub_card(ui, id("alab-open-eq"), "graphicEq", "Equalizer", if eq_on { "Active" } else { "Off" }, eq_on, Some(paint(move |p: &mut Painter<'_>, r: Rect| draw_eq_curve(p, r, &eq, false)).w(78.0).h(34.0).no_shrink()));
            let effects_on = shell.settings.normalize_volume
                || pref_bool(&shell.settings, FX_MONO, false)
                || pref_bool(&shell.settings, FX_REVERB, false)
                || pref_bool(&shell.settings, FX_8D, false);
            let effects_card = lab_hub_card(ui, id("alab-open-effects"), "sparkles", "Audio Effects",
                crate::i18n::effects_status(effects_on), effects_on, None);
            let q_card = lab_hub_card(ui, id("alab-open-quality"), "audioQuality", "Audio Quality", quality_label, false, None);
            let trans_card = lab_hub_card(ui, id("alab-open-transition"), "crossfade", "Transition", t_label, t_cross, Some(trans_preview));

            col().w_full().gap(12.0).child(page_title("Audio Lab"))
                .child(eq_card).child(effects_card).child(q_card).child(trans_card)
        }
    }
}

fn lab_hub_card<'a>(
    ui: &mut Ui,
    card_id: Id,
    badge_icon: &'static str,
    title: &'static str,
    subtitle: impl Into<std::borrow::Cow<'a, str>>,
    active_dot: bool,
    preview: Option<El<'a>>,
) -> El<'a> {
    let h = hover(ui, card_id);
    row()
        .id(card_id)
        .w_full()
        .pad(16.0, 18.0, 16.0, 18.0)
        .gap(14.0)
        .radius(26.0)
        .bg(Color::rgba(31.0 / 255.0 + 0.04 * h, 31.0 / 255.0 + 0.04 * h, 31.0 / 255.0 + 0.04 * h, 1.0))
        .child(light_badge(badge_icon))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    row()
                        .gap(7.0)
                        .align_center()
                        .child(text(title, bold(15.5, TEXT)))
                        .child_if(active_dot, || div().size(7.0, 7.0).radius(3.5).bg(GREEN)),
                )
                .child(text(tr(subtitle.into()), font(12.5, TEXT_SECONDARY))),
        )
        .child_opt(preview)
        .child(icon("chevron", 15.0, TEXT_SECONDARY))
}

fn render_transition_page<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let body = transition_section(shell, ui, dirty);
    col().w_full().child(back_button(ui, id("alab-back"), "Audio Lab")).child(page_title("Transition")).child(body)
}

pub(super) const FX_MONO: &[&str] = &["audioLab", "effects", "mono"];
pub(super) const FX_REVERB: &[&str] = &["audioLab", "effects", "reverb"];
pub(super) const FX_REVERB_MIX: &[&str] = &["audioLab", "effects", "reverbMix"];
pub(super) const DEFAULT_REVERB_MIX: f32 = 0.25;
pub(super) const FX_8D: &[&str] = &["audioLab", "effects", "eightD", "enabled"];
pub(super) const FX_8D_SPEED: &[&str] = &["audioLab", "effects", "eightD", "speedHz"];
pub(super) const FX_8D_DEPTH: &[&str] = &["audioLab", "effects", "eightD", "depth"];

fn render_audio_effects<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let normalization = normalization_row(&mut shell.settings, ui, "Audio normalization", dirty);
    let mono = pref_bool(&shell.settings, FX_MONO, false);
    let reverb = pref_bool(&shell.settings, FX_REVERB, false);
    let (mono_row, flip_mono) = toggle_row(ui, id("fx-mono"), Some("audioMono"), "Mono audio", mono);
    let (reverb_row, flip_reverb) = toggle_row(ui, id("fx-reverb"), Some("audioReverb"), "Reverb", reverb);
    if flip_mono {
        set_pref(&mut shell.settings, FX_MONO, json!(!mono));
        *dirty = true;
    }
    if flip_reverb {
        set_pref(&mut shell.settings, FX_REVERB, json!(!reverb));
        *dirty = true;
    }
    let mut reverb_card = card_group().child(reverb_row);
    if reverb {
        let percent = (pref_f32(&shell.settings, FX_REVERB_MIX, DEFAULT_REVERB_MIX) * 100.0).clamp(5.0, 60.0);
        let (mix_row, changed) = slider_row(ui, id("fx-reverb-mix"), "Reverb mix", format!("{percent:.0}%"), percent, 5.0, 60.0, 1.0);
        if let Some(percent) = changed {
            set_pref(&mut shell.settings, FX_REVERB_MIX, json!(percent / 100.0));
            *dirty = true;
        }
        reverb_card = reverb_card.child(row_divider()).child(mix_row);
    }
    col().w_full()
        .child(back_button(ui, id("alab-back"), "Audio Lab"))
        .child(page_title("Audio Effects"))
        .child(card_group().child(normalization).child(row_divider()).child(mono_row))
        .child(reverb_card.margin(10.0, 0.0, 0.0, 0.0))
        .child(eight_d_card(&mut shell.settings, ui, dirty, mono).margin(10.0, 0.0, 0.0, 0.0))
}

fn eight_d_card<'a>(settings: &mut AppSettings, ui: &mut Ui, dirty: &mut bool, mono: bool) -> El<'a> {
    let enabled = pref_bool(settings, FX_8D, false);
    let note = if mono {
        "8D is paused while mono audio is on."
    } else {
        "Requires stereo output."
    };
    let (toggle, flipped) = toggle_row_note(ui, id("fx-8d"), Some("audio8d"), "8D Audio", (note, TEXT_SECONDARY), enabled);
    if flipped {
        set_pref(settings, FX_8D, json!(!enabled));
        *dirty = true;
    }
    let mut card = card_group().child(toggle);
    if enabled {
        let speed = pref_f32(settings, FX_8D_SPEED, EIGHT_D_DEFAULT_SPEED).clamp(EIGHT_D_MIN_SPEED, EIGHT_D_MAX_SPEED);
        let depth = (100.0 * pref_f32(settings, FX_8D_DEPTH, EIGHT_D_DEFAULT_DEPTH)).clamp(0.0, 100.0);
        let (speed_row, new_speed) = slider_row(ui, id("fx-8d-speed"), "Rotation speed", format!("{speed:.2} Hz"),
            speed, EIGHT_D_MIN_SPEED, EIGHT_D_MAX_SPEED, 0.01);
        let (depth_row, new_depth) = slider_row(ui, id("fx-8d-depth"), "Spatial depth", format!("{depth:.0}%"),
            depth, 0.0, 100.0, 1.0);
        if let Some(speed) = new_speed {
            set_pref(settings, FX_8D_SPEED, json!(speed));
            *dirty = true;
        }
        if let Some(depth) = new_depth {
            set_pref(settings, FX_8D_DEPTH, json!(depth / 100.0));
            *dirty = true;
        }
        card = card.child(row_divider()).child(speed_row).child(row_divider()).child(depth_row);
    }
    card
}

fn normalization_row<'a>(settings: &mut AppSettings, ui: &mut Ui, title: &'static str, dirty: &mut bool) -> El<'a> {
    let (row, flipped) = toggle_row(ui, id("pb-norm"), Some("audioNormalize"), title, settings.normalize_volume);
    if flipped {
        settings.normalize_volume = !settings.normalize_volume;
        *dirty = true;
    }
    row
}

fn render_equalizer<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let enabled = pref_bool(&shell.settings, &["audioLab", "eq", "enabled"], false);
    let auto_preamp = pref_bool(&shell.settings, &["audioLab", "eq", "autoPreamp"], true);
    let preamp = pref_f32(&shell.settings, &["audioLab", "eq", "preamp"], 0.0);
    let preset_id = pref_str(&shell.settings, &["audioLab", "eq", "presetId"], "flat").to_string();
    let mut gains = eq_gains(&shell.settings);

    let (master_row, flip_master) = toggle_row(ui, id("eq-master"), Some("graphicEq"), "Enable equalizer (alpha)", enabled);
    if flip_master {
        set_pref(&mut shell.settings, &["audioLab", "eq", "enabled"], json!(!enabled));
        *dirty = true;
    }

    // preset chips
    let mut presets_row = row().w_full().wrap().gap(7.0).margin(10.0, 0.0, 12.0, 0.0);
    for (idx, preset) in EQ_PRESETS.iter().enumerate() {
        let me = id_at("eq-preset", idx);
        if ui.clicked(me) {
            gains = preset.gains;
            set_eq_gains(&mut shell.settings, gains, preset.id);
            set_pref(&mut shell.settings, &["audioLab", "eq", "enabled"], json!(true));
            *dirty = true;
        }
        presets_row = presets_row.child(eq_preset_chip(ui, me, preset.name, preset_id == preset.id));
    }

    let eq_preview = build_eq_settings(&shell.settings);
    let graph = div()
        .w_full()
        .h(132.0)
        .radius(22.0)
        .bg(Color::hex(0x111113))
        .stroke(1.0, Color::WHITE.with_alpha(0.06))
        .p(12.0)
        .child(paint(move |p: &mut Painter<'_>, r: Rect| draw_eq_curve(p, r, &eq_preview, true)).w_full().h_full());

    // 6 band sliders
    let mut bands_card = card_group();
    for i in 0..6 {
        let me = id_at("eq-band", i);
        let (sl, changed) = slider(ui, me, gains[i], -12.0, 12.0, 0.5);
        if let Some(v) = changed {
            gains[i] = v;
            set_eq_gains(&mut shell.settings, gains, "custom");
            *dirty = true;
        }
        let db_str = format!("{:+.1} dB", gains[i]);
        bands_card = bands_card.child(
            row()
                .w_full()
                .px(14.0)
                .py(5.0)
                .gap(12.0)
                .align_center()
                .child(text(format!("{} Hz", EQ_LABELS[i]), bold(12.5, TEXT_SECONDARY)).w(54.0).no_shrink())
                .child(div().grow(1.0).min_w(0.0).child(sl))
                .child(text(db_str, bold(12.0, TEXT)).w(56.0).no_shrink()),
        );
    }

    let (auto_row, flip_auto) = toggle_row(ui, id("eq-auto-pre"), None, "Auto-preamp", auto_preamp);
    if flip_auto {
        set_pref(&mut shell.settings, &["audioLab", "eq", "autoPreamp"], json!(!auto_preamp));
        clear_saved_eq_selection(&mut shell.settings);
        *dirty = true;
    }
    let (pre_row, pre_changed) = slider_row(
        ui,
        id("eq-preamp"),
        "Preamp",
        format!("{:+.1} dB", preamp),
        preamp,
        -12.0,
        12.0,
        0.5,
    );
    if let Some(v) = pre_changed {
        set_pref(&mut shell.settings, &["audioLab", "eq", "preamp"], json!(v));
        clear_saved_eq_selection(&mut shell.settings);
        *dirty = true;
    }
    if ui.clicked(id("eq-reset")) {
        set_eq_gains(&mut shell.settings, [0.0; 6], "flat");
        set_pref(&mut shell.settings, &["audioLab", "eq", "preamp"], json!(0.0));
        *dirty = true;
    }

    col()
        .w_full()
        .child(back_button(ui, id("alab-back"), "Audio Lab"))
        .child(page_title("Equalizer"))
        .child(card_group().child(master_row))
        .child(presets_row)
        .child(render_saved_eq_presets(shell, ui, dirty))
        .child(graph.margin(0.0, 0.0, 12.0, 0.0))
        .child(bands_card)
        .child(section_title("Headroom"))
        .child(card_group().child(auto_row).child(row_divider()).child(pre_row))
        .child(row().margin(12.0, 0.0, 0.0, 0.0).child(action_pill(ui, id("eq-reset"), "Reset to Flat", false, false)))
}

fn eq_preset_chip<'a>(ui: &mut Ui, me: Id, label: impl crate::ui::IntoText<'a>, active: bool) -> El<'a> {
    let h = hover(ui, me);
    row().id(me).px(13.0).py(7.0).radius(999.0)
        .bg(if active { Color::WHITE } else { Color::WHITE.with_alpha(0.09 + 0.07 * h) })
        .child(text(label, bold(12.5, if active { Color::BLACK } else { TEXT }).lines(1)))
}

fn render_saved_eq_presets<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let selected = pref_str(&shell.settings, &["audioLab", "eq", "presetId"], "")
        .strip_prefix(EQ_USER_PRESET_PREFIX).map(str::to_owned);
    let names: Vec<String> = saved_eq_presets(&shell.settings).map(str::to_owned).collect();
    let mut chips = row().w_full().wrap().gap(7.0);
    for (index, name) in names.iter().enumerate() {
        let chip = id_at("eq-saved-preset", index);
        if ui.clicked(chip) {
            apply_eq_preset(&mut shell.settings, name);
            shell.settings_ui.eq_preset_name.clone_from(name);
            *dirty = true;
        }
        chips = chips.child(eq_preset_chip(ui, chip, name.clone(), selected.as_ref() == Some(name)));
    }
    let (name_field, _, submitted) = text_field(ui, id("eq-preset-name"), &mut shell.settings_ui.eq_preset_name,
        TextFieldOpts { placeholder: "Preset name", max_len: 40, ..TextFieldOpts::default() });
    let name = shell.settings_ui.eq_preset_name.trim();
    let exists = names.iter().any(|saved| saved == name);
    let save = id("eq-preset-save");
    let remove = id("eq-preset-delete");
    let save_button = action_pill(ui, save, if exists { "Update preset" } else { "Save preset" }, false, true)
        .opacity(if name.is_empty() { 0.45 } else { 1.0 });
    if !name.is_empty() {
        if exists && ui.clicked(remove) {
            delete_eq_preset(&mut shell.settings, name);
            shell.settings_ui.eq_preset_name.clear();
            *dirty = true;
        } else if submitted || ui.clicked(save) {
            save_eq_preset(&mut shell.settings, name);
            *dirty = true;
        }
    }
    let actions = row().w_full().wrap().gap(7.0).child(save_button)
        .child_if(exists, || action_pill(ui, remove, "Delete preset", true, false));
    col().w_full().gap(8.0).margin(0.0, 0.0, 12.0, 0.0)
        .child(section_title("Saved EQ presets"))
        .child_if(!names.is_empty(), || chips)
        .child(name_field)
        .child(actions)
}

fn eq_freq_u(freq: f32) -> f32 {
    ((freq / 20.0).ln() / (1000.0f32).ln()).clamp(0.0, 1.0)
}

fn draw_eq_curve(p: &mut Painter<'_>, r: Rect, eq: &crate::audio::eq::EqSettings, detailed: bool) {
    let mid_y = r.y + r.h * 0.5;
    if detailed {
        for frac in [0.25, 0.75] {
            p.scene.fill(Rect::new(r.x, r.y + r.h * frac, r.w, 1.0), 0.0, Color::WHITE.with_alpha(0.045));
        }
        // log-spaced vertical gridlines aligning near the 6 EQ center frequencies
        for freq in EQ_FREQS {
            let gx = r.x + eq_freq_u(freq) * r.w;
            p.scene.fill(Rect::new(gx, r.y, 1.0, r.h), 0.0, Color::WHITE.with_alpha(0.045));
        }
    }
    p.scene.fill(Rect::new(r.x, mid_y, r.w, 1.0), 0.0, Color::WHITE.with_alpha(if detailed { 0.14 } else { 0.11 }));

    let samples = if detailed { 220 } else { 64 };
    let color = if eq.enabled { Color::WHITE } else { Color::WHITE.with_alpha(0.38) };
    let flat_eq = crate::audio::eq::EqSettings { preamp_db: 0.0, ..eq.clone() };
    let y_at_u = |u: f32| -> (f32, f32) {
        let freq = 20.0 * (1000.0f32).powf(u);
        let db = if eq.enabled { curve_db(&flat_eq, freq, 48_000.0).clamp(-13.0, 13.0) } else { 0.0 };
        let x = r.x + u * r.w;
        let y = mid_y - (db / 14.0) * (r.h * 0.44);
        (x, y)
    };

    let pts: Vec<(f32, f32)> = (0..samples).map(|i| y_at_u(i as f32 / (samples - 1) as f32)).collect();

    // soft layered fill under boosted/cut curve regions
    if detailed {
        let col_w = (r.w / (samples - 1) as f32) + 0.6;
        for &(x, y) in &pts {
            let dist = (y - mid_y).abs();
            if dist > 0.6 {
                p.scene.fill(Rect::new(x - col_w * 0.5, y.min(mid_y), col_w, dist), 0.0, color.with_alpha(0.08));
            }
        }
    }

    // continuous anti-aliased curve pass using feathered overlapping discs interpolated along steep slopes
    let stroke_r = if detailed { 1.45 } else { 1.05 };
    let feather = if detailed { 0.55 } else { 0.45 };
    let draw_ribbon = |scene: &mut crate::gfx::Scene, radius: f32, blur: f32, col: Color| {
        for pair in pts.windows(2) {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            let dist = ((x1 - x0).hypot(y1 - y0)).max(0.01);
            let sub_steps = ((dist / 1.1).ceil() as usize).clamp(1, 8);
            for s in 0..sub_steps {
                let t = s as f32 / sub_steps as f32;
                let cx = x0 + (x1 - x0) * t;
                let cy = y0 + (y1 - y0) * t;
                scene.soft(Rect::new(cx - radius, cy - radius, radius * 2.0, radius * 2.0), radius, blur, col);
            }
        }
        if let Some(&(lx, ly)) = pts.last() {
            scene.soft(Rect::new(lx - radius, ly - radius, radius * 2.0, radius * 2.0), radius, blur, col);
        }
    };

    if detailed && eq.enabled {
        draw_ribbon(p.scene, stroke_r * 2.4, 3.2, Color::WHITE.with_alpha(0.11));
    }
    draw_ribbon(p.scene, stroke_r, feather, color);

    // crisp frequency band handle dots along the curve in the editor view
    if detailed {
        for freq in EQ_FREQS {
            let (nx, ny) = y_at_u(eq_freq_u(freq));
            if eq.enabled {
                p.scene.fill(Rect::new(nx - 5.5, ny - 5.5, 11.0, 11.0), 5.5, Color::WHITE.with_alpha(0.16));
                p.scene.fill(Rect::new(nx - 3.2, ny - 3.2, 6.4, 6.4), 3.2, Color::WHITE);
            } else {
                p.scene.fill(Rect::new(nx - 2.4, ny - 2.4, 4.8, 4.8), 2.4, Color::WHITE.with_alpha(0.32));
            }
        }
    }
}

fn render_audio_quality<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let opts = [("auto", crate::i18n::quality_auto()), ("high", "High"), ("low", "Low")];
    let mut group = card_group();
    for (idx, (val, title)) in opts.iter().enumerate() {
        let me = id_at("aq-opt", idx);
        if ui.clicked(me) {
            shell.settings.audio_quality = (*val).to_string();
            shell.settings.high_quality_audio = *val != "low";
            *dirty = true;
        }
        let active = shell.settings.audio_quality == *val;
        let h = hover(ui, me);
        if idx > 0 {
            group = group.child(row_divider());
        }
        group = group.child(
            row()
                .id(me)
                .w_full()
                .min_h(52.0)
                .px(16.0)
                .py(12.0)
                .gap(12.0)
                .radius(20.0)
                .bg(Color::WHITE.with_alpha(if active { 0.08 } else { 0.04 * h }))
                .child(text(*title, bold(14.0, TEXT)).grow(1.0).min_w(0.0))
                .child(
                    div()
                        .size(18.0, 18.0)
                        .radius(9.0)
                        .stroke(2.0, if active { Color::WHITE } else { Color::WHITE.with_alpha(0.3) })
                        .center()
                        .child_if(active, || div().size(8.0, 8.0).radius(4.0).bg(Color::WHITE)),
                ),
        );
    }
    col().w_full().child(back_button(ui, id("alab-back"), "Audio Lab")).child(page_title("Audio Quality")).child(group)
}

// playback

fn render_playback<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let pause_mute = pref_bool(&shell.settings, &["playback", "pauseOnMute"], false);
    let remember = pref_bool(&shell.settings, &["playback", "rememberState"], true);
    let keep_shuffle = pref_bool(&shell.settings, &["playback", "persistentShuffle"], false);
    let skip_silence = pref_bool(&shell.settings, &["playback", "skipSilence"], false);
    let no_auto_skip = pref_bool(&shell.settings, &["playback", "disableAutoSkip"], false);
    let timeout = pref_f32(&shell.settings, &["playback", "skipTimeoutSecs"], 12.0);

    let r_norm = normalization_row(&mut shell.settings, ui, "Even out songs", dirty);
    let (r_mute, f_mute) = toggle_row(ui, id("pb-mute"), Some("mute"), "Pause when muted", pause_mute);
    let (r_rem, f_rem) = toggle_row(ui, id("pb-rem"), Some("clock"), "Save last state", remember);
    let (r_shuf, f_shuf) = toggle_row(ui, id("pb-shuf"), Some("shuffle"), "Keep shuffle on", keep_shuffle);
    let (r_sil, f_sil) = toggle_row(ui, id("pb-sil"), Some("next"), "Skip silence", skip_silence);
    let (r_fail, f_fail) = toggle_row(ui, id("pb-fail"), Some("pause"), "Don't skip on failure", no_auto_skip);
    let (r_to, to_changed) = slider_row(ui, id("pb-timeout"), "Skip timeout", format!("{}s", timeout as i32), timeout, 5.0, 30.0, 1.0);
    let autoplay = autoplay_enabled(&shell.settings);
    let (r_auto, f_auto) = toggle_row(ui, id("pb-autoplay"), Some("radio"), "Autoplay", autoplay);
    if f_auto {
        set_pref(&mut shell.settings, &["playback", "autoplay"], json!(!autoplay));
        *dirty = true;
    }

    if f_mute {
        set_pref(&mut shell.settings, &["playback", "pauseOnMute"], json!(!pause_mute));
        *dirty = true;
    }
    if f_rem {
        set_pref(&mut shell.settings, &["playback", "rememberState"], json!(!remember));
        *dirty = true;
    }
    if f_shuf {
        set_pref(&mut shell.settings, &["playback", "persistentShuffle"], json!(!keep_shuffle));
        *dirty = true;
    }
    if f_sil {
        set_pref(&mut shell.settings, &["playback", "skipSilence"], json!(!skip_silence));
        *dirty = true;
    }
    if f_fail {
        set_pref(&mut shell.settings, &["playback", "disableAutoSkip"], json!(!no_auto_skip));
        *dirty = true;
    }
    if let Some(v) = to_changed {
        set_pref(&mut shell.settings, &["playback", "skipTimeoutSecs"], json!(v));
        *dirty = true;
    }

    col()
        .w_full()
        .child(page_title("Playback"))
        .child(card_group().child(r_auto).child(row_divider()).child(r_norm).child(row_divider()).child(r_mute).child(row_divider()).child(r_rem).child(row_divider()).child(r_shuf))
        .child(section_title("Skipping & Recovery"))
        .child(card_group().child(r_sil).child(row_divider()).child(r_fail).child(row_divider()).child(r_to))
}

const LAST_MIX_MODE: &[&str] = &["playback", "lastMixTransition"];
const QUICK_CROSSMIX_STYLES: [crate::audio::CrossmixStyle; 5] = [
    crate::audio::CrossmixStyle::SilkBlend,
    crate::audio::CrossmixStyle::BassSwap,
    crate::audio::CrossmixStyle::FilterSweep,
    crate::audio::CrossmixStyle::EchoOut,
    crate::audio::CrossmixStyle::ReverbWash,
];

fn transition_section<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let mut mode = pref_str(&shell.settings, TRANSITION_MODE, "gapless").to_string();
    let manual = pref_f32(&shell.settings, CROSSFADE_SECS, 6.0).clamp(1.0, MAX_CROSSFADE_SECS);
    let secs = super::settings_prefs::crossfade_secs(&shell.settings);
    let modes = [
        ("crossmix", "CrossMix", 0.63),
        ("autoCrossfade", "Automatic crossfade", 0.30),
        ("crossfade", "Manual crossfade", 0.08 + 0.42 * (manual - 1.0) / (MAX_CROSSFADE_SECS - 1.0)),
    ];
    for (i, &(key, _, _)) in modes.iter().enumerate() {
        if ui.clicked(id_at("pb-transition", i)) && mode != key {
            mode = key.to_owned();
            set_pref(&mut shell.settings, TRANSITION_MODE, json!(key));
            shell.settings_ui.crossmix_styles_open = false;
            *dirty = true;
        }
    }
    let saved = pref_str(&shell.settings, LAST_MIX_MODE, "crossmix");
    let last_mix = modes.iter().find(|(key, _, _)| *key == saved).map_or("crossmix", |option| option.0);
    let gapless = !modes.iter().any(|(key, _, _)| *key == mode);
    let switch_id = if gapless { id("pb-resume-mix") } else { id("pb-gapless") };
    let (switch, flipped) = toggle_row(ui, switch_id, None, "Gapless playback", gapless);
    if flipped {
        if !gapless {
            set_pref(&mut shell.settings, LAST_MIX_MODE, json!(mode));
        }
        mode = if gapless { last_mix } else { "gapless" }.to_owned();
        set_pref(&mut shell.settings, TRANSITION_MODE, json!(mode));
        shell.settings_ui.crossmix_styles_open = false;
        *dirty = true;
    }
    let mut block = col().w_full().gap(10.0).child(card_group().child(switch));
    let mut alternatives = row().w_full().gap(10.0);
    let mut active_card = None;
    for (i, &(key, label, overlap)) in modes.iter().enumerate() {
        let me = id_at("pb-transition", i);
        let picked = mode == key;
        let h = hover(ui, me);

        let anim = animations_enabled(&shell.settings);
        let lit = ui.flag(crate::ui::sub(me, 3), picked, if anim { 0.150 } else { 0.0 });
        let picture = if key == "crossmix" {
            transition_picture::crossmix(ui, me, overlap, picked, anim, shell.player.theme_audio()[0])
        } else {
            transition_picture::picture(ui, me, overlap, picked && anim)
        }.w_full()
            .h(34.0 + 52.0 * lit);
        let card =
            col()
                .id(me)
                .min_w(0.0)
                .p(12.0 + 3.0 * lit)
                .gap(6.0)
                .radius(20.0)
                .bg(CARD_BG.lerp(Color::hex(0x2a2a2a), h.max(lit * 0.6)))
                .stroke(1.5, Color::WHITE.with_alpha(0.5 * lit))
                .child(row().justify_between().align_center()
                    .child(text(label, bold(13.0 + 2.0 * lit, TEXT)).wrap())
                    .child_if(picked, || icon("check", 15.0, TEXT)))
                .child(picture);
        if picked || (!modes.iter().any(|(mode_key, _, _)| *mode_key == mode) && key == last_mix) {
            active_card = Some(card.w_full().no_shrink());
        } else {
            alternatives = alternatives.child(card.grow(1.0));
        }
    }
    block = block.child_opt(active_card).child(alternatives);
    if mode == "autoCrossfade" {
        block = block.child(text("Five-second crossfade.", font(12.5, TEXT_SECONDARY)).margin(2.0, 12.0, 2.0, 12.0));
    }
    if mode == "crossfade" {
        let (r_len, changed) = slider_row(ui, id("pb-xfade"), "Length", format!("{}s", secs.round() as i32),
            secs, 1.0, MAX_CROSSFADE_SECS, 1.0);
        if let Some(value) = changed {
            set_pref(&mut shell.settings, CROSSFADE_SECS, json!(value));
            *dirty = true;
        }
        block = block.child(card_group().child(r_len));
    }
    if mode == "crossmix" {
        let selected = pref_str(&shell.settings, CROSSMIX_STYLE, "").to_string();
        let options = super::settings_prefs::crossmix_options(&shell.settings);
        let styles = crossmix_style_choices(shell, ui, dirty, &selected);
        let (length, length_change) = crossmix_segments(ui, "pb-crossmix-length", "Length", ["Short", "Medium", "Long"], options.length);
        let (tempo, tempo_change) = crossmix_segments(ui, "pb-crossmix-tempo", "Tempo matching", ["Off", "Gentle", "Full"], options.tempo);
        let (always, change_always) = toggle_row_note(ui, id_at("pb-crossmix-always", options.always_mix as usize),
            None, "Always mix", ("Blend the songs even when their beats cannot be matched.", TEXT_SECONDARY), options.always_mix);
        let (stunts, change_stunts) = toggle_row_note(ui, id_at("pb-crossmix-stunts", options.stunts as usize),
            None, "Stunts", ("Allow stronger effects when the energy changes sharply.", TEXT_SECONDARY), options.stunts);
        if let Some(index) = length_change {
            set_pref(&mut shell.settings, CROSSMIX_LENGTH, json!(["SHORT", "MEDIUM", "LONG"][index]));
            *dirty = true;
        }
        if let Some(index) = tempo_change {
            set_pref(&mut shell.settings, CROSSMIX_TEMPO, json!(["OFF", "GENTLE", "FULL"][index]));
            *dirty = true;
        }
        if change_always {
            set_pref(&mut shell.settings, CROSSMIX_ALWAYS, json!(!options.always_mix));
            *dirty = true;
        }
        if change_stunts {
            set_pref(&mut shell.settings, CROSSMIX_STUNTS, json!(!options.stunts));
            *dirty = true;
        }
        block = block.child(card_group().child(styles).child(row_divider())
            .child(length).child(tempo).child(row_divider()).child(always).child(stunts));
    }
    let keep_gapless = pref_bool(&shell.settings, KEEP_GAPLESS_ALBUMS, false);
    let (gapless_row, flipped) = toggle_row_note(ui, id("pb-gapless-albums"), Some("gaplessAlbum"),
        "Keep gapless albums", ("Skip crossfade between tracks from the same album.", TEXT_SECONDARY), keep_gapless);
    if flipped {
        set_pref(&mut shell.settings, KEEP_GAPLESS_ALBUMS, json!(!keep_gapless));
        *dirty = true;
    }
    block.child(card_group().child(gapless_row))
}

fn crossmix_segments<'a>(ui: &mut Ui, key: &'static str, title: &'static str,
    labels: [&'static str; 3], current: u32) -> (El<'a>, Option<usize>) {
    let mut change = None;
    let mut options = row().w_full().gap(4.0).p(3.0).radius(18.0)
        .stroke(1.0, Color::WHITE.with_alpha(0.12));
    for (index, label) in labels.into_iter().enumerate() {
        let choice = id_at(key, index);
        let active = index == current as usize;
        if ui.clicked(choice) && !active {
            change = Some(index);
        }
        options = options.child(action_pill(ui, choice, label, false, active).grow(1.0).min_w(0.0));
    }
    (col().w_full().px(14.0).py(8.0).gap(6.0)
        .child(text(title, bold(14.0, TEXT))).child(options), change)
}

fn crossmix_style_choices<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool, selected: &str) -> El<'a> {
    use crate::audio::CrossmixStyle;
    let control = id("pb-crossmix-styles");
    if ui.clicked(control) {
        shell.settings_ui.crossmix_styles_open = !shell.settings_ui.crossmix_styles_open;
    }
    let expanded = shell.settings_ui.crossmix_styles_open;
    let auto = id("pb-crossmix-auto");
    if ui.clicked(auto) && !selected.is_empty() {
        set_pref(&mut shell.settings, CROSSMIX_STYLE, json!(""));
        *dirty = true;
    }
    let mut quick = row().w_full().wrap().gap(7.0)
        .child(action_pill(ui, auto, "Let Mochy choose", false, selected.is_empty()));
    let mut extra = row().w_full().wrap().gap(7.0);
    for (index, style) in CrossmixStyle::ALL.into_iter().enumerate() {
        let name = style.name();
        let is_quick = QUICK_CROSSMIX_STYLES.contains(&style);
        let picked = name == selected;
        if !is_quick && !picked && !expanded {
            continue;
        }
        let choice = id_at("pb-crossmix-style", index);
        if ui.clicked(choice) && !picked {
            set_pref(&mut shell.settings, CROSSMIX_STYLE, json!(name));
            *dirty = true;
        }
        let chip = action_pill(ui, choice, name, false, picked);
        if is_quick || picked {
            quick = quick.child(chip);
        } else {
            extra = extra.child(chip);
        }
    }
    col().w_full().px(14.0).py(12.0).gap(8.0)
        .child(text("Transition style", bold(14.0, TEXT)))
        .child(quick.child(action_pill(ui, control, if expanded { "Fewer styles" } else { "More styles" }, false, false)))
        .child_if(expanded, || extra)
}

// now playing

fn render_now_playing<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let size = (shell.settings.lyrics_size as f32).clamp(0.8, 1.35);
    let high_bloom = high_bloom_enabled(&shell.settings);
    let romanize = romanize_enabled(&shell.settings);
    // the switch shows what was picked, and data saver can still keep covers still without flipping it
    let anim_covers = pref_bool(&shell.settings, &["nowPlaying", "animatedCovers"], true);

    let (r_size, size_changed) = slider_row(
        ui,
        id("np-ly-size"),
        "Lyrics text size",
        format!("{}%", (size * 100.0).round() as i32),
        size,
        0.8,
        1.35,
        0.05,
    );
    let offset_s = (shell.settings.lyrics_offset_ms as f32 / 1000.0).clamp(-5.0, 5.0);
    let offset_label = if shell.settings.lyrics_offset_ms == 0 {
        "0.00s".to_string()
    } else {
        format!("{:+.2}s", offset_s)
    };
    let (r_offset, offset_changed) = slider_row(ui, id("np-ly-offset"), "Lyrics timing offset", offset_label, offset_s, -5.0, 5.0, 0.05);
    let (r_rom, f_rom) = toggle_row(ui, id("np-ly-rom"), Some("lyrics"), "Romanise lyrics", romanize);
    let hangul = super::settings_prefs::hangul_readings(&shell.settings);
    let (r_hangul, f_hangul) = toggle_row(ui, id("np-ly-hangul"), Some("lyrics"), "Readings in Hangul (Japanese, Chinese)", hangul);
    let (r_blur, f_blur) = toggle_row(ui, id("np-ly-blur"), Some("expand"), "Distance blur", shell.settings.lyrics_blur);
    let (r_bloom, f_bloom) = toggle_row(ui, id("np-ly-bloom"), Some("sparkles"), "High quality bloom", high_bloom);
    let (r_cov, f_cov) = toggle_row(ui, id("np-anim-cov"), Some("album"), "Apple Music animated covers", anim_covers);
    let hq_cov = pref_bool(&shell.settings, &["nowPlaying", "canvasBestQuality"], true);
    let (r_hq, f_hq) = toggle_row(ui, id("np-anim-hq"), Some("expand"), "High quality animated covers", hq_cov);
    let yt_vid = pref_bool(&shell.settings, &["nowPlaying", "ytVideoBackground"], false);
    let (r_yt, f_yt) = toggle_row(ui, id("np-yt-vid"), Some("play"), "YouTube video background", yt_vid);
    let canvas_bg = canvas_background_enabled(&shell.settings);
    let (r_cbg, f_cbg) = toggle_row(ui, id("np-canvas-bg"), Some("sparkles"), "Show it behind the player too", canvas_bg);
    let style = player_style_section(shell, ui, dirty);
    if f_cbg {
        set_pref(&mut shell.settings, &["nowPlaying", "canvasBackground"], json!(!canvas_bg));
        *dirty = true;
    }
    if let Some(v) = size_changed {
        shell.settings.lyrics_size = v as f64;
        *dirty = true;
    }
    if let Some(v) = offset_changed {
        shell.settings.lyrics_offset_ms = (v * 1000.0).round() as i32;
        *dirty = true;
    }
    if f_rom {
        set_pref(&mut shell.settings, &["nowPlaying", "romanizeLyrics"], json!(!romanize));
        *dirty = true;
    }
    // the readings are worked out as lyrics load, so the song playing now loads its lyrics again to show the change at once
    if f_hangul {
        set_pref(&mut shell.settings, &["nowPlaying", "hangulReadings"], json!(!hangul));
        super::romanize::HANGUL.store(!hangul, std::sync::atomic::Ordering::Relaxed);
        if let (Some(song), super::LyricsState::Found(_)) = (shell.current.clone(), &shell.lyrics) {
            let pick = shell.lyrics_source.map_or(crate::backend::LyricsPick::Usual, crate::backend::LyricsPick::Provider);
            shell.backend.lyrics(song, pick);
        }
        *dirty = true;
    }
    if f_blur {
        shell.settings.lyrics_blur = !shell.settings.lyrics_blur;
        *dirty = true;
    }
    if f_bloom {
        set_pref(&mut shell.settings, &["nowPlaying", "lyricsHighBloom"], json!(!high_bloom));
        shell.settings.lyrics_glow = !high_bloom;
        *dirty = true;
    }
    if f_cov {
        set_pref(&mut shell.settings, &["nowPlaying", "animatedCovers"], json!(!anim_covers));
        *dirty = true;
    }
    if f_hq {
        set_pref(&mut shell.settings, &["nowPlaying", "canvasBestQuality"], json!(!hq_cov));
        *dirty = true;
    }
    if f_yt {
        set_pref(&mut shell.settings, &["nowPlaying", "ytVideoBackground"], json!(!yt_vid));
        *dirty = true;
    }
    if (f_cov || f_hq) && animated_covers_enabled(&shell.settings) {
        let hq = canvas_high_quality(&shell.settings);
        if let Some(song) = shell.current.clone() {
            shell.backend.canvas(song, hq);
        }
        if let Some((aid, url)) = shell.artist.as_ref().and_then(|a| Some((a.id.clone(), a.video()?.to_string()))) {
            shell.backend.artist_clip(&aid, &url, hq);
        }
        if let Some(page) = shell.route.as_ref() {
            if let Some(Ok(col_data)) = &page.loaded {
                let key = format!("{:?}", page.opened.id);
                let is_album = matches!(page.opened.id, crate::backend::CollectionId::Album(_));
                shell.backend.collection_canvas(key, col_data.title.clone(), col_data.subtitle.clone(), is_album, col_data.songs.first().cloned(), hq);
            }
        }
    }
    if (f_yt || f_hq) && yt_video_enabled(&shell.settings) {
        if let Some(song) = shell.current.clone() {
            shell.backend.video_stream(song, canvas_high_quality(&shell.settings));
        }
    }

    col()
        .w_full()
        .child(page_title("Now playing"))
        .child(section_title("Player style"))
        .child(style)
        .child(section_title("Lyrics"))
        .child(
            card_group()
                .child(r_size)
                .child(row_divider())
                .child(r_offset)
                .child(row_divider())
                .child(r_rom)
                .child_if(romanize, || row_divider())
                .child_if(romanize, || r_hangul)
                .child(row_divider())
                .child(r_blur)
                .child(row_divider())
                .child(r_bloom),
        )
        .child(section_title("Artwork"))
        .child(
            card_group()
                .child(r_cov)
                .child_if(anim_covers, row_divider)
                .child_if(anim_covers, || r_hq)
                .child(row_divider())
                .child(r_yt)
                .child_if(anim_covers || yt_vid, row_divider)
                .child_if(anim_covers || yt_vid, || r_cbg),
        )
}

// edge to edge or square, each card a tiny full player drawn with the playing song's cover
fn player_style_section<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let square = square_player(&shell.settings);
    let url = shell.current.as_ref().map(|s| s.thumbnail.clone()).unwrap_or_default();
    let cover = shell.images.get(&shell.backend, &url, 96.0, 96.0, 2.0);
    let styles = [("edge", "Edge to edge", false), ("square", "Square", true)];
    let mut cards = row().w_full().gap(10.0);
    for (i, (key, label, is_square)) in styles.into_iter().enumerate() {
        let me = id_at("np-style", i);
        if ui.clicked(me) && square != is_square {
            set_pref(&mut shell.settings, &["nowPlaying", "playerStyle"], json!(key));
            *dirty = true;
        }
        let picked = square == is_square;
        let lit = ui.flag(crate::ui::sub(me, 3), picked, 0.3);
        let h = hover(ui, me);

        let picture = paint(move |p: &mut Painter<'_>, r: Rect| style_picture(p, r, is_square, cover)).w_full().h(84.0);
        cards = cards.child(
            col()
                .id(me)
                .grow(1.0)
                .min_w(0.0)
                .p(14.0)
                .gap(10.0)
                .radius(24.0)
                .bg(CARD_BG.lerp(Color::hex(0x2a2a2a), h.max(lit * 0.6)))
                .stroke(1.5, Color::WHITE.with_alpha(0.5 * lit))
                .child(picture)
                .child(row().justify_between().align_center().child(text(label, bold(14.0, TEXT))).child_if(picked, || icon("check", 15.0, TEXT))),
        );
    }
    cards
}

// the cover on the left either filling its half and fading into the wash or as a small rounded square, and lyric lines on the right
fn style_picture(p: &mut Painter<'_>, r: Rect, square: bool, cover: Option<ImageId>) {
    let wash = Color::hex(0x161616);
    let empty = Color::hex(0x3a3a3a);
    p.scene.fill(r, 12.0, wash);
    let half = r.w * 0.5;
    if square {
        let side = (half * 0.6).min(r.h * 0.6);
        let card = Rect::new(r.x + (half - side) * 0.5, r.y + (r.h - side) * 0.5 - 6.0, side, side);
        match cover {
            Some(c) => p.scene.image(c, card, 4.0, 1.0),
            None => p.scene.fill(card, 4.0, empty),
        }
        p.scene.fill(Rect::new(card.x, card.bottom() + 6.0, side, 2.0), 1.0, Color::WHITE.with_alpha(0.35));
        p.scene.fill(Rect::new(card.x + side * 0.2, card.bottom() + 11.0, side * 0.6, 3.0), 1.5, Color::WHITE.with_alpha(0.6));
    } else {
        let left = Rect::new(r.x, r.y, half, r.h);
        // the middle of the square cover, cropped to the half it fills
        let a = left.w / left.h.max(1.0);
        let uv = if a >= 1.0 { [0.0, 0.5 - 0.5 / a, 1.0, 0.5 + 0.5 / a] } else { [0.5 - 0.5 * a, 0.0, 0.5 + 0.5 * a, 1.0] };
        match cover {
            Some(c) => p.scene.image_uv(c, left, uv, 12.0, 1.0),
            None => p.scene.fill(left, 12.0, empty),
        }
        let from = left.x + half * 0.5;
        p.scene.fill(Rect::new(from, r.y, left.right() - from + 1.0, r.h), 0.0, Fill::Linear { from: (from, 0.0), to: (left.right(), 0.0), start: Color::TRANSPARENT, end: wash });
        p.scene.fill(Rect::new(left.x + 10.0, r.bottom() - 14.0, half * 0.4, 3.0), 1.5, Color::WHITE.with_alpha(0.6));
    }
    // the square look's lyrics fade away down the side, the edge to edge ones rest at one strength
    let alphas = if square { [0.95, 0.45, 0.24, 0.1] } else { [0.95, 0.5, 0.36, 0.36] };
    let widths = [0.8, 0.95, 0.7, 0.85];
    let x = r.x + half + 12.0;
    for (k, alpha) in alphas.into_iter().enumerate() {
        let w = (r.right() - x - 12.0).max(0.0) * widths[k];
        p.scene.fill(Rect::new(x, r.y + r.h * 0.24 + k as f32 * 13.0, w, 5.0), 2.5, Color::WHITE.with_alpha(alpha));
    }
}

// app behaviour

fn render_behavior<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let data_saver = pref_bool(&shell.settings, &["behavior", "dataSaver"], false);
    let bg_restrict = background_restriction_enabled(&shell.settings);

    let (r_data, f_data) = toggle_row(ui, id("bh-saver"), Some("download"), "Data saver", data_saver);
    let (r_bg, f_bg) = toggle_row(ui, id("bh-bg-restrict"), Some("clock"), "Background restriction", bg_restrict);
    let (r_exp, f_exp) = toggle_row(ui, id("bh-exp"), Some("close"), "Hide explicit songs on Home", shell.settings.hide_explicit);

    if f_data {
        set_pref(&mut shell.settings, &["behavior", "dataSaver"], json!(!data_saver));
        *dirty = true;
    }
    if f_bg {
        set_pref(&mut shell.settings, &["behavior", "backgroundRestriction"], json!(!bg_restrict));
        *dirty = true;
    }
    if f_exp {
        shell.settings.hide_explicit = !shell.settings.hide_explicit;
        *dirty = true;
    }

    // Data saver, Background restriction, Hide explicit, then 8px spacer, then Language
    let spacer = div().h(8.0);
    let group = card_group()
        .child(r_data)
        .child(row_divider())
        .child(r_bg)
        .child(row_divider())
        .child(r_exp)
        .child(spacer)
        .child(language_row(shell, ui, dirty));
    #[cfg(any(target_os = "linux", windows))]
    let group = tray_rows(shell, ui, dirty, group);

    col()
        .w_full()
        .child(page_title("App behaviour"))
        .child(group)
}

// keep playing in the tray, and the gnome top bar buttons when gnome is the desktop
#[cfg(any(target_os = "linux", windows))]
fn tray_rows<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool, group: El<'a>) -> El<'a> {
    let close_to_tray = crate::shell::settings_prefs::close_to_tray_enabled(&shell.settings);
    let (r_tray, f_tray) = toggle_row(ui, id("bh-tray"), Some("winMin"), "Keep playing in tray when closed", close_to_tray);
    if f_tray {
        set_pref(&mut shell.settings, &["behavior", "closeToTray"], json!(!close_to_tray));
        *dirty = true;
    }
    let group = group.child(row_divider()).child(r_tray);
    #[cfg(windows)]
    {
        return group;
    }
    #[cfg(target_os = "linux")]
    {
    if !crate::gnome_panel::is_gnome_session() {
        return group;
    }
    let top_bar = crate::shell::settings_prefs::top_bar_controls_enabled(&shell.settings);
    let note = if top_bar && shell.top_bar_extension_active() {
        ("Active in your GNOME top bar", GREEN)
    } else if top_bar {
        ("Installed. Log out and back in once so GNOME can load it.", Color::hex(0xfbbf24))
    } else {
        ("Shows Mochy, Previous, Play/Pause and Next in the top bar", TEXT_SECONDARY)
    };
    let (r_bar, f_bar) = toggle_row_note(ui, id("bh-topbar"), Some("play"), "Show playback buttons in top bar (GNOME)", note, top_bar);
    if f_bar {
        let next = !top_bar;
        set_pref(&mut shell.settings, &["behavior", "topBarControls"], json!(next));
        shell.set_top_bar_controls(next);
        *dirty = true;
    }
    group.child(row_divider()).child(r_bar)
    }
}

// customisation

fn render_appearance<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let layout_key = ["appearance", "bento"];
    let mut layout = row().align_center().gap(6.0).px(16.0).py(14.0)
        .child(text("Interface layout", bold(14.0, TEXT)).grow(1.0).min_w(0.0));
    for (index, label) in ["Classic", "Bento"].into_iter().enumerate() {
        let choice = id_at("interface-layout", index);
        let selected = index == 1;
        if ui.clicked(choice) {
            set_pref(&mut shell.settings, &layout_key, json!(selected));
            *dirty = true;
        }
        layout = layout.child(action_pill(ui, choice, label, false, pref_bool(&shell.settings, &layout_key, true) == selected));
    }
    let cover_r = pref_f32(&shell.settings, &["appearance", "coverRadius"], 14.0).clamp(0.0, 24.0);
    let blur = pref_bool(&shell.settings, &["appearance", "blur"], true);
    let el_blur = pref_bool(&shell.settings, &["appearance", "elementBlur"], true);
    let anim = pref_bool(&shell.settings, &["appearance", "animations"], true);

    let (r_rad, rad_changed) = slider_row(ui, id("ap-rad"), "Cover rounding", format!("{} px", cover_r.round() as i32), cover_r, 0.0, 24.0, 2.0);
    let (r_hero, f_hero) = toggle_row(ui, id("ap-hero"), Some("home"), "Auto-advance Home hero", shell.settings.hero_auto_turn);
    let (r_amb, f_amb) = toggle_row(ui, id("ap-amb"), Some("sparkles"), "Animated ambient backdrop", shell.settings.animated_backgrounds);
    let (r_blur, f_blur) = toggle_row(ui, id("ap-blur"), Some("expand"), "Blur", blur);
    let profile = graphics_profile_row(shell, ui, dirty);
    let r_bq = blur_quality_row(shell, ui, dirty);
    let (r_eb, f_eb) = toggle_row(ui, id("ap-eb"), Some("lyrics"), "Soft blur on lyrics & sections", el_blur);
    let (r_anim, f_anim) = toggle_row(ui, id("ap-anim"), Some("play"), "Animations", anim);

    if let Some(v) = rad_changed {
        set_pref(&mut shell.settings, &["appearance", "coverRadius"], json!(v));
        *dirty = true;
    }
    if f_hero {
        shell.settings.hero_auto_turn = !shell.settings.hero_auto_turn;
        *dirty = true;
    }
    if f_amb {
        shell.settings.animated_backgrounds = !shell.settings.animated_backgrounds;
        *dirty = true;
    }
    if f_blur {
        set_pref(&mut shell.settings, &["appearance", "blur"], json!(!blur));
        *dirty = true;
    }
    if f_eb {
        set_pref(&mut shell.settings, &["appearance", "elementBlur"], json!(!el_blur));
        *dirty = true;
    }
    if f_anim {
        set_pref(&mut shell.settings, &["appearance", "animations"], json!(!anim));
        *dirty = true;
    }

    col()
        .w_full()
        .child(page_title("Customisation"))
        .child(card_group().child(layout))
        .child(card_group().child(profile).child(r_rad).child(row_divider()).child(r_hero).child(row_divider()).child(r_amb))
        .child(section_title("Effects & Motion"))
        .child(card_group().child(r_blur).child(row_divider()).child(r_bq).child(row_divider()).child(r_eb).child(row_divider()).child(r_anim))
}

// the app's language: the computer's own, or english, korean, spanish, french, portuguese whatever the computer uses
fn language_row<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let opts = [
        ("system", "System"),
        ("en", "English"),
        ("ko", "한국어"),
        ("es", "Español"),
        ("fr", "Français"),
        ("pt-BR", "Português (BR)"),
    ];
    let current = super::settings_prefs::language(&shell.settings).to_string();

    // horizontally scrollable row of language pills with visible scrollbar
    let mut strip = row()
        .id(id("bh-lang-strip"))
        .gap(8.0)
        .scroll_x(id("bh-lang-strip"))
        .no_shrink();

    for (idx, (value, label)) in opts.into_iter().enumerate() {
        let me = id_at("bh-lang", idx);
        let on = value == current;
        if ui.clicked(me) && !on {
            set_pref(&mut shell.settings, &["behavior", "language"], json!(value));
            let previous_language = crate::i18n::current_language();
            crate::i18n::set_choice(value);
            if previous_language != crate::i18n::current_language() {
                shell.refresh_youtube_language();
            }
            // korean lyrics drop their romanised line in korean, so the song playing now loads its lyrics again
            if let (Some(song), super::LyricsState::Found(_)) = (shell.current.clone(), &shell.lyrics) {
                let pick = shell.lyrics_source.map_or(crate::backend::LyricsPick::Usual, crate::backend::LyricsPick::Provider);
                shell.backend.lyrics(song, pick);
            }
            *dirty = true;
        }
        strip = strip.child(action_pill(ui, me, label, false, on));
    }

    // horizontal scrollbar track at bottom (visual indicator)
    let scrollbar_track = div()
        .id(id("bh-lang-scrollbar-track"))
        .absolute(Some(0.0), None, Some(0.0), None)
        .h(3.0)
        .radius(1.5)
        .bg(Color::WHITE.with_alpha(0.12));

    // scrollbar thumb indicator (visual only - shows scrollable area)
    let scrollbar_thumb = div()
        .id(id("bh-lang-scrollbar-thumb"))
        .absolute(Some(0.0), None, Some(0.0), None)
        .h(3.0)
        .radius(1.5)
        .bg(Color::WHITE.with_alpha(0.4))
        .w_pct(0.25);  // thumb covers ~25% indicating scrollable content

    let scrollbar = div()
        .id(id("bh-lang-scrollbar"))
        .absolute(Some(0.0), None, Some(0.0), None)
        .h(3.0)
        .child(scrollbar_track)
        .child(scrollbar_thumb);

    let copy = text("Language", bold(14.0, TEXT)).wrap();
    let pills_container = div().w_full().h(48.0).clip().child(strip).child(scrollbar);

    col().w_full().px(14.0).py(10.0).gap(6.0).child(copy).child(pills_container)
}

// Keep the recommendation separate from the saved choice.
fn graphics_profile_row<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    use super::settings_prefs::{GraphicsProfile, graphics_profile};
    let recommended = super::settings_prefs::suggested_profile(&shell.wake);
    let options = [
        (GraphicsProfile::Auto, "auto", "Balanced", "Keeps Mochy smooth and stable on your PC."),
        (GraphicsProfile::Full, "full", "High performance", "Prioritizes smooth motion and visual effects. Uses more resources."),
        (GraphicsProfile::Light, "light", "Compatibility", "Best for older PCs or when graphics don’t display correctly."),
    ];
    for (idx, (mode, value, _, _)) in options.into_iter().enumerate() {
        let me = id_at("ap-profile", idx);
        if ui.clicked(me) && graphics_profile(&shell.settings) != mode {
            let was_light = shell.light_graphics();
            set_pref(&mut shell.settings, &["appearance", "graphicsProfile"], json!(value));
            *dirty = true;
            ui.keep_moving();
            // A return to full graphics can restore the active song's previously selected video/cover.
            if was_light && !shell.light_graphics() {
                if let Some(song) = shell.current.clone() {
                    let hq = canvas_high_quality(&shell.settings);
                    if animated_covers_enabled(&shell.settings) { shell.backend.canvas(song.clone(), hq); }
                    if yt_video_enabled(&shell.settings) { shell.backend.video_stream(song, hq); }
                }
                if animated_covers_enabled(&shell.settings) {
                    let hq = canvas_high_quality(&shell.settings);
                    if let Some((aid, url)) = shell.artist.as_ref().and_then(|a| Some((a.id.clone(), a.video()?.to_string()))) {
                        shell.backend.artist_clip(&aid, &url, hq);
                    }
                    if let Some(page) = shell.route.as_ref() {
                        if let Some(Ok(col_data)) = &page.loaded {
                            let key = format!("{:?}", page.opened.id);
                            let is_album = matches!(page.opened.id, crate::backend::CollectionId::Album(_));
                            shell.backend.collection_canvas(key, col_data.title.clone(), col_data.subtitle.clone(), is_album, col_data.songs.first().cloned(), hq);
                        }
                    }
                }
            }
        }
    }
    let mut cards = col().w_full().px(14.0).py(12.0).gap(7.0)
        .child(text("Graphics settings", bold(14.0, TEXT)));
    for (idx, (mode, _, label, hint)) in options.into_iter().enumerate() {
        let me = id_at("ap-profile", idx);
        let selected = graphics_profile(&shell.settings) == mode;
        let h = hover(ui, me);
        let radio = div().size(15.0, 15.0).no_shrink().radius(8.0).center()
            .stroke(1.3, if selected { TEXT } else { TEXT_SECONDARY })
            .child_if(selected, || div().size(9.0, 9.0).radius(5.0).bg(TEXT));
        let title = row().align_center().gap(8.0)
            .child(text(label, bold(13.5, TEXT)).min_w(0.0).wrap())
            .child_if(recommended == Some(mode), || row().radius(10.0).px(8.0).py(3.0)
                .bg(Color::WHITE.with_alpha(0.13)).child(text("Recommended", bold(11.0, TEXT))));
        cards = cards.child(row().id(me).w_full().align_center().gap(11.0).px(12.0).py(10.0).radius(12.0)
            .bg(Color::WHITE.with_alpha(if selected { 0.09 } else { 0.035 + h * 0.04 }))
            .stroke(1.0, Color::WHITE.with_alpha(if selected { 0.55 } else { 0.09 }))
            .child(radio)
            .child(col().grow(1.0).min_w(0.0).gap(3.0).child(title)
                .child(text(hint, font(12.5, TEXT_SECONDARY)).wrap())));
    }
    cards
}

// three pills for how sharp blurs are, with a line under saying what the picked one costs
fn blur_quality_row<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let opts = [(BlurQuality::UltraLow, "ultraLow", "Ultra low"), (BlurQuality::Low, "low", "Low"), (BlurQuality::High, "high", "High")];
    let current = blur_quality(&shell.settings);
    let mut pills = row().gap(6.0);
    for (idx, (quality, value, label)) in opts.into_iter().enumerate() {
        let me = id_at("ap-bq", idx);
        if ui.clicked(me) && quality != current {
            set_pref(&mut shell.settings, &["appearance", "blurQuality"], json!(value));
            *dirty = true;
        }
        pills = pills.child(action_pill(ui, me, label, false, quality == current));
    }
    let note = match current {
        BlurQuality::UltraLow => "Lightest, for older computers",
        BlurQuality::Low => "Balanced look and speed",
        BlurQuality::High => "Smoothest, uses more of the GPU",
    };
    let copy = col().grow(1.0).min_w(0.0).gap(3.0).child(text("Blur quality", bold(14.0, TEXT))).child(text(note, font(12.5, TEXT_SECONDARY)));
    row().w_full().min_h(52.0).px(14.0).py(10.0).gap(13.0).child(light_badge("sparkles")).child(copy).child(pills)
}

// storage

fn render_storage<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    if ui.clicked(id("st-clear")) {
        shell.backend.clear_cache();
    }
    if ui.clicked(id("st-export")) {
        shell.backend.export_user_data();
    }
    if ui.clicked(id("st-import")) {
        shell.backend.import_user_data();
    }
    let st = shell.storage;
    let stat_box = |label: &'static str, value: String| {
        col()
            .grow(1.0)
            .min_w(0.0)
            .p(16.0)
            .radius(22.0)
            .bg(CARD_BG)
            .gap(4.0)
            .child(text(label, font(12.0, TEXT_SECONDARY)))
            .child(text(value, bold(20.0, TEXT)))
    };

    let stats_row = row()
        .w_full()
        .gap(10.0)
        .child(stat_box("Library DB", format_bytes(st.library_bytes)))
        .child(stat_box("Local Audio", format_bytes(st.local_bytes)))
        .child(stat_box("Playlist Covers", format_bytes(st.covers_bytes)));

    col()
        .w_full()
        .child(page_title("Storage"))
        .child(stats_row)
        .child(section_title("Maintenance & Backups"))
        .child(
            card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0).child(
                row()
                    .w_full()
                    .wrap()
                    .gap(10.0)
                    .child(action_pill(ui, id("st-clear"), "Clear Cache", false, false))
                    .child(action_pill(ui, id("st-export"), "Export Backup (.json)", false, false))
                    .child(action_pill(ui, id("st-import"), "Import Backup (.json)", false, false)),
            ),
        )
}

// local music

fn render_local<'a>(shell: &mut Shell, ui: &mut Ui, _dirty: &mut bool) -> El<'a> {
    if ui.clicked(id("loc-add")) {
        shell.backend.pick_music_folder();
    }
    if ui.clicked(id("loc-files")) {
        shell.backend.pick_local_files();
    }
    if ui.clicked(id("loc-scan-os")) {
        shell.backend.scan_os_local();
    }
    if ui.clicked(id("loc-rescan")) {
        shell.backend.rescan_local();
    }
    let mut remove_folder = None;
    for (idx, folder) in shell.settings.shared_folders.iter().enumerate() {
        if ui.clicked(id_at("loc-rm", idx)) {
            remove_folder = Some(folder.clone());
        }
    }
    if let Some(folder) = remove_folder {
        shell.backend.remove_local_folder(folder);
    }
    let mut remove_file = None;
    for (idx, file) in shell.settings.local_files.iter().enumerate() {
        if ui.clicked(id_at("loc-file-rm", idx)) {
            remove_file = Some(file.clone());
        }
    }
    if let Some(file) = remove_file {
        shell.backend.remove_local_file(file);
    }

    let mut list = card_group();
    if shell.settings.shared_folders.is_empty() {
        list = list.child(text("No folders added — songs are played straight from disk without copying", font(13.0, TEXT_SECONDARY)).p(14.0));
    } else {
        for (idx, folder) in shell.settings.shared_folders.iter().enumerate() {
            if idx > 0 {
                list = list.child(row_divider());
            }
            list = list.child(
                row()
                    .w_full()
                    .px(14.0)
                    .py(10.0)
                    .gap(10.0)
                    .child(light_badge("folder"))
                    .child(text(folder.clone(), font(13.0, TEXT).lines(1)).grow(1.0).min_w(0.0))
                    .child(action_pill(ui, id_at("loc-rm", idx), "Remove", true, false)),
            );
        }
    }

    let mut out = col()
        .w_full()
        .child(page_title("Local music"))
        .child(
            row()
                .w_full()
                .wrap()
                .gap(10.0)
                .margin(0.0, 0.0, 14.0, 0.0)
                .child(action_pill(ui, id("loc-add"), "Add folder", false, true))
                .child(action_pill(ui, id("loc-files"), "Import songs", false, false))
                .child(action_pill(ui, id("loc-scan-os"), "Scan whole OS", false, false))
                .child(action_pill(ui, id("loc-rescan"), "Rescan now", false, false)),
        )
        .child(section_title("Watched folders"))
        .child(list);

    if !shell.settings.local_files.is_empty() {
        let mut files = card_group();
        for (idx, file) in shell.settings.local_files.iter().enumerate() {
            if idx > 0 {
                files = files.child(row_divider());
            }
            let name = std::path::Path::new(file)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(file.as_str())
                .to_string();
            files = files.child(
                row()
                    .w_full()
                    .px(14.0)
                    .py(10.0)
                    .gap(10.0)
                    .child(light_badge("music"))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(name, font(13.0, TEXT).lines(1)))
                            .child(text(file.clone(), font(11.0, TEXT_SECONDARY).lines(1))),
                    )
                    .child(action_pill(ui, id_at("loc-file-rm", idx), "Remove", true, false)),
            );
        }
        out = out.child(section_title("Imported files")).child(files);
    }
    out
}

// advanced

fn render_advanced<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool, reset_defaults: &mut bool) -> El<'a> {
    let providers = shell.settings.provider_metas();

    // handle provider reorder / enable clicks
    for (idx, p) in providers.iter().enumerate() {
        if ui.clicked(id_at("prov-up", idx)) && idx > 0 {
            let mut order: Vec<String> = providers.iter().map(|m| m.id.clone()).collect();
            order.swap(idx, idx - 1);
            shell.settings.lyrics_provider_order = order;
            *dirty = true;
        }
        if ui.clicked(id_at("prov-dn", idx)) && idx + 1 < providers.len() {
            let mut order: Vec<String> = providers.iter().map(|m| m.id.clone()).collect();
            order.swap(idx, idx + 1);
            shell.settings.lyrics_provider_order = order;
            *dirty = true;
        }
        if ui.clicked(id_at("prov-tog", idx)) {
            if p.enabled {
                if !shell.settings.lyrics_providers_disabled.contains(&p.id) {
                    shell.settings.lyrics_providers_disabled.push(p.id.clone());
                }
            } else {
                shell.settings.lyrics_providers_disabled.retain(|x| x != &p.id);
            }
            *dirty = true;
        }
    }

    let providers = shell.settings.provider_metas();
    let mut prov_group = card_group();
    for (idx, p) in providers.iter().enumerate() {
        if idx > 0 {
            prov_group = prov_group.child(row_divider());
        }
        let btn = |ui: &mut Ui, me: Id, sym: &'static str, disabled: bool| {
            let h = if disabled { 0.0 } else { hover(ui, me) };
            row()
                .id(me)
                .size(28.0, 28.0)
                .radius(8.0)
                .center()
                .bg(Color::WHITE.with_alpha(if disabled { 0.03 } else { 0.08 + 0.08 * h }))
                .child(text(sym, bold(13.0, Color::WHITE.with_alpha(if disabled { 0.25 } else { 0.9 }))))
        };
        let info = col().grow(1.0).min_w(0.0).child(text(format!("{}. {}", idx + 1, p.display_name), bold(13.5, TEXT)));
        let tog_id = id_at("prov-tog", idx);
        prov_group = prov_group.child(
            row()
                .w_full()
                .px(14.0)
                .py(9.0)
                .gap(8.0)
                .child(info)
                .child(btn(ui, id_at("prov-up", idx), "↑", idx == 0))
                .child(btn(ui, id_at("prov-dn", idx), "↓", idx + 1 >= providers.len()))
                .child(div().id(tog_id).child(toggle_switch(ui, tog_id, p.enabled))),
        );
    }

    // the phone's override lyrics sorting, off lets the source with the most features win and on lets this order decide
    let order_first = pref_bool(&shell.settings, &["nowPlaying", "lyricsOrderOverride"], false);
    let (r_order, f_order) = toggle_row(ui, id("adv-lyrics-order"), Some("list"), "Use my source order", order_first);
    if f_order {
        set_pref(&mut shell.settings, &["nowPlaying", "lyricsOrderOverride"], json!(!order_first));
        *dirty = true;
    }
    let show_toast = pref_bool(&shell.settings, &["advanced", "showStreamSourceToast"], false);
    let (r_toast, f_toast) = toggle_row(ui, id("adv-toast"), None, "Show where songs play from", show_toast);
    if f_toast {
        set_pref(&mut shell.settings, &["advanced", "showStreamSourceToast"], json!(!show_toast));
        *dirty = true;
    }
    if ui.clicked(id("adv-reset")) {
        *reset_defaults = true;
    }
    let updates = super::update::section(shell, ui, dirty);

    col()
        .w_full()
        .child(page_title("Advanced"))
        .child(section_title("Lyrics sources"))
        .child(card_group().child(r_order))
        .child_if(order_first, || prov_group.margin(10.0, 0.0, 0.0, 0.0))
        .child(section_title("Diagnostics"))
        .child(
            card_group()
                .child(r_toast)
                .child(row_divider())
                .child(row().p(12.0).child(action_pill(ui, id("adv-reset"), "Reset all Settings to Default", true, false))),
        )
        .child(updates)
}

// experimental

fn render_experimental<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    if ui.clicked(id("exp-onboarding")) {
        shell.settings_ui.close(&shell.backend);
        shell.launch_onboarding();
    }

    let row_el = row()
        .w_full()
        .min_h(56.0)
        .px(14.0)
        .py(10.0)
        .gap(13.0)
        .radius(20.0)
        .align_center()
        .child(light_badge("mochy"))
        .child(text("First-user onboarding", bold(14.0, TEXT)).grow(1.0).min_w(0.0))
        .child(action_pill(ui, id("exp-onboarding"), "Launch", false, true));

    col()
        .w_full()
        .child(page_title("Experimental"))
        .child(section_title("Onboarding"))
        .child(card_group().child(row_el))
}

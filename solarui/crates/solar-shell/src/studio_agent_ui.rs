// ==============================================================================
// Blaze AI Motion Studio — Reactive Agent UI Components (Pure Rust + GTK4)
// - LiveTurnStreamPanel: real-time streaming response + collapsible "Calisiyor..." timeline
// - StudioDiffDrawer: Antigravity-style "N dosya degisti +X -Y > Incele" unified diff viewer
// - StudioBgTasksDrawer: live "1 gorev calisiyor" pill + split-pane stdout/stderr output drawer
// - Interactive /grill-me clickable option cards + Option-A Character Growth undo badges
// ==============================================================================

use crate::agent_stream::{global_bg_tasks, BgTaskSnapshot, LiveTurnEvent};
use crate::blazeai::discover_active_qemu_run_dir;
use crate::character_brain::{CharacterBrainStore, CharacterLearnedBadge};
use crate::cyber_engine::{CyberFinding, CyberVerificationStatus, ProposedVmPoc};
use crate::cyber_tools::{invoke_qemu_bridge_json, resolve_cyber_qemu_bridge_bin};
use crate::living_flow::{FluidCloud, FluidCloudTone};
use crate::sysdebug::redact_sensitive_diagnostics;
use crate::workspace_agent::{AgentToolStepLog, ChangedFileDiff, GrillQuestionCard};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Box as GtkBox, Button, CheckButton, Entry, Expander, Label, Orientation, ScrolledWindow,
};
use solar_common::{t, ui_lang};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

fn configure_wrap_label(lbl: &Label) {
    lbl.set_wrap(true);
    lbl.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
    lbl.set_xalign(0.0);
    lbl.set_halign(gtk4::Align::Fill);
    lbl.set_hexpand(true);
}

fn clip_text(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let head: String = s.chars().take(max.saturating_sub(3)).collect();
        format!("{}...", head)
    }
}

fn clear_box(b: &GtkBox) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

// =============================================================================
// 1. Live Streaming Turn & Activity Timeline Panel
// =============================================================================

#[derive(Clone)]
pub struct LiveTurnStreamPanel {
    pub root: GtkBox,
    speaker_lbl: Label,
    phase_lbl: Label,
    activity_exp: Expander,
    steps_box: GtkBox,
    think_exp: Expander,
    think_lbl: Label,
    answer_lbl: Label,
    answer_buf: Rc<RefCell<String>>,
    think_buf: Rc<RefCell<String>>,
    step_count: Rc<Cell<usize>>,
    active: Rc<Cell<bool>>,
    started_at: Rc<RefCell<Option<Instant>>>,
    scroll_ref: ScrolledWindow,
}

impl LiveTurnStreamPanel {
    pub fn new(chat_scroll: &ScrolledWindow) -> Self {
        let root = GtkBox::new(Orientation::Vertical, 8);
        root.add_css_class("blazeai-live-card");
        root.set_visible(false);
        root.set_hexpand(true);

        let hdr_row = GtkBox::new(Orientation::Horizontal, 8);
        let pulse_dot = GtkBox::new(Orientation::Horizontal, 0);
        pulse_dot.add_css_class("blazeai-live-dot");
        pulse_dot.set_size_request(8, 8);
        pulse_dot.set_valign(gtk4::Align::Center);
        hdr_row.append(&pulse_dot);

        let speaker_lbl = Label::new(Some("BlazeAI"));
        speaker_lbl.add_css_class("blazeai-msg-speaker");
        speaker_lbl.set_halign(gtk4::Align::Start);
        hdr_row.append(&speaker_lbl);

        let phase_lbl = Label::new(Some(t("Çalışıyor...", "Working...")));
        phase_lbl.add_css_class("blazeai-live-phase");
        phase_lbl.set_halign(gtk4::Align::Start);
        phase_lbl.set_hexpand(true);
        phase_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        hdr_row.append(&phase_lbl);
        root.append(&hdr_row);

        let activity_exp = Expander::new(Some(t("Çalışıyor...", "Working...")));
        activity_exp.add_css_class("blazeai-live-expander");
        activity_exp.set_expanded(true);
        let steps_box = GtkBox::new(Orientation::Vertical, 4);
        activity_exp.set_child(Some(&steps_box));
        activity_exp.set_visible(false);
        root.append(&activity_exp);

        let think_exp = Expander::new(Some(t("Canlı düşünme akışı", "Live thinking stream")));
        think_exp.set_visible(false);
        let think_lbl = Label::new(None);
        think_lbl.add_css_class("blazeai-msg-note");
        configure_wrap_label(&think_lbl);
        think_exp.set_child(Some(&think_lbl));
        root.append(&think_exp);

        let answer_lbl = Label::new(None);
        answer_lbl.add_css_class("blazeai-msg-text");
        configure_wrap_label(&answer_lbl);
        answer_lbl.set_selectable(true);
        answer_lbl.set_visible(false);
        root.append(&answer_lbl);

        Self {
            root,
            speaker_lbl,
            phase_lbl,
            activity_exp,
            steps_box,
            think_exp,
            think_lbl,
            answer_lbl,
            answer_buf: Rc::new(RefCell::new(String::new())),
            think_buf: Rc::new(RefCell::new(String::new())),
            step_count: Rc::new(Cell::new(0)),
            active: Rc::new(Cell::new(false)),
            started_at: Rc::new(RefCell::new(None)),
            scroll_ref: chat_scroll.clone(),
        }
    }

    pub fn start_turn(&self, speaker_name: &str, initial_phase: &str) {
        self.active.set(true);
        *self.started_at.borrow_mut() = Some(Instant::now());
        self.step_count.set(0);
        self.answer_buf.borrow_mut().clear();
        self.think_buf.borrow_mut().clear();
        clear_box(&self.steps_box);

        self.speaker_lbl.set_text(speaker_name);
        self.phase_lbl.set_text(initial_phase);
        self.activity_exp.set_label(Some(initial_phase));
        self.activity_exp.set_visible(false);
        self.think_lbl.set_text("");
        self.think_exp.set_visible(false);
        self.answer_lbl.set_text("");
        self.answer_lbl.set_visible(false);
        self.root.set_visible(true);
        self.scroll_to_bottom();

        // Live elapsed timer ("Calisiyor... · 4sn")
        let active_c = self.active.clone();
        let started_c = self.started_at.clone();
        let exp_w = self.activity_exp.downgrade();
        let count_c = self.step_count.clone();
        glib::timeout_add_seconds_local(1, move || {
            if !active_c.get() {
                return glib::ControlFlow::Break;
            }
            let Some(exp) = exp_w.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let secs = started_c
                .borrow()
                .map(|i| i.elapsed().as_secs())
                .unwrap_or(0);
            let steps = count_c.get();
            let lbl = if ui_lang().is_en() {
                if steps > 0 {
                    format!("Working for {}s · {} steps", secs, steps)
                } else {
                    format!("Working for {}s...", secs)
                }
            } else if steps > 0 {
                format!("{}sn çalışıyor · {} adım", secs, steps)
            } else {
                format!("{}sn çalışıyor...", secs)
            };
            exp.set_label(Some(&lbl));
            glib::ControlFlow::Continue
        });
    }

    pub fn apply_event(&self, ev: &LiveTurnEvent) {
        match ev {
            LiveTurnEvent::PhaseChanged(label) => {
                self.phase_lbl.set_text(label);
                self.scroll_to_bottom();
            }
            LiveTurnEvent::ThinkingDelta(delta) => {
                let mut tb = self.think_buf.borrow_mut();
                tb.push_str(delta);
                self.think_lbl.set_text(tb.trim());
                self.think_exp.set_visible(true);
            }
            LiveTurnEvent::AnswerDelta(delta) => {
                let mut ab = self.answer_buf.borrow_mut();
                ab.push_str(delta);
                self.answer_lbl.set_text(&ab);
                self.answer_lbl.set_visible(true);
                self.scroll_to_bottom();
            }
            LiveTurnEvent::AnswerReset => {
                self.answer_buf.borrow_mut().clear();
                self.answer_lbl.set_text("");
                self.answer_lbl.set_visible(false);
            }
            LiveTurnEvent::StepUpdated(step) => {
                self.append_step_row(step);
                self.scroll_to_bottom();
            }
            LiveTurnEvent::FileChanged(_)
            | LiveTurnEvent::BgTaskUpdated(_)
            | LiveTurnEvent::Completed(_) => {}
        }
    }

    fn append_step_row(&self, st: &AgentToolStepLog) {
        let next = self.step_count.get() + 1;
        self.step_count.set(next);
        self.activity_exp.set_visible(true);

        let row = GtkBox::new(Orientation::Vertical, 2);
        row.add_css_class("blazeai-step-row");
        let hdr = Label::new(Some(&format!(
            "{} · {} [{}]",
            st.tool,
            clip_text(&st.target, 54),
            st.status
        )));
        hdr.add_css_class("blazeai-msg-speaker");
        configure_wrap_label(&hdr);
        row.append(&hdr);

        if !st.preview.trim().is_empty() {
            let prev = Label::new(Some(&clip_text(&st.preview, 130)));
            prev.add_css_class("blazeai-proposal-code");
            configure_wrap_label(&prev);
            row.append(&prev);
        }
        self.steps_box.append(&row);
    }

    pub fn finish_turn(&self) {
        self.active.set(false);
        self.root.set_visible(false);
        self.answer_buf.borrow_mut().clear();
        self.think_buf.borrow_mut().clear();
        clear_box(&self.steps_box);
    }

    fn scroll_to_bottom(&self) {
        let sw = self.scroll_ref.clone();
        glib::idle_add_local_once(move || {
            let vadj = sw.vadjustment();
            vadj.set_value(vadj.upper());
        });
    }
}

// =============================================================================
// 2. Changed Files Diff Summary Pill & Inline Diff Reviewer (Screenshot 4)
// =============================================================================

#[derive(Clone)]
pub struct StudioDiffDrawer {
    pub pill_btn: Button,
    pub drawer_box: GtkBox,
    pill_lbl: Label,
    file_tabs_box: GtkBox,
    diff_lines_box: GtkBox,
    diffs: Rc<RefCell<Vec<ChangedFileDiff>>>,
    selected_idx: Rc<Cell<usize>>,
}

impl StudioDiffDrawer {
    pub fn new() -> Self {
        let pill_btn = Button::new();
        pill_btn.add_css_class("blazeai-diff-pill");
        pill_btn.set_visible(false);
        let pill_lbl = Label::new(None);
        pill_lbl.set_use_markup(true);
        pill_btn.set_child(Some(&pill_lbl));

        let drawer_box = GtkBox::new(Orientation::Vertical, 8);
        drawer_box.add_css_class("blazeai-drawer-panel");
        drawer_box.set_visible(false);

        let top_row = GtkBox::new(Orientation::Horizontal, 8);
        let title_lbl = Label::new(Some(t("Değişen Dosyalar (Diff İnceleme)", "Changed Files (Diff Review)")));
        title_lbl.add_css_class("blazeai-msg-speaker");
        title_lbl.set_halign(gtk4::Align::Start);
        title_lbl.set_hexpand(true);
        top_row.append(&title_lbl);

        let close_btn = Button::with_label(t("Kapat", "Close"));
        close_btn.add_css_class("blazeai-chip-toggle");
        top_row.append(&close_btn);
        drawer_box.append(&top_row);

        let tabs_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Automatic)
            .vscrollbar_policy(gtk4::PolicyType::Never)
            .propagate_natural_height(true)
            .build();
        let file_tabs_box = GtkBox::new(Orientation::Horizontal, 6);
        tabs_scroll.set_child(Some(&file_tabs_box));
        drawer_box.append(&tabs_scroll);

        let diff_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Automatic)
            .vscrollbar_policy(gtk4::PolicyType::Automatic)
            .min_content_height(150)
            .max_content_height(260)
            .build();
        let diff_lines_box = GtkBox::new(Orientation::Vertical, 1);
        diff_lines_box.add_css_class("blazeai-diff-code-box");
        diff_scroll.set_child(Some(&diff_lines_box));
        drawer_box.append(&diff_scroll);

        let drawer_c = drawer_box.clone();
        close_btn.connect_clicked(move |_| drawer_c.set_visible(false));

        let this = Self {
            pill_btn: pill_btn.clone(),
            drawer_box: drawer_box.clone(),
            pill_lbl,
            file_tabs_box,
            diff_lines_box,
            diffs: Rc::new(RefCell::new(Vec::new())),
            selected_idx: Rc::new(Cell::new(0)),
        };

        let me = this.clone();
        pill_btn.connect_clicked(move |_| {
            let next = !me.drawer_box.is_visible();
            me.drawer_box.set_visible(next);
            if next {
                me.render_drawer();
            }
        });

        this
    }

    pub fn record_diff(&self, diff: ChangedFileDiff) {
        {
            let mut list = self.diffs.borrow_mut();
            if let Some(pos) = list.iter().position(|d| d.path == diff.path) {
                list[pos] = diff;
                self.selected_idx.set(pos);
            } else {
                list.push(diff);
                self.selected_idx.set(list.len().saturating_sub(1));
            }
        }
        self.update_pill();
        if self.drawer_box.is_visible() {
            self.render_drawer();
        }
    }

    pub fn clear(&self) {
        self.diffs.borrow_mut().clear();
        self.selected_idx.set(0);
        self.pill_btn.set_visible(false);
        self.drawer_box.set_visible(false);
    }

    fn update_pill(&self) {
        let list = self.diffs.borrow();
        if list.is_empty() {
            self.pill_btn.set_visible(false);
            return;
        }
        let total_add: usize = list.iter().map(|d| d.added).sum();
        let total_rem: usize = list.iter().map(|d| d.removed).sum();
        let markup = if ui_lang().is_en() {
            format!(
                "{} files changed  <span foreground='#34d399'>+{}</span> <span foreground='#f87171'>-{}</span>  · Review",
                list.len(),
                total_add,
                total_rem
            )
        } else {
            format!(
                "{} dosya değişti  <span foreground='#34d399'>+{}</span> <span foreground='#f87171'>-{}</span>  · İncele",
                list.len(),
                total_add,
                total_rem
            )
        };
        self.pill_lbl.set_markup(&markup);
        self.pill_btn.set_visible(true);
    }

    fn render_drawer(&self) {
        clear_box(&self.file_tabs_box);
        clear_box(&self.diff_lines_box);
        let list = self.diffs.borrow().clone();
        if list.is_empty() {
            return;
        }
        let sel = self.selected_idx.get().min(list.len() - 1);
        for (idx, d) in list.iter().enumerate() {
            let short = std::path::Path::new(&d.path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&d.path);
            let btn = Button::with_label(&format!("{} (+{} -{})", short, d.added, d.removed));
            btn.add_css_class("blazeai-chip-toggle");
            if idx == sel {
                btn.add_css_class("active");
            }
            let me = self.clone();
            btn.connect_clicked(move |_| {
                me.selected_idx.set(idx);
                me.render_drawer();
            });
            self.file_tabs_box.append(&btn);
        }

        if let Some(active) = list.get(sel) {
            for line in active.unified_diff.lines().take(220) {
                let lbl = Label::new(Some(line));
                lbl.set_halign(gtk4::Align::Start);
                lbl.set_xalign(0.0);
                lbl.set_selectable(true);
                lbl.add_css_class("blazeai-diff-line");
                if line.starts_with('+') && !line.starts_with("+++") {
                    lbl.add_css_class("blazeai-diff-add");
                } else if line.starts_with('-') && !line.starts_with("---") {
                    lbl.add_css_class("blazeai-diff-del");
                } else if line.starts_with("@@") {
                    lbl.add_css_class("blazeai-diff-hunk");
                }
                self.diff_lines_box.append(&lbl);
            }
        }
    }
}

// =============================================================================
// 3. Background Tasks Live Pill & Split-Pane Output Drawer (Screenshots 2 & 3)
// =============================================================================

#[derive(Clone)]
pub struct StudioBgTasksDrawer {
    pub pill_btn: Button,
    pub drawer_box: GtkBox,
    pill_lbl: Label,
    cmd_header_lbl: Label,
    output_lbl: Label,
    stop_btn: Button,
    task_list_box: GtkBox,
    selected_task_id: Rc<Cell<Option<u64>>>,
}

impl StudioBgTasksDrawer {
    pub fn new() -> Self {
        let pill_btn = Button::new();
        pill_btn.add_css_class("blazeai-bgtask-pill");
        pill_btn.set_visible(false);
        let pill_lbl = Label::new(Some(t("Arka Plan Görevleri", "Background Tasks")));
        pill_btn.set_child(Some(&pill_lbl));

        let drawer_box = GtkBox::new(Orientation::Vertical, 8);
        drawer_box.add_css_class("blazeai-drawer-panel");
        drawer_box.set_visible(false);

        let top_row = GtkBox::new(Orientation::Horizontal, 8);
        let title_lbl = Label::new(Some(t("Arka Plan Görev Çıktısı", "Background Task Output")));
        title_lbl.add_css_class("blazeai-msg-speaker");
        title_lbl.set_halign(gtk4::Align::Start);
        title_lbl.set_hexpand(true);
        top_row.append(&title_lbl);

        let stop_btn = Button::with_label(t("Durdur", "Stop"));
        stop_btn.add_css_class("danger-btn");
        stop_btn.set_visible(false);
        top_row.append(&stop_btn);

        let close_btn = Button::with_label(t("Kapat", "Close"));
        close_btn.add_css_class("blazeai-chip-toggle");
        top_row.append(&close_btn);
        drawer_box.append(&top_row);

        let split_row = GtkBox::new(Orientation::Horizontal, 10);
        split_row.set_hexpand(true);

        // Left pane: command header + scrollable monospace stdout/stderr output
        let left_col = GtkBox::new(Orientation::Vertical, 6);
        left_col.set_hexpand(true);

        let cmd_header_lbl = Label::new(None);
        cmd_header_lbl.add_css_class("blazeai-proposal-code");
        configure_wrap_label(&cmd_header_lbl);
        cmd_header_lbl.set_selectable(true);
        left_col.append(&cmd_header_lbl);

        let out_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Automatic)
            .vscrollbar_policy(gtk4::PolicyType::Automatic)
            .min_content_height(145)
            .max_content_height(240)
            .hexpand(true)
            .build();
        let output_lbl = Label::new(None);
        output_lbl.add_css_class("blazeai-diff-line");
        output_lbl.set_halign(gtk4::Align::Start);
        output_lbl.set_valign(gtk4::Align::Start);
        output_lbl.set_xalign(0.0);
        output_lbl.set_selectable(true);
        out_scroll.set_child(Some(&output_lbl));
        left_col.append(&out_scroll);
        split_row.append(&left_col);

        // Right pane: task history sidebar
        let right_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .vscrollbar_policy(gtk4::PolicyType::Automatic)
            .min_content_width(185)
            .max_content_height(260)
            .build();
        let task_list_box = GtkBox::new(Orientation::Vertical, 4);
        right_scroll.set_child(Some(&task_list_box));
        split_row.append(&right_scroll);

        drawer_box.append(&split_row);

        let drawer_c = drawer_box.clone();
        close_btn.connect_clicked(move |_| drawer_c.set_visible(false));

        let this = Self {
            pill_btn: pill_btn.clone(),
            drawer_box: drawer_box.clone(),
            pill_lbl,
            cmd_header_lbl,
            output_lbl,
            stop_btn: stop_btn.clone(),
            task_list_box,
            selected_task_id: Rc::new(Cell::new(None)),
        };

        let me_stop = this.clone();
        stop_btn.connect_clicked(move |_| {
            if let Some(id) = me_stop.selected_task_id.get() {
                global_bg_tasks().cancel_task(id);
                me_stop.refresh_from_registry();
            }
        });

        let me_toggle = this.clone();
        pill_btn.connect_clicked(move |_| {
            let next = !me_toggle.drawer_box.is_visible();
            me_toggle.drawer_box.set_visible(next);
            if next {
                me_toggle.refresh_from_registry();
            }
        });

        this
    }

    pub fn on_task_snapshot(&self, snap: &BgTaskSnapshot) {
        if snap.running || self.selected_task_id.get().is_none() {
            self.selected_task_id.set(Some(snap.id));
        }
        self.refresh_from_registry();
    }

    pub fn refresh_from_registry(&self) {
        let snaps = global_bg_tasks().list_snapshots();
        if snaps.is_empty() {
            self.pill_btn.set_visible(false);
            return;
        }
        let running = snaps.iter().filter(|s| s.running).count();
        let pill_txt = if running > 0 {
            if ui_lang().is_en() {
                format!("{} task running", running)
            } else {
                format!("{} görev çalışıyor", running)
            }
        } else if ui_lang().is_en() {
            format!("Background Tasks ({})", snaps.len())
        } else {
            format!("Arka Plan Görevleri ({})", snaps.len())
        };
        self.pill_lbl.set_text(&pill_txt);
        self.pill_btn.set_visible(true);
        if running > 0 {
            self.pill_btn.add_css_class("running");
        } else {
            self.pill_btn.remove_css_class("running");
        }

        if !self.drawer_box.is_visible() {
            return;
        }

        clear_box(&self.task_list_box);
        let sel_id = self
            .selected_task_id
            .get()
            .filter(|id| snaps.iter().any(|s| s.id == *id))
            .unwrap_or(snaps[0].id);
        self.selected_task_id.set(Some(sel_id));

        for s in &snaps {
            let state_tag = if s.running {
                t("Çalışıyor", "Running")
            } else if s.exit_code == Some(0) {
                t("Tamam", "Done")
            } else {
                t("Hata", "Failed")
            };
            let btn = Button::with_label(&format!(
                "{} · {} ({}s)",
                clip_text(&s.title, 22),
                state_tag,
                s.elapsed_secs
            ));
            btn.add_css_class("blazeai-chip-toggle");
            if s.id == sel_id {
                btn.add_css_class("active");
            }
            let me = self.clone();
            let tid = s.id;
            btn.connect_clicked(move |_| {
                me.selected_task_id.set(Some(tid));
                me.refresh_from_registry();
            });
            self.task_list_box.append(&btn);
        }

        if let Some(active) = snaps.iter().find(|s| s.id == sel_id) {
            self.cmd_header_lbl
                .set_text(&format!("$ {}  ({})", active.command, active.cwd));
            let body = if active.output_lines.is_empty() {
                t("Çıktı bekleniyor...", "Waiting for output...").to_string()
            } else {
                active.output_lines.join("\n")
            };
            self.output_lbl.set_text(&body);
            self.stop_btn.set_visible(active.running);
        }
    }
}

// =============================================================================
// 4. Interactive /grill-me Clickable Question Card
// =============================================================================

pub fn build_grill_question_card(
    card: &GrillQuestionCard,
    on_submit: Rc<dyn Fn(String)>,
) -> GtkBox {
    let box_root = GtkBox::new(Orientation::Vertical, 10);
    box_root.add_css_class("blazeai-grill-card");

    let hdr = Label::new(Some(&format!(
        "{} · {}",
        t("Karar Netleştirme", "Decision Interview"),
        card.title
    )));
    hdr.add_css_class("blazeai-msg-speaker");
    configure_wrap_label(&hdr);
    box_root.append(&hdr);

    let selections: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(
        card.questions
            .iter()
            .map(|q| {
                let default_opt = q
                    .options
                    .iter()
                    .find(|o| o.recommended)
                    .or_else(|| q.options.first())
                    .map(|o| o.label.clone())
                    .unwrap_or_default();
                (q.question.clone(), default_opt)
            })
            .collect(),
    ));

    let custom_entries: Rc<RefCell<Vec<Entry>>> = Rc::new(RefCell::new(Vec::new()));

    for (q_idx, q) in card.questions.iter().enumerate() {
        let q_box = GtkBox::new(Orientation::Vertical, 6);
        let q_lbl = Label::new(Some(&format!("{}. {}", q_idx + 1, q.question)));
        q_lbl.add_css_class("blazeai-msg-text");
        configure_wrap_label(&q_lbl);
        q_box.append(&q_lbl);

        let mut group_head: Option<CheckButton> = None;
        for (o_idx, opt) in q.options.iter().enumerate() {
            let text = if opt.recommended {
                format!("{} ({})", opt.label, t("Önerilen", "Recommended"))
            } else {
                opt.label.clone()
            };
            let rb = CheckButton::with_label(&text);
            rb.add_css_class("blazeai-grill-opt");
            if let Some(ref head) = group_head {
                rb.set_group(Some(head));
            } else {
                group_head = Some(rb.clone());
            }
            let is_default = opt.recommended
                || (o_idx == 0 && !q.options.iter().any(|x| x.recommended));
            if is_default {
                rb.set_active(true);
            }
            let sel_ref = selections.clone();
            let lbl_val = opt.label.clone();
            rb.connect_toggled(move |b| {
                if b.is_active() {
                    if let Some(slot) = sel_ref.borrow_mut().get_mut(q_idx) {
                        slot.1 = lbl_val.clone();
                    }
                }
            });
            q_box.append(&rb);
        }

        let custom_entry = Entry::new();
        custom_entry.set_placeholder_text(Some(t(
            "Diğer / kendi cevabını yaz (isteğe bağlı)...",
            "Other / write your own answer (optional)...",
        )));
        custom_entries.borrow_mut().push(custom_entry.clone());
        q_box.append(&custom_entry);
        box_root.append(&q_box);
    }

    let submit_btn = Button::with_label(t(
        "Seçimleri Gönder ve Devam Et",
        "Submit Choices & Continue",
    ));
    submit_btn.add_css_class("companion-reset-btn");
    submit_btn.set_halign(gtk4::Align::Start);

    let sel_c = selections.clone();
    let cust_c = custom_entries.clone();
    let card_title = card.title.clone();
    submit_btn.connect_clicked(move |btn| {
        let mut lines = Vec::new();
        lines.push(if ui_lang().is_en() {
            format!("My choices for \"{}\":", card_title)
        } else {
            format!("\"{}\" için seçimlerim:", card_title)
        });
        let sels = sel_c.borrow();
        let entries = cust_c.borrow();
        for (i, (q, chosen)) in sels.iter().enumerate() {
            let custom_txt = entries
                .get(i)
                .map(|e| e.text().trim().to_string())
                .unwrap_or_default();
            let final_ans = if !custom_txt.is_empty() {
                custom_txt
            } else {
                chosen.clone()
            };
            lines.push(format!("- {}: {}", q, final_ans));
        }
        btn.set_sensitive(false);
        btn.set_label(t("Seçimler gönderildi", "Choices submitted"));
        on_submit(lines.join("\n"));
    });
    box_root.append(&submit_btn);

    box_root
}

// =============================================================================
// 5. Option-A Subtle Character Learning Badges (Automatic + 1-Click Undo)
// =============================================================================

pub fn build_character_learning_badges(
    badges: &[CharacterLearnedBadge],
    fluid_cloud: FluidCloud,
) -> Option<GtkBox> {
    if badges.is_empty() {
        return None;
    }
    let wrap = GtkBox::new(Orientation::Vertical, 4);
    for badge in badges {
        let row = GtkBox::new(Orientation::Horizontal, 8);
        row.add_css_class("blazeai-learn-badge");

        let verb = if badge.kind == "skill" {
            t("yeni yetenek öğrendi", "learned a new skill")
        } else {
            t("bunu öğrendi", "learned this")
        };
        let lbl = Label::new(Some(&format!(
            "{} {}: {}",
            badge.character_name,
            verb,
            clip_text(&badge.summary, 110)
        )));
        lbl.add_css_class("blazeai-learn-badge-text");
        configure_wrap_label(&lbl);
        row.append(&lbl);

        let undo_btn = Button::with_label(t("Geri Al", "Undo"));
        undo_btn.add_css_class("blazeai-chip-toggle");
        undo_btn.set_valign(gtk4::Align::Center);
        if badge.undone {
            undo_btn.set_sensitive(false);
            undo_btn.set_label(t("Geri alındı", "Undone"));
        }

        let badge_c = badge.clone();
        let lbl_c = lbl.clone();
        let cloud_c = fluid_cloud.clone();
        undo_btn.connect_clicked(move |btn| {
            let store = CharacterBrainStore::open_default();
            match store.undo_learning_badge(&badge_c) {
                Ok(_) => {
                    btn.set_sensitive(false);
                    btn.set_label(t("Geri alındı", "Undone"));
                    lbl_c.set_text(t(
                        "Karakter beyninden kaldırıldı",
                        "Removed from character brain",
                    ));
                    cloud_c.pulse(
                        t("Öğrenme kaydı geri alındı", "Learning entry undone"),
                        FluidCloudTone::Info,
                        false,
                    );
                }
                Err(_) => {
                    cloud_c.pulse(
                        t("Kayıt kaldırılamadı", "Could not remove entry"),
                        FluidCloudTone::Warning,
                        false,
                    );
                }
            }
        });
        row.append(&undo_btn);
        wrap.append(&row);
    }
    Some(wrap)
}

// =============================================================================
// 6. Per-Message Compact Changed Files Preview Expander
// =============================================================================

pub fn build_turn_changed_files_widget(diffs: &[ChangedFileDiff]) -> Option<GtkBox> {
    if diffs.is_empty() {
        return None;
    }
    let total_add: usize = diffs.iter().map(|d| d.added).sum();
    let total_rem: usize = diffs.iter().map(|d| d.removed).sum();
    let title = if ui_lang().is_en() {
        format!(
            "{} files changed (+{} -{})",
            diffs.len(),
            total_add,
            total_rem
        )
    } else {
        format!(
            "{} dosya değişti (+{} -{})",
            diffs.len(),
            total_add,
            total_rem
        )
    };
    let box_root = GtkBox::new(Orientation::Vertical, 4);
    let exp = Expander::new(Some(&title));
    exp.add_css_class("blazeai-diff-expander");
    let inner = GtkBox::new(Orientation::Vertical, 6);
    for d in diffs {
        let f_hdr = Label::new(Some(&format!(
            "{}  (+{} -{})",
            d.path, d.added, d.removed
        )));
        f_hdr.add_css_class("blazeai-msg-speaker");
        f_hdr.set_halign(gtk4::Align::Start);
        inner.append(&f_hdr);

        let code_box = GtkBox::new(Orientation::Vertical, 1);
        code_box.add_css_class("blazeai-diff-code-box");
        for line in d.unified_diff.lines().take(60) {
            let l = Label::new(Some(line));
            l.set_halign(gtk4::Align::Start);
            l.set_xalign(0.0);
            l.add_css_class("blazeai-diff-line");
            if line.starts_with('+') && !line.starts_with("+++") {
                l.add_css_class("blazeai-diff-add");
            } else if line.starts_with('-') && !line.starts_with("---") {
                l.add_css_class("blazeai-diff-del");
            } else if line.starts_with("@@") {
                l.add_css_class("blazeai-diff-hunk");
            }
            code_box.append(&l);
        }
        inner.append(&code_box);
    }
    exp.set_child(Some(&inner));
    box_root.append(&exp);
    Some(box_root)
}

// =============================================================================
// 7. Blaze Cyber Security Audit Cards & Inline HITL VM PoC Approval Cards
// =============================================================================

pub fn cyber_severity_css_class(severity: &str) -> &'static str {
    match severity.trim().to_ascii_lowercase().as_str() {
        "critical" | "kritik" => "cyber-sev-critical",
        "high" | "yuksek" | "yüksek" => "cyber-sev-high",
        "medium" | "orta" => "cyber-sev-medium",
        "low" | "dusuk" | "düşük" => "cyber-sev-low",
        _ => "cyber-sev-info",
    }
}

pub fn cyber_verification_css_class(status: CyberVerificationStatus) -> &'static str {
    match status {
        CyberVerificationStatus::Confirmed => "cyber-status-confirmed",
        CyberVerificationStatus::Hypothesis => "cyber-status-hypothesis",
        CyberVerificationStatus::FalsePositive => "cyber-status-false-positive",
    }
}

pub fn build_run_approved_poc_request(run_dir: &Path, poc: &ProposedVmPoc) -> serde_json::Value {
    serde_json::json!({
        "action": "run_approved_poc",
        "run_dir": run_dir.to_string_lossy(),
        "language": poc.language,
        "script": poc.script,
        "timeout_secs": poc.timeout_secs.clamp(1, 30),
        "approved_by_user": true,
    })
}

pub fn build_vm_poc_approval_card(
    finding_id: &str,
    poc: &ProposedVmPoc,
    fluid_cloud: FluidCloud,
) -> GtkBox {
    let card = GtkBox::new(Orientation::Vertical, 6);
    card.add_css_class("blazeai-proposal-card");
    card.add_css_class("cyber-poc-card");

    let clamped_timeout = poc.timeout_secs.clamp(1, 30);
    let hdr = Label::new(Some(&format!(
        "{}: {} ({}, {}s)",
        t("İzole VM PoC Doğrulaması", "Isolated VM PoC Verification"),
        finding_id,
        poc.language,
        clamped_timeout
    )));
    hdr.add_css_class("blazeai-msg-speaker");
    configure_wrap_label(&hdr);
    card.append(&hdr);

    let safety_note = Label::new(Some(t(
        "Yalnızca çevrimdışı QEMU anlık görüntüsü içinde çalışır; tamamlandıktan sonra cyber_clean noktasına geri döndürülür. Ana sisteme dokunmaz.",
        "Runs strictly inside an offline disposable QEMU snapshot and rolls back to cyber_clean afterward. Host filesystem is untouched.",
    )));
    safety_note.add_css_class("blazeai-msg-note");
    configure_wrap_label(&safety_note);
    card.append(&safety_note);

    let script_lbl = Label::new(Some(&clip_text(&poc.script, 1400)));
    script_lbl.add_css_class("blazeai-proposal-code");
    configure_wrap_label(&script_lbl);
    script_lbl.set_selectable(true);
    card.append(&script_lbl);

    if !poc.expected_signal.trim().is_empty() {
        let sig_lbl = Label::new(Some(&format!(
            "{}: {}",
            t("Beklenen Sinyal", "Expected Signal"),
            poc.expected_signal
        )));
        sig_lbl.add_css_class("studio-kbd-hint");
        configure_wrap_label(&sig_lbl);
        card.append(&sig_lbl);
    }

    let result_lbl = Label::new(None);
    result_lbl.add_css_class("blazeai-proposal-code");
    configure_wrap_label(&result_lbl);
    result_lbl.set_selectable(true);
    result_lbl.set_visible(false);

    let btn_row = GtkBox::new(Orientation::Horizontal, 6);
    let verify_btn = Button::with_label(t("İzole VM'de Doğrula", "Verify in Isolated VM"));
    verify_btn.add_css_class("studio-accent-btn");

    let bridge_opt = resolve_cyber_qemu_bridge_bin();
    if bridge_opt.is_none() {
        verify_btn.set_sensitive(false);
        verify_btn.set_tooltip_text(Some(t(
            "blaze-cyber-qemu-bridge ikilisi sistemde bulunamadı",
            "blaze-cyber-qemu-bridge binary not found on system",
        )));
        result_lbl.set_text(t(
            "QEMU köprüsü (/usr/libexec/blaze-cyber-qemu-bridge) bulunamadığı için VM doğrulaması devre dışı.",
            "VM verification is disabled because /usr/libexec/blaze-cyber-qemu-bridge was not found.",
        ));
        result_lbl.set_visible(true);
    }
    btn_row.append(&verify_btn);

    let copy_btn = Button::with_label(t("Betiği Kopyala", "Copy Script"));
    copy_btn.add_css_class("blazeai-chip-toggle");
    {
        let script_cp = poc.script.clone();
        let cl_cp = fluid_cloud.clone();
        copy_btn.connect_clicked(move |_| {
            if let Some(display) = gdk::Display::default() {
                display.clipboard().set_text(&script_cp);
            }
            cl_cp.pulse(
                t("PoC betiği panoya kopyalandı", "PoC script copied to clipboard"),
                FluidCloudTone::Info,
                false,
            );
        });
    }
    btn_row.append(&copy_btn);

    let reject_btn = Button::with_label(t("Reddet", "Reject"));
    reject_btn.add_css_class("blazeai-chip-toggle");
    {
        let v_ref = verify_btn.clone();
        let c_ref = card.clone();
        reject_btn.connect_clicked(move |_| {
            v_ref.set_sensitive(false);
            c_ref.set_visible(false);
        });
    }
    btn_row.append(&reject_btn);
    card.append(&btn_row);
    card.append(&result_lbl);

    if let Some(bridge_bin) = bridge_opt {
        let poc_c = poc.clone();
        let res_l = result_lbl.clone();
        let cl_c = fluid_cloud;
        let rej_c = reject_btn;
        verify_btn.connect_clicked(move |btn| {
            let Some(run_dir) = discover_active_qemu_run_dir() else {
                res_l.set_text(t(
                    "Aktif izole QEMU VM bulunamadı. Ayarlar > Siber Güvenlik sekmesinden VM Başlat'a tıklayın.",
                    "No active isolated QEMU VM found. Click Start VM in Settings > Cyber Security first.",
                ));
                res_l.set_visible(true);
                cl_c.pulse(
                    t("Aktif QEMU VM çalışmıyor", "No active QEMU VM running"),
                    FluidCloudTone::Warning,
                    false,
                );
                return;
            };

            btn.set_sensitive(false);
            btn.set_label(t("VM'de Çalıştırılıyor...", "Running in VM..."));
            res_l.set_text(t(
                "Anlık görüntü doğrulaması ve cyber_clean geri yüklemesi yürütülüyor...",
                "Running snapshot verification and cyber_clean rollback...",
            ));
            res_l.set_visible(true);

            let req = build_run_approved_poc_request(&run_dir, &poc_c);
            let wait_secs = clamped_timeout + 75;
            let bin_c = bridge_bin.clone();
            let (tx, rx) = async_channel::bounded::<Result<serde_json::Value, String>>(1);
            std::thread::spawn(move || {
                let _ = tx.send_blocking(invoke_qemu_bridge_json(&bin_c, &req, wait_secs));
            });

            let btn_u = btn.clone();
            let res_u = res_l.clone();
            let cl_u = cl_c.clone();
            let rej_u = rej_c.clone();
            glib::spawn_future_local(async move {
                match rx.recv().await {
                    Ok(Ok(val)) => {
                        let exitcode = val.get("exitcode").and_then(|v| v.as_i64()).unwrap_or(-1);
                        let restored = val
                            .get("snapshot_restored")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        let stdout_raw = val.get("stdout").and_then(|v| v.as_str()).unwrap_or("");
                        let stderr_raw = val.get("stderr").and_then(|v| v.as_str()).unwrap_or("");
                        let out_clean = redact_sensitive_diagnostics(stdout_raw);
                        let err_clean = redact_sensitive_diagnostics(stderr_raw);
                        let mut lines = vec![format!(
                            "exitcode={} · snapshot_restored={}",
                            exitcode, restored
                        )];
                        if !out_clean.trim().is_empty() {
                            lines.push(format!("stdout:\n{}", clip_text(out_clean.trim(), 700)));
                        }
                        if !err_clean.trim().is_empty() {
                            lines.push(format!("stderr:\n{}", clip_text(err_clean.trim(), 400)));
                        }
                        res_u.set_text(&lines.join("\n"));
                        res_u.set_visible(true);
                        btn_u.set_label(if exitcode == 0 {
                            t("VM'de Doğrulandı", "Verified in VM")
                        } else {
                            t("PoC Tamamlandı", "PoC Completed")
                        });
                        rej_u.set_visible(false);
                        cl_u.pulse(
                            t(
                                "VM PoC tamamlandı ve cyber_clean geri yüklendi",
                                "VM PoC finished and cyber_clean restored",
                            ),
                            if exitcode == 0 {
                                FluidCloudTone::Success
                            } else {
                                FluidCloudTone::Info
                            },
                            false,
                        );
                    }
                    Ok(Err(err)) => {
                        btn_u.set_sensitive(true);
                        btn_u.set_label(t("İzole VM'de Doğrula", "Verify in Isolated VM"));
                        let clean_err = redact_sensitive_diagnostics(&err);
                        res_u.set_text(&clip_text(&clean_err, 500));
                        res_u.set_visible(true);
                        cl_u.pulse(
                            t("VM PoC başarısız oldu", "VM PoC failed"),
                            FluidCloudTone::Danger,
                            false,
                        );
                    }
                    Err(_) => {
                        btn_u.set_sensitive(true);
                        btn_u.set_label(t("İzole VM'de Doğrula", "Verify in Isolated VM"));
                    }
                }
            });
        });
    }

    card
}

pub fn build_cyber_finding_card(finding: &CyberFinding, fluid_cloud: FluidCloud) -> GtkBox {
    let card = GtkBox::new(Orientation::Vertical, 6);
    card.add_css_class("blazeai-plan-card");
    card.add_css_class("cyber-finding-card");

    let top = GtkBox::new(Orientation::Horizontal, 6);
    let id_lbl = Label::new(Some(&finding.finding_id));
    id_lbl.add_css_class("studio-kbd-hint");
    top.append(&id_lbl);

    let sev_lbl = Label::new(Some(&finding.severity.to_ascii_uppercase()));
    sev_lbl.add_css_class("cyber-badge");
    sev_lbl.add_css_class(cyber_severity_css_class(&finding.severity));
    top.append(&sev_lbl);

    let status_lbl = Label::new(Some(&format!(
        "{} ({}%)",
        finding.verification_status.localized_label(),
        (finding.confidence.clamp(0.0, 1.0) * 100.0).round() as u32
    )));
    status_lbl.add_css_class("cyber-badge");
    status_lbl.add_css_class(cyber_verification_css_class(finding.verification_status));
    top.append(&status_lbl);

    if !finding.category.trim().is_empty() {
        let cat_lbl = Label::new(Some(&finding.category));
        cat_lbl.add_css_class("studio-kbd-hint");
        cat_lbl.set_hexpand(true);
        cat_lbl.set_halign(gtk4::Align::End);
        cat_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        top.append(&cat_lbl);
    }
    card.append(&top);

    let title_lbl = Label::new(Some(&finding.title));
    title_lbl.add_css_class("blazeai-msg-speaker");
    configure_wrap_label(&title_lbl);
    card.append(&title_lbl);

    if !finding.affected_target.trim().is_empty() {
        let target_lbl = Label::new(Some(&format!(
            "{}: {}",
            t("Hedef", "Target"),
            finding.affected_target
        )));
        target_lbl.add_css_class("studio-kbd-hint");
        configure_wrap_label(&target_lbl);
        target_lbl.set_selectable(true);
        card.append(&target_lbl);
    }

    if !finding.contradictions.is_empty() {
        let c_lbl = Label::new(Some(&format!(
            "{}: {}",
            t("Çelişki / Doğrulama Notu", "Contradiction / Verifier Note"),
            finding.contradictions.join(" | ")
        )));
        c_lbl.add_css_class("blazeai-msg-note");
        configure_wrap_label(&c_lbl);
        card.append(&c_lbl);
    }

    let ev_title = if ui_lang().is_en() {
        format!("Verified Evidence ({})", finding.evidence.len())
    } else {
        format!("Doğrulanmış Kanıtlar ({})", finding.evidence.len())
    };
    let ev_exp = Expander::new(Some(&ev_title));
    let ev_box = GtkBox::new(Orientation::Vertical, 4);
    if finding.evidence.is_empty() {
        let none_lbl = Label::new(Some(t(
            "Doğrulanmış kanıt kaydı bulunmuyor (hipotez).",
            "No verified evidence artifact recorded (hypothesis).",
        )));
        none_lbl.add_css_class("blazeai-msg-note");
        configure_wrap_label(&none_lbl);
        ev_box.append(&none_lbl);
    } else {
        for ev in &finding.evidence {
            let row = GtkBox::new(Orientation::Vertical, 2);
            row.add_css_class("blazeai-step-row");
            let meta = Label::new(Some(&format!(
                "{} · {} · sha256:{}",
                ev.artifact_id, ev.kind, ev.sha256_prefix
            )));
            meta.add_css_class("studio-kbd-hint");
            configure_wrap_label(&meta);
            row.append(&meta);

            if !ev.excerpt.trim().is_empty() {
                let ex_lbl = Label::new(Some(&clip_text(&ev.excerpt, 360)));
                ex_lbl.add_css_class("blazeai-proposal-code");
                configure_wrap_label(&ex_lbl);
                ex_lbl.set_selectable(true);
                row.append(&ex_lbl);
            }
            ev_box.append(&row);
        }
    }
    ev_exp.set_child(Some(&ev_box));
    card.append(&ev_exp);

    if !finding.reproduction_steps.is_empty() {
        let rep_exp = Expander::new(Some(&format!(
            "{} ({})",
            t("Yeniden Üretim Adımları", "Reproduction Steps"),
            finding.reproduction_steps.len()
        )));
        let rep_box = GtkBox::new(Orientation::Vertical, 3);
        for (idx, step) in finding.reproduction_steps.iter().enumerate() {
            let s_lbl = Label::new(Some(&format!("{}. {}", idx + 1, step)));
            s_lbl.add_css_class("blazeai-msg-note");
            configure_wrap_label(&s_lbl);
            rep_box.append(&s_lbl);
        }
        rep_exp.set_child(Some(&rep_box));
        card.append(&rep_exp);
    }

    if !finding.recommended_fix.trim().is_empty() {
        let fix_lbl = Label::new(Some(&format!(
            "{}: {}",
            t("Önerilen Düzeltme", "Recommended Fix"),
            finding.recommended_fix
        )));
        fix_lbl.add_css_class("blazeai-msg-text");
        configure_wrap_label(&fix_lbl);
        fix_lbl.set_selectable(true);
        card.append(&fix_lbl);
    }

    if let Some(ref poc) = finding.proposed_vm_poc {
        card.append(&build_vm_poc_approval_card(
            &finding.finding_id,
            poc,
            fluid_cloud,
        ));
    }

    card
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cyber_engine::{CyberVerificationStatus, ProposedVmPoc};
    use std::path::Path;

    #[test]
    fn build_run_approved_poc_request_enforces_hitl_approval_and_timeout_bounds() {
        let poc = ProposedVmPoc {
            language: "sh".to_string(),
            script: "id && getenforce".to_string(),
            expected_signal: "Enforcing".to_string(),
            timeout_secs: 999,
        };
        let req = build_run_approved_poc_request(Path::new("/tmp/blaze_cyber_vm_test"), &poc);
        assert_eq!(req["action"], "run_approved_poc");
        assert_eq!(req["run_dir"], "/tmp/blaze_cyber_vm_test");
        assert_eq!(req["language"], "sh");
        assert_eq!(req["script"], "id && getenforce");
        assert_eq!(req["timeout_secs"], 30);
        assert_eq!(req["approved_by_user"], true);
    }

    #[test]
    fn cyber_finding_severity_class_maps_known_levels() {
        assert_eq!(cyber_severity_css_class("CRITICAL"), "cyber-sev-critical");
        assert_eq!(cyber_severity_css_class("high"), "cyber-sev-high");
        assert_eq!(cyber_severity_css_class("Medium"), "cyber-sev-medium");
        assert_eq!(cyber_severity_css_class("low"), "cyber-sev-low");
        assert_eq!(cyber_severity_css_class("info"), "cyber-sev-info");
        assert_eq!(
            cyber_verification_css_class(CyberVerificationStatus::Confirmed),
            "cyber-status-confirmed"
        );
        assert_eq!(
            cyber_verification_css_class(CyberVerificationStatus::Hypothesis),
            "cyber-status-hypothesis"
        );
        assert_eq!(
            cyber_verification_css_class(CyberVerificationStatus::FalsePositive),
            "cyber-status-false-positive"
        );
    }
}

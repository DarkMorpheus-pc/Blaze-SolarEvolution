// ==============================================================================
// SolarUI Omnibar & BlazeAI Vector Companion
// - Side-by-side two-pane layout (1040x520 expanded / 680x492 collapsed)
// - Left pane: Persephone/Köz Cairo vector companion + BlazeAI local-memory chat
// - Right pane: Instant Math, Unit/Currency/Crypto, Clipboard, Process, Apps
// ==============================================================================

use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Box as GtkBox, Button, CheckButton, DropDown, Entry, EventControllerKey,
    EventControllerMotion, Expander, FileDialog, GestureClick, Grid, IconTheme, Image, Label,
    ListBox, ListBoxRow, Orientation, PasswordEntry, Picture, Popover, ProgressBar, Revealer,
    RevealerTransitionType, ScrolledWindow, Separator, Stack, StringList, ToggleButton, Window,
    WindowHandle,
};
use solar_common::{
    refresh_ui_lang, t, ui_lang, AgentPermissionMode, AiBrainMode, BlazeAiProvider,
    ChatParticipant, CompanionCharacter, CompanionExpression, CyberExecutionProfile,
    CyberQemuTargetMode, CyberTargetScope, ImageStylePreset, OmnibarConfig, SolarConfig,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::agent_stream::{global_bg_tasks, LiveTurnEvent};
use crate::agent_tools::{apply_approved_file_proposal, launch_approved_command_in_terminal};
use crate::apps::{scan_desktop_applications, AppInfo};
use crate::blazeai::{
    build_web_search_url, discover_active_qemu_run_dir, dispatch_cyber_studio_turn,
    execute_suggested_action, extract_implicit_personal_facts, extract_user_memory_command,
    migrate_legacy_api_key_if_needed, pick_preferred_live_model, probe_ollama_models,
    probe_provider_models_for_cfg, resolve_dispatch_mode, resolve_group_turn_targets,
    send_chat_completion_with_session_streaming, send_group_participant_turn, AiDispatchMode,
    BlazeAiSecrets, ChatCompletionOutcome, ChatMessage, ChatRole, CyberTurnOutcome,
    LocalMemoryStore, MemoryFact,
};
use crate::brain_store::BrainStore;
use crate::clipboard_media::{
    build_thumbnail_texture, is_supported_image_extension, read_wayland_clipboard_image_bytes,
    stage_image_from_bytes, stage_image_from_file, stage_text_file_from_path, StagedImage,
    StagedTextFile, MAX_ATTACHED_IMAGES,
};
use crate::companion_avatar::{
    build_companion_customizer_popover, build_static_mini_avatar_custom,
    build_static_mini_avatar_for_cfg, build_studio_companion_customizer_popover,
    resolve_character_visuals, CompanionAvatarWidget, CompanionCustomizerCallbacks,
};
use crate::image_gen::{
    generate_studio_image, parse_image_slash_command, wants_image_generation, GeneratedImageItem,
};
use crate::living_flow::{apply_living_flow_theme_dynamic, FluidCloud, FluidCloudTone};
use crate::local_ai::{
    delete_ollama_model, ensure_ollama_serving, find_ollama_binary, install_userspace_ollama,
    is_ollama_serving, pull_ollama_model, HardwareProfile, PullProgress, LOCAL_MODEL_TIERS,
};
use crate::prompt_enhancer::expand_user_draft_visibly;
use crate::studio_agent_ui::{
    build_character_learning_badges, build_cyber_finding_card, build_grill_question_card,
    build_turn_changed_files_widget, LiveTurnStreamPanel, StudioBgTasksDrawer, StudioDiffDrawer,
};
use crate::studio_theme::{build_studio_brand_mark, LiveStudioCssManager};
use crate::studio_views::{
    active_project_label_i18n, build_group_participant_popover, build_studio_agents_view,
    build_studio_character_popover, build_studio_models_view, build_studio_plugins_view,
    build_studio_providers_view, build_studio_theme_view, build_studio_usage_view,
    cyber_character_locked_tooltip, cyber_mode_banner_copy, effective_companion_subtitle_i18n,
    effective_companion_summary_i18n, filter_cyber_group_characters, hardware_profile_summary,
    local_tier_desc, local_tier_label, open_studio_command_palette, open_studio_settings_modal,
    permission_mode_description, permission_mode_title, provider_display_name, voice_profile_tone,
    CommandPaletteCallbacks, StudioNavHistory, StudioViewId,
};
use crate::subagent_router::parse_brain_slash_command;
use crate::voice_pipeline::{
    capture_wayland_screen_for_vision, install_turkish_tts_pack, install_whisper_stt_model,
    launch_install_whisper_cpp_in_terminal, resolve_voice_profile, ActiveRecording,
    VisionAttachment, VoicePackStatus, VoiceSpeaker, VOICE_PROFILES,
};
use crate::voice_stage::{VoiceStageCallbacks, VoiceStageHandle};
use crate::workspace_agent::{
    available_slash_commands, compute_file_diff, extract_grill_cards_from_reply,
    list_workspace_files_for_mention, parse_slash_invocation, ParsedSlashInvocation,
    SlashCommandDef,
};

static OMNIBAR_REBUILDING_FOR_LANG: AtomicBool = AtomicBool::new(false);

pub const OMNIBAR_OPEN_WIDTH: i32 = 1040;
pub const OMNIBAR_OPEN_HEIGHT: i32 = 520;
pub const OMNIBAR_COLLAPSED_WIDTH: i32 = 680;
pub const OMNIBAR_COLLAPSED_HEIGHT: i32 = 492;
pub const OMNIBAR_STUDIO_WIDTH: i32 = 1180;
pub const OMNIBAR_STUDIO_HEIGHT: i32 = 740;

pub fn generate_omnibar_extra_css(cfg: &solar_common::BlazeAppearanceConfig) -> String {
    let tk = solar_common::resolve_theme_tokens(cfg);
    let card_border = if tk.is_light && !tk.is_glass {
        "transparent".to_string()
    } else {
        tk.border_subtle.clone()
    };
    let card_shadow = if tk.is_glass {
        format!("{}, {}", tk.glass_top_highlight, tk.shadow_modal)
    } else {
        tk.shadow_modal.clone()
    };
    let r_win = tk.radius_window;
    let r_card = tk.radius_card;
    let r_ctrl = tk.radius_control;
    let r_inner = tk.radius_inner;
    format!(
        r#"
    .omnibar-card {{
        background-color: {shell_bg};
        background-image: none;
        border: 1px solid {border_default};
        border-radius: {r_win}px;
        padding: 0px;
        box-shadow: {card_shadow};
    }}

    .omnibar-left-pane {{
        background-color: {canvas_bg};
        background-image: none;
        border-right: 1px solid {border_subtle};
        border-top-left-radius: {r_win}px;
        border-bottom-left-radius: {r_win}px;
        padding: 16px;
    }}

    .omnibar-right-pane {{
        background-color: transparent;
        padding: 16px 20px;
    }}

    .omnibar-header {{
        margin-bottom: 12px;
    }}

    .omnibar-header-icon {{
        color: {tm};
        -gtk-icon-size: 16px;
    }}

    .omnibar-brand-title {{
        color: {tp};
        font-size: 14px;
        font-weight: 600;
        letter-spacing: -0.1px;
    }}

    .omnibar-brand-sub {{
        color: {tm};
        font-size: 12px;
        font-weight: 400;
        letter-spacing: 0px;
    }}

    .companion-name-title {{
        color: {tp};
        font-size: 14px;
        font-weight: 600;
        letter-spacing: -0.1px;
    }}

    .companion-archetype-sub {{
        color: {tm};
        font-size: 12px;
        font-weight: 400;
        letter-spacing: 0px;
    }}

    .model-pill-btn {{
        background-color: {surface_bg};
        background-image: none;
        color: {tp};
        border: 1px solid {border_default};
        border-radius: {r_ctrl}px;
        padding: 4px 10px;
        min-height: 26px;
        font-size: 12px;
        font-weight: 500;
        letter-spacing: 0px;
        box-shadow: none;
        transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    border-color 150ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    .model-pill-btn:hover {{
        background-color: {hover_bg};
        border-color: {border_strong};
    }}

    .companion-popover-box,
    .blazeai-gear-box {{
        padding: 12px;
    }}

    .companion-section-lbl {{
        color: {ts};
        font-size: 12px;
        font-weight: 500;
        letter-spacing: 0px;
    }}

    .companion-meaning-banner {{
        background-color: {surface_bg};
        border: 1px solid {card_border};
        border-radius: {r_ctrl}px;
        padding: 8px 10px;
        box-shadow: {shadow_card};
    }}

    .companion-banner-title {{
        color: {tp};
        font-size: 13px;
        font-weight: 600;
        letter-spacing: 0px;
    }}

    .companion-banner-desc {{
        color: {ts};
        font-size: 12px;
        font-weight: 400;
        letter-spacing: 0px;
    }}

    .companion-opt-btn {{
        background-color: {surface_bg};
        background-image: none;
        border: 1px solid {border_subtle};
        border-radius: {r_ctrl}px;
        padding: 6px 4px;
        min-width: 64px;
        box-shadow: none;
        transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    border-color 150ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    .companion-opt-btn:hover {{
        background-color: {hover_bg};
        border-color: {border_strong};
    }}

    .companion-opt-btn.companion-opt-active {{
        background-color: {accent_soft};
        border-color: {accent_border};
    }}

    .companion-opt-lbl {{
        color: {ts};
        font-size: 11px;
        font-weight: 400;
        letter-spacing: 0px;
    }}

    .companion-color-btn {{
        background-color: transparent;
        background-image: none;
        border: 2px solid transparent;
        border-radius: 999px;
        min-width: 30px;
        min-height: 30px;
        padding: 2px;
        box-shadow: none;
    }}

    .companion-color-btn:hover {{
        background-color: {hover_bg};
    }}

    .companion-color-btn.companion-color-active {{
        border-color: {accent};
        background-color: {accent_soft};
    }}

    .companion-reset-btn {{
        background-color: {raised_bg};
        background-image: none;
        color: {tp};
        border: 1px solid {border_default};
        border-radius: {r_ctrl}px;
        padding: 6px 10px;
        min-height: 32px;
        font-size: 12px;
        font-weight: 500;
        box-shadow: none;
    }}

    .companion-reset-btn:hover {{
        background-color: {hover_bg};
    }}

    .blazeai-chat-scroll {{
        background-color: {canvas_bg};
        border: 1px solid {border_subtle};
        border-radius: {r_card}px;
        padding: 8px;
    }}

    .blazeai-empty-card {{
        background-color: {surface_bg};
        border: 1px solid {card_border};
        border-radius: {r_card}px;
        padding: 12px;
        box-shadow: {shadow_card};
    }}

    .blazeai-msg-user {{
        background-color: {raised_bg};
        border: 1px solid {border_subtle};
        border-radius: {r_card}px;
        padding: 10px 12px;
    }}

    .blazeai-msg-assistant {{
        background-color: {surface_bg};
        border: 1px solid {card_border};
        border-radius: {r_card}px;
        padding: 10px 12px;
        box-shadow: {shadow_card};
    }}

    .blazeai-msg-speaker {{
        color: {tp};
        font-size: 12px;
        font-weight: 600;
        letter-spacing: 0px;
    }}

    .blazeai-msg-text {{
        color: {tp};
        font-size: 13px;
        font-weight: 400;
        letter-spacing: 0px;
    }}

    .blazeai-msg-note {{
        color: {tm};
        font-size: 12px;
        font-weight: 400;
        padding: 4px 8px;
        letter-spacing: 0px;
    }}

    .blazeai-copy-btn {{
        background-color: transparent;
        background-image: none;
        color: {tm};
        border: 1px solid transparent;
        border-radius: {r_inner}px;
        min-width: 24px;
        min-height: 24px;
        padding: 0px;
        box-shadow: none;
    }}

    .blazeai-tool-bar {{
        padding: 2px 0px;
    }}

    .blazeai-chip-toggle {{
        background-color: {surface_bg};
        background-image: none;
        color: {ts};
        border: 1px solid {border_subtle};
        border-radius: {r_ctrl}px;
        padding: 2px 8px;
        min-height: 26px;
        font-size: 11px;
        font-weight: 500;
        box-shadow: none;
    }}

    .blazeai-chip-toggle:hover {{
        background-color: {hover_bg};
        color: {tp};
    }}

    .blazeai-chip-toggle:checked,
    .blazeai-mic-active {{
        background-color: {accent_soft};
        border-color: {accent_border};
        color: {accent};
    }}

    .blazeai-vision-badge {{
        background-color: {surface_bg};
        border: 1px solid {accent_border};
        border-radius: {r_ctrl}px;
        padding: 4px 8px;
    }}

    .blazeai-proposal-card {{
        background-color: {surface_bg};
        border: 1px solid {accent_border};
        border-radius: {r_ctrl}px;
        padding: 8px;
        margin-top: 4px;
        box-shadow: {shadow_card};
    }}

    .blazeai-proposal-code {{
        color: {ts};
        font-family: "JetBrains Mono", monospace;
        font-size: 11px;
    }}

    .blazeai-local-card {{
        background-color: {surface_bg};
        border: 1px solid {card_border};
        border-radius: {r_card}px;
        padding: 8px 10px;
        box-shadow: {shadow_card};
    }}

    .blazeai-local-rec-badge {{
        background-color: {accent_soft};
        color: {accent};
        border: 1px solid {accent_border};
        border-radius: {r_inner}px;
        padding: 2px 6px;
        font-size: 10px;
        font-weight: 600;
    }}

    .blazeai-tab-btn {{
        background-color: {surface_bg};
        background-image: none;
        color: {ts};
        border: 1px solid {border_subtle};
        border-radius: {r_ctrl}px;
        padding: 4px 8px;
        min-height: 28px;
        font-size: 11px;
        font-weight: 500;
        box-shadow: none;
    }}

    .blazeai-tab-btn.blazeai-tab-active {{
        background-color: {accent_soft};
        border-color: {accent_border};
        color: {tp};
    }}

    .blazeai-copy-btn:hover {{
        background-color: {hover_bg};
        color: {tp};
    }}

    .blazeai-action-chip {{
        background-color: {raised_bg};
        background-image: none;
        color: {tp};
        border: 1px solid {border_default};
        border-radius: {r_inner}px;
        padding: 4px 10px;
        min-height: 26px;
        font-size: 12px;
        font-weight: 500;
        box-shadow: none;
    }}

    .blazeai-action-chip:hover {{
        background-color: {hover_bg};
        border-color: {accent_border};
    }}

    .blazeai-input-wrap {{
        background-color: {input_bg};
        border: 1px solid {border_default};
        border-radius: {r_ctrl}px;
        padding: 2px 6px 2px 10px;
        transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    border-color 150ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    .blazeai-input-wrap:focus-within {{
        background-color: {input_bg};
        border-color: {accent_border};
        outline: none;
    }}

    .blazeai-entry,
    .blazeai-entry > text {{
        background-color: transparent;
        background-image: none;
        border: none;
        outline: none;
        box-shadow: none;
        color: {tp};
        font-size: 13px;
        font-weight: 400;
        padding: 6px 0px;
        min-height: 24px;
        caret-color: {tp};
    }}

    .blazeai-entry:focus,
    .blazeai-entry:focus-within,
    .blazeai-entry > text:focus,
    .blazeai-entry > text:focus-visible {{
        background-color: transparent;
        border: none;
        outline: none;
        box-shadow: none;
    }}

    .blazeai-send-btn {{
        background-color: transparent;
        background-image: none;
        color: {ts};
        border: 1px solid transparent;
        border-radius: {r_inner}px;
        min-width: 30px;
        min-height: 30px;
        padding: 0px;
        box-shadow: none;
    }}

    .blazeai-send-btn:hover {{
        background-color: {hover_bg};
        color: {tp};
    }}

    .blazeai-mem-row {{
        background-color: {surface_bg};
        border: 1px solid {border_subtle};
        border-radius: {r_inner}px;
        padding: 6px 8px;
    }}

    .omnibar-entry {{
        background-color: {input_bg};
        background-image: none;
        color: {tp};
        border: 1px solid {border_default};
        border-radius: {r_ctrl}px;
        font-size: 14px;
        font-weight: 400;
        letter-spacing: 0px;
        font-feature-settings: "tnum";
        padding: 12px 16px;
        margin-bottom: 12px;
        caret-color: {tp};
        box-shadow: none;
        transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    color 150ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    .omnibar-entry > text,
    .omnibar-entry > text:focus,
    .omnibar-entry > text:focus-visible {{
        outline: none;
        border: none;
        box-shadow: none;
    }}

    .omnibar-entry:focus,
    .omnibar-entry:focus-within {{
        background-color: {input_bg};
        border-color: {accent_border};
        outline: none;
        box-shadow: none;
    }}

    .results-list {{
        background-color: transparent;
    }}

    .result-row {{
        background-color: transparent;
        background-image: none;
        border: 1px solid transparent;
        border-left: 2px solid transparent;
        border-radius: {r_ctrl}px;
        padding: 8px 12px;
        margin-bottom: 4px;
        box-shadow: none;
        transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    color 150ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    .result-row:hover {{
        background-color: {hover_bg};
        background-image: none;
        border-color: {border_subtle};
        border-left-color: {border_default};
    }}

    .result-row:selected {{
        background-color: {accent_soft};
        background-image: none;
        border: 1px solid {accent_border};
        border-left: 2px solid {accent};
    }}

    .result-icon-slot {{
        min-width: 24px;
        min-height: 24px;
    }}

    .result-symbolic-icon {{
        color: {ts};
        -gtk-icon-size: 16px;
    }}

    .result-row:selected .result-symbolic-icon {{
        color: {tp};
    }}

    .result-title {{
        color: {tp};
        font-size: 14px;
        font-weight: 500;
        letter-spacing: 0px;
        font-feature-settings: "tnum";
    }}

    .result-subtitle {{
        color: {ts};
        font-size: 12px;
        font-weight: 400;
        letter-spacing: 0px;
        font-feature-settings: "tnum";
    }}

    .result-badge {{
        background-color: {surface_bg};
        color: {tm};
        border: 1px solid {border_subtle};
        border-radius: 4px;
        padding: 2px 8px;
        font-size: 12px;
        font-weight: 400;
        letter-spacing: 0px;
        font-feature-settings: "tnum";
    }}

    .result-row:selected .result-badge {{
        background-color: {raised_bg};
        color: {ts};
        border-color: {border_default};
    }}

    .omnibar-footer {{
        border-top: 1px solid {border_subtle};
        padding-top: 12px;
        margin-top: 8px;
    }}

    .footer-hint-text {{
        color: {tm};
        font-size: 12px;
        font-weight: 400;
        letter-spacing: 0px;
    }}

    .studio-sidebar {{
        background-color: {canvas_bg};
        background-image: none;
        border-right: 1px solid {border_subtle};
        border-top-left-radius: {r_win}px;
        border-bottom-left-radius: {r_win}px;
        padding: 14px 12px;
    }}

    .omnibar-studio-stage {{
        background-color: {canvas_bg};
        background-image: none;
        border-right: none;
        border-top-left-radius: 0px;
        border-bottom-left-radius: 0px;
        border-top-right-radius: {r_win}px;
        border-bottom-right-radius: {r_win}px;
        padding: 16px 28px 20px 28px;
    }}

    .studio-nav-btn {{
        background-color: {surface_bg};
        background-image: none;
        color: {tp};
        border: 1px solid {border_subtle};
        border-radius: {r_ctrl}px;
        padding: 6px 10px;
        min-height: 32px;
        font-size: 12px;
        font-weight: 500;
        box-shadow: none;
    }}

    .studio-nav-btn:hover {{
        background-color: {hover_bg};
        border-color: {border_strong};
    }}

    .studio-hero-title {{
        color: {tp};
        font-size: 22px;
        font-weight: 600;
        letter-spacing: -0.25px;
    }}

    .studio-starter-btn {{
        background-color: {surface_bg};
        background-image: none;
        color: {ts};
        border: 1px solid {card_border};
        border-radius: {r_card}px;
        padding: 8px 12px;
        font-size: 13px;
        box-shadow: {shadow_card};
    }}

    .studio-starter-btn:hover {{
        background-color: {hover_bg};
        border-color: {accent_border};
        color: {tp};
    }}

    .blazeai-composer-card {{
        background-color: {surface_bg};
        border: 1px solid {border_default};
        border-radius: {r_card}px;
        padding: 8px 10px;
        box-shadow: {shadow_card};
        transition: border-color 150ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    .blazeai-composer-card:focus-within {{
        border-color: {accent_border};
    }}

    .blazeai-ctx-pill {{
        background-color: {raised_bg};
        background-image: none;
        color: {ts};
        border: 1px solid {border_subtle};
        border-radius: {r_inner}px;
        padding: 2px 8px;
        min-height: 24px;
        font-size: 11px;
        font-weight: 500;
        box-shadow: none;
    }}

    .blazeai-ctx-pill:hover {{
        background-color: {hover_bg};
        color: {tp};
    }}

    .blazeai-thumb-chip {{
        background-color: {raised_bg};
        border: 1px solid {border_default};
        border-radius: {r_ctrl}px;
        padding: 4px 6px;
    }}

    .blazeai-step-row {{
        background-color: {surface_bg};
        border: 1px solid {border_subtle};
        border-radius: {r_inner}px;
        padding: 5px 8px;
    }}

    .blazeai-plan-card {{
        background-color: {surface_bg};
        border: 1px solid {accent_border};
        border-radius: {r_card}px;
        padding: 10px 12px;
        margin-top: 4px;
        box-shadow: {shadow_card};
    }}
"#,
        shell_bg = tk.shell_bg,
        canvas_bg = tk.canvas_bg,
        surface_bg = tk.surface_bg,
        raised_bg = tk.raised_bg,
        hover_bg = tk.hover_bg,
        input_bg = tk.input_bg,
        tp = tk.text_primary,
        ts = tk.text_secondary,
        tm = tk.text_muted,
        border_subtle = tk.border_subtle,
        border_default = tk.border_default,
        border_strong = tk.border_strong,
        card_border = card_border,
        card_shadow = card_shadow,
        shadow_card = tk.shadow_card,
        accent = tk.accent_hex,
        accent_soft = tk.accent_soft_bg,
        accent_border = tk.accent_border,
        r_win = r_win,
        r_card = r_card,
        r_ctrl = r_ctrl,
        r_inner = r_inner,
    )
}

#[derive(Clone, Debug)]
pub enum OmnibarItemType {
    App(AppInfo),
    Calculation(String, f64),
    Conversion(String, String),
    Clipboard(String, String),
    ProcessKill(u32, String),
    SystemAction(String, String, String),
    WebSearch(String, String),
    AiQuery(String),
}

#[derive(Clone, Debug)]
pub struct OmnibarItem {
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub icon_name: Option<String>,
    pub item_type: OmnibarItemType,
}

pub fn window_dimensions_for_panel_state(panel_open: bool) -> (i32, i32) {
    if panel_open {
        (OMNIBAR_OPEN_WIDTH, OMNIBAR_OPEN_HEIGHT)
    } else {
        (OMNIBAR_COLLAPSED_WIDTH, OMNIBAR_COLLAPSED_HEIGHT)
    }
}

pub fn format_model_chip_label(cfg: &OmnibarConfig) -> String {
    let model = cfg.effective_ai_model();
    let short_model = truncate_chars(&model, 22);
    match cfg.ai_provider {
        BlazeAiProvider::Ollama => format!("Ollama · {}", short_model),
        BlazeAiProvider::OpenAiCompatible => format!("{} · {}", t("Özel", "Custom"), short_model),
        _ => short_model,
    }
}

pub fn format_model_chip_for_state(cfg: &OmnibarConfig, secrets: &BlazeAiSecrets) -> String {
    if cfg.ai_provider.requires_api_key() && !secrets.has_key_for(cfg.ai_provider) {
        t("API anahtarı ekle", "Add API key").to_string()
    } else {
        format_model_chip_label(cfg)
    }
}

pub fn blazeai_placeholder_text(cfg: &OmnibarConfig, secrets: &BlazeAiSecrets) -> &'static str {
    if !cfg.ai_provider.requires_api_key() || secrets.has_key_for(cfg.ai_provider) {
        t(
            "Herhangi bir şey sor, @ dosya, / komut, Ctrl+V görsel",
            "Ask anything, @ file, / command, Ctrl+V image",
        )
    } else {
        t(
            "BlazeAI'a sor (anahtar yoksa web'de arar)",
            "Ask BlazeAI (searches the web if no key is set)",
        )
    }
}

fn slash_command_title(cmd: &SlashCommandDef) -> &str {
    match cmd.command.as_str() {
        "/plan" => t("Plan Oluştur", "Create Plan"),
        "/learn" => t("Kalıcı Öğren", "Learn Permanently"),
        "/browser" => t("Tarayıcı Kontrol (Chrome CDP)", "Browser Control (Chrome CDP)"),
        "/incele" => t("Kod ve Proje İncele", "Inspect Code & Project"),
        "/temizle" => t("Yeni Sohbet", "New Chat"),
        _ => &cmd.title_tr,
    }
}

fn slash_command_desc(cmd: &SlashCommandDef) -> &str {
    match cmd.command.as_str() {
        "/plan" => t(
            "Kodlamadan önce adım adım onaylanabilir uygulama planı çıkarır",
            "Builds a step-by-step approvable implementation plan before coding",
        ),
        "/learn" => t(
            "Kural, tercih veya iş akışını yerel beyin klasörüne kalıcı kaydeder",
            "Saves a rule, preference, or workflow permanently into your local brain folder",
        ),
        "/browser" => t(
            "Google Chrome'da sayfa açar, DOM/konsol hatalarını inceler, ekran görüntüsü alır",
            "Opens pages in Google Chrome, inspects DOM/console errors, and captures screenshots",
        ),
        "/incele" => t(
            "Seçili proje klasörünü ve kaynak kodlarını tarayıp teknik analiz yapar",
            "Scans the active project folder and source files for technical analysis",
        ),
        "/temizle" => t(
            "Mevcut sohbeti arşivleyip temiz yeni sohbet başlatır",
            "Archives the current chat and starts a fresh session",
        ),
        _ if cmd.is_custom => t(
            "Özel beyin komutu (brain/commands)",
            "Custom brain command (brain/commands)",
        ),
        _ => &cmd.description_tr,
    }
}

fn resolve_user_greeting_name(store: &LocalMemoryStore) -> String {
    for fact in &store.memory_facts {
        for prefix in ["Kullanıcının adı:", "User's name:", "User name:"] {
            if let Some(rest) = fact.text.strip_prefix(prefix) {
                let clean = rest.trim();
                if !clean.is_empty() {
                    return clean.to_string();
                }
            }
        }
    }
    if let Ok(u) = std::env::var("USER") {
        let trimmed = u.trim();
        if !trimmed.is_empty() && trimmed != "liveuser" {
            let mut chars = trimmed.chars();
            if let Some(first) = chars.next() {
                return format!("{}{}", first.to_uppercase(), chars.as_str());
            }
        }
    }
    String::new()
}

fn omnibar_pid_file() -> std::path::PathBuf {
    solar_common::get_solar_runtime_dir().join("omnibar.pid")
}

/// Checks if an Omnibar window is already running, and if so, terminates it (toggle behavior).
pub fn close_running_omnibar() -> bool {
    let pid_file = omnibar_pid_file();
    let my_pid = std::process::id();
    if let Ok(content) = std::fs::read_to_string(&pid_file) {
        if let Ok(pid) = content.trim().parse::<u32>() {
            if pid > 0 && pid != my_pid {
                let proc_comm = std::path::PathBuf::from(format!("/proc/{}/comm", pid));
                if let Ok(comm) = std::fs::read_to_string(&proc_comm) {
                    let c = comm.trim();
                    if c.contains("solar") || c.contains("omnibar") || c.contains("blaze-ai") {
                        unsafe {
                            libc::kill(pid as i32, libc::SIGTERM);
                        }
                        let _ = std::fs::remove_file(&pid_file);
                        return true;
                    }
                }
            }
        }
        let _ = std::fs::remove_file(&pid_file);
    }
    false
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}...", truncated)
    } else {
        truncated
    }
}

pub fn launch_omnibar_window() {
    launch_omnibar_window_with_view(false, None, false, None);
}

pub fn launch_omnibar_window_with_options(
    start_in_studio: bool,
    initial_session_id: Option<String>,
    open_privacy_on_start: bool,
) {
    launch_omnibar_window_with_view(
        start_in_studio,
        initial_session_id,
        open_privacy_on_start,
        None,
    );
}

pub fn launch_omnibar_window_with_view(
    start_in_studio: bool,
    initial_session_id: Option<String>,
    open_privacy_on_start: bool,
    initial_view: Option<StudioViewId>,
) {
    refresh_ui_lang();
    glib::set_prgname(Some("solar-omnibar"));
    glib::set_application_name("SolarUI Omnibar");

    if let Err(err) = gtk4::init() {
        eprintln!("Failed to initialize GTK4: {}", err);
        return;
    }

    let pid_file = omnibar_pid_file();
    if let Some(parent) = pid_file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&pid_file, std::process::id().to_string());

    let _live_lf_theme = apply_living_flow_theme_dynamic(generate_omnibar_extra_css);
    let init_appearance = SolarConfig::load().effective_appearance();
    let studio_css_mgr = LiveStudioCssManager::attach(&init_appearance);

    let main_loop = glib::MainLoop::new(None, false);
    build_omnibar_ui_with_studio(
        main_loop.clone(),
        studio_css_mgr,
        start_in_studio,
        initial_session_id,
        open_privacy_on_start,
        initial_view,
    );
    main_loop.run();

    crate::studio_views::stop_managed_llama_server_if_running();
    let _ = std::fs::remove_file(&pid_file);
}

fn build_symbolic_icon(candidates: &[&str], css_class: &str) -> Image {
    let chosen = gdk::Display::default()
        .map(|d| IconTheme::for_display(&d))
        .and_then(|theme| {
            candidates
                .iter()
                .copied()
                .find(|name| theme.has_icon(name))
        })
        .unwrap_or_else(|| {
            candidates
                .first()
                .copied()
                .unwrap_or("application-x-executable-symbolic")
        });

    let img = Image::from_icon_name(chosen);
    img.set_pixel_size(16);
    img.add_css_class(css_class);
    img.set_halign(gtk4::Align::Center);
    img.set_valign(gtk4::Align::Center);
    img
}

fn append_footer_keycap_hint(container: &GtkBox, keys: &[&str], desc: &str) {
    let group = GtkBox::new(Orientation::Horizontal, 8);
    group.set_valign(gtk4::Align::Center);

    let keys_box = GtkBox::new(Orientation::Horizontal, 4);
    keys_box.set_valign(gtk4::Align::Center);
    for key in keys {
        let cap = Label::new(Some(key));
        cap.add_css_class("lf-keycap");
        cap.set_valign(gtk4::Align::Center);
        keys_box.append(&cap);
    }
    group.append(&keys_box);

    let lbl = Label::new(Some(desc));
    lbl.add_css_class("footer-hint-text");
    lbl.set_valign(gtk4::Align::Center);
    group.append(&lbl);

    container.append(&group);
}

fn copy_text_to_clipboard(text: &str) {
    if let Some(display) = gdk::Display::default() {
        display.clipboard().set_text(text);
    }
    let text_owned = text.to_string();
    std::thread::spawn(move || {
        if let Ok(mut copy_proc) = Command::new("wl-copy")
            .stdin(std::process::Stdio::piped())
            .spawn()
        {
            use std::io::Write;
            if let Some(mut stdin) = copy_proc.stdin.take() {
                let _ = stdin.write_all(text_owned.as_bytes());
            }
            let _ = copy_proc.wait();
        }
    });
}

fn is_focus_within(window: &Window, container: &impl IsA<gtk4::Widget>) -> bool {
    let target = container.upcast_ref::<gtk4::Widget>();
    gtk4::prelude::GtkWindowExt::focus(window)
        .is_some_and(|fw| fw == *target || fw.is_ancestor(target))
}

fn scroll_chat_to_bottom(scrolled: &ScrolledWindow) {
    let sc_idle = scrolled.downgrade();
    glib::idle_add_local_once(move || {
        if let Some(s) = sc_idle.upgrade() {
            let adj = s.vadjustment();
            adj.set_value((adj.upper() - adj.page_size()).max(0.0));
        }
    });
    for delay_ms in [45_u64, 120] {
        let sc_delayed = scrolled.downgrade();
        glib::timeout_add_local_once(std::time::Duration::from_millis(delay_ms), move || {
            if let Some(s) = sc_delayed.upgrade() {
                let adj = s.vadjustment();
                adj.set_value((adj.upper() - adj.page_size()).max(0.0));
            }
        });
    }
}

fn configure_wrappable_chat_label(lbl: &Label) {
    lbl.set_wrap(true);
    lbl.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
    lbl.set_width_chars(1);
    lbl.set_xalign(0.0);
    lbl.set_halign(gtk4::Align::Fill);
}

/// Computes the interactive Wayland resize edge and cursor name when pointer is near
/// the border of an undecorated Studio window.
pub fn studio_resize_edge_at(
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Option<(gdk::SurfaceEdge, &'static str)> {
    if w < 120.0 || h < 120.0 {
        return None;
    }
    let edge = 8.0;
    let corner = 15.0;
    let near_left = x <= edge;
    let near_right = x >= (w - edge);
    let near_top = y <= edge;
    let near_bottom = y >= (h - edge);

    if x <= corner && y <= corner && (near_left || near_top) {
        return Some((gdk::SurfaceEdge::NorthWest, "nwse-resize"));
    }
    if x >= (w - corner) && y <= corner && (near_right || near_top) {
        return Some((gdk::SurfaceEdge::NorthEast, "nesw-resize"));
    }
    if x <= corner && y >= (h - corner) && (near_left || near_bottom) {
        return Some((gdk::SurfaceEdge::SouthWest, "nesw-resize"));
    }
    if x >= (w - corner) && y >= (h - corner) && (near_right || near_bottom) {
        return Some((gdk::SurfaceEdge::SouthEast, "nwse-resize"));
    }
    if near_left {
        Some((gdk::SurfaceEdge::West, "ew-resize"))
    } else if near_right {
        Some((gdk::SurfaceEdge::East, "ew-resize"))
    } else if near_top {
        Some((gdk::SurfaceEdge::North, "ns-resize"))
    } else if near_bottom {
        Some((gdk::SurfaceEdge::South, "ns-resize"))
    } else {
        None
    }
}

/// Clamps default Full AI Studio dimensions to the active monitor logical geometry so
/// high-DPI scaled displays (125%–200%) never overflow screen bounds.
fn compute_clamped_studio_size(window: &Window) -> (i32, i32) {
    let mut target_w = OMNIBAR_STUDIO_WIDTH;
    let mut target_h = OMNIBAR_STUDIO_HEIGHT;
    if let Some(display) = gdk::Display::default() {
        let mon_opt = window
            .surface()
            .and_then(|s| display.monitor_at_surface(&s))
            .or_else(|| {
                display
                    .monitors()
                    .item(0)
                    .and_then(|o| o.downcast::<gdk::Monitor>().ok())
            });
        if let Some(mon) = mon_opt {
            let geom = mon.geometry();
            if geom.width() > 0 && geom.height() > 0 {
                target_w = OMNIBAR_STUDIO_WIDTH.min((geom.width() - 48).max(460));
                target_h = OMNIBAR_STUDIO_HEIGHT.min((geom.height() - 112).max(360));
            }
        }
    }
    (target_w, target_h)
}

/// Centers a floating Blaze AI Motion window within the active monitor logical geometry
/// (best-effort via Niri IPC so expanding from Classic Omnibar never clips below the screen).
fn center_floating_studio_window_in_niri(window: &Window, target_w: i32, target_h: i32) {
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let mon_opt = window
        .surface()
        .and_then(|s| display.monitor_at_surface(&s))
        .or_else(|| {
            display
                .monitors()
                .item(0)
                .and_then(|o| o.downcast::<gdk::Monitor>().ok())
        });
    let Some(mon) = mon_opt else {
        return;
    };
    let geom = mon.geometry();
    if geom.width() <= 0 || geom.height() <= 0 {
        return;
    }
    let cx = ((geom.width() - target_w) / 2).max(12);
    let cy = ((geom.height() - target_h) / 2).max(46);
    glib::timeout_add_local_once(std::time::Duration::from_millis(45), move || {
        let _ = std::process::Command::new("niri")
            .args([
                "msg",
                "action",
                "move-floating-window",
                "-x",
                &cx.to_string(),
                "-y",
                &cy.to_string(),
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    });
}

/// Installs native Wayland/Niri interactive edge & corner resizing on an undecorated
/// GTK4 window (active whenever Full AI Studio mode is enabled and not fullscreen).
fn install_borderless_window_resize(window: &Window, is_studio_flag: Rc<Cell<bool>>) {
    let resize_motion = EventControllerMotion::new();
    resize_motion.set_propagation_phase(gtk4::PropagationPhase::Capture);
    {
        let win_w = window.downgrade();
        let flag = is_studio_flag.clone();
        resize_motion.connect_motion(move |_, x, y| {
            let Some(win) = win_w.upgrade() else {
                return;
            };
            if !flag.get() || win.is_fullscreen() {
                win.set_cursor_from_name(None);
                return;
            }
            let w = win.width() as f64;
            let h = win.height() as f64;
            if let Some((_edge, cursor_name)) = studio_resize_edge_at(x, y, w, h) {
                win.set_cursor_from_name(Some(cursor_name));
            } else {
                win.set_cursor_from_name(None);
            }
        });
    }
    {
        let win_w = window.downgrade();
        resize_motion.connect_leave(move |_| {
            if let Some(win) = win_w.upgrade() {
                win.set_cursor_from_name(None);
            }
        });
    }
    window.add_controller(resize_motion);

    let resize_click = GestureClick::new();
    resize_click.set_button(1);
    resize_click.set_propagation_phase(gtk4::PropagationPhase::Capture);
    {
        let win_w = window.downgrade();
        let flag = is_studio_flag;
        resize_click.connect_pressed(move |gesture, _n_press, x, y| {
            if !flag.get() {
                return;
            }
            let Some(win) = win_w.upgrade() else {
                return;
            };
            if win.is_fullscreen() {
                return;
            }
            let w = win.width() as f64;
            let h = win.height() as f64;
            let Some((edge, _cursor)) = studio_resize_edge_at(x, y, w, h) else {
                return;
            };
            if let Some(surface) = win.surface() {
                if let Some(toplevel) = surface.downcast_ref::<gdk::Toplevel>() {
                    if let Some(device) = gesture.device() {
                        toplevel.begin_resize(
                            edge,
                            Some(&device),
                            1,
                            x,
                            y,
                            gesture.current_event_time(),
                        );
                        gesture.set_state(gtk4::EventSequenceState::Claimed);
                    }
                }
            }
        });
    }
    window.add_controller(resize_click);
}

#[allow(clippy::too_many_arguments)]
fn rebuild_chat_view(
    chat_box: &GtkBox,
    chat_scroll: &ScrolledWindow,
    store: &LocalMemoryStore,
    cfg: &OmnibarConfig,
    secrets: &BlazeAiSecrets,
    fluid_cloud: &FluidCloud,
    voice_speaker: &VoiceSpeaker,
    stop_speak_btn: &Button,
    pending_wait: bool,
    is_studio: bool,
    speaking_override: Option<&str>,
    dispatch_slot: &Rc<RefCell<Option<Rc<dyn Fn(String)>>>>,
    window_weak: &glib::WeakRef<Window>,
    hero_avatar_slot: &Rc<RefCell<Option<CompanionAvatarWidget>>>,
    on_hero_avatar_click: &Rc<RefCell<Option<Rc<dyn Fn()>>>>,
    diff_drawer: &StudioDiffDrawer,
    bg_drawer: &StudioBgTasksDrawer,
) {
    while let Some(child) = chat_box.first_child() {
        chat_box.remove(&child);
    }

    if store.messages.is_empty() && !pending_wait {
        if is_studio {
            let hero = GtkBox::new(Orientation::Vertical, 14);
            hero.set_halign(gtk4::Align::Center);
            hero.set_valign(gtk4::Align::Center);
            hero.set_vexpand(true);
            hero.set_margin_top(38);
            hero.set_margin_bottom(24);

            // Replaces the concept's grey BrandMark with our live cursor-tracking Cairo character
            let hero_av = CompanionAvatarWidget::new_with_glasses(
                cfg.companion_shape,
                cfg.companion_expression,
                &cfg.companion_color,
                cfg.wears_round_glasses(),
                78,
            );
            if let Some(win) = window_weak.upgrade() {
                hero_av.bind_window(&win);
            }
            hero_av.widget().set_halign(gtk4::Align::Center);
            *hero_avatar_slot.borrow_mut() = Some(hero_av.clone());

            let hero_av_btn = Button::new();
            hero_av_btn.add_css_class("studio-topbar-btn");
            hero_av_btn.set_halign(gtk4::Align::Center);
            hero_av_btn.set_tooltip_text(Some(t(
                "Karakter değiştir veya özelleştir",
                "Switch or customize character",
            )));
            hero_av_btn.set_child(Some(hero_av.widget()));
            {
                let click_slot = on_hero_avatar_click.clone();
                hero_av_btn.connect_clicked(move |_| {
                    if let Some(ref f) = *click_slot.borrow() {
                        f();
                    }
                });
            }
            hero.append(&hero_av_btn);

            let user_name = resolve_user_greeting_name(store);
            let greeting = if user_name.is_empty() {
                t("Hoş geldin. Sıradaki ne?", "Welcome back. What's next?").to_string()
            } else if ui_lang().is_tr() {
                format!("Hoş geldin, {}. Sıradaki ne?", user_name)
            } else {
                format!("Welcome back, {}. What's next?", user_name)
            };
            let greet_lbl = Label::new(Some(&greeting));
            greet_lbl.add_css_class("studio-hero-title-motion");
            greet_lbl.set_halign(gtk4::Align::Center);
            hero.append(&greet_lbl);

            let sub_lbl = Label::new(Some(&format!(
                "Blaze AI Motion · {} ({}) · {}: {}",
                cfg.effective_companion_name(),
                effective_companion_subtitle_i18n(cfg),
                t("İzin", "Permission"),
                permission_mode_title(cfg.ai_permission_mode)
            )));
            sub_lbl.add_css_class("studio-hero-sub-motion");
            sub_lbl.set_halign(gtk4::Align::Center);
            hero.append(&sub_lbl);

            let starters_box = GtkBox::new(Orientation::Vertical, 8);
            starters_box.set_hexpand(true);
            starters_box.set_halign(gtk4::Align::Fill);
            starters_box.set_margin_top(16);
            starters_box.set_margin_start(16);
            starters_box.set_margin_end(16);
            let starters: [(&'static str, &'static str, &'static str); 3] = if cfg.ai_layout_engineering {
                [
                    (
                        "document-properties-symbolic",
                        t(
                            "/incele Aktif projenin kaynak kodlarını ve modül yapısını incele",
                            "/incele Inspect the active project's source code and module layout",
                        ),
                        t(
                            "Aktif projenin kaynak kodlarını ve modül yapısını incele",
                            "Inspect the active project's source code and module layout",
                        ),
                    ),
                    (
                        "view-list-symbolic",
                        t(
                            "/plan Yeni özellik için adım adım onaylanabilir uygulama planı oluştur",
                            "/plan Create a step-by-step approvable implementation plan for a new feature",
                        ),
                        t(
                            "Yeni özellik için adım adım onaylanabilir uygulama planı oluştur",
                            "Create a step-by-step approvable implementation plan for a new feature",
                        ),
                    ),
                    (
                        "web-browser-symbolic",
                        t(
                            "/browser Google Chrome'da açık sayfayı, DOM ve konsol hatalarını denetle",
                            "/browser Inspect the open page, DOM, and console errors in Google Chrome",
                        ),
                        t(
                            "Chrome CDP ile sayfa aç, DOM ve konsol hatalarını denetle",
                            "Open a page with Chrome CDP and inspect DOM & console errors",
                        ),
                    ),
                ]
            } else {
                [
                    (
                        "system-search-symbolic",
                        t(
                            "Güncel bir konuyu web ve GitHub üzerinden derinlemesine araştır",
                            "Research a current topic in depth across the web and GitHub",
                        ),
                        t(
                            "Güncel bir konuyu web ve GitHub üzerinden derinlemesine araştır",
                            "Research a current topic in depth across the web and GitHub",
                        ),
                    ),
                    (
                        "accessories-dictionary-symbolic",
                        t(
                            "Karmaşık bir konuyu adım adım öğretici özetle anlat",
                            "Explain a complex topic with a clear step-by-step summary",
                        ),
                        t(
                            "Karmaşık bir konuyu adım adım öğretici özetle anlat",
                            "Explain a complex topic with a clear step-by-step summary",
                        ),
                    ),
                    (
                        "web-browser-symbolic",
                        t(
                            "/browser Google Chrome'da bir web sayfasını açıp içeriğini özetle",
                            "/browser Open a web page in Google Chrome and summarize its content",
                        ),
                        t(
                            "Chrome tarayıcıda bir web sayfasını açıp içeriğini özetle",
                            "Open a web page in Chrome and summarize its content",
                        ),
                    ),
                ]
            };
            for (icon_name, cmd_prompt, label_txt) in starters {
                let sbtn = Button::new();
                sbtn.add_css_class("studio-starter-card");
                let srow = GtkBox::new(Orientation::Horizontal, 12);
                srow.append(&build_symbolic_icon(
                    &[icon_name, "system-search-symbolic"],
                    "omnibar-header-icon",
                ));
                let slbl = Label::new(Some(label_txt));
                slbl.set_halign(gtk4::Align::Start);
                slbl.set_hexpand(true);
                slbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                slbl.set_max_width_chars(56);
                srow.append(&slbl);
                sbtn.set_child(Some(&srow));
                let prompt_owned = cmd_prompt.to_string();
                let d_slot = dispatch_slot.clone();
                sbtn.connect_clicked(move |_| {
                    if let Some(ref f) = *d_slot.borrow() {
                        f(prompt_owned.clone());
                    }
                });
                starters_box.append(&sbtn);
            }
            hero.append(&starters_box);
            chat_box.append(&hero);
            return;
        }
        *hero_avatar_slot.borrow_mut() = None;

        let card = GtkBox::new(Orientation::Vertical, 6);
        card.add_css_class("blazeai-empty-card");

        let title = Label::new(Some(&format!(
            "{} · {}",
            cfg.effective_companion_name(),
            effective_companion_subtitle_i18n(cfg)
        )));
        title.add_css_class("blazeai-msg-speaker");
        title.set_halign(gtk4::Align::Start);
        card.append(&title);

        let desc = Label::new(Some(effective_companion_summary_i18n(cfg)));
        desc.add_css_class("companion-banner-desc");
        desc.set_wrap(true);
        desc.set_xalign(0.0);
        desc.set_halign(gtk4::Align::Start);
        card.append(&desc);

        let mode_note = if !cfg.ai_provider.requires_api_key() || secrets.has_key_for(cfg.ai_provider) {
            t(
                "Tam AI Stüdyo için genişlet (Ctrl+Shift+E); /plan, /learn, /browser komutlarını veya Ctrl+V ile ekran görüntüsü yapıştırmayı kullanabilirsin.",
                "Expand to Full AI Studio (Ctrl+Shift+E); use /plan, /learn, /browser commands or Ctrl+V to paste screenshots.",
            )
        } else {
            t(
                "Dişli simgesinden API anahtarı girebilir, Yerel Modeller sekmesinden çevrimdışı model indirebilir veya doğrudan web araması başlatabilirsin",
                "Add an API key from the gear menu, download an offline model from Local Models, or start a web search directly.",
            )
        };
        let hint = Label::new(Some(mode_note));
        hint.add_css_class("blazeai-msg-note");
        hint.set_wrap(true);
        hint.set_xalign(0.0);
        hint.set_halign(gtk4::Align::Start);
        card.append(&hint);

        chat_box.append(&card);
        return;
    }

    *hero_avatar_slot.borrow_mut() = None;

    for msg in &store.messages {
        match msg.role {
            ChatRole::SystemNote => {
                let lbl = Label::new(Some(&msg.content));
                lbl.add_css_class("blazeai-msg-note");
                configure_wrappable_chat_label(&lbl);
                chat_box.append(&lbl);
            }
            ChatRole::User => {
                let card = GtkBox::new(Orientation::Vertical, 4);
                card.add_css_class("blazeai-msg-user");

                let head = GtkBox::new(Orientation::Horizontal, 6);
                let icon = build_symbolic_icon(
                    &["avatar-default-symbolic", "user-info-symbolic"],
                    "omnibar-header-icon",
                );
                head.append(&icon);
                let who = Label::new(Some(t("Sen", "You")));
                who.add_css_class("blazeai-msg-speaker");
                who.set_halign(gtk4::Align::Start);
                head.append(&who);
                if msg.attached_image_count > 0 {
                    let img_b = Label::new(Some(&if ui_lang().is_tr() {
                        format!("{} görsel", msg.attached_image_count)
                    } else {
                        format!(
                            "{} {}",
                            msg.attached_image_count,
                            if msg.attached_image_count == 1 {
                                "image"
                            } else {
                                "images"
                            }
                        )
                    }));
                    img_b.add_css_class("blazeai-local-rec-badge");
                    head.append(&img_b);
                }
                card.append(&head);

                let body = Label::new(Some(&msg.content));
                body.add_css_class("blazeai-msg-text");
                configure_wrappable_chat_label(&body);
                body.set_selectable(true);
                card.append(&body);

                chat_box.append(&card);
            }
            ChatRole::Assistant => {
                let card = GtkBox::new(Orientation::Vertical, 6);
                card.add_css_class("blazeai-msg-assistant");

                let head = GtkBox::new(Orientation::Horizontal, 6);
                let resolved_char = msg.character_id.or_else(|| {
                    let base_sp = msg
                        .speaker_name
                        .split(" · ")
                        .next()
                        .unwrap_or(&msg.speaker_name);
                    CompanionCharacter::from_name(base_sp)
                });
                if store.is_group_chat() || msg.character_id.is_some() {
                    if let Some(ch) = resolved_char {
                        head.append(&build_static_mini_avatar_for_cfg(ch, cfg, 22));
                    } else if !store.is_group_chat() {
                        head.append(&build_static_mini_avatar_custom(
                            cfg.companion_shape,
                            cfg.companion_expression,
                            &cfg.companion_color,
                            cfg.wears_round_glasses(),
                            22,
                        ));
                    }
                }
                let speaker_text = if msg.speaker_name.trim().is_empty() {
                    cfg.effective_companion_name()
                } else {
                    msg.speaker_name.clone()
                };
                let speaker = Label::new(Some(&speaker_text));
                speaker.add_css_class("blazeai-msg-speaker");
                speaker.set_hexpand(true);
                speaker.set_halign(gtk4::Align::Start);
                head.append(&speaker);

                // Inline speak aloud button (Piper Turkish TTS)
                let speak_btn = Button::new();
                speak_btn.add_css_class("blazeai-copy-btn");
                speak_btn.set_tooltip_text(Some(t(
                    "Türkçe sesli oku (Piper TTS)",
                    "Read aloud (Piper TTS)",
                )));
                speak_btn.set_child(Some(&build_symbolic_icon(
                    &["audio-speakers-symbolic"],
                    "omnibar-header-icon",
                )));
                let content_to_speak = msg.content.clone();
                let voice_id = cfg.effective_tts_voice();
                let spk_clone = voice_speaker.clone();
                let stop_btn_ref = stop_speak_btn.clone();
                let cloud_spk = fluid_cloud.clone();
                speak_btn.connect_clicked(move |_| {
                    let (tx, rx) = async_channel::bounded::<()>(1);
                    match spk_clone.speak_async(
                        content_to_speak.clone(),
                        voice_id.clone(),
                        move || {
                            let _ = tx.send_blocking(());
                        },
                    ) {
                        Ok(()) => {
                            stop_btn_ref.set_visible(true);
                            let sb = stop_btn_ref.clone();
                            glib::spawn_future_local(async move {
                                let _ = rx.recv().await;
                                sb.set_visible(false);
                            });
                        }
                        Err(err) => {
                            cloud_spk.pulse(&truncate_chars(&err, 42), FluidCloudTone::Warning, false);
                        }
                    }
                });
                head.append(&speak_btn);

                let copy_btn = Button::new();
                copy_btn.add_css_class("blazeai-copy-btn");
                copy_btn.set_tooltip_text(Some(t(
                    "Yanıtı panoya kopyala",
                    "Copy reply to clipboard",
                )));
                let copy_ic = build_symbolic_icon(&["edit-copy-symbolic"], "omnibar-header-icon");
                copy_btn.set_child(Some(&copy_ic));
                let content_to_copy = msg.content.clone();
                let cloud_copy = fluid_cloud.clone();
                copy_btn.connect_clicked(move |_| {
                    copy_text_to_clipboard(&content_to_copy);
                    cloud_copy.pulse(
                        t("Yanıt panoya kopyalandı", "Reply copied to clipboard"),
                        FluidCloudTone::Success,
                        false,
                    );
                });
                head.append(&copy_btn);
                card.append(&head);

                if !msg.subagent_steps.is_empty() {
                    let flow_names: Vec<&str> = msg
                        .subagent_steps
                        .iter()
                        .map(|s| s.brain_label.as_str())
                        .collect();
                    let sub_exp = Expander::new(Some(&if ui_lang().is_tr() {
                        format!(
                            "Alt Ajan Akışı ({} adım · {})",
                            msg.subagent_steps.len(),
                            flow_names.join(" -> ")
                        )
                    } else {
                        format!(
                            "Subagent Flow ({} steps · {})",
                            msg.subagent_steps.len(),
                            flow_names.join(" -> ")
                        )
                    }));
                    let sub_box = GtkBox::new(Orientation::Vertical, 6);
                    sub_box.set_margin_top(4);
                    for st in &msg.subagent_steps {
                        let srow = GtkBox::new(Orientation::Vertical, 3);
                        srow.add_css_class("studio-subagent-step");
                        let top = GtkBox::new(Orientation::Horizontal, 6);
                        let rl = Label::new(Some(&format!(
                            "{} · {}",
                            st.role, st.brain_label
                        )));
                        rl.add_css_class("blazeai-msg-speaker");
                        rl.set_halign(gtk4::Align::Start);
                        top.append(&rl);

                        let ml = Label::new(Some(&format!(
                            "{} · {}ms",
                            st.model_used, st.duration_ms
                        )));
                        ml.add_css_class("studio-participant-model");
                        ml.set_hexpand(true);
                        ml.set_halign(gtk4::Align::Start);
                        ml.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                        top.append(&ml);

                        if !st.verdict.trim().is_empty() {
                            let vb = Label::new(Some(&st.verdict));
                            vb.add_css_class("studio-subagent-badge");
                            top.append(&vb);
                        }
                        srow.append(&top);

                        if !st.summary.trim().is_empty() {
                            let sm = Label::new(Some(&st.summary));
                            sm.add_css_class("blazeai-msg-note");
                            configure_wrappable_chat_label(&sm);
                            srow.append(&sm);
                        }
                        sub_box.append(&srow);
                    }
                    sub_exp.set_child(Some(&sub_box));
                    card.append(&sub_exp);
                }

                if !msg.tool_steps.is_empty() {
                    let dur_prefix = if msg.duration_secs > 0 {
                        if ui_lang().is_en() {
                            format!("Worked for {}s · ", msg.duration_secs)
                        } else {
                            format!("{}sn çalıştı · ", msg.duration_secs)
                        }
                    } else {
                        String::new()
                    };
                    let steps_exp = Expander::new(Some(&format!(
                        "{}{} ({})",
                        dur_prefix,
                        t("Çalıştırılan adımlar", "Executed steps"),
                        msg.tool_steps.len()
                    )));
                    let steps_box = GtkBox::new(Orientation::Vertical, 4);
                    for st in &msg.tool_steps {
                        let srow = GtkBox::new(Orientation::Vertical, 2);
                        srow.add_css_class("blazeai-step-row");
                        let st_hdr = Label::new(Some(&format!(
                            "{} · {} [{}]",
                            st.tool,
                            truncate_chars(&st.target, 56),
                            st.status
                        )));
                        st_hdr.add_css_class("blazeai-msg-speaker");
                        configure_wrappable_chat_label(&st_hdr);
                        srow.append(&st_hdr);
                        if !st.preview.trim().is_empty() {
                            let st_prev = Label::new(Some(&truncate_chars(&st.preview, 150)));
                            st_prev.add_css_class("blazeai-proposal-code");
                            configure_wrappable_chat_label(&st_prev);
                            srow.append(&st_prev);
                        }
                        steps_box.append(&srow);
                    }
                    steps_exp.set_child(Some(&steps_box));
                    card.append(&steps_exp);
                }

                if !msg.thinking_text.trim().is_empty() {
                    let exp = Expander::new(Some(t("Düşünme süreci", "Thinking process")));
                    let t_lbl = Label::new(Some(msg.thinking_text.trim()));
                    t_lbl.add_css_class("blazeai-msg-note");
                    configure_wrappable_chat_label(&t_lbl);
                    exp.set_child(Some(&t_lbl));
                    card.append(&exp);
                }

                let body = Label::new(Some(&msg.content));
                body.add_css_class("blazeai-msg-text");
                configure_wrappable_chat_label(&body);
                body.set_selectable(true);
                card.append(&body);

                // Perchance-style Generated Image Cards (Art-Director prompt + Save / Wallpaper / Open / Regenerate)
                for img in &msg.generated_images {
                    let img_card = GtkBox::new(Orientation::Vertical, 8);
                    img_card.add_css_class("blazeai-plan-card");

                    if std::path::Path::new(&img.file_path).is_file() {
                        let pic = Picture::for_filename(&img.file_path);
                        pic.set_can_shrink(true);
                        pic.set_content_fit(gtk4::ContentFit::Contain);
                        pic.set_size_request(-1, 310);
                        pic.set_hexpand(true);
                        img_card.append(&pic);
                    }

                    let meta_lbl = Label::new(Some(&format!(
                        "{} · {} · #{}",
                        img.style_label, img.backend_used, img.seed % 100_000
                    )));
                    meta_lbl.add_css_class("studio-participant-model");
                    meta_lbl.set_halign(gtk4::Align::Start);
                    img_card.append(&meta_lbl);

                    let art_exp = Expander::new(Some(t(
                        "Sanat Yönetmeni İstemi & Negatif Filtre",
                        "Art-Director Prompt & Negative Filter",
                    )));
                    let art_box = GtkBox::new(Orientation::Vertical, 4);
                    let pos_lbl = Label::new(Some(&format!("+ {}", img.enhanced_prompt)));
                    pos_lbl.add_css_class("blazeai-msg-note");
                    configure_wrappable_chat_label(&pos_lbl);
                    pos_lbl.set_selectable(true);
                    art_box.append(&pos_lbl);
                    if !img.negative_prompt.trim().is_empty() {
                        let neg_lbl = Label::new(Some(&format!("− {}", img.negative_prompt)));
                        neg_lbl.add_css_class("companion-opt-lbl");
                        configure_wrappable_chat_label(&neg_lbl);
                        art_box.append(&neg_lbl);
                    }
                    art_exp.set_child(Some(&art_box));
                    img_card.append(&art_exp);

                    let act_row = GtkBox::new(Orientation::Horizontal, 6);
                    let save_btn = Button::with_label(t("Farklı Kaydet", "Save As"));
                    save_btn.add_css_class("blazeai-chip-toggle");
                    {
                        let src_path = img.file_path.clone();
                        let win_save = window_weak.clone();
                        let cl_save = fluid_cloud.clone();
                        save_btn.connect_clicked(move |_| {
                            let fname = std::path::Path::new(&src_path)
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("blaze-art.png")
                                .to_string();
                            let dlg = FileDialog::builder()
                                .title(t("Görseli Farklı Kaydet", "Save Image As"))
                                .initial_name(&fname)
                                .build();
                            let parent_win = win_save.upgrade();
                            let src_cp = src_path.clone();
                            let cl_cp = cl_save.clone();
                            dlg.save(
                                parent_win.as_ref(),
                                None::<&gio::Cancellable>,
                                move |res| {
                                    if let Ok(gfile) = res {
                                        if let Some(dest) = gfile.path() {
                                            if std::fs::copy(&src_cp, &dest).is_ok() {
                                                cl_cp.pulse(
                                                    t("Görsel kaydedildi", "Image saved"),
                                                    FluidCloudTone::Success,
                                                    false,
                                                );
                                            }
                                        }
                                    }
                                },
                            );
                        });
                    }
                    act_row.append(&save_btn);

                    let wp_btn = Button::with_label(t("Duvar Kağıdı Yap", "Set Wallpaper"));
                    wp_btn.add_css_class("blazeai-chip-toggle");
                    {
                        let src_path = img.file_path.clone();
                        let cl_wp = fluid_cloud.clone();
                        wp_btn.connect_clicked(move |_| {
                            match crate::wallpaper::apply_wallpaper_everywhere(&src_path, true) {
                                Ok(_) => cl_wp.pulse(
                                    t("Masaüstü duvar kağıdı güncellendi", "Desktop wallpaper updated"),
                                    FluidCloudTone::Success,
                                    false,
                                ),
                                Err(e) => cl_wp.pulse(
                                    &format!("{}: {}", t("Duvar kağıdı hatası", "Wallpaper error"), e),
                                    FluidCloudTone::Warning,
                                    false,
                                ),
                            }
                        });
                    }
                    act_row.append(&wp_btn);

                    let open_btn = Button::with_label(t("Aç", "Open"));
                    open_btn.add_css_class("blazeai-chip-toggle");
                    {
                        let src_path = img.file_path.clone();
                        open_btn.connect_clicked(move |_| {
                            let _ = Command::new("xdg-open").arg(&src_path).spawn();
                        });
                    }
                    act_row.append(&open_btn);

                    let regen_btn = Button::with_label(t("Yeniden Üret", "Regenerate"));
                    regen_btn.add_css_class("blazeai-chip-toggle");
                    {
                        let orig_p = img.original_prompt.clone();
                        let d_slot_r = dispatch_slot.clone();
                        regen_btn.connect_clicked(move |_| {
                            if let Some(ref f) = *d_slot_r.borrow() {
                                let cmd = if orig_p.trim_start().starts_with('/') {
                                    orig_p.clone()
                                } else {
                                    format!("/gorsel {}", orig_p)
                                };
                                f(cmd);
                            }
                        });
                    }
                    act_row.append(&regen_btn);

                    img_card.append(&act_row);
                    card.append(&img_card);
                }

                // Interactive /grill-me & model self-triggered Clarification Cards
                for gcard in &msg.grill_cards {
                    let d_slot_g = dispatch_slot.clone();
                    let on_sub: Rc<dyn Fn(String)> = Rc::new(move |formatted: String| {
                        if let Some(ref f) = *d_slot_g.borrow() {
                            f(formatted);
                        }
                    });
                    card.append(&build_grill_question_card(gcard, on_sub));
                }

                // Per-message Changed Files unified diff preview
                if let Some(diff_w) = build_turn_changed_files_widget(&msg.changed_files) {
                    card.append(&diff_w);
                }

                // Interactive /plan Artifact Cards with Approve & Apply
                for plan in &msg.plan_cards {
                    let pl_card = GtkBox::new(Orientation::Vertical, 6);
                    pl_card.add_css_class("blazeai-plan-card");

                    let pl_hdr = Label::new(Some(&format!(
                        "{}: {}",
                        t("Uygulama Planı", "Implementation Plan"),
                        plan.title
                    )));
                    pl_hdr.add_css_class("blazeai-msg-speaker");
                    configure_wrappable_chat_label(&pl_hdr);
                    pl_card.append(&pl_hdr);

                    let pl_body = Label::new(Some(&truncate_chars(&plan.content, 480)));
                    pl_body.add_css_class("blazeai-msg-text");
                    configure_wrappable_chat_label(&pl_body);
                    pl_body.set_selectable(true);
                    pl_card.append(&pl_body);

                    let pl_btns = GtkBox::new(Orientation::Horizontal, 6);
                    let proceed_btn = Button::with_label(t("Onayla ve Uygula", "Approve & Apply"));
                    proceed_btn.add_css_class("companion-reset-btn");
                    let d_slot = dispatch_slot.clone();
                    let plan_title = plan.title.clone();
                    proceed_btn.connect_clicked(move |b| {
                        b.set_sensitive(false);
                        b.set_label(t("Uygulanıyor...", "Applying..."));
                        if let Some(ref f) = *d_slot.borrow() {
                            f(if ui_lang().is_tr() {
                                format!(
                                    "'{}' planını onayladım; şimdi adım adım uygula.",
                                    plan_title
                                )
                            } else {
                                format!(
                                    "I approved the '{}' plan; proceed to implement it step by step.",
                                    plan_title
                                )
                            });
                        }
                    });
                    pl_btns.append(&proceed_btn);

                    if !plan.path.trim().is_empty() {
                        let open_pl = Button::with_label(t("Planı aç", "Open plan"));
                        open_pl.add_css_class("blazeai-chip-toggle");
                        let p_str = plan.path.clone();
                        open_pl.connect_clicked(move |_| {
                            let _ = Command::new("xdg-open").arg(&p_str).spawn();
                        });
                        pl_btns.append(&open_pl);
                    }
                    pl_card.append(&pl_btns);
                    card.append(&pl_card);
                }

                // Clickable verified web / Flathub links
                if !msg.web_links.is_empty() {
                    let links_box = GtkBox::new(Orientation::Vertical, 4);
                    for link in &msg.web_links {
                        let lbtn = Button::new();
                        lbtn.add_css_class("blazeai-action-chip");
                        lbtn.add_css_class("blazeai-web-link-btn");
                        lbtn.set_halign(gtk4::Align::Start);
                        lbtn.set_tooltip_text(Some(&link.url));
                        let lrow = GtkBox::new(Orientation::Horizontal, 6);
                        lrow.append(&build_symbolic_icon(
                            &["go-jump-symbolic", "emblem-shared-symbolic", "system-search-symbolic"],
                            "omnibar-header-icon",
                        ));
                        let llbl = Label::new(Some(&truncate_chars(&link.title, 44)));
                        llbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                        llbl.set_max_width_chars(44);
                        lrow.append(&llbl);
                        lbtn.set_child(Some(&lrow));
                        let target_url = link.url.clone();
                        let cloud_lnk = fluid_cloud.clone();
                        lbtn.connect_clicked(move |_| {
                            let _ = Command::new("xdg-open").arg(&target_url).spawn();
                            cloud_lnk.pulse(
                                t("Bağlantı tarayıcıda açılıyor", "Opening link in browser"),
                                FluidCloudTone::Info,
                                false,
                            );
                        });
                        links_box.append(&lbtn);
                    }
                    card.append(&links_box);
                }

                // Inline Approval Cards for system-compatible commands (NEVER executed silently!)
                for cprop in &msg.command_proposals {
                    let c_card = GtkBox::new(Orientation::Vertical, 6);
                    c_card.add_css_class("blazeai-proposal-card");

                    let c_hdr = Label::new(Some(&format!(
                        "{}: {}",
                        t("Komut önerisi", "Command proposal"),
                        cprop.title
                    )));
                    c_hdr.add_css_class("blazeai-msg-speaker");
                    c_hdr.set_halign(gtk4::Align::Start);
                    c_hdr.set_wrap(true);
                    c_card.append(&c_hdr);

                    let c_badge_text = if let Some(ref reason) = cprop.blocked_reason {
                        format!("{}: {}", t("Güvenlik engeli", "Security block"), reason)
                    } else if cprop.needs_sudo {
                        t(
                            "Yönetici yetkisi (sudo) gerektirir · Terminalde etkileşimli çalışır",
                            "Requires administrator privileges (sudo) · Runs interactively in terminal",
                        )
                        .to_string()
                    } else {
                        t(
                            "BlazeOS terminalinde etkileşimli olarak çalışır",
                            "Runs interactively in the BlazeOS terminal",
                        )
                        .to_string()
                    };
                    let c_badge = Label::new(Some(&c_badge_text));
                    c_badge.add_css_class("blazeai-msg-note");
                    c_badge.set_halign(gtk4::Align::Start);
                    c_badge.set_wrap(true);
                    c_card.append(&c_badge);

                    let c_code = Label::new(Some(&truncate_chars(&cprop.command, 260)));
                    c_code.add_css_class("blazeai-proposal-code");
                    configure_wrappable_chat_label(&c_code);
                    c_code.set_selectable(true);
                    c_card.append(&c_code);

                    let c_btns = GtkBox::new(Orientation::Horizontal, 6);
                    let is_review_mode =
                        cfg.ai_permission_mode == AgentPermissionMode::RequestReview;
                    let run_btn = Button::with_label(if is_review_mode {
                        t("Onayla ve Terminalde Çalıştır", "Approve & Run in Terminal")
                    } else {
                        t("Terminalde Çalıştır", "Run in Terminal")
                    });
                    run_btn.add_css_class("companion-reset-btn");
                    if cprop.blocked_reason.is_some() {
                        run_btn.set_sensitive(false);
                    }
                    c_btns.append(&run_btn);

                    if cprop.blocked_reason.is_none() && !cprop.needs_sudo {
                        let bg_btn = Button::with_label(if is_review_mode {
                            t("Onayla (Arka Plan)", "Approve (Background)")
                        } else {
                            t("Arka Planda Çalıştır", "Run in Background")
                        });
                        bg_btn.add_css_class("blazeai-chip-toggle");
                        let cprop_bg = cprop.clone();
                        let bg_dr = bg_drawer.clone();
                        let cloud_bg = fluid_cloud.clone();
                        let proj_root_bg = {
                            let raw = cfg.ai_active_project_dir.trim();
                            if !raw.is_empty() && std::path::Path::new(raw).is_dir() {
                                PathBuf::from(raw)
                            } else {
                                PathBuf::from(
                                    std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string()),
                                )
                            }
                        };
                        bg_btn.connect_clicked(move |btn| {
                            btn.set_sensitive(false);
                            btn.set_label(t("Çalışıyor...", "Running..."));
                            bg_dr.drawer_box.set_visible(true);
                            let (tx_bg, rx_bg) = async_channel::unbounded();
                            let title_bg = cprop_bg.title.clone();
                            let cmd_bg = cprop_bg.command.clone();
                            let cwd_bg = proj_root_bg.clone();
                            std::thread::spawn(move || {
                                let cb_tx = tx_bg.clone();
                                let cb = move |snap| {
                                    let _ = cb_tx.send_blocking(snap);
                                };
                                let _ = global_bg_tasks().run_tracked_command(
                                    &title_bg,
                                    &cmd_bg,
                                    &cwd_bg,
                                    120,
                                    Some(&cb),
                                );
                            });
                            let bg_dr_u = bg_dr.clone();
                            let btn_u = btn.clone();
                            let cloud_u = cloud_bg.clone();
                            glib::spawn_future_local(async move {
                                while let Ok(snap) = rx_bg.recv().await {
                                    bg_dr_u.on_task_snapshot(&snap);
                                    if !snap.running {
                                        btn_u.set_label(if snap.exit_code == Some(0) {
                                            t("Tamamlandı", "Finished")
                                        } else {
                                            t("Hata ile Bitti", "Exited with Error")
                                        });
                                        cloud_u.pulse(
                                            if snap.exit_code == Some(0) {
                                                t("Arka plan görevi tamamlandı", "Background task completed")
                                            } else {
                                                t("Arka plan görevi hata verdi", "Background task failed")
                                            },
                                            if snap.exit_code == Some(0) {
                                                FluidCloudTone::Success
                                            } else {
                                                FluidCloudTone::Warning
                                            },
                                            false,
                                        );
                                    }
                                }
                            });
                        });
                        c_btns.append(&bg_btn);
                    }

                    let copy_cmd_btn = Button::with_label(t("Kopyala", "Copy"));
                    copy_cmd_btn.add_css_class("blazeai-chip-toggle");
                    let rej_cmd_btn = Button::with_label(t("Reddet", "Reject"));
                    rej_cmd_btn.add_css_class("blazeai-chip-toggle");
                    c_btns.append(&copy_cmd_btn);
                    c_btns.append(&rej_cmd_btn);
                    c_card.append(&c_btns);

                    let cprop_run = cprop.clone();
                    let cloud_run = fluid_cloud.clone();
                    let rej_ref_c = rej_cmd_btn.clone();
                    run_btn.connect_clicked(move |btn| {
                        match launch_approved_command_in_terminal(&cprop_run) {
                            Ok(()) => {
                                let _ = BrainStore::open_default().record_task_summary(
                                    &format!(
                                        "{}: {}",
                                        t("Onaylı komut başlatıldı", "Approved command launched"),
                                        cprop_run.title
                                    ),
                                    &cprop_run.command,
                                );
                                btn.set_label(t("Terminal açıldı", "Terminal opened"));
                                btn.set_sensitive(false);
                                rej_ref_c.set_visible(false);
                                cloud_run.pulse(
                                    t(
                                        "Komut terminalde başlatıldı",
                                        "Command launched in terminal",
                                    ),
                                    FluidCloudTone::Success,
                                    false,
                                );
                            }
                            Err(err) => {
                                cloud_run.pulse(
                                    &truncate_chars(&err, 44),
                                    FluidCloudTone::Danger,
                                    false,
                                );
                            }
                        }
                    });
                    let cmd_copy_str = cprop.command.clone();
                    let cloud_cp = fluid_cloud.clone();
                    copy_cmd_btn.connect_clicked(move |_| {
                        copy_text_to_clipboard(&cmd_copy_str);
                        cloud_cp.pulse(
                            t("Komut panoya kopyalandı", "Command copied to clipboard"),
                            FluidCloudTone::Info,
                            false,
                        );
                    });
                    let run_ref_c = run_btn.clone();
                    let card_ref_c = c_card.clone();
                    rej_cmd_btn.connect_clicked(move |_| {
                        run_ref_c.set_sensitive(false);
                        card_ref_c.set_visible(false);
                    });

                    card.append(&c_card);
                }

                // Inline Approval Cards for proposed user files (never written silently!)
                for prop in &msg.file_proposals {
                    let p_card = GtkBox::new(Orientation::Vertical, 6);
                    p_card.add_css_class("blazeai-proposal-card");

                    let p_hdr = Label::new(Some(&format!(
                        "{}: {}",
                        t("Dosya önerisi", "File proposal"),
                        prop.display_path
                    )));
                    p_hdr.add_css_class("blazeai-msg-speaker");
                    p_hdr.set_halign(gtk4::Align::Start);
                    p_hdr.set_wrap(true);
                    p_card.append(&p_hdr);

                    let preview_lines: String = prop
                        .content
                        .lines()
                        .take(6)
                        .collect::<Vec<_>>()
                        .join("\n");
                    let p_code = Label::new(Some(&truncate_chars(&preview_lines, 240)));
                    p_code.add_css_class("blazeai-proposal-code");
                    configure_wrappable_chat_label(&p_code);
                    p_card.append(&p_code);

                    let p_btns = GtkBox::new(Orientation::Horizontal, 6);
                    let approve_btn = Button::with_label(t("Onayla ve Oluştur", "Approve & Create"));
                    approve_btn.add_css_class("companion-reset-btn");
                    let reject_btn = Button::with_label(t("Reddet", "Reject"));
                    reject_btn.add_css_class("blazeai-chip-toggle");
                    p_btns.append(&approve_btn);
                    p_btns.append(&reject_btn);
                    p_card.append(&p_btns);

                    let prop_clone = prop.clone();
                    let cloud_prop = fluid_cloud.clone();
                    let rej_ref = reject_btn.clone();
                    let diff_dr_p = diff_drawer.clone();
                    approve_btn.connect_clicked(move |btn| {
                        let home = std::path::PathBuf::from(
                            std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string()),
                        );
                        let rel_pre = prop_clone
                            .display_path
                            .trim()
                            .trim_start_matches("~/")
                            .trim_start_matches('/');
                        let target_pre = home.join(rel_pre);
                        let old_content = std::fs::read_to_string(&target_pre).ok();
                        match apply_approved_file_proposal(&prop_clone, &home) {
                            Ok(saved_path) => {
                                let new_content =
                                    std::fs::read_to_string(&saved_path).unwrap_or_else(|_| prop_clone.content.clone());
                                diff_dr_p.record_diff(compute_file_diff(
                                    &prop_clone.display_path,
                                    old_content.as_deref(),
                                    &new_content,
                                ));
                                let _ = BrainStore::open_default().record_task_summary(
                                    &format!(
                                        "{}: {}",
                                        t("Dosya oluşturuldu", "File created"),
                                        prop_clone.display_path
                                    ),
                                    &format!("{}: {}", t("Hedef", "Target"), saved_path.display()),
                                );
                                btn.set_label(t("Oluşturuldu", "Created"));
                                btn.set_sensitive(false);
                                rej_ref.set_visible(false);
                                cloud_prop.pulse(
                                    t("Dosya güvenle oluşturuldu", "File created safely"),
                                    FluidCloudTone::Success,
                                    false,
                                );
                            }
                            Err(err) => {
                                cloud_prop.pulse(
                                    &truncate_chars(&err, 42),
                                    FluidCloudTone::Danger,
                                    false,
                                );
                            }
                        }
                    });
                    let app_ref = approve_btn.clone();
                    let card_ref = p_card.clone();
                    reject_btn.connect_clicked(move |_| {
                        app_ref.set_sensitive(false);
                        card_ref.set_visible(false);
                    });

                    card.append(&p_card);
                }

                // Structured Blaze Cyber Security Audit Findings & Inline HITL PoC Cards
                if !msg.cyber_audit_summary.trim().is_empty() || !msg.cyber_findings.is_empty() {
                    if !msg.cyber_audit_summary.trim().is_empty() {
                        let sum_txt = if msg.cyber_evidence_count > 0 {
                            format!(
                                "{} · {} {}",
                                msg.cyber_audit_summary,
                                msg.cyber_evidence_count,
                                t("kanıt yapıtı", "evidence artifacts")
                            )
                        } else {
                            msg.cyber_audit_summary.clone()
                        };
                        let sum_lbl = Label::new(Some(&sum_txt));
                        sum_lbl.add_css_class("studio-kbd-hint");
                        configure_wrappable_chat_label(&sum_lbl);
                        card.append(&sum_lbl);
                    }
                    for finding in &msg.cyber_findings {
                        card.append(&build_cyber_finding_card(finding, fluid_cloud.clone()));
                    }
                }

                // Option-A Subtle Character Learning Badges (Automatic + 1-click Undo)
                if let Some(learn_box) =
                    build_character_learning_badges(&msg.character_learnings, fluid_cloud.clone())
                {
                    card.append(&learn_box);
                }

                if !msg.suggested_actions.is_empty() {
                    let action_box = GtkBox::new(Orientation::Vertical, 4);
                    for action in &msg.suggested_actions {
                        let abtn = Button::with_label(&action.label);
                        abtn.add_css_class("blazeai-action-chip");
                        abtn.set_halign(gtk4::Align::Start);
                        let cmd = action.command.clone();
                        let cloud_act = fluid_cloud.clone();
                        abtn.connect_clicked(move |_| {
                            if execute_suggested_action(&cmd) {
                                cloud_act.pulse(
                                    t("Uygulama açılıyor", "Launching application"),
                                    FluidCloudTone::Info,
                                    false,
                                );
                            }
                        });
                        action_box.append(&abtn);
                    }
                    card.append(&action_box);
                }

                chat_box.append(&card);
            }
        }
    }

    if pending_wait {
        let active_speaker = speaking_override
            .map(|s| s.to_string())
            .unwrap_or_else(|| cfg.effective_companion_name());
        let wait_lbl = Label::new(Some(&if ui_lang().is_tr() {
            format!("{} yanıt hazırlıyor...", active_speaker)
        } else {
            format!("{} is thinking...", active_speaker)
        }));
        wait_lbl.add_css_class("blazeai-msg-note");
        wait_lbl.set_halign(gtk4::Align::Start);
        chat_box.append(&wait_lbl);
    } else if store.is_group_chat() && !store.messages.is_empty() {
        let debate_row = GtkBox::new(Orientation::Horizontal, 8);
        debate_row.set_halign(gtk4::Align::Start);
        let debate_btn = Button::new();
        debate_btn.add_css_class("studio-debate-btn");
        let db_inner = GtkBox::new(Orientation::Horizontal, 6);
        db_inner.append(&build_symbolic_icon(
            &["mail-reply-all-symbolic", "system-users-symbolic"],
            "omnibar-header-icon",
        ));
        db_inner.append(&Label::new(Some(t(
            "Tartış (1 Tur Çapraz Değerlendirme)",
            "Debate (1 Cross-Critique Round)",
        ))));
        debate_btn.set_child(Some(&db_inner));
        let d_slot = dispatch_slot.clone();
        debate_btn.connect_clicked(move |_| {
            if let Some(ref f) = *d_slot.borrow() {
                f("__BLAZE_GROUP_DEBATE__".to_string());
            }
        });
        debate_row.append(&debate_btn);
        chat_box.append(&debate_row);
    }

    scroll_chat_to_bottom(chat_scroll);
}

pub(crate) fn is_cloud_provider_blocked_in_cyber_mode(
    cyber_enabled: bool,
    prov: BlazeAiProvider,
) -> bool {
    cyber_enabled
        && matches!(
            prov,
            BlazeAiProvider::Gemini | BlazeAiProvider::OpenAi | BlazeAiProvider::Anthropic
        )
}

pub(crate) fn cyber_image_attachments_ignored_notice() -> &'static str {
    t(
        "Siber Güvenlik Modu şu an görsel ekleri işlemez; yalnızca metin/kod analizi yürütüldü",
        "Cyber Security Mode does not process image attachments yet; text and code analysis only",
    )
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ResolvedCyberGroupDispatchPlan {
    pub cfg: OmnibarConfig,
    pub is_squad: bool,
    pub speaker_title: String,
    pub lead_char: CompanionCharacter,
}

/// Resolves group-chat participants inside Cyber Mode into either a multi-character
/// Cyber Squad plan (`is_squad = true`, `>= 2` eligible) or a single-character plan
/// whose cloned `OmnibarConfig` switches `active_character()` to that eligible member
/// so execution persona and UI attribution stay aligned.
pub(crate) fn resolve_cyber_group_dispatch_plan(
    base_cfg: &OmnibarConfig,
    participant_chars: &[CompanionCharacter],
) -> Option<ResolvedCyberGroupDispatchPlan> {
    let eligible_chars = filter_cyber_group_characters(participant_chars);
    let &lead_char = eligible_chars.first()?;
    let is_squad = eligible_chars.len() >= 2;
    let mut cfg = base_cfg.clone();
    let speaker_title = if is_squad {
        let squad_names: Vec<&'static str> =
            eligible_chars.iter().map(|c| c.display_name()).collect();
        format!(
            "{} ({})",
            t("Siber Takım", "Cyber Squad"),
            squad_names.join(" + ")
        )
    } else {
        cfg.apply_character_preset(lead_char);
        lead_char.display_name().to_string()
    };
    Some(ResolvedCyberGroupDispatchPlan {
        cfg,
        is_squad,
        speaker_title,
        lead_char,
    })
}

fn build_omnibar_ui_with_studio(
    main_loop: glib::MainLoop,
    studio_css_mgr: LiveStudioCssManager,
    start_in_studio: bool,
    initial_session_id: Option<String>,
    open_privacy_on_start: bool,
    initial_view: Option<StudioViewId>,
) {
    let _migrated_secrets = migrate_legacy_api_key_if_needed();
    let initial_cfg = SolarConfig::load();
    studio_css_mgr.apply(&initial_cfg.effective_appearance());
    let panel_open_init = initial_cfg.omnibar.companion_panel_open;
    let (init_w, init_h) = window_dimensions_for_panel_state(panel_open_init);

    let mut initial_store = LocalMemoryStore::load(initial_cfg.omnibar.ai_persist_chat);
    if let Some(ref sid) = initial_session_id {
        let _ = initial_store.switch_to_session(sid, initial_cfg.omnibar.ai_persist_chat);
    }
    let store_rc = Rc::new(RefCell::new(initial_store));
    let is_sending = Rc::new(Cell::new(false));
    let speaking_participant: Rc<RefCell<Option<ChatParticipant>>> = Rc::new(RefCell::new(None));
    let refresh_ui_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let open_settings_slot: Rc<RefCell<Option<Rc<dyn Fn(&'static str)>>>> =
        Rc::new(RefCell::new(None));
    let is_studio_mode = Rc::new(Cell::new(false));
    let studio_fullscreen = Rc::new(Cell::new(false));
    let studio_sidebar_open = Rc::new(Cell::new(true));
    let studio_nav_history = Rc::new(RefCell::new(StudioNavHistory::default()));
    let studio_nav_slot: Rc<RefCell<Option<Rc<dyn Fn(StudioViewId, bool)>>>> =
        Rc::new(RefCell::new(None));
    let hero_avatar_slot: Rc<RefCell<Option<CompanionAvatarWidget>>> = Rc::new(RefCell::new(None));
    let on_hero_avatar_click_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let voice_speaker = VoiceSpeaker::new();
    let active_recording: Rc<RefCell<Option<ActiveRecording>>> = Rc::new(RefCell::new(None));
    let staged_images: Rc<RefCell<Vec<StagedImage>>> = Rc::new(RefCell::new(Vec::new()));
    let staged_files: Rc<RefCell<Vec<StagedTextFile>>> = Rc::new(RefCell::new(Vec::new()));
    let dispatch_slot: Rc<RefCell<Option<Rc<dyn Fn(String)>>>> = Rc::new(RefCell::new(None));
    let voice_stage_slot: Rc<RefCell<Option<VoiceStageHandle>>> = Rc::new(RefCell::new(None));
    let local_pull_cancel = Arc::new(AtomicBool::new(false));
    let tts_dl_cancel = Arc::new(AtomicBool::new(false));
    let stt_dl_cancel = Arc::new(AtomicBool::new(false));

    let window = Window::builder()
        .title("Solar Omnibar")
        .decorated(false)
        .default_width(init_w)
        .default_height(init_h)
        .resizable(false)
        .build();

    install_borderless_window_resize(&window, is_studio_mode.clone());

    let loop_quit = main_loop.clone();
    let spk_on_close = voice_speaker.clone();
    let rec_on_close = active_recording.clone();
    let vs_on_close = voice_stage_slot.clone();
    window.connect_close_request(move |_| {
        spk_on_close.stop();
        if let Some(rec) = rec_on_close.borrow_mut().take() {
            rec.cancel();
        }
        if let Some(ref vs) = *vs_on_close.borrow() {
            vs.cancel_active_capture();
        }
        if !OMNIBAR_REBUILDING_FOR_LANG.load(Ordering::SeqCst) {
            crate::studio_views::stop_managed_llama_server_if_running();
            let _ = std::fs::remove_file(omnibar_pid_file());
            loop_quit.quit();
        }
        glib::Propagation::Proceed
    });

    let window_vbox = GtkBox::new(Orientation::Vertical, 0);
    window_vbox.add_css_class("omnibar-card");
    window_vbox.set_size_request(init_w, init_h);

    // =========================================================================
    // BLAZE AI MOTION TOP CHROME BAR (Draggable via native GTK4 WindowHandle)
    // =========================================================================
    let studio_topbar_handle = WindowHandle::new();
    studio_topbar_handle.set_visible(false);

    let studio_topbar = GtkBox::new(Orientation::Horizontal, 6);
    studio_topbar.add_css_class("studio-topbar");
    studio_topbar.set_valign(gtk4::Align::Center);

    let top_brand_mark = build_studio_brand_mark(20);
    top_brand_mark.set_valign(gtk4::Align::Center);
    studio_topbar.append(&top_brand_mark);

    let top_brand_lbl = Label::new(Some("Blaze AI Motion"));
    top_brand_lbl.add_css_class("studio-brand-title");
    top_brand_lbl.set_valign(gtk4::Align::Center);
    top_brand_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    top_brand_lbl.set_width_chars(6);
    top_brand_lbl.set_margin_end(4);
    studio_topbar.append(&top_brand_lbl);

    let sb_show_btn = Button::new();
    sb_show_btn.add_css_class("studio-topbar-btn");
    sb_show_btn.set_tooltip_text(Some(t(
        "Kenar çubuğunu göster veya gizle (Ctrl+B)",
        "Show or hide sidebar (Ctrl+B)",
    )));
    sb_show_btn.set_child(Some(&build_symbolic_icon(
        &["sidebar-show-symbolic", "view-list-symbolic"],
        "omnibar-header-icon",
    )));
    studio_topbar.append(&sb_show_btn);

    // Flexible middle strip wrapped in External-policy horizontal ScrolledWindow so
    // Blaze AI Motion can resize smoothly down to compact widths on low-res / high-DPI displays
    let studio_topbar_mid_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::External)
        .vscrollbar_policy(gtk4::PolicyType::Never)
        .propagate_natural_height(true)
        .propagate_natural_width(false)
        .min_content_width(120)
        .hexpand(true)
        .build();
    studio_topbar_mid_scroll.add_css_class("studio-topbar-scroll");
    studio_topbar_mid_scroll.set_valign(gtk4::Align::Center);

    let studio_topbar_mid = GtkBox::new(Orientation::Horizontal, 4);
    studio_topbar_mid.set_valign(gtk4::Align::Center);
    studio_topbar_mid.set_hexpand(true);

    let nav_back_btn = Button::new();
    nav_back_btn.add_css_class("studio-topbar-btn");
    nav_back_btn.set_tooltip_text(Some(t("Önceki görünüm", "Previous view")));
    nav_back_btn.set_sensitive(false);
    nav_back_btn.set_child(Some(&build_symbolic_icon(
        &["go-previous-symbolic"],
        "omnibar-header-icon",
    )));
    studio_topbar_mid.append(&nav_back_btn);

    let nav_fwd_btn = Button::new();
    nav_fwd_btn.add_css_class("studio-topbar-btn");
    nav_fwd_btn.set_tooltip_text(Some(t("Sonraki görünüm", "Next view")));
    nav_fwd_btn.set_sensitive(false);
    nav_fwd_btn.set_child(Some(&build_symbolic_icon(
        &["go-next-symbolic"],
        "omnibar-header-icon",
    )));
    studio_topbar_mid.append(&nav_fwd_btn);

    let cmd_palette_btn = Button::new();
    cmd_palette_btn.add_css_class("studio-topbar-btn");
    cmd_palette_btn.set_tooltip_text(Some(t(
        "Komut paletini aç (Ctrl+K)",
        "Open Command Palette (Ctrl+K)",
    )));
    cmd_palette_btn.set_child(Some(&build_symbolic_icon(
        &["system-search-symbolic", "edit-find-symbolic"],
        "omnibar-header-icon",
    )));
    studio_topbar_mid.append(&cmd_palette_btn);

    let top_vdiv = Separator::new(Orientation::Vertical);
    top_vdiv.set_margin_start(4);
    top_vdiv.set_margin_end(4);
    studio_topbar_mid.append(&top_vdiv);

    let breadcrumb_lbl = Label::new(Some(StudioViewId::Workspace.title()));
    breadcrumb_lbl.add_css_class("studio-breadcrumb");
    breadcrumb_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    breadcrumb_lbl.set_max_width_chars(18);
    studio_topbar_mid.append(&breadcrumb_lbl);

    let top_spacer = GtkBox::new(Orientation::Horizontal, 0);
    top_spacer.set_hexpand(true);
    studio_topbar_mid.append(&top_spacer);

    // Live 6-Character Selector Pill (replaces concept's persona dropdown)
    let studio_persona_btn = Button::new();
    studio_persona_btn.add_css_class("studio-persona-pill");
    studio_persona_btn.set_tooltip_text(Some(t(
        "BlazeAI karakterini değiştir veya özelleştir",
        "Switch or customize BlazeAI character",
    )));
    let persona_pill_row = GtkBox::new(Orientation::Horizontal, 7);
    let top_mini_avatar = CompanionAvatarWidget::new_with_glasses(
        initial_cfg.omnibar.companion_shape,
        initial_cfg.omnibar.companion_expression,
        &initial_cfg.omnibar.companion_color,
        initial_cfg.omnibar.wears_round_glasses(),
        22,
    );
    top_mini_avatar.bind_window(&window);
    persona_pill_row.append(top_mini_avatar.widget());
    let top_persona_name_lbl = Label::new(Some(&initial_cfg.omnibar.effective_companion_name()));
    top_persona_name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    top_persona_name_lbl.set_max_width_chars(14);
    persona_pill_row.append(&top_persona_name_lbl);
    persona_pill_row.append(&build_symbolic_icon(
        &["pan-down-symbolic"],
        "omnibar-header-icon",
    ));
    studio_persona_btn.set_child(Some(&persona_pill_row));
    studio_topbar_mid.append(&studio_persona_btn);

    // Multi-Character / Multi-Model Group Chat Participant Chips + "+ Katılımcı" Button
    let group_participants_bar = GtkBox::new(Orientation::Horizontal, 5);
    group_participants_bar.set_visible(false);
    studio_topbar_mid.append(&group_participants_bar);

    let add_participant_btn = Button::new();
    add_participant_btn.add_css_class("studio-topbar-btn");
    add_participant_btn.set_tooltip_text(Some(t(
        "Çoklu sohbete karakter/model ekle (ör. Stolas + Persephone)",
        "Add another character/model to this chat room (e.g. Stolas + Persephone)",
    )));
    let add_p_row = GtkBox::new(Orientation::Horizontal, 4);
    add_p_row.append(&build_symbolic_icon(
        &["contact-new-symbolic", "list-add-symbolic"],
        "omnibar-header-icon",
    ));
    add_p_row.append(&Label::new(Some(t("+ Katılımcı", "+ Member"))));
    add_participant_btn.set_child(Some(&add_p_row));
    studio_topbar_mid.append(&add_participant_btn);

    let top_model_lbl = Label::new(Some(&initial_cfg.omnibar.effective_ai_model()));
    top_model_lbl.add_css_class("studio-model-readout");
    top_model_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    top_model_lbl.set_max_width_chars(18);
    studio_topbar_mid.append(&top_model_lbl);

    let top_voice_btn = Button::new();
    top_voice_btn.add_css_class("studio-secondary-btn");
    top_voice_btn.set_tooltip_text(Some(t(
        "Sesli Sohbet Sahnesini aç (Ctrl+Shift+V)",
        "Open Voice Chat Stage (Ctrl+Shift+V)",
    )));
    let top_voice_row = GtkBox::new(Orientation::Horizontal, 5);
    top_voice_row.append(&build_symbolic_icon(
        &["audio-input-microphone-symbolic", "audio-headphones-symbolic"],
        "omnibar-header-icon",
    ));
    top_voice_row.append(&Label::new(Some(t("Sesli", "Voice"))));
    top_voice_btn.set_child(Some(&top_voice_row));
    studio_topbar_mid.append(&top_voice_btn);

    let top_theme_btn = Button::new();
    top_theme_btn.add_css_class("studio-topbar-btn");
    top_theme_btn.set_tooltip_text(Some(t("Tema Stüdyosunu aç", "Open Theme Studio")));
    top_theme_btn.set_child(Some(&build_symbolic_icon(
        &["preferences-desktop-theme-symbolic", "applications-graphics-symbolic"],
        "omnibar-header-icon",
    )));
    studio_topbar_mid.append(&top_theme_btn);

    let top_settings_btn = Button::new();
    top_settings_btn.add_css_class("studio-topbar-btn");
    top_settings_btn.set_tooltip_text(Some(t("Ayarları aç (Ctrl+,)", "Open Settings (Ctrl+,)")));
    top_settings_btn.set_child(Some(&build_symbolic_icon(
        &["emblem-system-symbolic", "preferences-system-symbolic"],
        "omnibar-header-icon",
    )));
    studio_topbar_mid.append(&top_settings_btn);

    studio_topbar_mid_scroll.set_child(Some(&studio_topbar_mid));
    studio_topbar.append(&studio_topbar_mid_scroll);

    let return_classic_btn = Button::with_label(t("Klasik", "Classic"));
    return_classic_btn.add_css_class("studio-secondary-btn");
    return_classic_btn.set_tooltip_text(Some(t(
        "Klasik Omnibar (AI + Uygulama Arama) görünümüne dön (Ctrl+Shift+E)",
        "Return to Classic Omnibar (AI + App Launcher) (Ctrl+Shift+E)",
    )));
    studio_topbar.append(&return_classic_btn);

    // Studio-only Fullscreen toggle button (never shown in Classic Omnibar mode)
    let studio_fullscreen_btn = Button::new();
    studio_fullscreen_btn.add_css_class("studio-topbar-btn");
    studio_fullscreen_btn.set_tooltip_text(Some(t("Tam ekran (F11)", "Fullscreen (F11)")));
    studio_fullscreen_btn.set_child(Some(&build_symbolic_icon(
        &["view-fullscreen-symbolic", "window-maximize-symbolic"],
        "omnibar-header-icon",
    )));
    studio_topbar.append(&studio_fullscreen_btn);

    let studio_close_btn = Button::new();
    studio_close_btn.add_css_class("studio-topbar-btn");
    studio_close_btn.add_css_class("lf-win-close");
    studio_close_btn.set_tooltip_text(Some(t("Kapat", "Close")));
    studio_close_btn.set_child(Some(&build_symbolic_icon(
        &["window-close-symbolic"],
        "omnibar-header-icon",
    )));
    studio_topbar.append(&studio_close_btn);

    studio_topbar_handle.set_child(Some(&studio_topbar));
    window_vbox.append(&studio_topbar_handle);

    let root_box = GtkBox::new(Orientation::Horizontal, 0);
    root_box.set_vexpand(true);
    root_box.set_hexpand(true);
    window_vbox.append(&root_box);

    // =========================================================================
    // BLAZE AI MOTION SIDEBAR (Smooth SlideRight Revealer + 5 Views + Sessions)
    // =========================================================================
    let studio_sidebar_revealer = Revealer::new();
    studio_sidebar_revealer.set_transition_type(RevealerTransitionType::SlideRight);
    studio_sidebar_revealer.set_transition_duration(200);
    studio_sidebar_revealer.set_reveal_child(false);
    studio_sidebar_revealer.set_visible(false);

    let studio_sidebar = GtkBox::new(Orientation::Vertical, 8);
    studio_sidebar.add_css_class("studio-motion-sidebar");
    studio_sidebar.set_size_request(214, -1);
    studio_sidebar.set_hexpand(false);
    studio_sidebar.set_vexpand(true);

    let studio_new_chat_btn = Button::new();
    studio_new_chat_btn.add_css_class("studio-new-session-btn");
    let snc_row = GtkBox::new(Orientation::Horizontal, 8);
    snc_row.append(&build_symbolic_icon(
        &["list-add-symbolic", "document-new-symbolic"],
        "omnibar-header-icon",
    ));
    snc_row.append(&Label::new(Some(t("Yeni Oturum", "New Session"))));
    studio_new_chat_btn.set_child(Some(&snc_row));
    studio_sidebar.append(&studio_new_chat_btn);

    // 5 Primary Studio Navigation Items
    let studio_nav_box = GtkBox::new(Orientation::Vertical, 2);
    let studio_nav_buttons: Rc<RefCell<Vec<(StudioViewId, Button)>>> =
        Rc::new(RefCell::new(Vec::new()));
    let sidebar_models_count_lbl = Label::new(None);
    sidebar_models_count_lbl.add_css_class("studio-kbd-hint");
    sidebar_models_count_lbl.set_visible(false);

    for vid in StudioViewId::ALL {
        let nb = Button::new();
        nb.add_css_class("studio-nav-item");
        if vid == StudioViewId::Workspace {
            nb.add_css_class("studio-nav-item-active");
        }
        let nrow = GtkBox::new(Orientation::Horizontal, 10);
        nrow.append(&build_symbolic_icon(
            vid.icon_candidates(),
            "omnibar-header-icon",
        ));
        let nlbl = Label::new(Some(vid.title()));
        nlbl.set_hexpand(true);
        nlbl.set_halign(gtk4::Align::Start);
        nrow.append(&nlbl);
        if vid == StudioViewId::Models {
            nrow.append(&sidebar_models_count_lbl);
        }
        nb.set_child(Some(&nrow));
        studio_nav_box.append(&nb);
        studio_nav_buttons.borrow_mut().push((vid, nb));
    }
    studio_sidebar.append(&studio_nav_box);
    studio_sidebar.append(&Separator::new(Orientation::Horizontal));

    let sb_proj_hdr = GtkBox::new(Orientation::Horizontal, 6);
    let sb_proj_lbl = Label::new(Some(t("Projeler", "Projects")));
    sb_proj_lbl.add_css_class("studio-sidebar-heading");
    sb_proj_lbl.set_hexpand(true);
    sb_proj_lbl.set_halign(gtk4::Align::Start);
    sb_proj_hdr.append(&sb_proj_lbl);
    let studio_add_proj_btn = Button::new();
    studio_add_proj_btn.add_css_class("studio-topbar-btn");
    studio_add_proj_btn.set_tooltip_text(Some(t("Yeni proje klasörü ekle", "Add project folder")));
    studio_add_proj_btn.set_child(Some(&build_symbolic_icon(
        &["folder-new-symbolic", "list-add-symbolic"],
        "omnibar-header-icon",
    )));
    sb_proj_hdr.append(&studio_add_proj_btn);
    studio_sidebar.append(&sb_proj_hdr);

    let studio_projects_box = GtkBox::new(Orientation::Vertical, 3);
    studio_sidebar.append(&studio_projects_box);

    let sb_chats_lbl = Label::new(Some(t("Oturumlar", "Sessions")));
    sb_chats_lbl.add_css_class("studio-sidebar-heading");
    sb_chats_lbl.set_halign(gtk4::Align::Start);
    sb_chats_lbl.set_margin_top(6);
    studio_sidebar.append(&sb_chats_lbl);

    let studio_chats_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_width(false)
        .propagate_natural_height(false)
        .vexpand(true)
        .build();
    let studio_chats_box = GtkBox::new(Orientation::Vertical, 3);
    studio_chats_scroll.set_child(Some(&studio_chats_box));
    studio_sidebar.append(&studio_chats_scroll);

    studio_sidebar.append(&Separator::new(Orientation::Horizontal));

    let studio_settings_btn = Button::new();
    studio_settings_btn.add_css_class("studio-nav-item");
    let sset_row = GtkBox::new(Orientation::Horizontal, 8);
    sset_row.append(&build_symbolic_icon(
        &["emblem-system-symbolic", "preferences-system-symbolic"],
        "omnibar-header-icon",
    ));
    let sset_lbl = Label::new(Some(t("Ayarlar", "Settings")));
    sset_lbl.set_hexpand(true);
    sset_lbl.set_halign(gtk4::Align::Start);
    let sset_kbd = Label::new(Some("Ctrl+,"));
    sset_kbd.add_css_class("studio-kbd-hint");
    sset_row.append(&sset_lbl);
    sset_row.append(&sset_kbd);
    studio_settings_btn.set_child(Some(&sset_row));
    studio_sidebar.append(&studio_settings_btn);

    let studio_sidebar_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_width(true)
        .propagate_natural_height(false)
        .vexpand(true)
        .build();
    studio_sidebar_scroll.add_css_class("studio-topbar-scroll");
    studio_sidebar_scroll.set_child(Some(&studio_sidebar));

    studio_sidebar_revealer.set_child(Some(&studio_sidebar_scroll));
    root_box.append(&studio_sidebar_revealer);

    // =========================================================================
    // CANVAS FRAME & 5-VIEW STUDIO STACK (Classic Left Pane <-> Rounded Canvas)
    // =========================================================================
    let studio_canvas_frame = GtkBox::new(Orientation::Vertical, 0);
    studio_canvas_frame.add_css_class("omnibar-left-pane");
    studio_canvas_frame.set_size_request(356, -1);
    studio_canvas_frame.set_hexpand(false);
    studio_canvas_frame.set_vexpand(true);
    studio_canvas_frame.set_visible(panel_open_init);

    let studio_stack = Stack::new();
    studio_stack.set_transition_type(gtk4::StackTransitionType::Crossfade);
    studio_stack.set_transition_duration(200);
    studio_stack.set_vhomogeneous(false);
    studio_stack.set_hhomogeneous(false);
    studio_stack.set_hexpand(true);
    studio_stack.set_vexpand(true);
    studio_canvas_frame.append(&studio_stack);

    // Workspace View (Classic Left Pane + Studio Center Chat Stage)
    let left_pane = GtkBox::new(Orientation::Vertical, 10);
    left_pane.set_hexpand(true);
    left_pane.set_vexpand(true);

    let left_top = GtkBox::new(Orientation::Horizontal, 10);
    left_top.set_valign(gtk4::Align::Center);

    let avatar = CompanionAvatarWidget::new_with_glasses(
        initial_cfg.omnibar.companion_shape,
        initial_cfg.omnibar.companion_expression,
        &initial_cfg.omnibar.companion_color,
        initial_cfg.omnibar.wears_round_glasses(),
        52,
    );
    avatar.bind_window(&window);
    left_top.append(avatar.widget());

    let meta_col = GtkBox::new(Orientation::Vertical, 4);
    meta_col.set_hexpand(true);
    meta_col.set_valign(gtk4::Align::Center);

    let name_ctrl_row = GtkBox::new(Orientation::Horizontal, 4);
    name_ctrl_row.set_valign(gtk4::Align::Center);

    let companion_name_lbl = Label::new(Some(&initial_cfg.omnibar.effective_companion_name()));
    companion_name_lbl.add_css_class("companion-name-title");
    companion_name_lbl.set_hexpand(true);
    companion_name_lbl.set_halign(gtk4::Align::Start);
    companion_name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    name_ctrl_row.append(&companion_name_lbl);

    let edit_btn = Button::new();
    edit_btn.add_css_class("lf-win-btn");
    edit_btn.set_tooltip_text(Some(t("Karakteri özelleştir", "Customize character")));
    edit_btn.set_child(Some(&build_symbolic_icon(
        &["document-edit-symbolic"],
        "omnibar-header-icon",
    )));
    name_ctrl_row.append(&edit_btn);

    let chats_btn = Button::new();
    chats_btn.add_css_class("lf-win-btn");
    chats_btn.set_tooltip_text(Some(t(
        "Sohbetler (geçmiş konuşmalar)",
        "Chats (past conversations)",
    )));
    chats_btn.set_child(Some(&build_symbolic_icon(
        &["document-open-recent-symbolic", "view-list-symbolic"],
        "omnibar-header-icon",
    )));
    name_ctrl_row.append(&chats_btn);

    let new_chat_btn = Button::new();
    new_chat_btn.add_css_class("lf-win-btn");
    new_chat_btn.set_tooltip_text(Some(t(
        "Yeni sohbet (önceki sohbet kaydedilir)",
        "New chat (previous chat is saved)",
    )));
    new_chat_btn.set_child(Some(&build_symbolic_icon(
        &["list-add-symbolic", "document-new-symbolic"],
        "omnibar-header-icon",
    )));
    name_ctrl_row.append(&new_chat_btn);

    let expand_studio_btn = Button::new();
    expand_studio_btn.add_css_class("lf-win-btn");
    expand_studio_btn.set_tooltip_text(Some(t(
        "Tam AI Stüdyo moduna büyüt (Ctrl+Shift+E)",
        "Expand to Full AI Studio mode (Ctrl+Shift+E)",
    )));
    expand_studio_btn.set_child(Some(&build_symbolic_icon(
        &["view-fullscreen-symbolic", "window-maximize-symbolic"],
        "omnibar-header-icon",
    )));
    name_ctrl_row.append(&expand_studio_btn);

    let gear_btn = Button::new();
    gear_btn.add_css_class("lf-win-btn");
    gear_btn.set_tooltip_text(Some(t(
        "BlazeAI ve yerel hafıza ayarları",
        "BlazeAI & local memory settings",
    )));
    gear_btn.set_child(Some(&build_symbolic_icon(
        &["emblem-system-symbolic", "preferences-system-symbolic"],
        "omnibar-header-icon",
    )));
    name_ctrl_row.append(&gear_btn);

    meta_col.append(&name_ctrl_row);

    let sub_model_row = GtkBox::new(Orientation::Horizontal, 6);
    sub_model_row.set_valign(gtk4::Align::Center);

    let companion_arch_lbl = Label::new(Some(effective_companion_subtitle_i18n(&initial_cfg.omnibar)));
    companion_arch_lbl.add_css_class("companion-archetype-sub");
    companion_arch_lbl.set_hexpand(true);
    companion_arch_lbl.set_halign(gtk4::Align::Start);
    companion_arch_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    sub_model_row.append(&companion_arch_lbl);

    let model_btn = Button::new();
    model_btn.add_css_class("model-pill-btn");
    model_btn.set_tooltip_text(Some(t("Desteklenen modelleri seç", "Select supported models")));
    let model_btn_box = GtkBox::new(Orientation::Horizontal, 4);
    let initial_secrets = BlazeAiSecrets::load();
    let model_btn_lbl = Label::new(Some(&format_model_chip_for_state(
        &initial_cfg.omnibar,
        &initial_secrets,
    )));
    model_btn_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    model_btn_lbl.set_max_width_chars(18);
    model_btn_box.append(&model_btn_lbl);
    model_btn_box.append(&build_symbolic_icon(
        &["pan-down-symbolic"],
        "omnibar-header-icon",
    ));
    model_btn.set_child(Some(&model_btn_box));
    sub_model_row.append(&model_btn);

    meta_col.append(&sub_model_row);
    left_top.append(&meta_col);
    left_pane.append(&left_top);

    // Persistent Cyber Mode Warning Banner (STRICTLY Studio-only when cyber_security.enabled == true)
    let cyber_warning_banner = GtkBox::new(Orientation::Vertical, 6);
    cyber_warning_banner.add_css_class("studio-cyber-warning-banner");
    cyber_warning_banner.set_visible(false);

    let cyber_banner_top = GtkBox::new(Orientation::Horizontal, 8);
    cyber_banner_top.append(&build_symbolic_icon(
        &["security-high-symbolic", "dialog-warning-symbolic"],
        "omnibar-header-icon",
    ));
    let (init_banner_title, init_banner_sub) = cyber_mode_banner_copy();
    let cyber_banner_title_lbl = Label::new(Some(init_banner_title));
    cyber_banner_title_lbl.add_css_class("studio-cyber-warning-title");
    cyber_banner_title_lbl.set_hexpand(true);
    cyber_banner_title_lbl.set_halign(gtk4::Align::Start);
    cyber_banner_top.append(&cyber_banner_title_lbl);

    let cyber_banner_settings_btn = Button::with_label(t("Ayarlar", "Settings"));
    cyber_banner_settings_btn.add_css_class("studio-secondary-btn");
    cyber_banner_settings_btn.set_tooltip_text(Some(t(
        "Siber Güvenlik Modunu Ayarlar > Siber sekmesinden yönetin",
        "Manage Cyber Security Mode in Settings > Cyber",
    )));
    {
        let os_slot = open_settings_slot.clone();
        cyber_banner_settings_btn.connect_clicked(move |_| {
            if let Some(ref open_set) = *os_slot.borrow() {
                open_set("cyber");
            }
        });
    }
    cyber_banner_top.append(&cyber_banner_settings_btn);
    cyber_warning_banner.append(&cyber_banner_top);

    let cyber_banner_sub_lbl = Label::new(Some(init_banner_sub));
    cyber_banner_sub_lbl.add_css_class("studio-cyber-warning-sub");
    cyber_banner_sub_lbl.set_wrap(true);
    cyber_banner_sub_lbl.set_xalign(0.0);
    cyber_banner_sub_lbl.set_halign(gtk4::Align::Start);
    cyber_warning_banner.append(&cyber_banner_sub_lbl);

    let cyber_banner_chips = GtkBox::new(Orientation::Horizontal, 6);
    let cyber_chip_scope = Label::new(None);
    cyber_chip_scope.add_css_class("studio-cyber-chip");
    let cyber_chip_qemu = Label::new(None);
    cyber_chip_qemu.add_css_class("studio-cyber-chip");
    let cyber_chip_local = Label::new(None);
    cyber_chip_local.add_css_class("studio-cyber-chip");
    cyber_banner_chips.append(&cyber_chip_scope);
    cyber_banner_chips.append(&cyber_chip_qemu);
    cyber_banner_chips.append(&cyber_chip_local);
    cyber_warning_banner.append(&cyber_banner_chips);

    left_pane.append(&cyber_warning_banner);

    // Chat stage: docked top-left live character (active Studio chats) + fluid scrollable stream
    let chat_stage_row = GtkBox::new(Orientation::Horizontal, 14);
    chat_stage_row.set_hexpand(true);
    chat_stage_row.set_vexpand(true);

    let docked_avatar_revealer = Revealer::new();
    docked_avatar_revealer.set_transition_type(RevealerTransitionType::Crossfade);
    docked_avatar_revealer.set_transition_duration(220);
    docked_avatar_revealer.set_reveal_child(false);
    docked_avatar_revealer.set_visible(false);
    docked_avatar_revealer.set_valign(gtk4::Align::Start);
    docked_avatar_revealer.set_halign(gtk4::Align::Start);

    let docked_avatar_col = GtkBox::new(Orientation::Vertical, 4);
    docked_avatar_col.add_css_class("studio-docked-avatar-panel");
    docked_avatar_col.set_valign(gtk4::Align::Start);
    docked_avatar_col.set_halign(gtk4::Align::Center);

    let docked_chat_avatar = CompanionAvatarWidget::new_with_glasses(
        initial_cfg.omnibar.companion_shape,
        initial_cfg.omnibar.companion_expression,
        &initial_cfg.omnibar.companion_color,
        initial_cfg.omnibar.wears_round_glasses(),
        52,
    );
    docked_chat_avatar.bind_window(&window);
    docked_chat_avatar.set_idle_gaze(0.70, 0.25);

    let docked_avatar_btn = Button::new();
    docked_avatar_btn.add_css_class("studio-docked-avatar-btn");
    docked_avatar_btn.set_tooltip_text(Some(t(
        "Karakter değiştir veya özelleştir",
        "Switch or customize character",
    )));
    docked_avatar_btn.set_halign(gtk4::Align::Center);
    docked_avatar_btn.set_child(Some(docked_chat_avatar.widget()));
    docked_avatar_col.append(&docked_avatar_btn);

    let docked_avatar_name_lbl = Label::new(Some(&initial_cfg.omnibar.effective_companion_name()));
    docked_avatar_name_lbl.add_css_class("studio-docked-avatar-caption");
    docked_avatar_name_lbl.set_halign(gtk4::Align::Center);
    docked_avatar_name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    docked_avatar_name_lbl.set_max_width_chars(11);
    docked_avatar_col.append(&docked_avatar_name_lbl);

    docked_avatar_revealer.set_child(Some(&docked_avatar_col));
    chat_stage_row.append(&docked_avatar_revealer);

    let chat_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_width(false)
        .propagate_natural_height(false)
        .hexpand(true)
        .vexpand(true)
        .build();
    chat_scroll.add_css_class("blazeai-chat-scroll");

    let chat_feed_wrap = GtkBox::new(Orientation::Vertical, 10);
    chat_feed_wrap.set_hexpand(true);

    let chat_box = GtkBox::new(Orientation::Vertical, 10);
    chat_box.set_hexpand(true);
    chat_feed_wrap.append(&chat_box);

    let live_panel = LiveTurnStreamPanel::new(&chat_scroll);
    chat_feed_wrap.append(&live_panel.root);

    chat_scroll.set_child(Some(&chat_feed_wrap));
    chat_stage_row.append(&chat_scroll);
    left_pane.append(&chat_stage_row);

    let diff_drawer = StudioDiffDrawer::new();
    let bg_drawer = StudioBgTasksDrawer::new();

    let studio_live_status_bar = GtkBox::new(Orientation::Horizontal, 8);
    studio_live_status_bar.add_css_class("blazeai-status-strip");
    studio_live_status_bar.set_halign(gtk4::Align::Start);
    studio_live_status_bar.append(&diff_drawer.pill_btn);
    studio_live_status_bar.append(&bg_drawer.pill_btn);
    left_pane.append(&studio_live_status_bar);
    left_pane.append(&diff_drawer.drawer_box);
    left_pane.append(&bg_drawer.drawer_box);

    // =========================================================================
    // DOUBLE-SHELL NESTED COMPOSER DECK (Blaze AI Motion Tray + Inner Card)
    // =========================================================================
    let composer_card = GtkBox::new(Orientation::Vertical, 6);
    composer_card.add_css_class("blazeai-composer-card");

    // Top Open Context Shelf: Bu Bilgisayar · Proje yok · Slash badge · Permissions
    let composer_ctx_row = GtkBox::new(Orientation::Horizontal, 8);

    let studio_target_chip = GtkBox::new(Orientation::Horizontal, 5);
    studio_target_chip.append(&build_symbolic_icon(
        &["computer-symbolic"],
        "omnibar-header-icon",
    ));
    let target_lbl = Label::new(Some(t("Bu Bilgisayar", "This Computer")));
    target_lbl.add_css_class("studio-view-sub");
    studio_target_chip.append(&target_lbl);
    studio_target_chip.set_visible(false);
    composer_ctx_row.append(&studio_target_chip);

    let project_btn = Button::new();
    project_btn.add_css_class("blazeai-ctx-pill");
    project_btn.set_tooltip_text(Some(t(
        "Çalışma alanı / proje klasörü seç",
        "Select workspace / project folder",
    )));
    let project_btn_row = GtkBox::new(Orientation::Horizontal, 4);
    project_btn_row.append(&build_symbolic_icon(
        &["folder-symbolic"],
        "omnibar-header-icon",
    ));
    let project_btn_lbl = Label::new(Some(&active_project_label_i18n(&initial_cfg.omnibar)));
    project_btn_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    project_btn_lbl.set_max_width_chars(18);
    project_btn_row.append(&project_btn_lbl);
    project_btn_row.append(&build_symbolic_icon(
        &["pan-down-symbolic"],
        "omnibar-header-icon",
    ));
    project_btn.set_child(Some(&project_btn_row));
    composer_ctx_row.append(&project_btn);

    let slash_mode_badge = Label::new(None);
    slash_mode_badge.add_css_class("blazeai-local-rec-badge");
    slash_mode_badge.set_visible(false);
    composer_ctx_row.append(&slash_mode_badge);

    let ctx_spacer = GtkBox::new(Orientation::Horizontal, 0);
    ctx_spacer.set_hexpand(true);
    composer_ctx_row.append(&ctx_spacer);

    let perm_btn = Button::new();
    perm_btn.add_css_class("blazeai-ctx-pill");
    perm_btn.set_tooltip_text(Some(t(
        "Yerel İzinler (İnceleme İste / Varsayılan / Otomatik / Turbo)",
        "Local Permissions (Request Review / Default / Auto / Turbo)",
    )));
    let perm_btn_row = GtkBox::new(Orientation::Horizontal, 4);
    let perm_btn_icon = build_symbolic_icon(
        initial_cfg.omnibar.ai_permission_mode.icon_candidates(),
        "omnibar-header-icon",
    );
    let perm_btn_lbl = Label::new(Some(permission_mode_title(
        initial_cfg.omnibar.ai_permission_mode,
    )));
    perm_btn_row.append(&perm_btn_icon);
    perm_btn_row.append(&perm_btn_lbl);
    perm_btn_row.append(&build_symbolic_icon(
        &["pan-down-symbolic"],
        "omnibar-header-icon",
    ));
    perm_btn.set_child(Some(&perm_btn_row));
    composer_ctx_row.append(&perm_btn);

    composer_card.append(&composer_ctx_row);

    // Inner Nested Elevated Input Card
    let composer_inner = GtkBox::new(Orientation::Vertical, 6);

    // Multi-image & file thumbnail preview strip (hidden when empty)
    let attachment_strip_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Automatic)
        .vscrollbar_policy(gtk4::PolicyType::Never)
        .propagate_natural_height(true)
        .build();
    attachment_strip_scroll.set_visible(false);
    let attachment_strip_box = GtkBox::new(Orientation::Horizontal, 6);
    attachment_strip_scroll.set_child(Some(&attachment_strip_box));
    composer_inner.append(&attachment_strip_scroll);

    // Prompt input + Send button
    let blazeai_input_wrap = GtkBox::new(Orientation::Horizontal, 4);
    blazeai_input_wrap.add_css_class("blazeai-input-wrap");

    let blazeai_entry = Entry::new();
    blazeai_entry.add_css_class("blazeai-entry");
    blazeai_entry.set_hexpand(true);
    blazeai_entry.set_placeholder_text(Some(blazeai_placeholder_text(
        &initial_cfg.omnibar,
        &BlazeAiSecrets::load(),
    )));
    blazeai_input_wrap.append(&blazeai_entry);

    let send_btn = Button::new();
    send_btn.add_css_class("blazeai-send-btn");
    send_btn.set_tooltip_text(Some(t("Gönder", "Send")));
    send_btn.set_child(Some(&build_symbolic_icon(
        &["document-send-symbolic", "mail-send-symbolic", "go-next-symbolic"],
        "omnibar-header-icon",
    )));
    blazeai_input_wrap.append(&send_btn);
    composer_inner.append(&blazeai_input_wrap);

    // Bottom multimodal toolbar inside composer: [+], Model (Studio), Screen, Think, Web, Mic, Stop TTS, Local Models
    let blazeai_tool_bar = GtkBox::new(Orientation::Horizontal, 4);
    blazeai_tool_bar.add_css_class("blazeai-tool-bar");

    let attach_btn = Button::new();
    attach_btn.add_css_class("blazeai-chip-toggle");
    attach_btn.set_tooltip_text(Some(t(
        "Görsel veya kod dosyası ekle (+ / Ctrl+V)",
        "Attach image or code file (+ / Ctrl+V)",
    )));
    attach_btn.set_child(Some(&build_symbolic_icon(
        &["list-add-symbolic"],
        "omnibar-header-icon",
    )));
    blazeai_tool_bar.append(&attach_btn);

    let studio_composer_model_btn = Button::new();
    studio_composer_model_btn.add_css_class("studio-composer-pill");
    studio_composer_model_btn.set_tooltip_text(Some(t(
        "Bulut veya yerel model değiştir",
        "Switch cloud or local model",
    )));
    let scm_row = GtkBox::new(Orientation::Horizontal, 5);
    scm_row.append(&build_symbolic_icon(
        &["network-server-symbolic", "computer-symbolic"],
        "omnibar-header-icon",
    ));
    let studio_composer_model_lbl = Label::new(Some(&initial_cfg.omnibar.effective_ai_model()));
    studio_composer_model_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    studio_composer_model_lbl.set_max_width_chars(22);
    scm_row.append(&studio_composer_model_lbl);
    scm_row.append(&build_symbolic_icon(
        &["pan-down-symbolic"],
        "omnibar-header-icon",
    ));
    studio_composer_model_btn.set_child(Some(&scm_row));
    studio_composer_model_btn.set_visible(false);
    blazeai_tool_bar.append(&studio_composer_model_btn);

    let vision_btn = Button::new();
    vision_btn.add_css_class("blazeai-chip-toggle");
    vision_btn.set_tooltip_text(Some(t(
        "Ekran görüntüsü yakala ve modele göster (grim)",
        "Capture screenshot and attach to prompt (grim)",
    )));
    let vision_btn_row = GtkBox::new(Orientation::Horizontal, 4);
    vision_btn_row.append(&build_symbolic_icon(
        &["camera-photo-symbolic"],
        "omnibar-header-icon",
    ));
    vision_btn_row.append(&Label::new(Some(t("Ekran", "Screen"))));
    vision_btn.set_child(Some(&vision_btn_row));
    blazeai_tool_bar.append(&vision_btn);

    let think_toggle = ToggleButton::with_label(t("Düşün", "Think"));
    think_toggle.add_css_class("blazeai-chip-toggle");
    think_toggle.set_active(initial_cfg.omnibar.ai_thinking_mode);
    think_toggle.set_tooltip_text(Some(t(
        "Hibrit derin düşünme / hızlı yanıt modu",
        "Hybrid deep thinking / fast response mode",
    )));
    blazeai_tool_bar.append(&think_toggle);

    let web_toggle = ToggleButton::with_label("Web");
    web_toggle.add_css_class("blazeai-chip-toggle");
    web_toggle.set_tooltip_text(Some(t(
        "Sonraki soruda ücretsiz canlı web ve GitHub araştırması yap",
        "Run live web and GitHub research for the next prompt",
    )));
    blazeai_tool_bar.append(&web_toggle);

    // Subagent Auto-Router toggle & Brain selector pill (Oto / Qwen / MiMo / DeepSeek / Math / Hibrit)
    let subagent_auto_toggle = ToggleButton::with_label(t("Alt Ajan", "Subagents"));
    subagent_auto_toggle.add_css_class("blazeai-chip-toggle");
    subagent_auto_toggle.set_active(initial_cfg.omnibar.subagent_router.auto_subagents_enabled);
    subagent_auto_toggle.set_tooltip_text(Some(t(
        "Karmaşık kod/mantık sorularında Kontrolcü -> MiMo Kod Yazıcı -> DeepSeek Eleştirmen alt ajanlarını otomatik çalıştır",
        "Automatically route complex coding/logic tasks through Orchestrator -> MiMo Coder -> DeepSeek Critic subagents",
    )));
    blazeai_tool_bar.append(&subagent_auto_toggle);

    let brain_mode_btn = Button::new();
    brain_mode_btn.add_css_class("blazeai-chip-toggle");
    brain_mode_btn.set_tooltip_text(Some(t(
        "Aktif beyin modunu seç (/usemimobrain, /usedeepseekbrain, /usehybridbrain)",
        "Choose active brain mode (/usemimobrain, /usedeepseekbrain, /usehybridbrain)",
    )));
    let brain_btn_row = GtkBox::new(Orientation::Horizontal, 4);
    let brain_mode_lbl = Label::new(Some(&format!(
        "{}: {}",
        t("Beyin", "Brain"),
        initial_cfg.omnibar.subagent_router.active_brain.short_label()
    )));
    brain_btn_row.append(&brain_mode_lbl);
    brain_btn_row.append(&build_symbolic_icon(
        &["pan-down-symbolic"],
        "omnibar-header-icon",
    ));
    brain_mode_btn.set_child(Some(&brain_btn_row));
    blazeai_tool_bar.append(&brain_mode_btn);

    let enhance_draft_btn = Button::with_label(t("Zenginleştir", "Enhance"));
    enhance_draft_btn.add_css_class("blazeai-chip-toggle");
    enhance_draft_btn.set_tooltip_text(Some(t(
        "Yazdığınız cümlenin anlamını %100 koruyarak küçük ve büyük modeller için yapılandırılmış isteme dönüştürür",
        "Expands your draft into a structured high-precision prompt while preserving 100% of your exact meaning",
    )));
    blazeai_tool_bar.append(&enhance_draft_btn);

    let image_gen_btn = Button::new();
    image_gen_btn.add_css_class("blazeai-chip-toggle");
    image_gen_btn.set_tooltip_text(Some(t(
        "Sanat Yönetmeni ile görsel üret (/gorsel · Sinematik, Anime, 3D, Fotoğraf, Siberpunk, Piksel)",
        "Generate images with Art Director (/imagine · Cinematic, Anime, 3D, Photo, Cyberpunk, Pixel)",
    )));
    let img_btn_row = GtkBox::new(Orientation::Horizontal, 4);
    img_btn_row.append(&build_symbolic_icon(
        &["image-x-generic-symbolic", "applications-graphics-symbolic"],
        "omnibar-header-icon",
    ));
    let image_gen_lbl = Label::new(Some(&format!(
        "{}: {}",
        t("Görsel", "Image"),
        initial_cfg.omnibar.ai_image_style.label()
    )));
    img_btn_row.append(&image_gen_lbl);
    img_btn_row.append(&build_symbolic_icon(
        &["pan-down-symbolic"],
        "omnibar-header-icon",
    ));
    image_gen_btn.set_child(Some(&img_btn_row));
    blazeai_tool_bar.append(&image_gen_btn);

    let tool_spacer = GtkBox::new(Orientation::Horizontal, 0);
    tool_spacer.set_hexpand(true);
    blazeai_tool_bar.append(&tool_spacer);

    let mic_btn = Button::new();
    mic_btn.add_css_class("blazeai-chip-toggle");
    mic_btn.set_tooltip_text(Some(t(
        "Türkçe sesli sor (Bas-başlat / tekrar bas-gönder)",
        "Voice input (click to start / click again to send)",
    )));
    mic_btn.set_child(Some(&build_symbolic_icon(
        &["audio-input-microphone-symbolic"],
        "omnibar-header-icon",
    )));
    blazeai_tool_bar.append(&mic_btn);

    let stop_speak_btn = Button::new();
    stop_speak_btn.add_css_class("blazeai-chip-toggle");
    stop_speak_btn.set_tooltip_text(Some(t(
        "Konuşmayı durdur (Barge-in)",
        "Stop speaking (Barge-in)",
    )));
    stop_speak_btn.set_child(Some(&build_symbolic_icon(
        &["audio-volume-muted-symbolic"],
        "omnibar-header-icon",
    )));
    stop_speak_btn.set_visible(false);
    blazeai_tool_bar.append(&stop_speak_btn);

    let local_hub_shortcut_btn = Button::new();
    local_hub_shortcut_btn.add_css_class("blazeai-chip-toggle");
    local_hub_shortcut_btn.set_tooltip_text(Some(t(
        "Yerel model indir veya yönet (1.5B–16B)",
        "Download or manage local models (1.5B–16B)",
    )));
    local_hub_shortcut_btn.set_child(Some(&build_symbolic_icon(
        &["folder-download-symbolic"],
        "omnibar-header-icon",
    )));
    blazeai_tool_bar.append(&local_hub_shortcut_btn);

    let blazeai_tool_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Automatic)
        .vscrollbar_policy(gtk4::PolicyType::Never)
        .propagate_natural_height(true)
        .propagate_natural_width(false)
        .min_content_width(200)
        .hexpand(true)
        .build();
    blazeai_tool_scroll.add_css_class("studio-composer-toolbar-scroll");
    blazeai_tool_scroll.set_child(Some(&blazeai_tool_bar));
    composer_inner.append(&blazeai_tool_scroll);
    composer_card.append(&composer_inner);
    left_pane.append(&composer_card);

    studio_stack.add_named(&left_pane, Some(StudioViewId::Workspace.as_str()));

    let consent_gate_host = GtkBox::new(Orientation::Vertical, 0);
    consent_gate_host.set_hexpand(true);
    consent_gate_host.set_vexpand(true);
    consent_gate_host.set_valign(gtk4::Align::Center);
    consent_gate_host.set_halign(gtk4::Align::Fill);
    consent_gate_host.set_margin_top(14);
    consent_gate_host.set_margin_bottom(14);
    consent_gate_host.set_margin_start(14);
    consent_gate_host.set_margin_end(14);
    studio_stack.add_named(&consent_gate_host, Some("consent"));
    let rebuild_consent_gate_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> =
        Rc::new(RefCell::new(None));

    if initial_cfg.omnibar.has_valid_ai_consent() {
        studio_stack.set_visible_child_name(StudioViewId::Workspace.as_str());
    } else {
        studio_stack.set_visible_child_name("consent");
    }
    root_box.append(&studio_canvas_frame);

    // =========================================================================
    // RIGHT PANE: Fast Launcher, Math, Unit/Currency, Clipboard, Processes
    // =========================================================================
    let right_pane = GtkBox::new(Orientation::Vertical, 0);
    right_pane.add_css_class("omnibar-right-pane");
    right_pane.set_hexpand(true);
    right_pane.set_vexpand(true);

    let header_row = GtkBox::new(Orientation::Horizontal, 10);
    header_row.add_css_class("omnibar-header");
    let header_icon = build_symbolic_icon(
        &["system-search-symbolic", "edit-find-symbolic"],
        "omnibar-header-icon",
    );
    header_row.append(&header_icon);

    let brand_col = GtkBox::new(Orientation::Vertical, 2);
    brand_col.set_valign(gtk4::Align::Center);
    let b_title = Label::new(Some("Solar Omnibar"));
    b_title.add_css_class("omnibar-brand-title");
    b_title.set_halign(gtk4::Align::Start);
    brand_col.append(&b_title);

    let b_sub = Label::new(Some(t(
        "Uygulama, hesaplama, kur, pano ve sistem",
        "Apps, calculator, currency, clipboard & system",
    )));
    b_sub.add_css_class("omnibar-brand-sub");
    b_sub.set_halign(gtk4::Align::Start);
    brand_col.append(&b_sub);
    header_row.append(&brand_col);

    let spacer = GtkBox::new(Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    header_row.append(&spacer);

    let fluid_cloud = FluidCloud::new(t("Hazır", "Ready"));
    header_row.append(fluid_cloud.widget());

    let toggle_panel_btn = Button::new();
    toggle_panel_btn.add_css_class("lf-win-btn");
    toggle_panel_btn.set_tooltip_text(Some(t(
        "BlazeAI panelini göster veya gizle",
        "Show or hide BlazeAI panel",
    )));
    toggle_panel_btn.set_child(Some(&build_symbolic_icon(
        &["sidebar-show-symbolic", "view-left-pane-symbolic", "pan-start-symbolic"],
        "omnibar-header-icon",
    )));
    header_row.append(&toggle_panel_btn);

    let close_btn = Button::new();
    let close_icon = build_symbolic_icon(&["window-close-symbolic"], "omnibar-header-icon");
    close_btn.set_child(Some(&close_icon));
    close_btn.add_css_class("lf-win-btn");
    close_btn.add_css_class("lf-win-close");
    close_btn.set_tooltip_text(Some(t("Kapat", "Close")));
    let win_close = window.downgrade();
    let loop_close = main_loop.clone();
    let spk_close_btn = voice_speaker.clone();
    close_btn.connect_clicked(move |_| {
        spk_close_btn.stop();
        let _ = std::fs::remove_file(omnibar_pid_file());
        if let Some(w) = win_close.upgrade() {
            w.close();
        }
        loop_close.quit();
    });
    header_row.append(&close_btn);
    right_pane.append(&header_row);

    {
        let win_sc = window.downgrade();
        let loop_sc = main_loop.clone();
        let spk_sc = voice_speaker.clone();
        studio_close_btn.connect_clicked(move |_| {
            spk_sc.stop();
            let _ = std::fs::remove_file(omnibar_pid_file());
            if let Some(w) = win_sc.upgrade() {
                w.close();
            }
            loop_sc.quit();
        });
    }

    // Search input (initial focus always starts here!)
    let entry = Entry::new();
    entry.add_css_class("omnibar-entry");
    entry.set_placeholder_text(Some(t(
        "Uygulama, komut, =hesaplama, kur veya pano (cb) ara",
        "Search apps, commands, =math, units, or clipboard (cb)",
    )));
    right_pane.append(&entry);

    let scrolled = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .vexpand(true)
        .build();

    let list_box = ListBox::new();
    list_box.add_css_class("results-list");
    list_box.set_selection_mode(gtk4::SelectionMode::Single);
    scrolled.set_child(Some(&list_box));
    right_pane.append(&scrolled);

    // Footer keycap hints
    let footer_box = GtkBox::new(Orientation::Horizontal, 16);
    footer_box.add_css_class("omnibar-footer");
    footer_box.set_valign(gtk4::Align::Center);
    append_footer_keycap_hint(&footer_box, &["Tab"], t("Panel değiştir", "Switch pane"));
    append_footer_keycap_hint(&footer_box, &["↑", "↓"], t("Seç", "Select"));
    append_footer_keycap_hint(
        &footer_box,
        &["Enter"],
        t("Çalıştır veya gönder", "Launch or send"),
    );
    append_footer_keycap_hint(&footer_box, &["Esc"], t("Kapat", "Close"));
    right_pane.append(&footer_box);

    root_box.append(&right_pane);
    window.set_child(Some(&window_vbox));

    // Initial chat render
    let win_weak_init = window.downgrade();
    rebuild_chat_view(
        &chat_box,
        &chat_scroll,
        &store_rc.borrow(),
        &initial_cfg.omnibar,
        &BlazeAiSecrets::load(),
        &fluid_cloud,
        &voice_speaker,
        &stop_speak_btn,
        false,
        false,
        None,
        &dispatch_slot,
        &win_weak_init,
        &hero_avatar_slot,
        &on_hero_avatar_click_slot,
        &diff_drawer,
        &bg_drawer,
    );

    // Helper closure to refresh chat + avatars + placeholder + model/project/permission labels
    let refresh_ui_state = {
        let chat_b = chat_box.clone();
        let chat_s = chat_scroll.clone();
        let live_p_ref = live_panel.clone();
        let diff_dr_ref = diff_drawer.clone();
        let bg_dr_ref = bg_drawer.clone();
        let st_rc = store_rc.clone();
        let cloud_c = fluid_cloud.clone();
        let model_lbl = model_btn_lbl.clone();
        let top_m_lbl = top_model_lbl.clone();
        let comp_m_lbl = studio_composer_model_lbl.clone();
        let name_lbl = companion_name_lbl.clone();
        let arch_lbl = companion_arch_lbl.clone();
        let top_p_lbl = top_persona_name_lbl.clone();
        let dock_p_lbl = docked_avatar_name_lbl.clone();
        let dock_rev = docked_avatar_revealer.clone();
        let av_classic = avatar.clone();
        let av_top = top_mini_avatar.clone();
        let av_docked = docked_chat_avatar.clone();
        let proj_lbl = project_btn_lbl.clone();
        let perm_lbl = perm_btn_lbl.clone();
        let perm_ic = perm_btn_icon.clone();
        let b_entry = blazeai_entry.clone();
        let send_flag = is_sending.clone();
        let studio_flag = is_studio_mode.clone();
        let spk_ref = voice_speaker.clone();
        let stop_btn_ref = stop_speak_btn.clone();
        let d_slot = dispatch_slot.clone();
        let win_w = window.downgrade();
        let hero_slot = hero_avatar_slot.clone();
        let hero_click = on_hero_avatar_click_slot.clone();
        let grp_bar = group_participants_bar.clone();
        let persona_pill = studio_persona_btn.clone();
        let speaking_rc = speaking_participant.clone();
        let ref_slot_inner = refresh_ui_slot.clone();
        let brain_lbl_c = brain_mode_lbl.clone();
        let img_lbl_c = image_gen_lbl.clone();
        let sub_auto_c = subagent_auto_toggle.clone();
        let stack_priv = studio_stack.clone();
        let gate_host_priv = consent_gate_host.clone();
        let reb_gate_slot = rebuild_consent_gate_slot.clone();
        let cy_banner = cyber_warning_banner.clone();
        let cy_title = cyber_banner_title_lbl.clone();
        let cy_sub = cyber_banner_sub_lbl.clone();
        let cy_scope = cyber_chip_scope.clone();
        let cy_qemu = cyber_chip_qemu.clone();
        let cy_local = cyber_chip_local.clone();
        Rc::new(move || {
            let cfg = SolarConfig::load();
            let secrets = BlazeAiSecrets::load();
            let cyber_studio = studio_flag.get() && cfg.omnibar.cyber_security.enabled;
            cy_banner.set_visible(cyber_studio);
            if cyber_studio {
                let (b_title, b_sub) = cyber_mode_banner_copy();
                cy_title.set_text(b_title);
                cy_sub.set_text(b_sub);
                cy_scope.set_text(match cfg.omnibar.cyber_security.target_scope {
                    CyberTargetScope::QemuAndRepoOnly => {
                        t("Kapsam: QEMU + Repo", "Scope: QEMU + Repo")
                    }
                    CyberTargetScope::QemuRepoAndHostReadOnly => {
                        t("Kapsam: QEMU + Repo + Host R/O", "Scope: QEMU + Repo + Host R/O")
                    }
                });
                let qemu_mode_txt = match cfg.omnibar.cyber_security.qemu_target_mode {
                    CyberQemuTargetMode::LiveIso => "Live ISO",
                    CyberQemuTargetMode::InstalledGoldenDisk => "Golden QCOW2",
                };
                let qemu_state_txt = if discover_active_qemu_run_dir().is_some() {
                    t("Aktif", "Active")
                } else {
                    t("Hazır", "Standby")
                };
                cy_qemu.set_text(&format!("QEMU: {} ({})", qemu_state_txt, qemu_mode_txt));
                cy_local.set_text(match cfg.omnibar.cyber_security.execution_profile {
                    CyberExecutionProfile::HotDualVram8Gb => {
                        t("Profil: Hot-Dual 8GB", "Profile: Hot-Dual 8GB")
                    }
                    CyberExecutionProfile::SequentialColdSwap => {
                        t("Profil: Sıralı Takas", "Profile: Cold Swap")
                    }
                    CyberExecutionProfile::SingleModelFallback => {
                        t("Profil: Tek Model", "Profile: Single Model")
                    }
                });
            }
            if !cfg.omnibar.has_valid_ai_consent() {
                if stack_priv.visible_child_name().as_deref() != Some("consent")
                    || gate_host_priv.first_child().is_none()
                {
                    if let Some(ref reb) = *reb_gate_slot.borrow() {
                        reb();
                    }
                }
                stack_priv.set_visible_child_name("consent");
            } else if stack_priv.visible_child_name().as_deref() == Some("consent") {
                stack_priv.set_visible_child_name(StudioViewId::Workspace.as_str());
            }
            let eff_name = cfg.omnibar.effective_companion_name();
            let eff_model = cfg.omnibar.effective_ai_model();
            name_lbl.set_text(&eff_name);
            arch_lbl.set_text(effective_companion_subtitle_i18n(&cfg.omnibar));
            top_p_lbl.set_text(&eff_name);
            top_m_lbl.set_text(&eff_model);
            comp_m_lbl.set_text(&eff_model);
            brain_lbl_c.set_text(&format!(
                "{}: {}",
                t("Beyin", "Brain"),
                cfg.omnibar.subagent_router.active_brain.short_label()
            ));
            img_lbl_c.set_text(&format!(
                "{}: {}",
                t("Görsel", "Image"),
                cfg.omnibar.ai_image_style.label()
            ));
            if sub_auto_c.is_active() != cfg.omnibar.subagent_router.auto_subagents_enabled {
                sub_auto_c.set_active(cfg.omnibar.subagent_router.auto_subagents_enabled);
            }

            let active_spk = speaking_rc.borrow().clone();
            for av in [&av_classic, &av_top] {
                av.set_shape(cfg.omnibar.companion_shape);
                av.set_expression(cfg.omnibar.companion_expression);
                av.set_color(&cfg.omnibar.companion_color);
                av.set_glasses(cfg.omnibar.wears_round_glasses());
            }
            if let Some(ref spk_p) = active_spk {
                dock_p_lbl.set_text(&spk_p.display_name());
                let (s_shape, s_expr, s_color, s_glasses) =
                    resolve_character_visuals(spk_p.character, &cfg.omnibar);
                av_docked.set_shape(s_shape);
                av_docked.set_expression(s_expr);
                av_docked.set_color(&s_color);
                av_docked.set_glasses(s_glasses);
            } else {
                dock_p_lbl.set_text(&eff_name);
                av_docked.set_shape(cfg.omnibar.companion_shape);
                av_docked.set_expression(cfg.omnibar.companion_expression);
                av_docked.set_color(&cfg.omnibar.companion_color);
                av_docked.set_glasses(cfg.omnibar.wears_round_glasses());
            }

            let participants_snapshot = st_rc.borrow().active_participants.clone();
            let is_group = participants_snapshot.len() >= 2;

            // Rebuild live top-bar participant chips when in group chat mode
            while let Some(child) = grp_bar.first_child() {
                grp_bar.remove(&child);
            }
            grp_bar.set_visible(is_group);
            persona_pill.set_visible(!is_group);
            if is_group {
                for p in &participants_snapshot {
                    let chip = GtkBox::new(Orientation::Horizontal, 5);
                    chip.add_css_class("studio-participant-chip");
                    if cyber_studio && !p.character.supports_cyber_mode() {
                        chip.add_css_class("cyber-locked-character");
                        chip.set_tooltip_text(Some(cyber_character_locked_tooltip()));
                    }
                    if active_spk.as_ref().is_some_and(|s| s.id == p.id) {
                        chip.add_css_class("studio-participant-speaking");
                    }
                    chip.append(&build_static_mini_avatar_for_cfg(
                        p.character,
                        &cfg.omnibar,
                        18,
                    ));
                    let p_name = Label::new(Some(&p.display_name()));
                    p_name.add_css_class("studio-participant-name");
                    chip.append(&p_name);
                    let m_str = if p.model.trim().is_empty() {
                        eff_model.clone()
                    } else {
                        p.model.clone()
                    };
                    let short_m: String = if m_str.len() > 16 {
                        format!("{}...", &m_str[..13])
                    } else {
                        m_str.clone()
                    };
                    let p_mod = Label::new(Some(&short_m));
                    p_mod.add_css_class("studio-participant-model");
                    p_mod.set_tooltip_text(Some(&m_str));
                    chip.append(&p_mod);

                    let rm_btn = Button::with_label("×");
                    rm_btn.add_css_class("studio-participant-remove-btn");
                    rm_btn.set_tooltip_text(Some(t(
                        "Bu katılımcıyı sohbetten çıkar",
                        "Remove this participant from chat",
                    )));
                    let pid = p.id.clone();
                    let st_rm = st_rc.clone();
                    let rs_rm = ref_slot_inner.clone();
                    let cl_rm = cloud_c.clone();
                    let persist_rm = cfg.omnibar.ai_persist_chat;
                    let pname_rm = p.display_name();
                    rm_btn.connect_clicked(move |_| {
                        let removed = st_rm
                            .borrow_mut()
                            .remove_participant(&pid, persist_rm)
                            .unwrap_or(false);
                        if removed {
                            cl_rm.pulse(
                                &if ui_lang().is_tr() {
                                    format!("{} sohbetten çıkarıldı", pname_rm)
                                } else {
                                    format!("{} removed from chat", pname_rm)
                                },
                                FluidCloudTone::Info,
                                false,
                            );
                            if let Some(ref f) = *rs_rm.borrow() {
                                f();
                            }
                        }
                    });
                    chip.append(&rm_btn);
                    grp_bar.append(&chip);
                }
            }

            let st_borrow = st_rc.borrow();
            let show_docked =
                studio_flag.get() && (!st_borrow.messages.is_empty() || send_flag.get());
            dock_rev.set_visible(show_docked);
            dock_rev.set_reveal_child(show_docked);
            model_lbl.set_text(&format_model_chip_for_state(&cfg.omnibar, &secrets));
            proj_lbl.set_text(&active_project_label_i18n(&cfg.omnibar));
            perm_lbl.set_text(permission_mode_title(cfg.omnibar.ai_permission_mode));
            if let Some(first_ic) = cfg.omnibar.ai_permission_mode.icon_candidates().first() {
                perm_ic.set_icon_name(Some(first_ic));
            }
            if is_group {
                let raw_chars: Vec<CompanionCharacter> =
                    participants_snapshot.iter().map(|p| p.character).collect();
                let eligible_cyber = filter_cyber_group_characters(&raw_chars);
                let names_hint: Vec<String> = if cyber_studio && !eligible_cyber.is_empty() {
                    eligible_cyber
                        .iter()
                        .take(3)
                        .map(|c| format!("@{}", c.display_name()))
                        .collect()
                } else {
                    participants_snapshot
                        .iter()
                        .take(3)
                        .map(|p| format!("@{}", p.display_name()))
                        .collect()
                };
                b_entry.set_placeholder_text(Some(&if cyber_studio {
                    if ui_lang().is_tr() {
                        format!(
                            "Siber Takım ({}) ile denetim başlatın...",
                            names_hint.join(" / ")
                        )
                    } else {
                        format!(
                            "Start Cyber Squad audit ({})...",
                            names_hint.join(" / ")
                        )
                    }
                } else if ui_lang().is_tr() {
                    format!(
                        "Herkese sor veya {} ile tek kişiyi hedefle...",
                        names_hint.join(" / ")
                    )
                } else {
                    format!(
                        "Ask everyone or target with {}...",
                        names_hint.join(" / ")
                    )
                }));
            } else if cyber_studio {
                b_entry.set_placeholder_text(Some(t(
                    "Siber güvenlik denetimi veya VM kanıt görevi yazın...",
                    "Describe a cybersecurity audit or VM evidence task...",
                )));
            } else {
                b_entry.set_placeholder_text(Some(blazeai_placeholder_text(&cfg.omnibar, &secrets)));
            }
            let speaking_label_owned = active_spk.as_ref().map(|p| p.display_name());
            rebuild_chat_view(
                &chat_b,
                &chat_s,
                &st_borrow,
                &cfg.omnibar,
                &secrets,
                &cloud_c,
                &spk_ref,
                &stop_btn_ref,
                send_flag.get() && !live_p_ref.root.is_visible(),
                studio_flag.get(),
                speaking_label_owned.as_deref(),
                &d_slot,
                &win_w,
                &hero_slot,
                &hero_click,
                &diff_dr_ref,
                &bg_dr_ref,
            );
        })
    };
    *refresh_ui_slot.borrow_mut() = Some(refresh_ui_state.clone());

    // Wire "+ Katılımcı" group participant popover
    {
        let st_add = store_rc.clone();
        let ref_add = refresh_ui_state.clone();
        let cl_add = fluid_cloud.clone();
        let pop = build_group_participant_popover(Rc::new(move |new_p: ChatParticipant| {
            let cfg_now = SolarConfig::load();
            let cur_char = cfg_now
                .omnibar
                .active_character()
                .unwrap_or(CompanionCharacter::Persephone);
            let cur_prov = cfg_now.omnibar.ai_provider;
            let cur_mod = cfg_now.omnibar.effective_ai_model();
            let pname = new_p.display_name();
            let added = st_add
                .borrow_mut()
                .add_participant(cur_char, cur_prov, &cur_mod, new_p, cfg_now.omnibar.ai_persist_chat)
                .unwrap_or(false);
            if added {
                cl_add.pulse(
                    &if ui_lang().is_tr() {
                        format!("{} sohbet odasına eklendi", pname)
                    } else {
                        format!("{} joined the chat room", pname)
                    },
                    FluidCloudTone::Success,
                    false,
                );
                ref_add();
            } else {
                cl_add.pulse(
                    t("En fazla 6 katılımcı eklenebilir", "Up to 6 participants can join a room"),
                    FluidCloudTone::Warning,
                    false,
                );
            }
        }));
        pop.set_parent(&add_participant_btn);
        let pop_ref = pop.clone();
        add_participant_btn.connect_clicked(move |_| {
            pop_ref.popup();
        });
    }

    // Wire Composer "Alt Ajan" auto-router toggle & Brain selector popover
    {
        let cl_sa = fluid_cloud.clone();
        let ref_sa = refresh_ui_state.clone();
        subagent_auto_toggle.connect_toggled(move |btn| {
            let active = btn.is_active();
            let cur = SolarConfig::load().omnibar.subagent_router.auto_subagents_enabled;
            if cur != active {
                let _ = SolarConfig::update(|c| {
                    c.omnibar.subagent_router.auto_subagents_enabled = active;
                });
                cl_sa.pulse(
                    if active {
                        t("Oto Alt Ajan yönlendirici açık", "Auto Subagent router enabled")
                    } else {
                        t("Oto Alt Ajan yönlendirici kapalı", "Auto Subagent router disabled")
                    },
                    FluidCloudTone::Info,
                    false,
                );
                ref_sa();
            }
        });
    }
    {
        let bpop = Popover::new();
        bpop.set_has_arrow(false);
        let bcol = GtkBox::new(Orientation::Vertical, 4);
        bcol.set_margin_top(6);
        bcol.set_margin_bottom(6);
        bcol.set_margin_start(6);
        bcol.set_margin_end(6);
        for mode in AiBrainMode::ALL {
            let mb = Button::with_label(mode.title());
            mb.add_css_class("studio-nav-item");
            let bp_w = bpop.downgrade();
            let cl_b = fluid_cloud.clone();
            let ref_b = refresh_ui_state.clone();
            mb.connect_clicked(move |_| {
                let _ = SolarConfig::update(|c| {
                    c.omnibar.subagent_router.active_brain = mode;
                });
                if let Some(p) = bp_w.upgrade() {
                    p.popdown();
                }
                cl_b.pulse(
                    &format!("{}: {}", t("Aktif beyin", "Active brain"), mode.title()),
                    FluidCloudTone::Success,
                    false,
                );
                ref_b();
            });
            bcol.append(&mb);
        }
        bcol.append(&Separator::new(Orientation::Horizontal));
        let cfg_sub_btn = Button::with_label(t(
            "Alt Ajan Rol & Model Ayarları...",
            "Subagent Role & Model Settings...",
        ));
        cfg_sub_btn.add_css_class("studio-secondary-btn");
        {
            let bp_w = bpop.downgrade();
            let os_slot = open_settings_slot.clone();
            cfg_sub_btn.connect_clicked(move |_| {
                if let Some(p) = bp_w.upgrade() {
                    p.popdown();
                }
                if let Some(ref f) = *os_slot.borrow() {
                    f("subagents");
                }
            });
        }
        bcol.append(&cfg_sub_btn);
        bpop.set_child(Some(&bcol));
        bpop.set_parent(&brain_mode_btn);
        let bpop_c = bpop.clone();
        brain_mode_btn.connect_clicked(move |_| {
            bpop_c.popup();
        });
    }

    // Wire Composer "Zenginleştir / Enhance" (semantic-preserving 1-click rewrite) & "Görsel / Image" popover
    {
        let entry_enh = blazeai_entry.clone();
        let cl_enh = fluid_cloud.clone();
        enhance_draft_btn.connect_clicked(move |_| {
            let raw = entry_enh.text().to_string();
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                cl_enh.pulse(
                    t(
                        "Önce bir soru yazın (otomatik anlam koruyucu zenginleştirme zaten açık)",
                        "Type a prompt first (automatic semantic enhancement is already active)",
                    ),
                    FluidCloudTone::Info,
                    false,
                );
                entry_enh.grab_focus();
                return;
            }
            if trimmed.contains(" — ") || trimmed.starts_with('/') {
                cl_enh.pulse(
                    t("İstem zaten yapılandırılmış durumda", "Prompt is already structured"),
                    FluidCloudTone::Info,
                    false,
                );
                return;
            }
            let has_proj = !SolarConfig::load()
                .omnibar
                .ai_active_project_dir
                .trim()
                .is_empty();
            let expanded = expand_user_draft_visibly(trimmed, has_proj);
            entry_enh.set_text(&expanded);
            entry_enh.set_position(-1);
            entry_enh.grab_focus();
            cl_enh.pulse(
                t(
                    "İstem anlam korunarak zenginleştirildi",
                    "Prompt enhanced with exact meaning preserved",
                ),
                FluidCloudTone::Success,
                false,
            );
        });
    }
    {
        let ipop = Popover::new();
        ipop.set_has_arrow(false);
        let icol = GtkBox::new(Orientation::Vertical, 8);
        icol.set_margin_top(10);
        icol.set_margin_bottom(10);
        icol.set_margin_start(10);
        icol.set_margin_end(10);
        icol.set_size_request(290, -1);

        let ihdr = Label::new(Some(t(
            "Sanat Yönetmeni Görsel Stili (/gorsel)",
            "Art-Director Image Style (/imagine)",
        )));
        ihdr.add_css_class("studio-sidebar-heading");
        ihdr.set_halign(gtk4::Align::Start);
        icol.append(&ihdr);

        let igrid = Grid::new();
        igrid.set_column_spacing(6);
        igrid.set_row_spacing(6);
        igrid.set_column_homogeneous(true);
        let style_btns: Rc<RefCell<Vec<(ImageStylePreset, Button)>>> =
            Rc::new(RefCell::new(Vec::new()));
        let init_style = SolarConfig::load().omnibar.ai_image_style;
        for (idx, &st_p) in ImageStylePreset::ALL.iter().enumerate() {
            let sb = Button::with_label(st_p.label());
            sb.add_css_class("studio-secondary-btn");
            if st_p == init_style {
                sb.add_css_class("studio-pill-selected");
            }
            igrid.attach(&sb, (idx % 2) as i32, (idx / 2) as i32, 1, 1);
            style_btns.borrow_mut().push((st_p, sb));
        }
        for (st_p, sb) in style_btns.borrow().iter().cloned() {
            let all_sb = style_btns.clone();
            let ref_i = refresh_ui_state.clone();
            sb.connect_clicked(move |_| {
                let _ = SolarConfig::update(|c| c.omnibar.ai_image_style = st_p);
                for (p_i, b_i) in all_sb.borrow().iter() {
                    if *p_i == st_p {
                        b_i.add_css_class("studio-pill-selected");
                    } else {
                        b_i.remove_css_class("studio-pill-selected");
                    }
                }
                ref_i();
            });
        }
        icol.append(&igrid);

        let gen_now_btn = Button::with_label(t(
            "Görsel Oluştur (/gorsel)",
            "Generate Image (/imagine)",
        ));
        gen_now_btn.add_css_class("studio-accent-btn");
        {
            let ip_w = ipop.downgrade();
            let entry_ig = blazeai_entry.clone();
            let d_slot_ig = dispatch_slot.clone();
            gen_now_btn.connect_clicked(move |_| {
                if let Some(p) = ip_w.upgrade() {
                    p.popdown();
                }
                let txt = entry_ig.text().trim().to_string();
                if txt.is_empty() || txt == "/gorsel" || txt == "/imagine" {
                    let prefix = if ui_lang().is_tr() {
                        "/gorsel "
                    } else {
                        "/imagine "
                    };
                    entry_ig.set_text(prefix);
                    entry_ig.set_position(-1);
                    entry_ig.grab_focus();
                } else {
                    let cmd = if parse_image_slash_command(&txt).is_some() {
                        txt
                    } else {
                        format!("/gorsel {}", txt)
                    };
                    entry_ig.set_text("");
                    if let Some(ref f) = *d_slot_ig.borrow() {
                        f(cmd);
                    }
                }
            });
        }
        icol.append(&gen_now_btn);
        ipop.set_child(Some(&icol));
        ipop.set_parent(&image_gen_btn);
        let ipop_c = ipop.clone();
        image_gen_btn.connect_clicked(move |_| {
            ipop_c.popup();
        });
    }

    // =========================================================================
    // POPOVERS: Companion Customizer, Model Selector, Gear Settings & Memory
    // =========================================================================
    let customizer_popover = {
        let name_lbl_c = companion_name_lbl.clone();
        let arch_lbl_c = companion_arch_lbl.clone();
        let refresh_c = refresh_ui_state.clone();
        let st_trans = store_rc.clone();
        build_companion_customizer_popover(
            &edit_btn,
            &avatar,
            CompanionCustomizerCallbacks {
                on_appearance_changed: Rc::new(move |omnibar_cfg: &OmnibarConfig| {
                    name_lbl_c.set_text(&omnibar_cfg.effective_companion_name());
                    arch_lbl_c.set_text(effective_companion_subtitle_i18n(omnibar_cfg));
                    refresh_c();
                }),
                on_persona_transition: Rc::new(move |from_n, to_n, expr| {
                    let cfg = SolarConfig::load();
                    let _ = st_trans.borrow_mut().record_character_transition(
                        from_n,
                        to_n,
                        expr,
                        cfg.omnibar.ai_persist_chat,
                    );
                }),
            },
        )
    };
    {
        let pop = customizer_popover.clone();
        edit_btn.connect_clicked(move |_| {
            pop.popup();
        });
    }

    // Gear Popover (Provider, Model, Base URL, 0600 PasswordEntry, Switches & Memory)
    let gear_popover = Popover::new();
    gear_popover.set_parent(&gear_btn);
    gear_popover.set_has_arrow(true);
    gear_popover.add_css_class("companion-popover");
    {
        let pop_clean = gear_popover.downgrade();
        gear_btn.connect_destroy(move |_| {
            if let Some(p) = pop_clean.upgrade() {
                p.unparent();
            }
        });
    }

    let gear_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_height(true)
        .max_content_height(460)
        .min_content_width(356)
        .build();
    let gear_outer = GtkBox::new(Orientation::Vertical, 8);
    gear_outer.add_css_class("blazeai-gear-box");

    let gear_title = Label::new(Some(t(
        "BlazeAI, Yerel Modeller ve Ses",
        "BlazeAI, Local Models & Voice",
    )));
    gear_title.add_css_class("companion-banner-title");
    gear_title.set_halign(gtk4::Align::Start);
    gear_outer.append(&gear_title);

    // 3-tab navigation row inside Gear Popover
    let gear_tabs_row = GtkBox::new(Orientation::Horizontal, 4);
    let tab_api_btn = Button::with_label(t("API & Genel", "API & General"));
    tab_api_btn.add_css_class("blazeai-tab-btn");
    tab_api_btn.add_css_class("blazeai-tab-active");
    tab_api_btn.set_hexpand(true);
    let tab_local_btn = Button::with_label(t("Yerel Modeller", "Local Models"));
    tab_local_btn.add_css_class("blazeai-tab-btn");
    tab_local_btn.set_hexpand(true);
    let tab_voice_btn = Button::with_label(t("Ses & Beyin", "Voice & Brain"));
    tab_voice_btn.add_css_class("blazeai-tab-btn");
    tab_voice_btn.set_hexpand(true);
    gear_tabs_row.append(&tab_api_btn);
    gear_tabs_row.append(&tab_local_btn);
    gear_tabs_row.append(&tab_voice_btn);
    gear_outer.append(&gear_tabs_row);

    let gear_stack = Stack::new();
    let gear_box = GtkBox::new(Orientation::Vertical, 8);
    let local_hub_box = GtkBox::new(Orientation::Vertical, 8);
    let voice_brain_box = GtkBox::new(Orientation::Vertical, 8);
    gear_stack.add_named(&gear_box, Some("api"));
    gear_stack.add_named(&local_hub_box, Some("local"));
    gear_stack.add_named(&voice_brain_box, Some("voice"));
    gear_stack.set_visible_child_name("api");
    gear_outer.append(&gear_stack);

    let switch_gear_tab: Rc<dyn Fn(&'static str)> = {
        let st = gear_stack.clone();
        let b1 = tab_api_btn.clone();
        let b2 = tab_local_btn.clone();
        let b3 = tab_voice_btn.clone();
        Rc::new(move |tab: &'static str| {
            st.set_visible_child_name(tab);
            for (btn, id) in [(&b1, "api"), (&b2, "local"), (&b3, "voice")] {
                if id == tab {
                    btn.add_css_class("blazeai-tab-active");
                } else {
                    btn.remove_css_class("blazeai-tab-active");
                }
            }
        })
    };
    {
        let sw = switch_gear_tab.clone();
        tab_api_btn.connect_clicked(move |_| sw("api"));
    }
    {
        let sw = switch_gear_tab.clone();
        tab_local_btn.connect_clicked(move |_| sw("local"));
    }
    {
        let sw = switch_gear_tab.clone();
        tab_voice_btn.connect_clicked(move |_| sw("voice"));
    }

    let syncing_gear = Rc::new(Cell::new(false));

    let provider_labels: Vec<&str> = BlazeAiProvider::ALL
        .iter()
        .map(|p| provider_display_name(*p))
        .collect();
    let provider_dropdown =
        DropDown::new(Some(StringList::new(&provider_labels)), None::<gtk4::Expression>);
    gear_box.append(&provider_dropdown);

    let gear_model_lbl = Label::new(Some(t("Model adı", "Model name")));
    gear_model_lbl.add_css_class("companion-section-lbl");
    gear_model_lbl.set_halign(gtk4::Align::Start);
    gear_box.append(&gear_model_lbl);

    let gear_model_entry = Entry::new();
    gear_model_entry.set_placeholder_text(Some("gemini-3.8-flash"));
    gear_box.append(&gear_model_entry);

    let gear_url_lbl = Label::new(Some(t(
        "Özel API veya Ollama adresi",
        "Custom API or Ollama URL",
    )));
    gear_url_lbl.add_css_class("companion-section-lbl");
    gear_url_lbl.set_halign(gtk4::Align::Start);
    gear_box.append(&gear_url_lbl);

    let gear_url_entry = Entry::new();
    gear_url_entry.set_placeholder_text(Some("http://127.0.0.1:11434"));
    gear_box.append(&gear_url_entry);

    let gear_key_lbl = Label::new(Some(t(
        "API anahtarı (0600 yerel kasa)",
        "API key (0600 local vault)",
    )));
    gear_key_lbl.add_css_class("companion-section-lbl");
    gear_key_lbl.set_halign(gtk4::Align::Start);
    gear_box.append(&gear_key_lbl);

    let gear_key_entry = PasswordEntry::builder()
        .placeholder_text(t(
            "Anahtar girin (Ollama için gerekmez)",
            "Enter key (not required for Ollama)",
        ))
        .show_peek_icon(true)
        .build();
    gear_box.append(&gear_key_entry);

    let gear_probe_status_lbl = Label::new(Some(t(
        "API anahtarı girildiğinde destekli modeller otomatik listelenir",
        "Supported models are listed automatically once an API key is entered",
    )));
    gear_probe_status_lbl.add_css_class("blazeai-msg-note");
    gear_probe_status_lbl.set_wrap(true);
    gear_probe_status_lbl.set_xalign(0.0);
    gear_probe_status_lbl.set_halign(gtk4::Align::Start);
    gear_box.append(&gear_probe_status_lbl);

    let discovered_models: Rc<RefCell<HashMap<BlazeAiProvider, Result<Vec<String>, String>>>> =
        Rc::new(RefCell::new(HashMap::new()));
    let probe_generation = Rc::new(Cell::new(0u64));

    let chk_persist = CheckButton::with_label(t("Sohbet geçmişini koru", "Persist chat history"));
    let chk_local_mem = CheckButton::with_label(t(
        "Uzun vadeli hafıza ve sohbetler arası erişim",
        "Long-term memory & cross-chat recall",
    ));
    let chk_guide = CheckButton::with_label(t(
        "Yerleşik BlazeOS rehberini ekle",
        "Include built-in BlazeOS guide",
    ));
    let chk_web_research = CheckButton::with_label(t(
        "Otomatik web araştırması (DuckDuckGo)",
        "Automatic web research (DuckDuckGo)",
    ));
    let chk_agent_tools = CheckButton::with_label(t(
        "Onay kartlı dosya oluşturma araçları",
        "File creation tools with approval cards",
    ));
    let chk_slang = CheckButton::with_label(t(
        "Argo serbest (samimi halk dili)",
        "Casual slang mode",
    ));
    chk_slang.set_tooltip_text(Some(t(
        "Açıldığında tüm karakterler yakın arkadaş muhabbeti tadında doğal Türkçe argo kullanabilir (varsayılan: kapalı)",
        "When enabled, all characters can speak in relaxed, friendly casual slang (default: off)",
    )));
    gear_box.append(&chk_persist);
    gear_box.append(&chk_local_mem);
    gear_box.append(&chk_guide);
    gear_box.append(&chk_web_research);
    gear_box.append(&chk_agent_tools);
    gear_box.append(&chk_slang);

    gear_box.append(&Separator::new(Orientation::Horizontal));

    let mem_hdr = Label::new(Some(t("Yerel hafıza notları", "Local memory notes")));
    mem_hdr.add_css_class("companion-section-lbl");
    mem_hdr.set_halign(gtk4::Align::Start);
    gear_box.append(&mem_hdr);

    let mem_list_box = GtkBox::new(Orientation::Vertical, 4);
    gear_box.append(&mem_list_box);

    let mem_add_row = GtkBox::new(Orientation::Horizontal, 6);
    let mem_add_entry = Entry::new();
    mem_add_entry.set_hexpand(true);
    mem_add_entry.set_placeholder_text(Some(t("Yeni hafıza notu ekle", "Add a new memory note")));
    mem_add_row.append(&mem_add_entry);
    let mem_add_btn = Button::with_label(t("Ekle", "Add"));
    mem_add_btn.add_css_class("companion-reset-btn");
    mem_add_row.append(&mem_add_btn);
    gear_box.append(&mem_add_row);

    let gear_privacy_btn = Button::with_label(t(
        "Gizlilik, KVKK Onayı ve Veri Temizleme...",
        "Privacy, KVKK Consent & Data Purge...",
    ));
    gear_privacy_btn.add_css_class("companion-reset-btn");
    gear_box.append(&gear_privacy_btn);

    let clear_all_btn = Button::with_label(t(
        "Tüm yerel AI verilerini temizle",
        "Clear all local AI data",
    ));
    clear_all_btn.add_css_class("danger-btn");
    gear_box.append(&clear_all_btn);

    // =========================================================================
    // TAB 2: LOCAL MODEL HUB (1.5B-16B, Hardware Probe, User-Space Ollama)
    // =========================================================================
    let hw_summary_lbl = Label::new(Some(t("Donanım algılanıyor...", "Detecting hardware...")));
    hw_summary_lbl.add_css_class("companion-banner-desc");
    hw_summary_lbl.set_wrap(true);
    hw_summary_lbl.set_xalign(0.0);
    hw_summary_lbl.set_halign(gtk4::Align::Start);
    local_hub_box.append(&hw_summary_lbl);

    let ollama_engine_row = GtkBox::new(Orientation::Horizontal, 6);
    let ollama_status_lbl = Label::new(Some(t(
        "Yerel motor durumu kontrol ediliyor...",
        "Checking local engine status...",
    )));
    ollama_status_lbl.add_css_class("blazeai-msg-note");
    ollama_status_lbl.set_hexpand(true);
    ollama_status_lbl.set_wrap(true);
    ollama_status_lbl.set_xalign(0.0);
    ollama_status_lbl.set_halign(gtk4::Align::Start);
    ollama_engine_row.append(&ollama_status_lbl);

    let ollama_setup_btn = Button::with_label(t("Motoru kur", "Install engine"));
    ollama_setup_btn.add_css_class("companion-reset-btn");
    ollama_engine_row.append(&ollama_setup_btn);
    local_hub_box.append(&ollama_engine_row);

    let pull_progress_box = GtkBox::new(Orientation::Vertical, 4);
    pull_progress_box.set_visible(false);
    let pull_status_lbl = Label::new(Some(t("İndiriliyor...", "Downloading...")));
    pull_status_lbl.add_css_class("blazeai-msg-note");
    pull_status_lbl.set_halign(gtk4::Align::Start);
    pull_progress_box.append(&pull_status_lbl);
    let pull_bar_row = GtkBox::new(Orientation::Horizontal, 6);
    let pull_progress_bar = ProgressBar::new();
    pull_progress_bar.set_hexpand(true);
    pull_progress_bar.set_show_text(true);
    pull_bar_row.append(&pull_progress_bar);
    let pull_cancel_btn = Button::with_label(t("İptal", "Cancel"));
    pull_cancel_btn.add_css_class("danger-btn");
    pull_bar_row.append(&pull_cancel_btn);
    pull_progress_box.append(&pull_bar_row);
    local_hub_box.append(&pull_progress_box);

    let local_tiers_box = GtkBox::new(Orientation::Vertical, 6);
    local_hub_box.append(&local_tiers_box);

    // =========================================================================
    // TAB 3: VOICE GALLERY (Gemini/Siri/Grok style) & LOCAL BRAIN FOLDER
    // =========================================================================
    let voice_hdr = Label::new(Some(t(
        "Ses Galerisi ve Türkçe Sesli Sohbet",
        "Voice Gallery & Voice Chat",
    )));
    voice_hdr.add_css_class("companion-section-lbl");
    voice_hdr.set_halign(gtk4::Align::Start);
    voice_brain_box.append(&voice_hdr);

    let chk_tts_auto = CheckButton::with_label(t(
        "Yanıtları otomatik Türkçe seslendir",
        "Auto-speak replies aloud",
    ));
    voice_brain_box.append(&chk_tts_auto);

    let chk_voice_auto_char = CheckButton::with_label(t(
        "Karaktere göre otomatik ses seç",
        "Auto-match voice to character",
    ));
    voice_brain_box.append(&chk_voice_auto_char);

    let voice_sel_lbl = Label::new(Some(t(
        "Ses profili seç veya önizle (Dinle)",
        "Select or preview voice profile",
    )));
    voice_sel_lbl.add_css_class("companion-section-lbl");
    voice_sel_lbl.set_halign(gtk4::Align::Start);
    voice_brain_box.append(&voice_sel_lbl);

    let voice_gallery_grid = Grid::new();
    voice_gallery_grid.set_row_spacing(6);
    voice_gallery_grid.set_column_spacing(6);
    voice_gallery_grid.set_column_homogeneous(true);
    let voice_card_buttons: Rc<RefCell<Vec<(&'static str, Button)>>> =
        Rc::new(RefCell::new(Vec::new()));

    for (idx, prof) in VOICE_PROFILES.iter().enumerate() {
        let cell_box = GtkBox::new(Orientation::Horizontal, 4);
        let sel_btn = Button::new();
        sel_btn.add_css_class("companion-opt-btn");
        sel_btn.set_hexpand(true);
        let txt_col = GtkBox::new(Orientation::Vertical, 1);
        let v_name = Label::new(Some(prof.display_name));
        v_name.add_css_class("blazeai-msg-speaker");
        v_name.set_halign(gtk4::Align::Start);
        let v_tone = Label::new(Some(voice_profile_tone(prof)));
        v_tone.add_css_class("companion-opt-lbl");
        v_tone.set_halign(gtk4::Align::Start);
        txt_col.append(&v_name);
        txt_col.append(&v_tone);
        sel_btn.set_child(Some(&txt_col));

        let play_btn = Button::new();
        play_btn.add_css_class("blazeai-copy-btn");
        play_btn.set_tooltip_text(Some(&if ui_lang().is_tr() {
            format!("{} sesini dinle", prof.display_name)
        } else {
            format!("Preview {} voice", prof.display_name)
        }));
        play_btn.set_child(Some(&build_symbolic_icon(
            &["audio-speakers-symbolic"],
            "omnibar-header-icon",
        )));
        let sample_txt = prof.sample_text_tr.to_string();
        let pid_str = prof.id.to_string();
        let spk_prev = voice_speaker.clone();
        let stop_prev = stop_speak_btn.clone();
        let cloud_prev = fluid_cloud.clone();
        play_btn.connect_clicked(move |_| {
            let (tx, rx) = async_channel::bounded::<()>(1);
            match spk_prev.speak_async(sample_txt.clone(), pid_str.clone(), move || {
                let _ = tx.send_blocking(());
            }) {
                Ok(()) => {
                    stop_prev.set_visible(true);
                    let sb = stop_prev.clone();
                    glib::spawn_future_local(async move {
                        let _ = rx.recv().await;
                        sb.set_visible(false);
                    });
                }
                Err(err) => {
                    cloud_prev.pulse(&truncate_chars(&err, 44), FluidCloudTone::Warning, false);
                }
            }
        });

        cell_box.append(&sel_btn);
        cell_box.append(&play_btn);
        voice_gallery_grid.attach(&cell_box, (idx % 2) as i32, (idx / 2) as i32, 1, 1);
        voice_card_buttons.borrow_mut().push((prof.id, sel_btn));
    }
    voice_brain_box.append(&voice_gallery_grid);

    let voice_status_lbl = Label::new(Some(t(
        "Ses paketleri kontrol ediliyor...",
        "Checking voice packs...",
    )));
    voice_status_lbl.add_css_class("blazeai-msg-note");
    voice_status_lbl.set_wrap(true);
    voice_status_lbl.set_xalign(0.0);
    voice_status_lbl.set_halign(gtk4::Align::Start);
    voice_brain_box.append(&voice_status_lbl);

    let dl_tts_btn = Button::with_label(t(
        "Türkçe ses galerisini indir (6 ses · Piper)",
        "Download voice gallery (6 voices · Piper)",
    ));
    dl_tts_btn.add_css_class("companion-reset-btn");
    voice_brain_box.append(&dl_tts_btn);

    let dl_stt_btn = Button::with_label(t(
        "Çevrimdışı Whisper modelini indir (~142 MB)",
        "Download offline Whisper model (~142 MB)",
    ));
    dl_stt_btn.add_css_class("companion-reset-btn");
    voice_brain_box.append(&dl_stt_btn);

    let install_whisper_bin_btn = Button::with_label(t(
        "whisper-cpp motorunu kur (Çevrimdışı STT)",
        "Install whisper-cpp engine (Offline STT)",
    ));
    install_whisper_bin_btn.add_css_class("blazeai-chip-toggle");
    voice_brain_box.append(&install_whisper_bin_btn);

    voice_brain_box.append(&Separator::new(Orientation::Horizontal));

    let brain_hdr = Label::new(Some(t(
        "Yerel Beyin Klasörü (Antigravity mantığı)",
        "Local Brain Folder",
    )));
    brain_hdr.add_css_class("companion-section-lbl");
    brain_hdr.set_halign(gtk4::Align::Start);
    voice_brain_box.append(&brain_hdr);

    let brain_desc = Label::new(Some(t(
        "memory.md, tasks/ ve knowledge/ dosyaları yerel bilgisayarında 0600 izniyle tutulur; doğrudan açıp düzenleyebilirsin.",
        "memory.md, tasks/, and knowledge/ are stored locally with 0600 permissions; you can open and edit them directly.",
    )));
    brain_desc.add_css_class("blazeai-msg-note");
    brain_desc.set_wrap(true);
    brain_desc.set_xalign(0.0);
    brain_desc.set_halign(gtk4::Align::Start);
    voice_brain_box.append(&brain_desc);

    let open_brain_btn = Button::new();
    open_brain_btn.add_css_class("companion-reset-btn");
    let open_brain_row = GtkBox::new(Orientation::Horizontal, 6);
    open_brain_row.set_halign(gtk4::Align::Center);
    open_brain_row.append(&build_symbolic_icon(&["folder-open-symbolic"], "omnibar-header-icon"));
    open_brain_row.append(&Label::new(Some(t("Beyin klasörünü aç", "Open Brain folder"))));
    open_brain_btn.set_child(Some(&open_brain_row));
    voice_brain_box.append(&open_brain_btn);

    gear_scroll.set_child(Some(&gear_outer));
    gear_popover.set_child(Some(&gear_scroll));

    let rebuild_gear_memory_list: Rc<dyn Fn()> = {
        let list_c = mem_list_box.clone();
        let st_c = store_rc.clone();
        let cloud_c = fluid_cloud.clone();
        Rc::new(move || {
            while let Some(ch) = list_c.first_child() {
                list_c.remove(&ch);
            }
            let facts = st_c.borrow().memory_facts.clone();
            if facts.is_empty() {
                let empty_lbl = Label::new(Some(t(
                    "Kayıtlı yerel hafıza notu yok",
                    "No saved local memory notes",
                )));
                empty_lbl.add_css_class("blazeai-msg-note");
                empty_lbl.set_halign(gtk4::Align::Start);
                list_c.append(&empty_lbl);
                return;
            }
            for fact in facts {
                let row = GtkBox::new(Orientation::Horizontal, 6);
                row.add_css_class("blazeai-mem-row");
                let lbl = Label::new(Some(&fact.text));
                lbl.add_css_class("companion-banner-desc");
                lbl.set_wrap(true);
                lbl.set_xalign(0.0);
                lbl.set_hexpand(true);
                lbl.set_halign(gtk4::Align::Start);
                row.append(&lbl);

                let del_btn = Button::new();
                del_btn.add_css_class("blazeai-copy-btn");
                del_btn.set_tooltip_text(Some(t("Notu sil", "Delete note")));
                del_btn.set_child(Some(&build_symbolic_icon(
                    &["edit-delete-symbolic", "window-close-symbolic"],
                    "omnibar-header-icon",
                )));
                let fact_id = fact.id.clone();
                let st_del = st_c.clone();
                let list_del = list_c.clone();
                let cloud_del = cloud_c.clone();
                let row_del = row.clone();
                del_btn.connect_clicked(move |_| {
                    let _ = st_del.borrow_mut().remove_memory_fact(&fact_id);
                    list_del.remove(&row_del);
                    if st_del.borrow().memory_facts.is_empty() {
                        let empty_lbl = Label::new(Some(t(
                            "Kayıtlı yerel hafıza notu yok",
                            "No saved local memory notes",
                        )));
                        empty_lbl.add_css_class("blazeai-msg-note");
                        empty_lbl.set_halign(gtk4::Align::Start);
                        list_del.append(&empty_lbl);
                    }
                    cloud_del.pulse(
                        t("Hafıza notu silindi", "Memory note deleted"),
                        FluidCloudTone::Info,
                        false,
                    );
                });
                row.append(&del_btn);
                list_c.append(&row);
            }
        })
    };

    let sync_gear_fields = {
        let sync_flag = syncing_gear.clone();
        let dd = provider_dropdown.clone();
        let m_entry = gear_model_entry.clone();
        let u_entry = gear_url_entry.clone();
        let k_entry = gear_key_entry.clone();
        let c_persist = chk_persist.clone();
        let c_mem = chk_local_mem.clone();
        let c_guide = chk_guide.clone();
        let c_web = chk_web_research.clone();
        let c_tools = chk_agent_tools.clone();
        let c_slang = chk_slang.clone();
        let c_tts = chk_tts_auto.clone();
        let c_vauto = chk_voice_auto_char.clone();
        let v_cards = voice_card_buttons.clone();
        let v_lbl = voice_status_lbl.clone();
        let w_bin_btn = install_whisper_bin_btn.clone();
        let rebuild_mem = rebuild_gear_memory_list.clone();
        Rc::new(move || {
            sync_flag.set(true);
            let cfg = SolarConfig::load();
            let secrets = BlazeAiSecrets::load();
            let p_idx = BlazeAiProvider::ALL
                .iter()
                .position(|p| *p == cfg.omnibar.ai_provider)
                .unwrap_or(0);
            dd.set_selected(p_idx as u32);
            m_entry.set_text(&cfg.omnibar.effective_ai_model());
            u_entry.set_text(&cfg.omnibar.effective_ai_base_url());
            u_entry.set_sensitive(matches!(
                cfg.omnibar.ai_provider,
                BlazeAiProvider::OpenAiCompatible | BlazeAiProvider::Ollama
            ));
            k_entry.set_text(secrets.key_for(cfg.omnibar.ai_provider));
            k_entry.set_sensitive(cfg.omnibar.ai_provider.requires_api_key());
            c_persist.set_active(cfg.omnibar.ai_persist_chat);
            c_mem.set_active(cfg.omnibar.ai_local_memory_enabled);
            c_guide.set_active(cfg.omnibar.ai_include_blazeos_guide);
            c_web.set_active(cfg.omnibar.ai_web_research_enabled);
            c_tools.set_active(cfg.omnibar.ai_agent_tools_enabled);
            c_slang.set_active(cfg.omnibar.ai_slang_enabled);
            c_tts.set_active(cfg.omnibar.ai_voice_tts_auto);
            c_vauto.set_active(cfg.omnibar.ai_voice_tts_voice.trim().is_empty());
            let active_prof = resolve_voice_profile(&cfg.omnibar.effective_tts_voice());
            for (vid, btn) in v_cards.borrow().iter() {
                if *vid == active_prof.id {
                    btn.add_css_class("companion-opt-active");
                } else {
                    btn.remove_css_class("companion-opt-active");
                }
            }
            let vp = VoicePackStatus::probe(&cfg.omnibar.ai_voice_stt_model);
            let has_gemini =
                cfg.omnibar.allows_cloud_ai() && secrets.has_key_for(BlazeAiProvider::Gemini);
            w_bin_btn.set_visible(!vp.whisper_ready);
            v_lbl.set_text(&if ui_lang().is_tr() {
                format!(
                    "Konuşma (Piper): {} ({}/3 Türkçe motor) · Dinleme: {}",
                    if vp.piper_ready && vp.ready_onnx_voice_count() > 0 {
                        "Hazır"
                    } else {
                        "İndirilmedi"
                    },
                    vp.ready_onnx_voice_count(),
                    if vp.stt_ready() {
                        "Çevrimdışı Whisper hazır"
                    } else if has_gemini {
                        "Gemini canlı ses hazır (çevrimdışı için whisper-cpp kurulabilir)"
                    } else if vp.whisper_model_ready {
                        "Model indi (whisper-cpp kurulumu bekliyor)"
                    } else {
                        "İndirilmedi"
                    }
                )
            } else {
                format!(
                    "Speech (Piper): {} ({}/3 Turkish engines) · Listening: {}",
                    if vp.piper_ready && vp.ready_onnx_voice_count() > 0 {
                        "Ready"
                    } else {
                        "Not downloaded"
                    },
                    vp.ready_onnx_voice_count(),
                    if vp.stt_ready() {
                        "Offline Whisper ready"
                    } else if has_gemini {
                        "Gemini live audio ready (install whisper-cpp for offline)"
                    } else if vp.whisper_model_ready {
                        "Model downloaded (waiting for whisper-cpp install)"
                    } else {
                        "Not downloaded"
                    }
                )
            });
            rebuild_mem();
            sync_flag.set(false);
        })
    };
    sync_gear_fields();

    // Model Selector Popover (strictly lists live supported models for configured keys / running Ollama)
    let model_popover = Popover::new();
    model_popover.set_parent(&model_btn);
    model_popover.set_has_arrow(true);
    model_popover.add_css_class("companion-popover");
    {
        let pop_clean = model_popover.downgrade();
        model_btn.connect_destroy(move |_| {
            if let Some(p) = pop_clean.upgrade() {
                p.unparent();
            }
        });
    }

    let model_list_wrap = GtkBox::new(Orientation::Vertical, 4);
    model_list_wrap.add_css_class("companion-popover-box");
    model_list_wrap.set_size_request(272, -1);
    let model_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_height(true)
        .max_content_height(360)
        .build();
    model_scroll.set_child(Some(&model_list_wrap));
    model_popover.set_child(Some(&model_scroll));

    let populate_model_popover: Rc<dyn Fn(bool)> = {
        let wrap = model_list_wrap.clone();
        let pop = model_popover.clone();
        let gear_pop = gear_popover.clone();
        let refresh_c = refresh_ui_state.clone();
        let sync_g = sync_gear_fields.clone();
        let cache_rc = discovered_models.clone();
        let sw_tab_pop = switch_gear_tab.clone();
        Rc::new(move |is_loading: bool| {
            while let Some(ch) = wrap.first_child() {
                wrap.remove(&ch);
            }
            let cfg = SolarConfig::load();
            let secrets = BlazeAiSecrets::load();
            let active_p = cfg.omnibar.ai_provider;
            let active_m = cfg.omnibar.effective_ai_model();
            let cache = cache_rc.borrow();

            let mut visible_providers: Vec<BlazeAiProvider> = BlazeAiProvider::ALL
                .into_iter()
                .filter(|p| p.requires_api_key() && secrets.has_key_for(*p))
                .collect();

            let ollama_live_has_models = matches!(
                cache.get(&BlazeAiProvider::Ollama),
                Some(Ok(list)) if !list.is_empty()
            );
            if ollama_live_has_models || active_p == BlazeAiProvider::Ollama {
                visible_providers.push(BlazeAiProvider::Ollama);
            }

            if visible_providers.is_empty() {
                let title = Label::new(Some(if is_loading {
                    t("Modeller kontrol ediliyor...", "Checking models...")
                } else {
                    t("Henüz API anahtarı eklenmedi", "No API key added yet")
                }));
                title.add_css_class("companion-section-lbl");
                title.set_halign(gtk4::Align::Start);
                wrap.append(&title);

                let note = Label::new(Some(t(
                    "Desteklenen modeller, API anahtarını girdiğinde veya yerel Ollama çalıştırdığında burada otomatik listelenir.",
                    "Supported models appear here automatically once you enter an API key or run local Ollama.",
                )));
                note.add_css_class("blazeai-msg-note");
                note.set_wrap(true);
                note.set_xalign(0.0);
                note.set_halign(gtk4::Align::Start);
                wrap.append(&note);

                let open_gear_btn = Button::with_label(t("API anahtarı gir", "Enter API key"));
                open_gear_btn.add_css_class("companion-reset-btn");
                open_gear_btn.set_margin_top(6);
                let pop_c = pop.clone();
                let gpop_c = gear_pop.clone();
                let sync_c = sync_g.clone();
                let sw_api = sw_tab_pop.clone();
                open_gear_btn.connect_clicked(move |_| {
                    pop_c.popdown();
                    sync_c();
                    sw_api("api");
                    gpop_c.popup();
                });
                wrap.append(&open_gear_btn);

                let open_local_btn = Button::with_label(t(
                    "Yerel model indir (1.5B–16B)",
                    "Download local model (1.5B–16B)",
                ));
                open_local_btn.add_css_class("companion-reset-btn");
                open_local_btn.set_margin_top(4);
                let pop_c2 = pop.clone();
                let gpop_c2 = gear_pop.clone();
                let sync_c2 = sync_g.clone();
                let sw_loc = sw_tab_pop.clone();
                open_local_btn.connect_clicked(move |_| {
                    pop_c2.popdown();
                    sync_c2();
                    sw_loc("local");
                    gpop_c2.popup();
                });
                wrap.append(&open_local_btn);
                return;
            }

            for provider in visible_providers {
                let hdr = Label::new(Some(provider_display_name(provider)));
                hdr.add_css_class("companion-section-lbl");
                hdr.set_halign(gtk4::Align::Start);
                hdr.set_margin_top(4);
                wrap.append(&hdr);

                match cache.get(&provider) {
                    None => {
                        let loading_lbl = Label::new(Some(if is_loading {
                            t("Desteklenen modeller yükleniyor...", "Loading supported models...")
                        } else {
                            t("Liste hazırlanıyor...", "Preparing list...")
                        }));
                        loading_lbl.add_css_class("blazeai-msg-note");
                        loading_lbl.set_halign(gtk4::Align::Start);
                        wrap.append(&loading_lbl);
                    }
                    Some(Err(err_msg)) => {
                        let err_lbl = Label::new(Some(&format!(
                            "{}: {}",
                            t("Modeller alınamadı", "Failed to fetch models"),
                            truncate_chars(err_msg, 110)
                        )));
                        err_lbl.add_css_class("blazeai-msg-note");
                        err_lbl.set_wrap(true);
                        err_lbl.set_xalign(0.0);
                        err_lbl.set_halign(gtk4::Align::Start);
                        wrap.append(&err_lbl);
                    }
                    Some(Ok(models)) if models.is_empty() => {
                        let empty_lbl = Label::new(Some(if provider == BlazeAiProvider::Ollama {
                            t("Yerel Ollama modeli bulunamadı", "No local Ollama models found")
                        } else {
                            t(
                                "Bu anahtar için uyumlu sohbet modeli bulunamadı",
                                "No compatible chat models found for this key",
                            )
                        }));
                        empty_lbl.add_css_class("blazeai-msg-note");
                        empty_lbl.set_wrap(true);
                        empty_lbl.set_xalign(0.0);
                        empty_lbl.set_halign(gtk4::Align::Start);
                        wrap.append(&empty_lbl);
                    }
                    Some(Ok(models)) => {
                        for model_name in models {
                            let is_cur = active_p == provider && active_m == *model_name;
                            let btn = Button::new();
                            btn.add_css_class("companion-opt-btn");
                            if is_cur {
                                btn.add_css_class("companion-opt-active");
                            }
                            let row = GtkBox::new(Orientation::Horizontal, 8);
                            let lbl = Label::new(Some(model_name));
                            lbl.add_css_class("companion-banner-desc");
                            lbl.set_hexpand(true);
                            lbl.set_halign(gtk4::Align::Start);
                            row.append(&lbl);
                            if is_cur {
                                row.append(&build_symbolic_icon(
                                    &["object-select-symbolic"],
                                    "omnibar-header-icon",
                                ));
                            }
                            btn.set_child(Some(&row));

                            let pop_c = pop.clone();
                            let refresh_in = refresh_c.clone();
                            let sync_in = sync_g.clone();
                            let m_owned = model_name.clone();
                            btn.connect_clicked(move |_| {
                                let _ = SolarConfig::update(|c| {
                                    let switched_provider = c.omnibar.ai_provider != provider;
                                    c.omnibar.ai_provider = provider;
                                    c.omnibar.ai_model = m_owned.clone();
                                    if switched_provider {
                                        c.omnibar.ai_custom_base_url =
                                            provider.default_base_url().to_string();
                                    }
                                });
                                sync_in();
                                refresh_in();
                                pop_c.popdown();
                            });
                            wrap.append(&btn);
                        }
                    }
                }
            }

            wrap.append(&Separator::new(Orientation::Horizontal));
            let footer_local_btn = Button::with_label(t(
                "Yerel model indir / yönet (1.5B–16B)",
                "Download / manage local models (1.5B–16B)",
            ));
            footer_local_btn.add_css_class("companion-reset-btn");
            footer_local_btn.set_margin_top(4);
            let pop_fl = pop.clone();
            let gpop_fl = gear_pop.clone();
            let sync_fl = sync_g.clone();
            let sw_fl = sw_tab_pop.clone();
            footer_local_btn.connect_clicked(move |_| {
                pop_fl.popdown();
                sync_fl();
                sw_fl("local");
                gpop_fl.popup();
            });
            wrap.append(&footer_local_btn);
        })
    };

    let schedule_active_provider_probe: Rc<dyn Fn(u64)> = {
        let gen_rc = probe_generation.clone();
        let cache_rc = discovered_models.clone();
        let status_lbl = gear_probe_status_lbl.clone();
        let sync_flag = syncing_gear.clone();
        let m_entry = gear_model_entry.clone();
        let refresh_c = refresh_ui_state.clone();
        let pop_fill = populate_model_popover.clone();
        let pop_w = model_popover.downgrade();
        let cloud_c = fluid_cloud.clone();

        Rc::new(move |delay_ms: u64| {
            let my_gen = gen_rc.get().wrapping_add(1);
            gen_rc.set(my_gen);

            let gen_in = gen_rc.clone();
            let cache_in = cache_rc.clone();
            let status_in = status_lbl.clone();
            let sync_in = sync_flag.clone();
            let m_entry_in = m_entry.clone();
            let refresh_in = refresh_c.clone();
            let pop_fill_in = pop_fill.clone();
            let pop_w_in = pop_w.clone();
            let cloud_in = cloud_c.clone();

            glib::timeout_add_local_once(std::time::Duration::from_millis(delay_ms), move || {
                if gen_in.get() != my_gen {
                    return;
                }
                let cfg = SolarConfig::load();
                let secrets = BlazeAiSecrets::load();
                let provider = cfg.omnibar.ai_provider;
                let key = secrets.key_for(provider).trim().to_string();

                if provider.requires_api_key() && key.is_empty() {
                    cache_in.borrow_mut().remove(&provider);
                    status_in.set_text(t(
                        "API anahtarı girildiğinde destekli modeller otomatik listelenir",
                        "Supported models are listed automatically once an API key is entered",
                    ));
                    refresh_in();
                    if pop_w_in.upgrade().is_some_and(|p| p.is_visible()) {
                        pop_fill_in(false);
                    }
                    return;
                }
                if provider.requires_api_key() && key.len() < 8 {
                    status_in.set_text(t(
                        "Anahtar tamamlandığında modeller sorgulanacak...",
                        "Models will be queried once the key is complete...",
                    ));
                    return;
                }

                let base_url = cfg.omnibar.effective_ai_base_url();
                if let Err(err) = crate::ai_privacy::ensure_provider_probe_allowed(
                    &cfg.omnibar,
                    provider,
                    &base_url,
                ) {
                    status_in.set_text(&err);
                    return;
                }
                status_in.set_text(&if ui_lang().is_tr() {
                    format!(
                        "{} destekli modelleri sorgulanıyor...",
                        provider_display_name(provider)
                    )
                } else {
                    format!(
                        "Querying supported {} models...",
                        provider_display_name(provider)
                    )
                });

                let (tx, rx) = async_channel::bounded::<Result<Vec<String>, String>>(1);
                let probe_cfg = cfg.omnibar.clone();
                std::thread::spawn(move || {
                    let res = probe_provider_models_for_cfg(&probe_cfg, provider, &key, &base_url);
                    let _ = tx.send_blocking(res);
                });

                glib::spawn_future_local(async move {
                    if let Ok(res) = rx.recv().await {
                        if gen_in.get() != my_gen {
                            return;
                        }
                        match &res {
                            Ok(models) if !models.is_empty() => {
                                let cur_cfg = SolarConfig::load();
                                if cur_cfg.omnibar.ai_provider == provider {
                                    if let Some(chosen) = pick_preferred_live_model(
                                        provider,
                                        &cur_cfg.omnibar.effective_ai_model(),
                                        models,
                                    ) {
                                        if chosen != cur_cfg.omnibar.ai_model {
                                            let _ = SolarConfig::update(|c| {
                                                if c.omnibar.ai_provider == provider {
                                                    c.omnibar.ai_model = chosen.clone();
                                                }
                                            });
                                            sync_in.set(true);
                                            m_entry_in.set_text(&chosen);
                                            sync_in.set(false);
                                        }
                                        status_in.set_text(&if ui_lang().is_tr() {
                                            format!(
                                                "{} destekli model bulundu ({})",
                                                models.len(),
                                                chosen
                                            )
                                        } else {
                                            format!(
                                                "{} supported models found ({})",
                                                models.len(),
                                                chosen
                                            )
                                        });
                                    } else {
                                        status_in.set_text(&if ui_lang().is_tr() {
                                            format!("{} destekli model bulundu", models.len())
                                        } else {
                                            format!("{} supported models found", models.len())
                                        });
                                    }
                                }
                                cloud_in.pulse(
                                    t("Destekli modeller yüklendi", "Supported models loaded"),
                                    FluidCloudTone::Success,
                                    false,
                                );
                            }
                            Ok(_) => {
                                status_in.set_text(if provider == BlazeAiProvider::Ollama {
                                    t(
                                        "Yerel Ollama modeli bulunamadı",
                                        "No local Ollama models found",
                                    )
                                } else {
                                    t(
                                        "Bu anahtar için destekli sohbet modeli bulunamadı",
                                        "No supported chat models found for this key",
                                    )
                                });
                            }
                            Err(err) => {
                                status_in.set_text(&format!(
                                    "{}: {}",
                                    t("Modeller alınamadı", "Failed to fetch models"),
                                    truncate_chars(err, 90)
                                ));
                            }
                        }
                        cache_in.borrow_mut().insert(provider, res);
                        refresh_in();
                        if pop_w_in.upgrade().is_some_and(|p| p.is_visible()) {
                            pop_fill_in(false);
                        }
                    }
                });
            });
        })
    };

    {
        let sync_flag = syncing_gear.clone();
        let m_entry = gear_model_entry.clone();
        let u_entry = gear_url_entry.clone();
        let k_entry = gear_key_entry.clone();
        let refresh_c = refresh_ui_state.clone();
        let probe_fn = schedule_active_provider_probe.clone();
        provider_dropdown.connect_selected_notify(move |dd| {
            if sync_flag.get() {
                return;
            }
            let sel = dd.selected() as usize;
            if let Some(provider) = BlazeAiProvider::ALL.get(sel).copied() {
                sync_flag.set(true);
                let mut new_model = provider.default_model().to_string();
                let mut new_url = provider.default_base_url().to_string();
                let _ = SolarConfig::update(|c| {
                    c.omnibar.ai_provider = provider;
                    c.omnibar.ai_model = provider.default_model().to_string();
                    c.omnibar.ai_custom_base_url = provider.default_base_url().to_string();
                    new_model = c.omnibar.ai_model.clone();
                    new_url = c.omnibar.effective_ai_base_url();
                });
                let secrets = BlazeAiSecrets::load();
                m_entry.set_text(&new_model);
                u_entry.set_text(&new_url);
                u_entry.set_sensitive(matches!(
                    provider,
                    BlazeAiProvider::OpenAiCompatible | BlazeAiProvider::Ollama
                ));
                k_entry.set_text(secrets.key_for(provider));
                k_entry.set_sensitive(provider.requires_api_key());
                sync_flag.set(false);
                refresh_c();
                probe_fn(120);
            }
        });
    }

    {
        let sync_flag = syncing_gear.clone();
        let refresh_c = refresh_ui_state.clone();
        gear_model_entry.connect_changed(move |e| {
            if sync_flag.get() {
                return;
            }
            let txt = e.text().trim().to_string();
            let _ = SolarConfig::update(|c| {
                c.omnibar.ai_model = if txt.is_empty() {
                    c.omnibar.ai_provider.default_model().to_string()
                } else {
                    txt
                };
            });
            refresh_c();
        });
    }

    {
        let sync_flag = syncing_gear.clone();
        let probe_fn = schedule_active_provider_probe.clone();
        gear_url_entry.connect_changed(move |e| {
            if sync_flag.get() {
                return;
            }
            let txt = e.text().trim().to_string();
            let _ = SolarConfig::update(|c| {
                c.omnibar.ai_custom_base_url = txt;
            });
            probe_fn(500);
        });
    }

    {
        let sync_flag = syncing_gear.clone();
        let refresh_c = refresh_ui_state.clone();
        let probe_fn = schedule_active_provider_probe.clone();
        gear_key_entry.connect_changed(move |e| {
            if sync_flag.get() {
                return;
            }
            let cfg = SolarConfig::load();
            if !cfg.omnibar.ai_provider.requires_api_key() {
                return;
            }
            let mut secrets = BlazeAiSecrets::load();
            secrets.set_key_for(cfg.omnibar.ai_provider, &e.text());
            let _ = secrets.save();
            refresh_c();
            probe_fn(450);
        });
    }

    {
        let sync_flag = syncing_gear.clone();
        let refresh_c = refresh_ui_state.clone();
        chk_persist.connect_toggled(move |cb| {
            if sync_flag.get() {
                return;
            }
            let active = cb.is_active();
            let _ = SolarConfig::update(|c| {
                c.omnibar.ai_persist_chat = active;
            });
            refresh_c();
        });
    }

    {
        let sync_flag = syncing_gear.clone();
        chk_local_mem.connect_toggled(move |cb| {
            if sync_flag.get() {
                return;
            }
            let active = cb.is_active();
            let _ = SolarConfig::update(|c| {
                c.omnibar.ai_local_memory_enabled = active;
            });
        });
    }

    {
        let sync_flag = syncing_gear.clone();
        chk_guide.connect_toggled(move |cb| {
            if sync_flag.get() {
                return;
            }
            let active = cb.is_active();
            let _ = SolarConfig::update(|c| {
                c.omnibar.ai_include_blazeos_guide = active;
            });
        });
    }

    {
        let sync_flag = syncing_gear.clone();
        chk_slang.connect_toggled(move |cb| {
            if sync_flag.get() {
                return;
            }
            let active = cb.is_active();
            let _ = SolarConfig::update(|c| {
                c.omnibar.ai_slang_enabled = active;
            });
        });
    }

    {
        let sync_flag = syncing_gear.clone();
        chk_web_research.connect_toggled(move |cb| {
            if sync_flag.get() {
                return;
            }
            let active = cb.is_active();
            let _ = SolarConfig::update(|c| {
                c.omnibar.ai_web_research_enabled = active;
            });
        });
    }

    {
        let sync_flag = syncing_gear.clone();
        chk_agent_tools.connect_toggled(move |cb| {
            if sync_flag.get() {
                return;
            }
            let active = cb.is_active();
            let _ = SolarConfig::update(|c| {
                c.omnibar.ai_agent_tools_enabled = active;
            });
        });
    }

    {
        let sync_flag = syncing_gear.clone();
        chk_tts_auto.connect_toggled(move |cb| {
            if sync_flag.get() {
                return;
            }
            let active = cb.is_active();
            let _ = SolarConfig::update(|c| {
                c.omnibar.ai_voice_tts_auto = active;
            });
        });
    }

    {
        let sync_flag = syncing_gear.clone();
        let sync_g = sync_gear_fields.clone();
        chk_voice_auto_char.connect_toggled(move |cb| {
            if sync_flag.get() {
                return;
            }
            let auto_on = cb.is_active();
            let _ = SolarConfig::update(|c| {
                if auto_on {
                    c.omnibar.ai_voice_tts_voice.clear();
                } else if c.omnibar.ai_voice_tts_voice.trim().is_empty() {
                    c.omnibar.ai_voice_tts_voice = c.omnibar.effective_tts_voice();
                }
            });
            sync_g();
        });
    }

    for (vid, sel_btn) in voice_card_buttons.borrow().iter().cloned() {
        let sync_g = sync_gear_fields.clone();
        let cloud_vs = fluid_cloud.clone();
        sel_btn.connect_clicked(move |_| {
            let _ = SolarConfig::update(|c| {
                c.omnibar.ai_voice_tts_voice = vid.to_string();
            });
            sync_g();
            let p = resolve_voice_profile(vid);
            cloud_vs.pulse(
                &format!(
                    "{}: {} ({})",
                    t("Ses seçildi", "Voice selected"),
                    p.display_name,
                    voice_profile_tone(p)
                ),
                FluidCloudTone::Success,
                false,
            );
        });
    }

    {
        let cloud_wb = fluid_cloud.clone();
        install_whisper_bin_btn.connect_clicked(move |_| {
            match launch_install_whisper_cpp_in_terminal() {
                Ok(()) => {
                    cloud_wb.pulse(
                        t(
                            "Terminalde whisper-cpp kurulumu açıldı",
                            "Opened whisper-cpp setup in terminal",
                        ),
                        FluidCloudTone::Info,
                        false,
                    );
                }
                Err(err) => {
                    cloud_wb.pulse(&truncate_chars(&err, 44), FluidCloudTone::Danger, false);
                }
            }
        });
    }

    {
        let cloud_b = fluid_cloud.clone();
        open_brain_btn.connect_clicked(move |_| {
            let brain_dir = BrainStore::open_default().root_dir;
            let _ = Command::new("xdg-open").arg(&brain_dir).spawn();
            cloud_b.pulse(
                t("Beyin klasörü açıldı", "Brain folder opened"),
                FluidCloudTone::Info,
                false,
            );
        });
    }

    // On-demand Turkish Piper TTS Voice Gallery pack download (all 3 verified v1.0.0 voices)
    {
        let cancel_arc = tts_dl_cancel.clone();
        let status_lbl = voice_status_lbl.clone();
        let sync_g = sync_gear_fields.clone();
        let cloud_v = fluid_cloud.clone();
        dl_tts_btn.connect_clicked(move |btn| {
            btn.set_sensitive(false);
            cancel_arc.store(false, Ordering::Relaxed);
            let cancel_t = cancel_arc.clone();
            let (tx, rx) = async_channel::unbounded::<Result<String, String>>();
            std::thread::spawn(move || {
                let tx_prog = tx.clone();
                let res = install_turkish_tts_pack(&cancel_t, move |msg| {
                    let _ = tx_prog.send_blocking(Ok(msg.to_string()));
                });
                match res {
                    Ok(()) => {
                        let _ = tx.send_blocking(Ok("__DONE__".to_string()));
                    }
                    Err(e) => {
                        let _ = tx.send_blocking(Err(e));
                    }
                }
            });
            let btn_ref = btn.clone();
            let st_ref = status_lbl.clone();
            let sync_ref = sync_g.clone();
            let cloud_ref = cloud_v.clone();
            glib::spawn_future_local(async move {
                while let Ok(item) = rx.recv().await {
                    match item {
                        Ok(s) if s == "__DONE__" => {
                            btn_ref.set_sensitive(true);
                            sync_ref();
                            cloud_ref.pulse(
                                t("Türkçe ses galerisi hazır", "Voice gallery ready"),
                                FluidCloudTone::Success,
                                false,
                            );
                            break;
                        }
                        Ok(msg) => st_ref.set_text(&msg),
                        Err(e) => {
                            btn_ref.set_sensitive(true);
                            st_ref.set_text(&format!(
                                "{}: {}",
                                t("Hata", "Error"),
                                truncate_chars(&e, 140)
                            ));
                            cloud_ref.pulse(
                                t("Ses paketi indirilemedi", "Failed to download voice pack"),
                                FluidCloudTone::Danger,
                                false,
                            );
                            break;
                        }
                    }
                }
            });
        });
    }

    // On-demand Whisper Turkish STT model download
    {
        let cancel_arc = stt_dl_cancel.clone();
        let status_lbl = voice_status_lbl.clone();
        let sync_g = sync_gear_fields.clone();
        let cloud_v = fluid_cloud.clone();
        dl_stt_btn.connect_clicked(move |btn| {
            btn.set_sensitive(false);
            cancel_arc.store(false, Ordering::Relaxed);
            let stt_model = SolarConfig::load().omnibar.ai_voice_stt_model;
            let cancel_t = cancel_arc.clone();
            let (tx, rx) = async_channel::unbounded::<Result<String, String>>();
            std::thread::spawn(move || {
                let tx_prog = tx.clone();
                let res = install_whisper_stt_model(&stt_model, &cancel_t, move |msg| {
                    let _ = tx_prog.send_blocking(Ok(msg.to_string()));
                });
                match res {
                    Ok(()) => {
                        let _ = tx.send_blocking(Ok("__DONE__".to_string()));
                    }
                    Err(e) => {
                        let _ = tx.send_blocking(Err(e));
                    }
                }
            });
            let btn_ref = btn.clone();
            let st_ref = status_lbl.clone();
            let sync_ref = sync_g.clone();
            let cloud_ref = cloud_v.clone();
            glib::spawn_future_local(async move {
                while let Ok(item) = rx.recv().await {
                    match item {
                        Ok(s) if s == "__DONE__" => {
                            btn_ref.set_sensitive(true);
                            sync_ref();
                            cloud_ref.pulse(
                                t("Whisper modeli hazır", "Whisper model ready"),
                                FluidCloudTone::Success,
                                false,
                            );
                            break;
                        }
                        Ok(msg) => st_ref.set_text(&msg),
                        Err(e) => {
                            btn_ref.set_sensitive(true);
                            st_ref.set_text(&format!(
                                "{}: {}",
                                t("Hata", "Error"),
                                truncate_chars(&e, 100)
                            ));
                            cloud_ref.pulse(
                                t("Whisper indirilemedi", "Failed to download Whisper"),
                                FluidCloudTone::Danger,
                                false,
                            );
                            break;
                        }
                    }
                }
            });
        });
    }

    // Local Model Hub (1.5B - 16B) dynamic builder + hardware probe + pull/cancel/delete
    let hw_profile_rc: Rc<RefCell<Option<HardwareProfile>>> = Rc::new(RefCell::new(None));
    let pull_busy = Rc::new(Cell::new(false));

    let refresh_local_hub: Rc<dyn Fn()> = {
        let tiers_box = local_tiers_box.clone();
        let hw_lbl = hw_summary_lbl.clone();
        let eng_lbl = ollama_status_lbl.clone();
        let eng_btn = ollama_setup_btn.clone();
        let hw_rc = hw_profile_rc.clone();
        let p_box = pull_progress_box.clone();
        let p_lbl = pull_status_lbl.clone();
        let p_bar = pull_progress_bar.clone();
        let p_busy = pull_busy.clone();
        let p_cancel = local_pull_cancel.clone();
        let cache_rc = discovered_models.clone();
        let refresh_ui = refresh_ui_state.clone();
        let sync_g = sync_gear_fields.clone();
        let cloud_l = fluid_cloud.clone();
        let gear_pop = gear_popover.clone();

        Rc::new(move || {
            let cfg = SolarConfig::load();
            let ollama_url = if cfg.omnibar.ai_provider == BlazeAiProvider::Ollama
                && !cfg.omnibar.ai_custom_base_url.trim().is_empty()
            {
                cfg.omnibar.effective_ai_base_url()
            } else {
                BlazeAiProvider::Ollama.default_base_url().to_string()
            };
            let existing_hw = hw_rc.borrow().clone();
            let (tx, rx) =
                async_channel::bounded::<(HardwareProfile, bool, bool, Vec<String>)>(1);
            std::thread::spawn(move || {
                let hw = existing_hw.unwrap_or_else(HardwareProfile::probe);
                let has_bin = find_ollama_binary().is_some();
                let models = probe_ollama_models(&ollama_url).unwrap_or_default();
                let serving = is_ollama_serving(&ollama_url);
                let _ = tx.send_blocking((hw, has_bin, serving, models));
            });

            let tiers_box_c = tiers_box.clone();
            let hw_lbl_c = hw_lbl.clone();
            let eng_lbl_c = eng_lbl.clone();
            let eng_btn_c = eng_btn.clone();
            let hw_rc_c = hw_rc.clone();
            let p_box_c = p_box.clone();
            let p_lbl_c = p_lbl.clone();
            let p_bar_c = p_bar.clone();
            let p_busy_c = p_busy.clone();
            let p_cancel_c = p_cancel.clone();
            let cache_rc_c = cache_rc.clone();
            let refresh_ui_c = refresh_ui.clone();
            let sync_g_c = sync_g.clone();
            let cloud_l_c = cloud_l.clone();
            let gear_pop_c = gear_pop.clone();

            glib::spawn_future_local(async move {
                let Ok((hw, has_bin, serving, installed_models)) = rx.recv().await else {
                    return;
                };
                *hw_rc_c.borrow_mut() = Some(hw.clone());
                hw_lbl_c.set_text(&hardware_profile_summary(&hw));
                if serving {
                    cache_rc_c
                        .borrow_mut()
                        .insert(BlazeAiProvider::Ollama, Ok(installed_models.clone()));
                    eng_lbl_c.set_text(&if ui_lang().is_tr() {
                        format!(
                            "Yerel Ollama hazır (127.0.0.1:11434 · {} yüklü model)",
                            installed_models.len()
                        )
                    } else {
                        format!(
                            "Local Ollama ready (127.0.0.1:11434 · {} installed models)",
                            installed_models.len()
                        )
                    });
                    eng_btn_c.set_visible(false);
                } else if has_bin {
                    eng_lbl_c.set_text(t(
                        "Yerel Ollama kurulu ancak duraklatılmış",
                        "Local Ollama is installed but stopped",
                    ));
                    eng_btn_c.set_label(t("Motoru başlat", "Start engine"));
                    eng_btn_c.set_visible(true);
                } else {
                    eng_lbl_c.set_text(t(
                        "Yerel motor kurulu değil (sudo gerektirmez)",
                        "Local engine not installed (no sudo required)",
                    ));
                    eng_btn_c.set_label(t("Motoru kur", "Install engine"));
                    eng_btn_c.set_visible(true);
                }

                while let Some(ch) = tiers_box_c.first_child() {
                    tiers_box_c.remove(&ch);
                }

                let cur_cfg = SolarConfig::load();
                for tier in LOCAL_MODEL_TIERS {
                    let is_rec = tier.tier_id == hw.recommended_tier_id;
                    let is_installed = installed_models.iter().any(|m| {
                        m == tier.primary_tag
                            || m.starts_with(&format!("{}:", tier.primary_tag))
                            || m == tier.alt_tag
                    });
                    let is_active = cur_cfg.omnibar.ai_provider == BlazeAiProvider::Ollama
                        && cur_cfg.omnibar.effective_ai_model() == tier.primary_tag;

                    let card = GtkBox::new(Orientation::Vertical, 4);
                    card.add_css_class("blazeai-local-card");

                    let top = GtkBox::new(Orientation::Horizontal, 6);
                    let title = Label::new(Some(&format!(
                        "{} ({})",
                        local_tier_label(tier),
                        tier.primary_tag
                    )));
                    title.add_css_class("blazeai-msg-speaker");
                    title.set_hexpand(true);
                    title.set_halign(gtk4::Align::Start);
                    top.append(&title);

                    if is_rec {
                        let rec_b = Label::new(Some(t("Önerilen", "Recommended")));
                        rec_b.add_css_class("blazeai-local-rec-badge");
                        top.append(&rec_b);
                    }
                    card.append(&top);

                    let meta_lbl = Label::new(Some(&format!(
                        "{} · {} · {}{}",
                        tier.size_hint,
                        local_tier_desc(tier),
                        if tier.supports_vision {
                            t("Görsel", "Vision")
                        } else {
                            t("Metin", "Text")
                        },
                        if tier.supports_thinking {
                            t(" + Düşünme", " + Thinking")
                        } else {
                            ""
                        }
                    )));
                    meta_lbl.add_css_class("blazeai-msg-note");
                    meta_lbl.set_wrap(true);
                    meta_lbl.set_xalign(0.0);
                    meta_lbl.set_halign(gtk4::Align::Start);
                    card.append(&meta_lbl);

                    let btn_row = GtkBox::new(Orientation::Horizontal, 6);
                    if is_installed {
                        let use_btn = Button::with_label(if is_active {
                            t("Aktif", "Active")
                        } else {
                            t("Kullan", "Use")
                        });
                        use_btn.add_css_class("companion-reset-btn");
                        use_btn.set_sensitive(!is_active);
                        let tag = tier.primary_tag.to_string();
                        let sync_u = sync_g_c.clone();
                        let ref_u = refresh_ui_c.clone();
                        let pop_u = gear_pop_c.clone();
                        let cl_u = cloud_l_c.clone();
                        use_btn.connect_clicked(move |_| {
                            let _ = SolarConfig::update(|c| {
                                c.omnibar.ai_provider = BlazeAiProvider::Ollama;
                                c.omnibar.ai_model = tag.clone();
                                if c.omnibar.ai_custom_base_url.trim().is_empty() {
                                    c.omnibar.ai_custom_base_url =
                                        BlazeAiProvider::Ollama.default_base_url().to_string();
                                }
                            });
                            sync_u();
                            ref_u();
                            pop_u.popdown();
                            cl_u.pulse(
                                t("Yerel model seçildi", "Local model selected"),
                                FluidCloudTone::Success,
                                false,
                            );
                        });
                        btn_row.append(&use_btn);

                        let del_btn = Button::with_label(t("Sil", "Remove"));
                        del_btn.add_css_class("danger-btn");
                        let tag_d = tier.primary_tag.to_string();
                        let cl_d = cloud_l_c.clone();
                        let card_d = card.clone();
                        del_btn.connect_clicked(move |b| {
                            b.set_sensitive(false);
                            let t_owned = tag_d.clone();
                            let url_d = BlazeAiProvider::Ollama.default_base_url().to_string();
                            let (dtx, drx) = async_channel::bounded::<Result<(), String>>(1);
                            std::thread::spawn(move || {
                                let _ = dtx.send_blocking(delete_ollama_model(&url_d, &t_owned));
                            });
                            let cl_in = cl_d.clone();
                            let b_in = b.clone();
                            let card_in = card_d.clone();
                            glib::spawn_future_local(async move {
                                match drx.recv().await {
                                    Ok(Ok(())) => {
                                        card_in.set_opacity(0.65);
                                        b_in.set_label(t("Silindi", "Removed"));
                                        cl_in.pulse(
                                            t("Yerel model silindi", "Local model removed"),
                                            FluidCloudTone::Info,
                                            false,
                                        );
                                    }
                                    _ => {
                                        b_in.set_sensitive(true);
                                        cl_in.pulse(
                                            t("Model silinemedi", "Failed to remove model"),
                                            FluidCloudTone::Danger,
                                            false,
                                        );
                                    }
                                }
                            });
                        });
                        btn_row.append(&del_btn);
                    } else {
                        let dl_btn = Button::with_label(&format!(
                            "{} ({})",
                            t("İndir", "Download"),
                            tier.size_hint
                        ));
                        dl_btn.add_css_class("companion-reset-btn");
                        let tag_p = tier.primary_tag.to_string();
                        let p_box_in = p_box_c.clone();
                        let p_lbl_in = p_lbl_c.clone();
                        let p_bar_in = p_bar_c.clone();
                        let p_busy_in = p_busy_c.clone();
                        let p_cancel_in = p_cancel_c.clone();
                        let cache_in = cache_rc_c.clone();
                        let sync_in = sync_g_c.clone();
                        let ref_in = refresh_ui_c.clone();
                        let cl_in = cloud_l_c.clone();
                        dl_btn.connect_clicked(move |btn| {
                            if p_busy_in.get() {
                                cl_in.pulse(
                                    t(
                                        "Başka bir indirme sürüyor",
                                        "Another download is already in progress",
                                    ),
                                    FluidCloudTone::Warning,
                                    false,
                                );
                                return;
                            }
                            p_busy_in.set(true);
                            btn.set_sensitive(false);
                            p_cancel_in.store(false, Ordering::Relaxed);
                            p_box_in.set_visible(true);
                            p_bar_in.set_fraction(0.0);
                            p_bar_in.set_text(Some("0%"));
                            p_lbl_in.set_text(&if ui_lang().is_tr() {
                                format!("{} hazırlanıyor...", tag_p)
                            } else {
                                format!("Preparing {}...", tag_p)
                            });

                            let cancel_t = p_cancel_in.clone();
                            let tag_t = tag_p.clone();
                            let url_t = BlazeAiProvider::Ollama.default_base_url().to_string();
                            let (ptx, prx) =
                                async_channel::unbounded::<Result<PullProgress, String>>();
                            std::thread::spawn(move || {
                                if !is_ollama_serving(&url_t) {
                                    if find_ollama_binary().is_none() {
                                        let ptx_i = ptx.clone();
                                        if let Err(e) = install_userspace_ollama(&cancel_t, move |s| {
                                            let _ = ptx_i.send_blocking(Ok(PullProgress {
                                                status: s.to_string(),
                                                completed: 0,
                                                total: 0,
                                                fraction: None,
                                                done: false,
                                                error: None,
                                            }));
                                        }) {
                                            let _ = ptx.send_blocking(Err(e));
                                            return;
                                        }
                                    }
                                    if let Err(e) = ensure_ollama_serving(&url_t) {
                                        let _ = ptx.send_blocking(Err(e));
                                        return;
                                    }
                                }
                                let ptx_u = ptx.clone();
                                match pull_ollama_model(&url_t, &tag_t, &cancel_t, move |prog| {
                                    let _ = ptx_u.send_blocking(Ok(prog));
                                }) {
                                    Ok(()) => {
                                        let _ = ptx.send_blocking(Ok(PullProgress {
                                            status: "__PULL_DONE__".to_string(),
                                            completed: 1,
                                            total: 1,
                                            fraction: Some(1.0),
                                            done: true,
                                            error: None,
                                        }));
                                    }
                                    Err(e) => {
                                        let _ = ptx.send_blocking(Err(e));
                                    }
                                }
                            });

                            let pb_u = p_box_in.clone();
                            let pl_u = p_lbl_in.clone();
                            let pbar_u = p_bar_in.clone();
                            let busy_u = p_busy_in.clone();
                            let btn_u = btn.clone();
                            let tag_done = tag_p.clone();
                            let cache_done = cache_in.clone();
                            let sync_done = sync_in.clone();
                            let ref_done = ref_in.clone();
                            let cl_done = cl_in.clone();
                            glib::spawn_future_local(async move {
                                while let Ok(ev) = prx.recv().await {
                                    match ev {
                                        Ok(p) if p.status == "__PULL_DONE__" => {
                                            busy_u.set(false);
                                            pb_u.set_visible(false);
                                            btn_u.set_label(t(
                                                "Yüklendi (Aktif)",
                                                "Installed (Active)",
                                            ));
                                            let _ = SolarConfig::update(|c| {
                                                c.omnibar.ai_provider = BlazeAiProvider::Ollama;
                                                c.omnibar.ai_model = tag_done.clone();
                                                c.omnibar.ai_custom_base_url =
                                                    BlazeAiProvider::Ollama
                                                        .default_base_url()
                                                        .to_string();
                                            });
                                            cache_done.borrow_mut().remove(&BlazeAiProvider::Ollama);
                                            sync_done();
                                            ref_done();
                                            cl_done.pulse(
                                                t(
                                                    "Yerel model indirildi ve seçildi",
                                                    "Local model downloaded and selected",
                                                ),
                                                FluidCloudTone::Success,
                                                false,
                                            );
                                            break;
                                        }
                                        Ok(p) => {
                                            if let Some(frac) = p.fraction {
                                                pbar_u.set_fraction(frac);
                                                pbar_u.set_text(Some(&format!(
                                                    "{}%",
                                                    (frac * 100.0).round() as u32
                                                )));
                                            } else {
                                                pbar_u.pulse();
                                            }
                                            pl_u.set_text(&format!(
                                                "{}: {}",
                                                tag_done,
                                                truncate_chars(&p.status, 48)
                                            ));
                                        }
                                        Err(e) => {
                                            busy_u.set(false);
                                            pb_u.set_visible(false);
                                            btn_u.set_sensitive(true);
                                            cl_done.pulse(
                                                &truncate_chars(&e, 44),
                                                FluidCloudTone::Danger,
                                                false,
                                            );
                                            break;
                                        }
                                    }
                                }
                            });
                        });
                        btn_row.append(&dl_btn);
                    }
                    card.append(&btn_row);
                    tiers_box_c.append(&card);
                }
            });
        })
    };

    {
        let cancel_p = local_pull_cancel.clone();
        pull_cancel_btn.connect_clicked(move |_| {
            cancel_p.store(true, Ordering::Relaxed);
        });
    }

    {
        let cancel_e = local_pull_cancel.clone();
        let busy_e = pull_busy.clone();
        let p_box_e = pull_progress_box.clone();
        let p_lbl_e = pull_status_lbl.clone();
        let p_bar_e = pull_progress_bar.clone();
        let ref_hub = refresh_local_hub.clone();
        let cl_e = fluid_cloud.clone();
        ollama_setup_btn.connect_clicked(move |btn| {
            if busy_e.get() {
                return;
            }
            busy_e.set(true);
            btn.set_sensitive(false);
            cancel_e.store(false, Ordering::Relaxed);
            p_box_e.set_visible(true);
            p_bar_e.pulse();
            let cancel_t = cancel_e.clone();
            let url_t = BlazeAiProvider::Ollama.default_base_url().to_string();
            let ollama_starting_msg =
                t("Yerel Ollama başlatılıyor...", "Starting local Ollama...").to_string();
            let (tx, rx) = async_channel::unbounded::<Result<String, String>>();
            std::thread::spawn(move || {
                if find_ollama_binary().is_none() {
                    let tx_s = tx.clone();
                    if let Err(e) = install_userspace_ollama(&cancel_t, move |s| {
                        let _ = tx_s.send_blocking(Ok(s.to_string()));
                    }) {
                        let _ = tx.send_blocking(Err(e));
                        return;
                    }
                }
                let _ = tx.send_blocking(Ok(ollama_starting_msg));
                match ensure_ollama_serving(&url_t) {
                    Ok(()) => {
                        let _ = tx.send_blocking(Ok("__OK__".to_string()));
                    }
                    Err(e) => {
                        let _ = tx.send_blocking(Err(e));
                    }
                }
            });
            let busy_u = busy_e.clone();
            let btn_u = btn.clone();
            let pb_u = p_box_e.clone();
            let pl_u = p_lbl_e.clone();
            let ref_u = ref_hub.clone();
            let cl_u = cl_e.clone();
            glib::spawn_future_local(async move {
                while let Ok(msg) = rx.recv().await {
                    match msg {
                        Ok(s) if s == "__OK__" => {
                            busy_u.set(false);
                            btn_u.set_sensitive(true);
                            pb_u.set_visible(false);
                            ref_u();
                            cl_u.pulse(
                                t("Yerel Ollama motoru hazır", "Local Ollama engine ready"),
                                FluidCloudTone::Success,
                                false,
                            );
                            break;
                        }
                        Ok(s) => pl_u.set_text(&s),
                        Err(e) => {
                            busy_u.set(false);
                            btn_u.set_sensitive(true);
                            pb_u.set_visible(false);
                            cl_u.pulse(&truncate_chars(&e, 44), FluidCloudTone::Danger, false);
                            break;
                        }
                    }
                }
            });
        });
    }

    // Refresh live Ollama + Hardware state whenever the Local Models tab becomes active
    {
        let ref_hub = refresh_local_hub.clone();
        gear_stack.connect_visible_child_name_notify(move |st| {
            if st.visible_child_name().as_deref() == Some("local") {
                ref_hub();
            }
        });
    }
    {
        let pop = gear_popover.clone();
        let sync_g = sync_gear_fields.clone();
        let sw = switch_gear_tab.clone();
        local_hub_shortcut_btn.connect_clicked(move |_| {
            sync_g();
            sw("local");
            pop.popup();
        });
    }

    // Multimodal toolbar handlers: Thinking toggle, Vision capture, Stop TTS (Barge-in)
    {
        let cloud_t = fluid_cloud.clone();
        think_toggle.connect_toggled(move |tb| {
            let active = tb.is_active();
            let _ = SolarConfig::update(|c| {
                c.omnibar.ai_thinking_mode = active;
            });
            cloud_t.pulse(
                if active {
                    t("Derin düşünme modu açık", "Deep thinking mode enabled")
                } else {
                    t("Hızlı yanıt modu aktif", "Fast response mode active")
                },
                FluidCloudTone::Info,
                false,
            );
        });
    }

    // =========================================================================
    // MULTI-IMAGE & FILE ATTACHMENT STRIP (Ctrl+V Paste, [+] Picker, grim)
    // =========================================================================
    let rebuild_attachment_strip: Rc<dyn Fn()> = {
        let strip_scroll = attachment_strip_scroll.clone();
        let strip_box = attachment_strip_box.clone();
        let imgs_rc = staged_images.clone();
        let files_rc = staged_files.clone();
        let self_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
        let self_slot_in = self_slot.clone();
        let cb: Rc<dyn Fn()> = Rc::new(move || {
            while let Some(ch) = strip_box.first_child() {
                strip_box.remove(&ch);
            }
            let imgs = imgs_rc.borrow().clone();
            let files = files_rc.borrow().clone();
            if imgs.is_empty() && files.is_empty() {
                strip_scroll.set_visible(false);
                return;
            }
            strip_scroll.set_visible(true);
            for (idx, img) in imgs.iter().enumerate() {
                let chip = GtkBox::new(Orientation::Horizontal, 6);
                chip.add_css_class("blazeai-thumb-chip");
                if let Some(tex) = build_thumbnail_texture(&img.jpeg_bytes, 36) {
                    let pic = Picture::for_paintable(&tex);
                    pic.set_size_request(36, 36);
                    pic.set_can_shrink(true);
                    chip.append(&pic);
                }
                let lbl = Label::new(Some(&truncate_chars(&img.label, 16)));
                lbl.add_css_class("companion-opt-lbl");
                chip.append(&lbl);

                let rm = Button::new();
                rm.add_css_class("blazeai-copy-btn");
                rm.set_tooltip_text(Some(t("Görseli kaldır", "Remove image")));
                rm.set_child(Some(&build_symbolic_icon(
                    &["window-close-symbolic"],
                    "omnibar-header-icon",
                )));
                let imgs_rm = imgs_rc.clone();
                let slot_rm = self_slot_in.clone();
                rm.connect_clicked(move |_| {
                    let mut v = imgs_rm.borrow_mut();
                    if idx < v.len() {
                        v.remove(idx);
                    }
                    drop(v);
                    if let Some(ref f) = *slot_rm.borrow() {
                        f();
                    }
                });
                chip.append(&rm);
                strip_box.append(&chip);
            }
            for (idx, f_item) in files.iter().enumerate() {
                let chip = GtkBox::new(Orientation::Horizontal, 6);
                chip.add_css_class("blazeai-thumb-chip");
                chip.append(&build_symbolic_icon(
                    &["text-x-generic-symbolic", "document-properties-symbolic"],
                    "omnibar-header-icon",
                ));
                let lbl = Label::new(Some(&truncate_chars(&f_item.display_name, 18)));
                lbl.add_css_class("companion-opt-lbl");
                chip.append(&lbl);

                let rm = Button::new();
                rm.add_css_class("blazeai-copy-btn");
                rm.set_tooltip_text(Some(t("Dosyayı kaldır", "Remove file")));
                rm.set_child(Some(&build_symbolic_icon(
                    &["window-close-symbolic"],
                    "omnibar-header-icon",
                )));
                let files_rm = files_rc.clone();
                let slot_rm = self_slot_in.clone();
                rm.connect_clicked(move |_| {
                    let mut v = files_rm.borrow_mut();
                    if idx < v.len() {
                        v.remove(idx);
                    }
                    drop(v);
                    if let Some(ref f) = *slot_rm.borrow() {
                        f();
                    }
                });
                chip.append(&rm);
                strip_box.append(&chip);
            }
        });
        *self_slot.borrow_mut() = Some(cb.clone());
        cb
    };

    let trigger_grim_capture: Rc<dyn Fn()> = {
        let imgs_rc = staged_images.clone();
        let reb_strip = rebuild_attachment_strip.clone();
        let win_w = window.downgrade();
        let cloud_v = fluid_cloud.clone();
        let v_btn = vision_btn.clone();
        Rc::new(move || {
            if imgs_rc.borrow().len() >= MAX_ATTACHED_IMAGES {
                cloud_v.pulse(
                    t("En fazla 4 görsel eklenebilir", "Up to 4 images can be attached"),
                    FluidCloudTone::Warning,
                    false,
                );
                return;
            }
            v_btn.set_sensitive(false);
            if let Some(w) = win_w.upgrade() {
                w.set_visible(false);
            }
            let imgs_in = imgs_rc.clone();
            let reb_in = reb_strip.clone();
            let win_in = win_w.clone();
            let cl_in = cloud_v.clone();
            let btn_in = v_btn.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(180), move || {
                let (tx, rx) = async_channel::bounded::<Result<VisionAttachment, String>>(1);
                std::thread::spawn(move || {
                    let _ = tx.send_blocking(capture_wayland_screen_for_vision());
                });
                glib::spawn_future_local(async move {
                    if let Some(w) = win_in.upgrade() {
                        w.set_visible(true);
                        w.present();
                    }
                    btn_in.set_sensitive(true);
                    match rx.recv().await {
                        Ok(Ok(att)) => {
                            let label = format!("{} {}x{}", t("Ekran", "Screen"), att.width, att.height);
                            // Decode JPEG preview or reuse empty fallback safely
                            let staged = StagedImage {
                                label,
                                attachment: att,
                                jpeg_bytes: Vec::new(),
                            };
                            imgs_in.borrow_mut().push(staged);
                            reb_in();
                            cl_in.pulse(
                                t("Ekran görüntüsü eklendi", "Screenshot attached"),
                                FluidCloudTone::Success,
                                false,
                            );
                        }
                        Ok(Err(err)) => {
                            cl_in.pulse(&truncate_chars(&err, 44), FluidCloudTone::Danger, false);
                        }
                        Err(_) => {}
                    }
                });
            });
        })
    };
    {
        let cap = trigger_grim_capture.clone();
        vision_btn.connect_clicked(move |_| cap());
    }

    let paste_clipboard_image: Rc<dyn Fn()> = {
        let imgs_rc = staged_images.clone();
        let reb_strip = rebuild_attachment_strip.clone();
        let cloud_p = fluid_cloud.clone();
        Rc::new(move || {
            if imgs_rc.borrow().len() >= MAX_ATTACHED_IMAGES {
                cloud_p.pulse(
                    t("En fazla 4 görsel eklenebilir", "Up to 4 images can be attached"),
                    FluidCloudTone::Warning,
                    false,
                );
                return;
            }
            let Some(display) = gdk::Display::default() else {
                return;
            };
            let clipboard = display.clipboard();
            let imgs_cb = imgs_rc.clone();
            let reb_cb = reb_strip.clone();
            let cl_cb = cloud_p.clone();
            clipboard.read_texture_async(gio::Cancellable::NONE, move |res| {
                if let Ok(Some(tex)) = res {
                    let png = tex.save_to_png_bytes();
                    match stage_image_from_bytes(png.as_ref(), t("Pano görseli", "Clipboard image")) {
                        Ok(staged) => {
                            if imgs_cb.borrow().len() < MAX_ATTACHED_IMAGES {
                                imgs_cb.borrow_mut().push(staged);
                                reb_cb();
                                cl_cb.pulse(
                                    t("Görsel panodan yapıştırıldı", "Image pasted from clipboard"),
                                    FluidCloudTone::Success,
                                    false,
                                );
                            }
                            return;
                        }
                        Err(e) => {
                            cl_cb.pulse(&truncate_chars(&e, 44), FluidCloudTone::Warning, false);
                            return;
                        }
                    }
                }
                // Fallback to Wayland wl-paste for grim/slurp/external screenshot tools
                let clip_img_lbl = t("Pano görseli", "Clipboard image");
                let (tx, rx) = async_channel::bounded::<Option<Result<StagedImage, String>>>(1);
                std::thread::spawn(move || {
                    let out = read_wayland_clipboard_image_bytes()
                        .map(|b| stage_image_from_bytes(&b, clip_img_lbl));
                    let _ = tx.send_blocking(out);
                });
                let imgs_fb = imgs_cb.clone();
                let reb_fb = reb_cb.clone();
                let cl_fb = cl_cb.clone();
                glib::spawn_future_local(async move {
                    match rx.recv().await {
                        Ok(Some(Ok(staged))) => {
                            if imgs_fb.borrow().len() < MAX_ATTACHED_IMAGES {
                                imgs_fb.borrow_mut().push(staged);
                                reb_fb();
                                cl_fb.pulse(
                                    t("Görsel panodan yapıştırıldı", "Image pasted from clipboard"),
                                    FluidCloudTone::Success,
                                    false,
                                );
                            }
                        }
                        Ok(Some(Err(e))) => {
                            cl_fb.pulse(&truncate_chars(&e, 44), FluidCloudTone::Warning, false);
                        }
                        _ => {
                            cl_fb.pulse(
                                t("Panoda görsel bulunamadı", "No image found in clipboard"),
                                FluidCloudTone::Info,
                                false,
                            );
                        }
                    }
                });
            });
        })
    };

    // Intercept Ctrl+V inside blazeai_entry ONLY when clipboard holds an image; plain text pastes normally!
    {
        let entry_paste_ctrl = EventControllerKey::new();
        entry_paste_ctrl.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let paste_fn = paste_clipboard_image.clone();
        entry_paste_ctrl.connect_key_pressed(move |_ctrl, key, _code, modifier| {
            let is_ctrl_v = modifier.contains(gdk::ModifierType::CONTROL_MASK)
                && matches!(key, gdk::Key::v | gdk::Key::V);
            if is_ctrl_v {
                if let Some(display) = gdk::Display::default() {
                    let fmts = display.clipboard().formats();
                    let has_img = fmts.contains_type(gdk::Texture::static_type())
                        || fmts.contain_mime_type("image/png")
                        || fmts.contain_mime_type("image/jpeg")
                        || fmts.contain_mime_type("image/webp")
                        || fmts.contain_mime_type("image/bmp");
                    if has_img {
                        paste_fn();
                        return glib::Propagation::Stop;
                    }
                }
            }
            glib::Propagation::Proceed
        });
        blazeai_entry.add_controller(entry_paste_ctrl);
    }

    // [+] Attach Popover (Image/Code File Picker, Clipboard Paste, Screen Capture)
    let attach_popover = Popover::new();
    attach_popover.set_parent(&attach_btn);
    attach_popover.set_has_arrow(true);
    attach_popover.add_css_class("companion-popover");
    {
        let pop_clean = attach_popover.downgrade();
        attach_btn.connect_destroy(move |_| {
            if let Some(p) = pop_clean.upgrade() {
                p.unparent();
            }
        });
    }
    let attach_box = GtkBox::new(Orientation::Vertical, 4);
    attach_box.add_css_class("companion-popover-box");
    attach_box.set_size_request(248, -1);

    let att_pick_btn = Button::with_label(t(
        "Görsel veya kod dosyası seç...",
        "Choose image or code file...",
    ));
    att_pick_btn.add_css_class("companion-opt-btn");
    let att_paste_btn = Button::with_label(t(
        "Panodan görsel yapıştır (Ctrl+V)",
        "Paste image from clipboard (Ctrl+V)",
    ));
    att_paste_btn.add_css_class("companion-opt-btn");
    let att_screen_btn = Button::with_label(t(
        "Ekran görüntüsü yakala (grim)",
        "Capture screenshot (grim)",
    ));
    att_screen_btn.add_css_class("companion-opt-btn");
    attach_box.append(&att_pick_btn);
    attach_box.append(&att_paste_btn);
    attach_box.append(&att_screen_btn);
    attach_popover.set_child(Some(&attach_box));

    {
        let pop = attach_popover.clone();
        attach_btn.connect_clicked(move |_| pop.popup());
    }
    {
        let pop = attach_popover.clone();
        let paste_fn = paste_clipboard_image.clone();
        att_paste_btn.connect_clicked(move |_| {
            pop.popdown();
            paste_fn();
        });
    }
    {
        let pop = attach_popover.clone();
        let cap_fn = trigger_grim_capture.clone();
        att_screen_btn.connect_clicked(move |_| {
            pop.popdown();
            cap_fn();
        });
    }
    {
        let pop = attach_popover.clone();
        let win_w = window.downgrade();
        let imgs_rc = staged_images.clone();
        let files_rc = staged_files.clone();
        let reb_strip = rebuild_attachment_strip.clone();
        let cloud_a = fluid_cloud.clone();
        att_pick_btn.connect_clicked(move |_| {
            pop.popdown();
            let Some(win) = win_w.upgrade() else {
                return;
            };
            let dialog = FileDialog::builder()
                .title(t("Görsel veya Kod Dosyası Ekle", "Attach Image or Code File"))
                .modal(true)
                .build();
            let imgs_in = imgs_rc.clone();
            let files_in = files_rc.clone();
            let reb_in = reb_strip.clone();
            let cl_in = cloud_a.clone();
            dialog.open(Some(&win), gio::Cancellable::NONE, move |res| {
                let Ok(file) = res else {
                    return;
                };
                let Some(path) = file.path() else {
                    return;
                };
                if is_supported_image_extension(&path) {
                    if imgs_in.borrow().len() >= MAX_ATTACHED_IMAGES {
                        cl_in.pulse(
                            t("En fazla 4 görsel eklenebilir", "Up to 4 images can be attached"),
                            FluidCloudTone::Warning,
                            false,
                        );
                        return;
                    }
                    match stage_image_from_file(&path) {
                        Ok(staged) => {
                            imgs_in.borrow_mut().push(staged);
                            reb_in();
                            cl_in.pulse(
                                t("Görsel eklendi", "Image attached"),
                                FluidCloudTone::Success,
                                false,
                            );
                        }
                        Err(e) => {
                            cl_in.pulse(&truncate_chars(&e, 44), FluidCloudTone::Danger, false);
                        }
                    }
                } else {
                    match stage_text_file_from_path(&path) {
                        Ok(tf) => {
                            files_in.borrow_mut().push(tf);
                            reb_in();
                            cl_in.pulse(
                                t("Dosya eklendi", "File attached"),
                                FluidCloudTone::Success,
                                false,
                            );
                        }
                        Err(e) => {
                            cl_in.pulse(&truncate_chars(&e, 44), FluidCloudTone::Danger, false);
                        }
                    }
                }
            });
        });
    }

    // =========================================================================
    // LOCAL PERMISSIONS POPOVER (Antigravity 4-Tier: RequestReview/Default/Auto/Turbo)
    // =========================================================================
    let perm_popover = Popover::new();
    perm_popover.set_parent(&perm_btn);
    perm_popover.set_has_arrow(true);
    perm_popover.add_css_class("companion-popover");
    {
        let pop_clean = perm_popover.downgrade();
        perm_btn.connect_destroy(move |_| {
            if let Some(p) = pop_clean.upgrade() {
                p.unparent();
            }
        });
    }
    let perm_box = GtkBox::new(Orientation::Vertical, 6);
    perm_box.add_css_class("blazeai-gear-box");
    perm_box.set_size_request(316, -1);
    perm_popover.set_child(Some(&perm_box));

    let populate_perm_popover: Rc<dyn Fn()> = {
        let pbox = perm_box.clone();
        let pop = perm_popover.clone();
        let ref_ui = refresh_ui_state.clone();
        let cloud_p = fluid_cloud.clone();
        Rc::new(move || {
            while let Some(ch) = pbox.first_child() {
                pbox.remove(&ch);
            }
            let cur_mode = SolarConfig::load().omnibar.ai_permission_mode;
            let hdr = Label::new(Some(t("Yerel İzinler", "Local Permissions")));
            hdr.add_css_class("companion-section-lbl");
            hdr.set_halign(gtk4::Align::Start);
            pbox.append(&hdr);

            for mode in AgentPermissionMode::ALL {
                let is_cur = mode == cur_mode;
                let btn = Button::new();
                btn.add_css_class("companion-opt-btn");
                if is_cur {
                    btn.add_css_class("companion-opt-active");
                }
                let row = GtkBox::new(Orientation::Horizontal, 10);
                row.append(&build_symbolic_icon(
                    mode.icon_candidates(),
                    "omnibar-header-icon",
                ));
                let col = GtkBox::new(Orientation::Vertical, 2);
                col.set_hexpand(true);
                let title_row = GtkBox::new(Orientation::Horizontal, 6);
                let t_lbl = Label::new(Some(permission_mode_title(mode)));
                t_lbl.add_css_class("blazeai-msg-speaker");
                t_lbl.set_halign(gtk4::Align::Start);
                title_row.append(&t_lbl);
                if mode == AgentPermissionMode::Default {
                    let def_b = Label::new(Some(t("Önerilen", "Recommended")));
                    def_b.add_css_class("blazeai-local-rec-badge");
                    title_row.append(&def_b);
                }
                col.append(&title_row);

                let d_lbl = Label::new(Some(permission_mode_description(mode)));
                d_lbl.add_css_class("companion-opt-lbl");
                d_lbl.set_halign(gtk4::Align::Start);
                d_lbl.set_xalign(0.0);
                d_lbl.set_wrap(true);
                col.append(&d_lbl);
                row.append(&col);

                if is_cur {
                    row.append(&build_symbolic_icon(
                        &["object-select-symbolic"],
                        "omnibar-header-icon",
                    ));
                }
                btn.set_child(Some(&row));

                let pop_c = pop.clone();
                let ref_c = ref_ui.clone();
                let cl_c = cloud_p.clone();
                btn.connect_clicked(move |_| {
                    let _ = SolarConfig::update(|c| {
                        c.omnibar.ai_permission_mode = mode;
                    });
                    ref_c();
                    pop_c.popdown();
                    cl_c.pulse(
                        &format!(
                            "{}: {}",
                            t("İzin modu", "Permission mode"),
                            permission_mode_title(mode)
                        ),
                        FluidCloudTone::Info,
                        false,
                    );
                });
                pbox.append(&btn);
            }
        })
    };
    {
        let pop = perm_popover.clone();
        let fill = populate_perm_popover.clone();
        perm_btn.connect_clicked(move |_| {
            fill();
            pop.popup();
        });
    }

    // =========================================================================
    // PROJECT WORKSPACE PICKER & STUDIO SIDEBAR (Projeler + Sohbetler)
    // =========================================================================
    let project_popover = Popover::new();
    project_popover.set_parent(&project_btn);
    project_popover.set_has_arrow(true);
    project_popover.add_css_class("companion-popover");
    {
        let pop_clean = project_popover.downgrade();
        project_btn.connect_destroy(move |_| {
            if let Some(p) = pop_clean.upgrade() {
                p.unparent();
            }
        });
    }
    let proj_pop_box = GtkBox::new(Orientation::Vertical, 6);
    proj_pop_box.add_css_class("blazeai-gear-box");
    proj_pop_box.set_size_request(296, -1);
    project_popover.set_child(Some(&proj_pop_box));

    let rebuild_studio_sidebar: Rc<dyn Fn()> = {
        let p_box = studio_projects_box.clone();
        let c_box = studio_chats_box.clone();
        let st_c = store_rc.clone();
        let ref_ui = refresh_ui_state.clone();
        let cloud_s = fluid_cloud.clone();
        let nav_s = studio_nav_slot.clone();
        let mod_badge = sidebar_models_count_lbl.clone();
        let self_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
        let self_slot_in = self_slot.clone();
        let cb: Rc<dyn Fn()> = Rc::new(move || {
            if let Ok(ol_models) = probe_ollama_models("http://127.0.0.1:11434") {
                if !ol_models.is_empty() {
                    mod_badge.set_text(&ol_models.len().to_string());
                    mod_badge.set_visible(true);
                } else {
                    mod_badge.set_visible(false);
                }
            } else {
                mod_badge.set_visible(false);
            }

            while let Some(ch) = p_box.first_child() {
                p_box.remove(&ch);
            }
            let cfg = SolarConfig::load();
            if cfg.omnibar.ai_recent_projects.is_empty() {
                let empty = Label::new(Some(t(
                    "Henüz proje klasörü eklenmedi",
                    "No project folders added yet",
                )));
                empty.add_css_class("blazeai-msg-note");
                empty.set_halign(gtk4::Align::Start);
                p_box.append(&empty);
            } else {
                for proj in &cfg.omnibar.ai_recent_projects {
                    let is_act = cfg.omnibar.ai_active_project_dir == *proj;
                    let row = GtkBox::new(Orientation::Horizontal, 4);
                    let btn = Button::new();
                    btn.add_css_class("studio-sidebar-row-btn");
                    if is_act {
                        btn.add_css_class("studio-sidebar-row-active");
                    }
                    btn.set_hexpand(true);
                    let brow = GtkBox::new(Orientation::Horizontal, 6);
                    brow.append(&build_symbolic_icon(
                        &["folder-symbolic"],
                        "omnibar-header-icon",
                    ));
                    let name = PathBuf::from(proj)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(proj)
                        .to_string();
                    let lbl = Label::new(Some(&truncate_chars(&name, 20)));
                    lbl.set_hexpand(true);
                    lbl.set_halign(gtk4::Align::Start);
                    brow.append(&lbl);
                    btn.set_child(Some(&brow));
                    btn.set_tooltip_text(Some(proj));
                    let p_sel = proj.clone();
                    let ref_p = ref_ui.clone();
                    let slot_p = self_slot_in.clone();
                    let cl_p = cloud_s.clone();
                    btn.connect_clicked(move |_| {
                        let _ = SolarConfig::update(|c| {
                            c.omnibar.set_active_project_dir(&p_sel);
                        });
                        ref_p();
                        if let Some(ref f) = *slot_p.borrow() {
                            f();
                        }
                        cl_p.pulse(
                            t("Aktif proje değiştirildi", "Active project switched"),
                            FluidCloudTone::Success,
                            false,
                        );
                    });
                    row.append(&btn);

                    let rm_p = Button::new();
                    rm_p.add_css_class("studio-topbar-btn");
                    rm_p.set_tooltip_text(Some(t(
                        "Projeyi listeden çıkar",
                        "Remove project from list",
                    )));
                    rm_p.set_child(Some(&build_symbolic_icon(
                        &["window-close-symbolic"],
                        "omnibar-header-icon",
                    )));
                    let p_rm = proj.clone();
                    let ref_rm = ref_ui.clone();
                    let slot_rm = self_slot_in.clone();
                    rm_p.connect_clicked(move |_| {
                        let _ = SolarConfig::update(|c| {
                            c.omnibar.remove_recent_project(&p_rm);
                        });
                        ref_rm();
                        if let Some(ref f) = *slot_rm.borrow() {
                            f();
                        }
                    });
                    row.append(&rm_p);
                    p_box.append(&row);
                }
            }

            while let Some(ch) = c_box.first_child() {
                c_box.remove(&ch);
            }
            let (sessions, active_id) = {
                let st = st_c.borrow();
                (st.list_sessions(), st.active_session_id.clone())
            };
            if sessions.is_empty() {
                let empty = Label::new(Some(t("Henüz kayıtlı oturum yok", "No saved sessions yet")));
                empty.add_css_class("blazeai-msg-note");
                empty.set_halign(gtk4::Align::Start);
                c_box.append(&empty);
            } else {
                for meta in sessions.into_iter().take(24) {
                    let is_act = meta.id == active_id;
                    let row = GtkBox::new(Orientation::Horizontal, 4);
                    let btn = Button::new();
                    btn.add_css_class("studio-sidebar-row-btn");
                    if is_act {
                        btn.add_css_class("studio-sidebar-row-active");
                    }
                    btn.set_hexpand(true);
                    let lbl = Label::new(Some(&truncate_chars(&meta.title, 22)));
                    lbl.set_halign(gtk4::Align::Start);
                    lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                    btn.set_child(Some(&lbl));
                    let sid = meta.id.clone();
                    let st_o = st_c.clone();
                    let ref_o = ref_ui.clone();
                    let slot_o = self_slot_in.clone();
                    let cl_o = cloud_s.clone();
                    let nav_o = nav_s.clone();
                    btn.connect_clicked(move |_| {
                        let persist = SolarConfig::load().omnibar.ai_persist_chat;
                        if st_o
                            .borrow_mut()
                            .switch_to_session(&sid, persist)
                            .unwrap_or(false)
                        {
                            if let Some(ref go) = *nav_o.borrow() {
                                go(StudioViewId::Workspace, true);
                            }
                            ref_o();
                            if let Some(ref f) = *slot_o.borrow() {
                                f();
                            }
                            cl_o.pulse(
                                t("Oturum yüklendi", "Session loaded"),
                                FluidCloudTone::Success,
                                false,
                            );
                        }
                    });
                    row.append(&btn);

                    let del = Button::new();
                    del.add_css_class("studio-topbar-btn");
                    del.set_tooltip_text(Some(t("Oturumu sil", "Delete session")));
                    del.set_child(Some(&build_symbolic_icon(
                        &["edit-delete-symbolic", "window-close-symbolic"],
                        "omnibar-header-icon",
                    )));
                    let sid_d = meta.id.clone();
                    let st_d = st_c.clone();
                    let ref_d = ref_ui.clone();
                    let slot_d = self_slot_in.clone();
                    del.connect_clicked(move |_| {
                        if st_d.borrow_mut().delete_session(&sid_d).unwrap_or(false) {
                            ref_d();
                            if let Some(ref f) = *slot_d.borrow() {
                                f();
                            }
                        }
                    });
                    row.append(&del);
                    c_box.append(&row);
                }
            }
        });
        *self_slot.borrow_mut() = Some(cb.clone());
        cb
    };

    let open_project_folder_picker: Rc<dyn Fn()> = {
        let win_w = window.downgrade();
        let ref_ui = refresh_ui_state.clone();
        let reb_sb = rebuild_studio_sidebar.clone();
        let cloud_p = fluid_cloud.clone();
        Rc::new(move || {
            let Some(win) = win_w.upgrade() else {
                return;
            };
            let dialog = FileDialog::builder()
                .title(t("Proje Klasörü Seç", "Select Project Folder"))
                .modal(true)
                .build();
            let ref_in = ref_ui.clone();
            let sb_in = reb_sb.clone();
            let cl_in = cloud_p.clone();
            dialog.select_folder(Some(&win), gio::Cancellable::NONE, move |res| {
                let Ok(folder) = res else {
                    return;
                };
                let Some(path) = folder.path() else {
                    return;
                };
                let p_str = path.to_string_lossy().to_string();
                let _ = SolarConfig::update(|c| {
                    c.omnibar.set_active_project_dir(&p_str);
                });
                ref_in();
                sb_in();
                cl_in.pulse(
                    t("Proje çalışma alanı bağlandı", "Project workspace connected"),
                    FluidCloudTone::Success,
                    false,
                );
            });
        })
    };

    {
        let pick = open_project_folder_picker.clone();
        studio_add_proj_btn.connect_clicked(move |_| pick());
    }

    let populate_project_popover: Rc<dyn Fn()> = {
        let pbox = proj_pop_box.clone();
        let pop = project_popover.clone();
        let pick = open_project_folder_picker.clone();
        let ref_ui = refresh_ui_state.clone();
        let reb_sb = rebuild_studio_sidebar.clone();
        Rc::new(move || {
            while let Some(ch) = pbox.first_child() {
                pbox.remove(&ch);
            }
            let cfg = SolarConfig::load();
            let hdr = Label::new(Some(t(
                "Çalışma Alanı / Proje Klasörü",
                "Workspace / Project Folder",
            )));
            hdr.add_css_class("companion-section-lbl");
            hdr.set_halign(gtk4::Align::Start);
            pbox.append(&hdr);

            let add_btn = Button::with_label(t(
                "+ Proje Ekle (Klasör Seç...)",
                "+ Add Project (Select Folder...)",
            ));
            add_btn.add_css_class("companion-reset-btn");
            let pop_a = pop.clone();
            let pick_a = pick.clone();
            add_btn.connect_clicked(move |_| {
                pop_a.popdown();
                pick_a();
            });
            pbox.append(&add_btn);

            if !cfg.omnibar.ai_active_project_dir.is_empty() {
                let none_btn = Button::with_label(t(
                    "Proje bağlantısını kaldır",
                    "Disconnect project",
                ));
                none_btn.add_css_class("blazeai-chip-toggle");
                let pop_n = pop.clone();
                let ref_n = ref_ui.clone();
                let sb_n = reb_sb.clone();
                none_btn.connect_clicked(move |_| {
                    let _ = SolarConfig::update(|c| {
                        c.omnibar.ai_active_project_dir.clear();
                    });
                    ref_n();
                    sb_n();
                    pop_n.popdown();
                });
                pbox.append(&none_btn);
            }

            for proj in &cfg.omnibar.ai_recent_projects {
                let is_cur = cfg.omnibar.ai_active_project_dir == *proj;
                let b = Button::new();
                b.add_css_class("companion-opt-btn");
                if is_cur {
                    b.add_css_class("companion-opt-active");
                }
                let lbl = Label::new(Some(&truncate_chars(proj, 38)));
                lbl.add_css_class("companion-banner-desc");
                lbl.set_halign(gtk4::Align::Start);
                b.set_child(Some(&lbl));
                let p_owned = proj.clone();
                let pop_s = pop.clone();
                let ref_s = ref_ui.clone();
                let sb_s = reb_sb.clone();
                b.connect_clicked(move |_| {
                    let _ = SolarConfig::update(|c| {
                        c.omnibar.set_active_project_dir(&p_owned);
                    });
                    ref_s();
                    sb_s();
                    pop_s.popdown();
                });
                pbox.append(&b);
            }
        })
    };
    {
        let pop = project_popover.clone();
        let fill = populate_project_popover.clone();
        project_btn.connect_clicked(move |_| {
            fill();
            pop.popup();
        });
    }

    // =========================================================================
    // LIVE `/` SLASH COMMANDS & `@` WORKSPACE FILE AUTOCOMPLETE POPOVER
    // =========================================================================
    let suggest_popover = Popover::new();
    suggest_popover.set_parent(&blazeai_entry);
    suggest_popover.set_has_arrow(false);
    suggest_popover.set_autohide(false);
    suggest_popover.set_position(gtk4::PositionType::Top);
    suggest_popover.add_css_class("companion-popover");
    {
        let pop_clean = suggest_popover.downgrade();
        blazeai_entry.connect_destroy(move |_| {
            if let Some(p) = pop_clean.upgrade() {
                p.unparent();
            }
        });
    }
    let suggest_box = GtkBox::new(Orientation::Vertical, 4);
    suggest_box.add_css_class("companion-popover-box");
    suggest_box.set_size_request(330, -1);
    suggest_popover.set_child(Some(&suggest_box));

    {
        let pop = suggest_popover.clone();
        let sbox = suggest_box.clone();
        let badge = slash_mode_badge.clone();
        let av_dock = docked_chat_avatar.clone();
        blazeai_entry.connect_changed(move |ent| {
            let txt = ent.text().to_string();
            let trimmed = txt.trim_start();
            // Docked character tracks composer typing cleanly when pointer is idle
            if trimmed.is_empty() {
                av_dock.set_idle_gaze(0.70, 0.25);
            } else {
                av_dock.set_idle_gaze(0.58, 0.72);
            }
            // Live slash mode indicator pill
            if let Some(first_tok) = trimmed.split_whitespace().next() {
                if first_tok.starts_with('/') && first_tok.len() >= 2 {
                    badge.set_text(&format!("{}: {}", t("Mod", "Mode"), first_tok));
                    badge.set_visible(true);
                } else {
                    badge.set_visible(false);
                }
            } else {
                badge.set_visible(false);
            }

            while let Some(ch) = sbox.first_child() {
                sbox.remove(&ch);
            }

            // Case 1: Leading `/` slash command completion (before first space)
            if trimmed.starts_with('/') && !trimmed.contains(' ') {
                let brain = BrainStore::open_default();
                let q = trimmed.to_lowercase();
                let matches: Vec<_> = available_slash_commands(&brain)
                    .into_iter()
                    .filter(|c| c.command.to_lowercase().starts_with(&q))
                    .take(8)
                    .collect();
                if matches.is_empty() {
                    pop.popdown();
                    return;
                }
                for cmd in matches {
                    let b = Button::new();
                    b.add_css_class("companion-opt-btn");
                    let col = GtkBox::new(Orientation::Vertical, 1);
                    let top = Label::new(Some(&format!(
                        "{} — {}",
                        cmd.command,
                        slash_command_title(&cmd)
                    )));
                    top.add_css_class("blazeai-msg-speaker");
                    top.set_halign(gtk4::Align::Start);
                    let desc = Label::new(Some(&truncate_chars(slash_command_desc(&cmd), 54)));
                    desc.add_css_class("companion-opt-lbl");
                    desc.set_halign(gtk4::Align::Start);
                    col.append(&top);
                    col.append(&desc);
                    b.set_child(Some(&col));
                    let ent_c = ent.clone();
                    let pop_c = pop.clone();
                    let ins = format!("{} ", cmd.command);
                    b.connect_clicked(move |_| {
                        ent_c.set_text(&ins);
                        ent_c.set_position(-1);
                        pop_c.popdown();
                        ent_c.grab_focus();
                    });
                    sbox.append(&b);
                }
                pop.popup();
                return;
            }

            // Case 2: Trailing `@filter` workspace file mention autocomplete
            if let Some(last_tok) = txt.split_whitespace().last() {
                if let Some(filter) = last_tok.strip_prefix('@') {
                    let proj = SolarConfig::load().omnibar.ai_active_project_dir;
                    if !proj.trim().is_empty() {
                        let items = list_workspace_files_for_mention(
                            &PathBuf::from(proj.trim()),
                            filter,
                            8,
                        );
                        if !items.is_empty() {
                            for (rel, is_dir) in items {
                                let b = Button::new();
                                b.add_css_class("companion-opt-btn");
                                let row = GtkBox::new(Orientation::Horizontal, 6);
                                row.append(&build_symbolic_icon(
                                    &[if is_dir {
                                        "folder-symbolic"
                                    } else {
                                        "text-x-generic-symbolic"
                                    }],
                                    "omnibar-header-icon",
                                ));
                                let lbl = Label::new(Some(&truncate_chars(&rel, 40)));
                                lbl.add_css_class("companion-banner-desc");
                                lbl.set_halign(gtk4::Align::Start);
                                row.append(&lbl);
                                b.set_child(Some(&row));

                                let ent_c = ent.clone();
                                let pop_c = pop.clone();
                                let rel_c = rel.clone();
                                b.connect_clicked(move |_| {
                                    let cur = ent_c.text().to_string();
                                    let prefix = cur
                                        .rsplit_once('@')
                                        .map(|(head, _)| head)
                                        .unwrap_or(&cur);
                                    let next = format!("{}@{} ", prefix, rel_c);
                                    ent_c.set_text(&next);
                                    ent_c.set_position(-1);
                                    pop_c.popdown();
                                    ent_c.grab_focus();
                                });
                                sbox.append(&b);
                            }
                            pop.popup();
                            return;
                        }
                    }
                }
            }
            pop.popdown();
        });
    }

    // =========================================================================
    // BLAZE AI MOTION STUDIO VIEWS (Models, Providers, Usage, Theme) & MODALS
    // =========================================================================
    let on_studio_state_changed: Rc<dyn Fn()> = {
        let r_ui = refresh_ui_state.clone();
        let r_sb = rebuild_studio_sidebar.clone();
        Rc::new(move || {
            r_ui();
            r_sb();
        })
    };

    let (studio_models_scroll, refresh_studio_models) = build_studio_models_view(
        fluid_cloud.clone(),
        local_pull_cancel.clone(),
        on_studio_state_changed.clone(),
    );
    studio_stack.add_named(&studio_models_scroll, Some(StudioViewId::Models.as_str()));

    let (studio_providers_scroll, refresh_studio_providers) = build_studio_providers_view(
        fluid_cloud.clone(),
        on_studio_state_changed.clone(),
    );
    studio_stack.add_named(
        &studio_providers_scroll,
        Some(StudioViewId::Providers.as_str()),
    );

    let (studio_usage_scroll, refresh_studio_usage) = build_studio_usage_view(store_rc.clone());
    studio_stack.add_named(&studio_usage_scroll, Some(StudioViewId::Usage.as_str()));

    let (studio_theme_scroll, refresh_studio_theme) = build_studio_theme_view(
        studio_css_mgr.clone(),
        fluid_cloud.clone(),
        on_studio_state_changed.clone(),
    );
    studio_stack.add_named(&studio_theme_scroll, Some(StudioViewId::Theme.as_str()));

    let (studio_agents_scroll, refresh_studio_agents) = build_studio_agents_view(
        fluid_cloud.clone(),
        on_studio_state_changed.clone(),
        {
            let nav_s = studio_nav_slot.clone();
            let d_slot = dispatch_slot.clone();
            Rc::new(move |prompt: String| {
                if let Some(ref nav) = *nav_s.borrow() {
                    nav(StudioViewId::Workspace, true);
                }
                if let Some(ref f) = *d_slot.borrow() {
                    f(prompt);
                }
            })
        },
    );
    studio_stack.add_named(&studio_agents_scroll, Some(StudioViewId::Agents.as_str()));

    let (studio_plugins_scroll, refresh_studio_plugins) = build_studio_plugins_view(
        fluid_cloud.clone(),
        on_studio_state_changed.clone(),
    );
    studio_stack.add_named(&studio_plugins_scroll, Some(StudioViewId::Plugins.as_str()));

    let voice_stage = VoiceStageHandle::build(
        &window,
        store_rc.clone(),
        voice_speaker.clone(),
        fluid_cloud.clone(),
        VoiceStageCallbacks {
            on_dispatch_prompt: {
                let d_slot = dispatch_slot.clone();
                Rc::new(move |prompt: String| {
                    if let Some(ref f) = *d_slot.borrow() {
                        f(prompt);
                    }
                })
            },
            on_back_to_chat: {
                let nav_s = studio_nav_slot.clone();
                Rc::new(move || {
                    if let Some(ref nav) = *nav_s.borrow() {
                        nav(StudioViewId::Workspace, true);
                    }
                })
            },
            on_open_voice_settings: {
                let set_s = open_settings_slot.clone();
                Rc::new(move || {
                    if let Some(ref open_set) = *set_s.borrow() {
                        open_set("voice");
                    }
                })
            },
        },
    );
    studio_stack.add_named(&voice_stage.root, Some(StudioViewId::Voice.as_str()));
    *voice_stage_slot.borrow_mut() = Some(voice_stage.clone());

    let navigate_studio_view: Rc<dyn Fn(StudioViewId, bool)> = {
        let st_stack = studio_stack.clone();
        let nav_hist = studio_nav_history.clone();
        let bc_lbl = breadcrumb_lbl.clone();
        let nav_btns = studio_nav_buttons.clone();
        let back_b = nav_back_btn.clone();
        let fwd_b = nav_fwd_btn.clone();
        let ref_m = refresh_studio_models.clone();
        let ref_p = refresh_studio_providers.clone();
        let ref_u = refresh_studio_usage.clone();
        let ref_t = refresh_studio_theme.clone();
        let ref_a = refresh_studio_agents.clone();
        let ref_pl = refresh_studio_plugins.clone();
        let ref_w = refresh_ui_state.clone();
        let vs_nav = voice_stage.clone();
        Rc::new(move |view: StudioViewId, record_history: bool| {
            if view != StudioViewId::Voice {
                vs_nav.cancel_active_capture();
            }
            if !SolarConfig::load().omnibar.has_valid_ai_consent() {
                st_stack.set_visible_child_name("consent");
                bc_lbl.set_text(t("Gizlilik & KVKK Onayı", "Privacy & KVKK Consent"));
                return;
            }
            if record_history {
                nav_hist.borrow_mut().push(view);
            }
            st_stack.set_visible_child_name(view.as_str());
            bc_lbl.set_text(view.title());
            for (vid, btn) in nav_btns.borrow().iter() {
                if *vid == view {
                    btn.add_css_class("studio-nav-item-active");
                } else {
                    btn.remove_css_class("studio-nav-item-active");
                }
            }
            {
                let h = nav_hist.borrow();
                back_b.set_sensitive(h.can_back());
                fwd_b.set_sensitive(h.can_forward());
            }
            match view {
                StudioViewId::Workspace => ref_w(),
                StudioViewId::Voice => vs_nav.refresh_meta(),
                StudioViewId::Models => ref_m(),
                StudioViewId::Providers => ref_p(),
                StudioViewId::Usage => ref_u(),
                StudioViewId::Theme => ref_t(),
                StudioViewId::Agents => ref_a(),
                StudioViewId::Plugins => ref_pl(),
            }
        })
    };
    *studio_nav_slot.borrow_mut() = Some(navigate_studio_view.clone());

    {
        let nav = navigate_studio_view.clone();
        top_voice_btn.connect_clicked(move |_| nav(StudioViewId::Voice, true));
    }

    for (vid, btn) in studio_nav_buttons.borrow().iter() {
        let target = *vid;
        let nav = navigate_studio_view.clone();
        btn.connect_clicked(move |_| nav(target, true));
    }
    {
        let nav_hist = studio_nav_history.clone();
        let nav = navigate_studio_view.clone();
        nav_back_btn.connect_clicked(move |_| {
            let prev = nav_hist.borrow_mut().go_back();
            if let Some(v) = prev {
                nav(v, false);
            }
        });
    }
    {
        let nav_hist = studio_nav_history.clone();
        let nav = navigate_studio_view.clone();
        nav_fwd_btn.connect_clicked(move |_| {
            let next = nav_hist.borrow_mut().go_forward();
            if let Some(v) = next {
                nav(v, false);
            }
        });
    }
    {
        let nav = navigate_studio_view.clone();
        top_theme_btn.connect_clicked(move |_| nav(StudioViewId::Theme, true));
    }

    // Studio Customizer Popover (parented to top-bar character pill so it always pops cleanly in Studio mode)
    let studio_customizer_popover = {
        let ref_c = on_studio_state_changed.clone();
        let st_trans = store_rc.clone();
        build_studio_companion_customizer_popover(
            &studio_persona_btn,
            &top_mini_avatar,
            CompanionCustomizerCallbacks {
                on_appearance_changed: Rc::new(move |_omnibar_cfg: &OmnibarConfig| {
                    ref_c();
                }),
                on_persona_transition: Rc::new(move |from_n, to_n, expr| {
                    let cfg = SolarConfig::load();
                    let _ = st_trans.borrow_mut().record_character_transition(
                        from_n,
                        to_n,
                        expr,
                        cfg.omnibar.ai_persist_chat,
                    );
                }),
            },
        )
    };

    let studio_character_popover = {
        let on_sel = on_studio_state_changed.clone();
        let cust_pop = studio_customizer_popover.clone();
        build_studio_character_popover(
            &studio_persona_btn,
            store_rc.clone(),
            on_sel,
            Rc::new(move || {
                cust_pop.popup();
            }),
        )
    };
    {
        let pop = studio_character_popover.clone();
        studio_persona_btn.connect_clicked(move |_| pop.popup());
    }
    {
        let pop = studio_character_popover.clone();
        docked_avatar_btn.connect_clicked(move |_| pop.popup());
    }
    {
        let pop = studio_character_popover.clone();
        *on_hero_avatar_click_slot.borrow_mut() = Some(Rc::new(move || pop.popup()));
    }

    // Studio Composer Quick Model Picker Popover (Cloud + Installed Local Ollama Models)
    let studio_model_popover = Popover::new();
    studio_model_popover.set_parent(&studio_composer_model_btn);
    studio_model_popover.set_has_arrow(false);
    studio_model_popover.set_position(gtk4::PositionType::Top);
    studio_model_popover.add_css_class("companion-popover");
    {
        let pop_w = studio_model_popover.downgrade();
        studio_composer_model_btn.connect_destroy(move |_| {
            if let Some(p) = pop_w.upgrade() {
                p.unparent();
            }
        });
    }
    let studio_model_pop_box = GtkBox::new(Orientation::Vertical, 4);
    studio_model_pop_box.add_css_class("blazeai-gear-box");
    studio_model_pop_box.set_size_request(290, -1);
    studio_model_popover.set_child(Some(&studio_model_pop_box));
    {
        let pbox = studio_model_pop_box.clone();
        let pop = studio_model_popover.clone();
        let on_ch = on_studio_state_changed.clone();
        let nav = navigate_studio_view.clone();
        studio_composer_model_btn.connect_clicked(move |_| {
            while let Some(ch) = pbox.first_child() {
                pbox.remove(&ch);
            }
            let cfg = SolarConfig::load();
            let cur_model = cfg.omnibar.effective_ai_model();
            let cur_prov = cfg.omnibar.ai_provider;

            let hdr1 = GtkBox::new(Orientation::Horizontal, 6);
            let hl1 = Label::new(Some(t("Bulut API Modelleri", "Cloud API Models")));
            hl1.add_css_class("studio-sidebar-heading");
            hl1.set_hexpand(true);
            hl1.set_halign(gtk4::Align::Start);
            let mg1 = Button::with_label(t("Yönet", "Manage"));
            mg1.add_css_class("studio-topbar-btn");
            {
                let pop_c = pop.clone();
                let nav_c = nav.clone();
                mg1.connect_clicked(move |_| {
                    pop_c.popdown();
                    nav_c(StudioViewId::Providers, true);
                });
            }
            hdr1.append(&hl1);
            hdr1.append(&mg1);
            pbox.append(&hdr1);

            let cyber_active = cfg.omnibar.cyber_security.enabled;
            for prov in [
                BlazeAiProvider::Gemini,
                BlazeAiProvider::OpenAi,
                BlazeAiProvider::Anthropic,
                BlazeAiProvider::OpenAiCompatible,
            ] {
                let m_id = if cur_prov == prov {
                    cur_model.clone()
                } else {
                    prov.default_model().to_string()
                };
                let b = Button::new();
                b.add_css_class("studio-sidebar-row-btn");
                if cur_prov == prov {
                    b.add_css_class("studio-sidebar-row-active");
                }
                let col = GtkBox::new(Orientation::Vertical, 1);
                let l1 = Label::new(Some(&m_id));
                l1.add_css_class("blazeai-msg-speaker");
                l1.set_halign(gtk4::Align::Start);
                let l2 = Label::new(Some(provider_display_name(prov)));
                l2.add_css_class("companion-opt-lbl");
                l2.set_halign(gtk4::Align::Start);
                col.append(&l1);
                col.append(&l2);
                b.set_child(Some(&col));
                if is_cloud_provider_blocked_in_cyber_mode(cyber_active, prov) {
                    b.set_sensitive(false);
                    b.set_tooltip_text(Some(t(
                        "Siber Güvenlik Modunda bulut API sağlayıcıları devre dışıdır (yalnızca yerel 127.0.0.1 / Ollama)",
                        "Cloud API providers are disabled in Cyber Security Mode (local 127.0.0.1 / Ollama only)",
                    )));
                } else {
                    let pop_c = pop.clone();
                    let on_c = on_ch.clone();
                    let m_sel = m_id.clone();
                    b.connect_clicked(move |_| {
                        let _ = SolarConfig::update(|c| {
                            c.omnibar.ai_provider = prov;
                            c.omnibar.ai_model = m_sel.clone();
                        });
                        pop_c.popdown();
                        on_c();
                    });
                }
                pbox.append(&b);
            }

            pbox.append(&Separator::new(Orientation::Horizontal));

            let hdr2 = GtkBox::new(Orientation::Horizontal, 6);
            let hl2 = Label::new(Some(t(
                "İndirilen Yerel Modeller",
                "Downloaded Local Models",
            )));
            hl2.add_css_class("studio-sidebar-heading");
            hl2.set_hexpand(true);
            hl2.set_halign(gtk4::Align::Start);
            let mg2 = Button::with_label(t("İndir", "Download"));
            mg2.add_css_class("studio-topbar-btn");
            {
                let pop_c = pop.clone();
                let nav_c = nav.clone();
                mg2.connect_clicked(move |_| {
                    pop_c.popdown();
                    nav_c(StudioViewId::Models, true);
                });
            }
            hdr2.append(&hl2);
            hdr2.append(&mg2);
            pbox.append(&hdr2);

            let locals = probe_ollama_models("http://127.0.0.1:11434").unwrap_or_default();
            if locals.is_empty() {
                let emp = Label::new(Some(t(
                    "Henüz yerel model indirilmedi.",
                    "No local models downloaded yet.",
                )));
                emp.add_css_class("blazeai-msg-note");
                emp.set_halign(gtk4::Align::Start);
                pbox.append(&emp);
            } else {
                for lm in locals.into_iter().take(6) {
                    let b = Button::new();
                    b.add_css_class("studio-sidebar-row-btn");
                    if cur_prov == BlazeAiProvider::Ollama && cur_model == lm {
                        b.add_css_class("studio-sidebar-row-active");
                    }
                    let l1 = Label::new(Some(&lm));
                    l1.set_halign(gtk4::Align::Start);
                    b.set_child(Some(&l1));
                    let pop_c = pop.clone();
                    let on_c = on_ch.clone();
                    b.connect_clicked(move |_| {
                        let _ = SolarConfig::update(|c| {
                            c.omnibar.ai_provider = BlazeAiProvider::Ollama;
                            c.omnibar.ai_model = lm.clone();
                        });
                        pop_c.popdown();
                        on_c();
                    });
                    pbox.append(&b);
                }
            }
            pop.popup();
        });
    }

    // Live language rebuild callback: saves pref in Studio Settings, closes old window, rebuilds in new language
    let on_language_changed: Rc<dyn Fn()> = {
        let win_w = window.downgrade();
        let loop_c = main_loop.clone();
        let css_c = studio_css_mgr.clone();
        let studio_flag = is_studio_mode.clone();
        let spk_c = voice_speaker.clone();
        let rec_c = active_recording.clone();
        Rc::new(move || {
            let win_in = win_w.clone();
            let loop_in = loop_c.clone();
            let css_in = css_c.clone();
            let was_studio = studio_flag.get();
            let spk_in = spk_c.clone();
            let rec_in = rec_c.clone();
            glib::idle_add_local_once(move || {
                spk_in.stop();
                if let Some(rec) = rec_in.borrow_mut().take() {
                    rec.cancel();
                }
                OMNIBAR_REBUILDING_FOR_LANG.store(true, Ordering::SeqCst);
                if let Some(w) = win_in.upgrade() {
                    w.close();
                }
                OMNIBAR_REBUILDING_FOR_LANG.store(false, Ordering::SeqCst);
                refresh_ui_lang();
                build_omnibar_ui_with_studio(loop_in, css_in, was_studio, None, false, None);
            });
        })
    };

    // Split-Pane Studio Settings Modal helper (Ctrl+,)
    let open_studio_settings_tab: Rc<dyn Fn(&'static str)> = {
        let win_w = window.downgrade();
        let st_c = store_rc.clone();
        let spk = voice_speaker.clone();
        let sbtn = stop_speak_btn.clone();
        let cl = fluid_cloud.clone();
        let tts_c = tts_dl_cancel.clone();
        let stt_c = stt_dl_cancel.clone();
        let on_ch = on_studio_state_changed.clone();
        let on_lang = on_language_changed.clone();
        Rc::new(move |tab: &'static str| {
            if let Some(w) = win_w.upgrade() {
                open_studio_settings_modal(
                    &w,
                    tab,
                    st_c.clone(),
                    spk.clone(),
                    sbtn.clone(),
                    cl.clone(),
                    tts_c.clone(),
                    stt_c.clone(),
                    on_ch.clone(),
                    on_lang.clone(),
                );
            }
        })
    };
    *open_settings_slot.borrow_mut() = Some(open_studio_settings_tab.clone());

    let rebuild_consent_gate: Rc<dyn Fn()> = {
        let host = consent_gate_host.clone();
        let st_stack = studio_stack.clone();
        let studio_flag = is_studio_mode.clone();
        let canvas_frame = studio_canvas_frame.clone();
        let win_vbox_g = window_vbox.clone();
        let win_w = window.downgrade();
        let b_ent = blazeai_entry.clone();
        let r_ent = entry.clone();
        let on_ch = on_studio_state_changed.clone();
        let cl = fluid_cloud.clone();
        Rc::new(move || {
            while let Some(child) = host.first_child() {
                host.remove(&child);
            }
            let mode = if studio_flag.get() {
                crate::ai_privacy::ConsentGateMode::FullCard
            } else {
                crate::ai_privacy::ConsentGateMode::CompactInline
            };
            let st_ok = st_stack.clone();
            let on_ch_ok = on_ch.clone();
            let cl_ok = cl.clone();
            let b_ok = b_ent.clone();
            let on_accepted: Rc<dyn Fn(solar_common::AiPrivacyConsentScope)> = Rc::new(move |scope| {
                st_ok.set_visible_child_name(StudioViewId::Workspace.as_str());
                on_ch_ok();
                let msg = match scope {
                    solar_common::AiPrivacyConsentScope::LocalOnly => t(
                        "KVKK onayı kaydedildi · Yalnızca Yerel (Ollama) modu etkin",
                        "Privacy consent saved · Local-Only (Ollama) mode active",
                    ),
                    _ => t(
                        "KVKK ve gizlilik onayı kaydedildi",
                        "Privacy & KVKK consent saved",
                    ),
                };
                cl_ok.pulse(msg, FluidCloudTone::Success, false);
                b_ok.grab_focus();
            });
            let st_flag_c = studio_flag.clone();
            let win_c = win_w.clone();
            let cf_c = canvas_frame.clone();
            let wv_c = win_vbox_g.clone();
            let r_ent_c = r_ent.clone();
            let on_cancel: Rc<dyn Fn()> = Rc::new(move || {
                if st_flag_c.get() {
                    if let Some(w) = win_c.upgrade() {
                        w.close();
                    }
                } else {
                    cf_c.set_visible(false);
                    let (w, h) = window_dimensions_for_panel_state(false);
                    wv_c.set_size_request(w, h);
                    if let Some(win) = win_c.upgrade() {
                        win.set_default_size(w, h);
                    }
                    let _ = SolarConfig::update(|c| {
                        c.omnibar.companion_panel_open = false;
                    });
                    r_ent_c.grab_focus();
                }
            });
            let card = crate::ai_privacy::build_ai_consent_gate_panel(
                mode,
                on_accepted,
                Some(on_cancel),
            );
            if studio_flag.get() {
                card.set_halign(gtk4::Align::Center);
                card.set_valign(gtk4::Align::Center);
                card.set_size_request(660, -1);
            } else {
                card.set_halign(gtk4::Align::Fill);
                card.set_size_request(332, -1);
            }
            host.append(&card);
        })
    };
    *rebuild_consent_gate_slot.borrow_mut() = Some(rebuild_consent_gate.clone());
    rebuild_consent_gate();

    // Studio-only Fullscreen State Synchronizer & Toggle (STRICTLY disabled in Classic Omnibar)
    let sync_studio_fullscreen_chrome: Rc<dyn Fn(bool)> = {
        let fs_flag = studio_fullscreen.clone();
        let fs_btn = studio_fullscreen_btn.clone();
        let win_vbox = window_vbox.clone();
        Rc::new(move |is_fs: bool| {
            fs_flag.set(is_fs);
            if is_fs {
                win_vbox.add_css_class("studio-fullscreen-active");
                fs_btn.set_tooltip_text(Some(t(
                    "Tam ekrandan çık (F11)",
                    "Exit fullscreen (F11)",
                )));
                fs_btn.set_child(Some(&build_symbolic_icon(
                    &["view-restore-symbolic", "window-restore-symbolic"],
                    "omnibar-header-icon",
                )));
            } else {
                win_vbox.remove_css_class("studio-fullscreen-active");
                fs_btn.set_tooltip_text(Some(t("Tam ekran (F11)", "Fullscreen (F11)")));
                fs_btn.set_child(Some(&build_symbolic_icon(
                    &["view-fullscreen-symbolic", "window-maximize-symbolic"],
                    "omnibar-header-icon",
                )));
            }
        })
    };

    let toggle_studio_fullscreen: Rc<dyn Fn()> = {
        let studio_flag = is_studio_mode.clone();
        let fs_flag = studio_fullscreen.clone();
        let sync_fs = sync_studio_fullscreen_chrome.clone();
        let win_w = window.downgrade();
        Rc::new(move || {
            if !studio_flag.get() {
                return;
            }
            let Some(win) = win_w.upgrade() else {
                return;
            };
            let next = !(win.is_fullscreen() || fs_flag.get());
            if next {
                win.fullscreen();
            } else {
                win.unfullscreen();
            }
            sync_fs(next);
        })
    };

    {
        let tog = toggle_studio_fullscreen.clone();
        studio_fullscreen_btn.connect_clicked(move |_| tog());
    }
    {
        let studio_flag = is_studio_mode.clone();
        let sync_fs = sync_studio_fullscreen_chrome.clone();
        window.connect_fullscreened_notify(move |win| {
            let now_fs = win.is_fullscreen();
            if now_fs && !studio_flag.get() {
                // Classic Omnibar must never stay in fullscreen mode
                win.unfullscreen();
                sync_fs(false);
                return;
            }
            sync_fs(now_fs);
        });
    }

    // =========================================================================
    // DUAL-MODE SWITCHER: Classic Dual-Pane Omnibar (1040x520) <-> Blaze AI Motion Studio
    // =========================================================================
    let apply_studio_mode: Rc<dyn Fn(bool)> = {
        let studio_flag = is_studio_mode.clone();
        let fs_sync = sync_studio_fullscreen_chrome.clone();
        let sb_open = studio_sidebar_open.clone();
        let sb_rev = studio_sidebar_revealer.clone();
        let topbar_h = studio_topbar_handle.clone();
        let win_vbox = window_vbox.clone();
        let canvas_frame = studio_canvas_frame.clone();
        let st_stack = studio_stack.clone();
        let classic_top = left_top.clone();
        let ch_scroll = chat_scroll.clone();
        let comp_card = composer_card.clone();
        let comp_inner = composer_inner.clone();
        let in_wrap = blazeai_input_wrap.clone();
        let target_chip = studio_target_chip.clone();
        let comp_model_btn = studio_composer_model_btn.clone();
        let send_b = send_btn.clone();
        let local_hub_b = local_hub_shortcut_btn.clone();
        let right_p = right_pane.clone();
        let win_w = window.downgrade();
        let b_ent = blazeai_entry.clone();
        let r_ent = entry.clone();
        let ref_ui = refresh_ui_state.clone();
        let reb_sb = rebuild_studio_sidebar.clone();
        let nav_go = navigate_studio_view.clone();
        let reb_gate = rebuild_consent_gate.clone();
        Rc::new(move |studio: bool| {
            let was_studio = studio_flag.get();
            studio_flag.set(studio);
            if studio && !was_studio && !OMNIBAR_REBUILDING_FOR_LANG.load(Ordering::SeqCst) {
                crate::live_companion::trigger_edge_aurora_pulse();
            }
            if !SolarConfig::load().omnibar.has_valid_ai_consent() {
                reb_gate();
            }
            if studio {
                win_vbox.remove_css_class("omnibar-card");
                win_vbox.add_css_class("studio-shell-window");
                topbar_h.set_visible(true);
                right_p.set_visible(false);
                classic_top.set_visible(false);
                canvas_frame.set_visible(true);
                canvas_frame.remove_css_class("omnibar-left-pane");
                canvas_frame.add_css_class("studio-main-canvas");
                canvas_frame.set_size_request(-1, -1);
                canvas_frame.set_hexpand(true);
                ch_scroll.remove_css_class("blazeai-chat-scroll");
                ch_scroll.add_css_class("studio-chat-scroll-clean");
                comp_card.remove_css_class("blazeai-composer-card");
                comp_card.add_css_class("studio-composer-tray");
                comp_card.set_margin_start(16);
                comp_card.set_margin_end(16);
                comp_inner.add_css_class("studio-composer-inner");
                in_wrap.remove_css_class("blazeai-input-wrap");
                in_wrap.add_css_class("studio-entry-clean-wrap");
                target_chip.set_visible(true);
                comp_model_btn.set_visible(true);
                local_hub_b.set_visible(false);
                send_b.remove_css_class("blazeai-send-btn");
                send_b.add_css_class("studio-send-circle");
                send_b.set_child(Some(&build_symbolic_icon(
                    &["go-up-symbolic", "document-send-symbolic"],
                    "omnibar-header-icon",
                )));
                sb_rev.set_visible(true);
                // Fluid minimum so low-res displays, HiDPI fractional scaling (125%-200%),
                // and manual window resizing always adapt cleanly
                win_vbox.set_size_request(460, 340);
                if let Some(w) = win_w.upgrade() {
                    let (target_w, target_h) = compute_clamped_studio_size(&w);
                    if target_w < 860 {
                        sb_open.set(false);
                    }
                    sb_rev.set_reveal_child(sb_open.get());
                    w.set_title(Some("Blaze AI Motion"));
                    w.set_resizable(true);
                    if !w.is_fullscreen() {
                        w.set_default_size(target_w, target_h);
                        center_floating_studio_window_in_niri(&w, target_w, target_h);
                    }
                } else {
                    sb_rev.set_reveal_child(sb_open.get());
                }
                reb_sb();
                ref_ui();
                if SolarConfig::load().omnibar.has_valid_ai_consent() {
                    b_ent.grab_focus();
                }
            } else {
                if let Some(win) = win_w.upgrade() {
                    if win.is_fullscreen() {
                        win.unfullscreen();
                    }
                }
                fs_sync(false);
                win_vbox.remove_css_class("studio-shell-window");
                win_vbox.add_css_class("omnibar-card");
                topbar_h.set_visible(false);
                sb_rev.set_reveal_child(false);
                sb_rev.set_visible(false);
                nav_go(StudioViewId::Workspace, false);
                if SolarConfig::load().omnibar.has_valid_ai_consent() {
                    st_stack.set_visible_child_name(StudioViewId::Workspace.as_str());
                } else {
                    st_stack.set_visible_child_name("consent");
                }
                classic_top.set_visible(true);
                canvas_frame.remove_css_class("studio-main-canvas");
                canvas_frame.add_css_class("omnibar-left-pane");
                canvas_frame.set_size_request(356, -1);
                canvas_frame.set_hexpand(false);
                canvas_frame.set_visible(true);
                ch_scroll.remove_css_class("studio-chat-scroll-clean");
                ch_scroll.add_css_class("blazeai-chat-scroll");
                comp_card.remove_css_class("studio-composer-tray");
                comp_card.add_css_class("blazeai-composer-card");
                comp_card.set_margin_start(0);
                comp_card.set_margin_end(0);
                comp_inner.remove_css_class("studio-composer-inner");
                in_wrap.remove_css_class("studio-entry-clean-wrap");
                in_wrap.add_css_class("blazeai-input-wrap");
                target_chip.set_visible(false);
                comp_model_btn.set_visible(false);
                local_hub_b.set_visible(true);
                send_b.remove_css_class("studio-send-circle");
                send_b.add_css_class("blazeai-send-btn");
                send_b.set_child(Some(&build_symbolic_icon(
                    &["document-send-symbolic", "mail-send-symbolic", "go-next-symbolic"],
                    "omnibar-header-icon",
                )));
                right_p.set_visible(true);
                let (w, h) = window_dimensions_for_panel_state(true);
                win_vbox.set_size_request(w, h);
                if let Some(win) = win_w.upgrade() {
                    win.set_cursor_from_name(None);
                    win.set_title(Some("Solar Omnibar"));
                    win.set_resizable(false);
                    win.set_default_size(w, h);
                }
                ref_ui();
                r_ent.grab_focus();
            }
        })
    };

    // Searchable Command Palette helper (Ctrl+K)
    let open_studio_palette: Rc<dyn Fn()> = {
        let win_w = window.downgrade();
        let nav = navigate_studio_view.clone();
        let open_set = open_studio_settings_tab.clone();
        let css_m = studio_css_mgr.clone();
        let st_c = store_rc.clone();
        let on_ch = on_studio_state_changed.clone();
        let sw_studio = apply_studio_mode.clone();
        let cl = fluid_cloud.clone();
        Rc::new(move || {
            let Some(w) = win_w.upgrade() else {
                return;
            };
            let nav_c = nav.clone();
            let set_c = open_set.clone();
            let css_c = css_m.clone();
            let on_t = on_ch.clone();
            let cl_t = cl.clone();
            let cl_char = cl.clone();
            let st_ch = st_c.clone();
            let on_char = on_ch.clone();
            let st_new = st_c.clone();
            let nav_new = nav.clone();
            let on_new = on_ch.clone();
            let sw_ret = sw_studio.clone();
            open_studio_command_palette(
                &w,
                CommandPaletteCallbacks {
                    on_navigate: Rc::new(move |v| nav_c(v, true)),
                    on_open_settings: Rc::new(move |t| set_c(t)),
                    on_select_theme: Rc::new(move |preset| {
                        let mut saved = SolarConfig::load();
                        let mut next = saved.effective_appearance();
                        next.preset = preset;
                        saved.set_appearance(next);
                        let _ = saved.save();
                        let effective = saved.effective_appearance();
                        css_c.apply(&effective);
                        crate::appearance_sync::sync_system_appearance(&saved);
                        on_t();
                        cl_t.pulse(
                            &format!("{}: {}", t("Tema", "Theme"), preset.display_name()),
                            FluidCloudTone::Info,
                            false,
                        );
                    }),
                    on_select_character: Rc::new(move |ch| {
                        let prev = SolarConfig::load();
                        if prev.omnibar.cyber_security.enabled && !ch.supports_cyber_mode() {
                            cl_char.pulse(
                                cyber_character_locked_tooltip(),
                                FluidCloudTone::Warning,
                                false,
                            );
                            return;
                        }
                        let from = prev.omnibar.effective_companion_name();
                        let _ = SolarConfig::update(|c| c.omnibar.apply_character_preset(ch));
                        if from != ch.display_name() {
                            let _ = st_ch.borrow_mut().record_character_transition(
                                &from,
                                ch.display_name(),
                                ch.default_expression(),
                                prev.omnibar.ai_persist_chat,
                            );
                        }
                        on_char();
                    }),
                    on_new_session: Rc::new(move || {
                        let cfg = SolarConfig::load();
                        let _ = st_new.borrow_mut().start_new_chat(
                            &cfg.omnibar.effective_companion_name(),
                            cfg.omnibar.ai_persist_chat,
                        );
                        nav_new(StudioViewId::Workspace, true);
                        on_new();
                    }),
                    on_return_classic: Rc::new(move || sw_ret(false)),
                },
            );
        })
    };

    {
        let sw = apply_studio_mode.clone();
        expand_studio_btn.connect_clicked(move |_| sw(true));
    }
    {
        let sw = apply_studio_mode.clone();
        return_classic_btn.connect_clicked(move |_| sw(false));
    }
    {
        let sb_rev = studio_sidebar_revealer.clone();
        let open_flag = studio_sidebar_open.clone();
        let reb_sb = rebuild_studio_sidebar.clone();
        sb_show_btn.connect_clicked(move |_| {
            let next = !open_flag.get();
            open_flag.set(next);
            if next {
                reb_sb();
            }
            sb_rev.set_reveal_child(next);
        });
    }
    {
        let open_pal = open_studio_palette.clone();
        cmd_palette_btn.connect_clicked(move |_| open_pal());
    }
    {
        let open_set = open_studio_settings_tab.clone();
        top_settings_btn.connect_clicked(move |_| open_set("general"));
    }
    {
        let open_set = open_studio_settings_tab.clone();
        studio_settings_btn.connect_clicked(move |_| open_set("general"));
    }
    {
        let open_set = open_studio_settings_tab.clone();
        let pop_priv = gear_popover.clone();
        gear_privacy_btn.connect_clicked(move |_| {
            pop_priv.popdown();
            open_set("privacy");
        });
    }
    {
        let st_new = store_rc.clone();
        let refresh_c = refresh_ui_state.clone();
        let reb_sb = rebuild_studio_sidebar.clone();
        let cloud_new = fluid_cloud.clone();
        let nav_new = navigate_studio_view.clone();
        studio_new_chat_btn.connect_clicked(move |_| {
            let cfg = SolarConfig::load();
            let archived = st_new
                .borrow_mut()
                .start_new_chat(
                    &cfg.omnibar.effective_companion_name(),
                    cfg.omnibar.ai_persist_chat,
                )
                .unwrap_or(false);
            nav_new(StudioViewId::Workspace, true);
            refresh_c();
            reb_sb();
            cloud_new.pulse(
                if archived {
                    t(
                        "Yeni oturum açıldı (önceki kaydedildi)",
                        "New session opened (previous saved)",
                    )
                } else {
                    t("Yeni sohbet hazır", "New chat ready")
                },
                FluidCloudTone::Info,
                false,
            );
        });
    }

    {
        let spk = voice_speaker.clone();
        stop_speak_btn.connect_clicked(move |b| {
            spk.stop();
            b.set_visible(false);
        });
    }

    {
        let st_add = store_rc.clone();
        let m_entry = mem_add_entry.clone();
        let rebuild_mem = rebuild_gear_memory_list.clone();
        let cloud_add = fluid_cloud.clone();
        let add_fact_fn = Rc::new(move || {
            let txt = m_entry.text().to_string();
            if st_add.borrow_mut().add_memory_fact(&txt).unwrap_or(false) {
                m_entry.set_text("");
                rebuild_mem();
                cloud_add.pulse(
                    t("Yerel hafızaya eklendi", "Added to local memory"),
                    FluidCloudTone::Success,
                    false,
                );
            }
        });
        let add_click = add_fact_fn.clone();
        mem_add_btn.connect_clicked(move |_| add_click());
        mem_add_entry.connect_activate(move |_| add_fact_fn());
    }

    {
        let st_clr = store_rc.clone();
        let rebuild_mem = rebuild_gear_memory_list.clone();
        let refresh_c = refresh_ui_state.clone();
        let reb_sb = rebuild_studio_sidebar.clone();
        let cloud_clr = fluid_cloud.clone();
        clear_all_btn.connect_clicked(move |_| {
            match crate::ai_privacy::purge_all_local_ai_data(
                Some(&mut *st_clr.borrow_mut()),
                false,
            ) {
                Ok(_) => {
                    rebuild_mem();
                    refresh_c();
                    reb_sb();
                    cloud_clr.pulse(
                        t("Tüm yerel AI verileri temizlendi", "All local AI data cleared"),
                        FluidCloudTone::Info,
                        false,
                    );
                }
                Err(err) => {
                    cloud_clr.pulse(&truncate_chars(&err, 52), FluidCloudTone::Danger, false);
                }
            }
        });
    }

    {
        let pop = gear_popover.clone();
        let sync_g = sync_gear_fields.clone();
        gear_btn.connect_clicked(move |_| {
            sync_g();
            pop.popup();
        });
    }

    // Chats History Popover (Sohbetler menüsü — switch, review, delete, or start new without wiping!)
    let chats_popover = Popover::new();
    chats_popover.set_parent(&chats_btn);
    chats_popover.set_has_arrow(true);
    chats_popover.add_css_class("companion-popover");
    {
        let pop_clean = chats_popover.downgrade();
        chats_btn.connect_destroy(move |_| {
            if let Some(p) = pop_clean.upgrade() {
                p.unparent();
            }
        });
    }

    let chats_outer = GtkBox::new(Orientation::Vertical, 8);
    chats_outer.add_css_class("blazeai-gear-box");
    chats_outer.set_size_request(312, -1);

    let chats_hdr_row = GtkBox::new(Orientation::Horizontal, 6);
    let chats_title = Label::new(Some(t("Sohbetler", "Chats")));
    chats_title.add_css_class("companion-banner-title");
    chats_title.set_hexpand(true);
    chats_title.set_halign(gtk4::Align::Start);
    chats_hdr_row.append(&chats_title);

    let chats_new_btn = Button::with_label(t("+ Yeni sohbet", "+ New chat"));
    chats_new_btn.add_css_class("companion-reset-btn");
    chats_hdr_row.append(&chats_new_btn);
    chats_outer.append(&chats_hdr_row);

    let chats_sub = Label::new(Some(t(
        "Önceki sohbetler silinmez; model gerektiğinde diğer sohbetlerden ve hafızasından bilgi alabilir.",
        "Previous chats are kept; the model can draw context from other chats and memory when needed.",
    )));
    chats_sub.add_css_class("blazeai-msg-note");
    chats_sub.set_wrap(true);
    chats_sub.set_xalign(0.0);
    chats_sub.set_halign(gtk4::Align::Start);
    chats_outer.append(&chats_sub);

    let chats_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_height(true)
        .max_content_height(360)
        .build();
    let chats_list_box = GtkBox::new(Orientation::Vertical, 6);
    chats_scroll.set_child(Some(&chats_list_box));
    chats_outer.append(&chats_scroll);
    chats_popover.set_child(Some(&chats_outer));

    let rebuild_chats_list: Rc<dyn Fn()> = {
        let list_c = chats_list_box.clone();
        let st_c = store_rc.clone();
        let pop_c = chats_popover.clone();
        let refresh_c = refresh_ui_state.clone();
        let reb_sb = rebuild_studio_sidebar.clone();
        let cloud_c = fluid_cloud.clone();
        Rc::new(move || {
            while let Some(ch) = list_c.first_child() {
                list_c.remove(&ch);
            }
            let (sessions, active_id) = {
                let st = st_c.borrow();
                (st.list_sessions(), st.active_session_id.clone())
            };
            if sessions.is_empty() {
                let empty_lbl = Label::new(Some(t(
                    "Henüz kayıtlı geçmiş sohbet yok",
                    "No saved chat history yet",
                )));
                empty_lbl.add_css_class("blazeai-msg-note");
                empty_lbl.set_halign(gtk4::Align::Start);
                list_c.append(&empty_lbl);
                return;
            }
            for meta in sessions {
                let is_active = meta.id == active_id;
                let row = GtkBox::new(Orientation::Horizontal, 4);

                let open_btn = Button::new();
                open_btn.add_css_class("companion-opt-btn");
                if is_active {
                    open_btn.add_css_class("companion-opt-active");
                }
                open_btn.set_hexpand(true);

                let col = GtkBox::new(Orientation::Vertical, 2);
                let top_r = GtkBox::new(Orientation::Horizontal, 6);
                let t_lbl = Label::new(Some(&truncate_chars(&meta.title, 34)));
                t_lbl.add_css_class("blazeai-msg-speaker");
                t_lbl.set_hexpand(true);
                t_lbl.set_halign(gtk4::Align::Start);
                t_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                top_r.append(&t_lbl);
                if is_active {
                    let badge = Label::new(Some(t("Aktif", "Active")));
                    badge.add_css_class("blazeai-local-rec-badge");
                    top_r.append(&badge);
                }
                col.append(&top_r);

                let date_short: String = meta.updated_at.chars().take(16).collect::<String>().replace('T', " ");
                let msg_word = if ui_lang().is_tr() {
                    "mesaj"
                } else if meta.message_count == 1 {
                    "message"
                } else {
                    "messages"
                };
                let meta_lbl = Label::new(Some(&format!(
                    "{} · {} {} · {}",
                    if meta.character_name.is_empty() {
                        "BlazeAI"
                    } else {
                        &meta.character_name
                    },
                    meta.message_count,
                    msg_word,
                    date_short
                )));
                meta_lbl.add_css_class("companion-opt-lbl");
                meta_lbl.set_halign(gtk4::Align::Start);
                meta_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                col.append(&meta_lbl);

                if !meta.preview.trim().is_empty() {
                    let prev_lbl = Label::new(Some(&truncate_chars(&meta.preview, 54)));
                    prev_lbl.add_css_class("blazeai-msg-note");
                    prev_lbl.set_halign(gtk4::Align::Start);
                    prev_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                    col.append(&prev_lbl);
                }
                open_btn.set_child(Some(&col));

                let sid_open = meta.id.clone();
                let st_open = st_c.clone();
                let pop_open = pop_c.clone();
                let ref_open = refresh_c.clone();
                let sb_open = reb_sb.clone();
                let cl_open = cloud_c.clone();
                open_btn.connect_clicked(move |_| {
                    let persist = SolarConfig::load().omnibar.ai_persist_chat;
                    if st_open
                        .borrow_mut()
                        .switch_to_session(&sid_open, persist)
                        .unwrap_or(false)
                    {
                        ref_open();
                        sb_open();
                        pop_open.popdown();
                        cl_open.pulse(t("Sohbet yüklendi", "Chat loaded"), FluidCloudTone::Success, false);
                    }
                });
                row.append(&open_btn);

                let del_btn = Button::new();
                del_btn.add_css_class("blazeai-copy-btn");
                del_btn.set_valign(gtk4::Align::Center);
                del_btn.set_tooltip_text(Some(t("Bu sohbeti sil", "Delete this chat")));
                del_btn.set_child(Some(&build_symbolic_icon(
                    &["edit-delete-symbolic", "window-close-symbolic"],
                    "omnibar-header-icon",
                )));
                let sid_del = meta.id.clone();
                let st_del = st_c.clone();
                let list_del = list_c.clone();
                let row_del = row.clone();
                let ref_del = refresh_c.clone();
                let sb_del = reb_sb.clone();
                let cl_del = cloud_c.clone();
                del_btn.connect_clicked(move |_| {
                    if st_del.borrow_mut().delete_session(&sid_del).unwrap_or(false) {
                        list_del.remove(&row_del);
                        if st_del.borrow().list_sessions().is_empty() {
                            let empty_lbl = Label::new(Some(t(
                                "Henüz kayıtlı geçmiş sohbet yok",
                                "No saved chat history yet",
                            )));
                            empty_lbl.add_css_class("blazeai-msg-note");
                            empty_lbl.set_halign(gtk4::Align::Start);
                            list_del.append(&empty_lbl);
                        }
                        ref_del();
                        sb_del();
                        cl_del.pulse(t("Sohbet silindi", "Chat deleted"), FluidCloudTone::Info, false);
                    }
                });
                row.append(&del_btn);
                list_c.append(&row);
            }
        })
    };

    {
        let pop = chats_popover.clone();
        let rebuild = rebuild_chats_list.clone();
        chats_btn.connect_clicked(move |_| {
            rebuild();
            pop.popup();
        });
    }

    {
        let st_new = store_rc.clone();
        let refresh_c = refresh_ui_state.clone();
        let reb_sb = rebuild_studio_sidebar.clone();
        let pop_c = chats_popover.clone();
        let cloud_new = fluid_cloud.clone();
        chats_new_btn.connect_clicked(move |_| {
            let cfg = SolarConfig::load();
            let archived = st_new
                .borrow_mut()
                .start_new_chat(
                    &cfg.omnibar.effective_companion_name(),
                    cfg.omnibar.ai_persist_chat,
                )
                .unwrap_or(false);
            refresh_c();
            reb_sb();
            pop_c.popdown();
            cloud_new.pulse(
                if archived {
                    t(
                        "Yeni sohbet açıldı (önceki kaydedildi)",
                        "New chat opened (previous saved)",
                    )
                } else {
                    t("Yeni sohbet hazır", "New chat ready")
                },
                FluidCloudTone::Info,
                false,
            );
        });
    }

    // Non-destructive New chat button (archives previous chat instead of deleting it!)
    {
        let st_new = store_rc.clone();
        let refresh_c = refresh_ui_state.clone();
        let reb_sb = rebuild_studio_sidebar.clone();
        let cloud_new = fluid_cloud.clone();
        new_chat_btn.connect_clicked(move |_| {
            let cfg = SolarConfig::load();
            let archived = st_new
                .borrow_mut()
                .start_new_chat(
                    &cfg.omnibar.effective_companion_name(),
                    cfg.omnibar.ai_persist_chat,
                )
                .unwrap_or(false);
            refresh_c();
            reb_sb();
            cloud_new.pulse(
                if archived {
                    t(
                        "Yeni sohbet açıldı (önceki kaydedildi)",
                        "New chat opened (previous saved)",
                    )
                } else {
                    t("Yeni sohbet hazır", "New chat ready")
                },
                FluidCloudTone::Info,
                false,
            );
        });
    }

    {
        let pop = model_popover.clone();
        let pop_fill = populate_model_popover.clone();
        let cache_rc = discovered_models.clone();
        let refresh_c = refresh_ui_state.clone();
        let sync_g = sync_gear_fields.clone();
        model_btn.connect_clicked(move |_| {
            let cfg = SolarConfig::load();
            let secrets = BlazeAiSecrets::load();

            // Build targets strictly for providers allowed by KVKK/Privacy scope with configured API keys (+ local Ollama)
            let mut targets: Vec<(BlazeAiProvider, String, String)> = Vec::new();
            for p in BlazeAiProvider::ALL {
                if p.requires_api_key() {
                    let key = secrets.key_for(p).trim().to_string();
                    if !key.is_empty() {
                        let base = if cfg.omnibar.ai_provider == p {
                            cfg.omnibar.effective_ai_base_url()
                        } else {
                            p.default_base_url().to_string()
                        };
                        if crate::ai_privacy::ensure_provider_probe_allowed(&cfg.omnibar, p, &base)
                            .is_ok()
                        {
                            targets.push((p, key, base));
                        }
                    } else {
                        cache_rc.borrow_mut().remove(&p);
                    }
                }
            }
            let ollama_url = if cfg.omnibar.ai_provider == BlazeAiProvider::Ollama
                && !cfg.omnibar.ai_custom_base_url.trim().is_empty()
            {
                cfg.omnibar.effective_ai_base_url()
            } else {
                BlazeAiProvider::Ollama.default_base_url().to_string()
            };
            if crate::ai_privacy::ensure_provider_probe_allowed(
                &cfg.omnibar,
                BlazeAiProvider::Ollama,
                &ollama_url,
            )
            .is_ok()
            {
                targets.push((BlazeAiProvider::Ollama, String::new(), ollama_url));
            }

            // Always refresh any uncached or previously errored configured provider
            let pending_targets: Vec<(BlazeAiProvider, String, String)> = {
                let cache = cache_rc.borrow();
                targets
                    .into_iter()
                    .filter(|(p, _, _)| !matches!(cache.get(p), Some(Ok(v)) if !v.is_empty()))
                    .collect()
            };

            pop_fill(!pending_targets.is_empty());
            pop.popup();

            if pending_targets.is_empty() {
                return;
            }

            let (tx, rx) =
                async_channel::bounded::<Vec<(BlazeAiProvider, Result<Vec<String>, String>)>>(1);
            let probe_cfg = cfg.omnibar.clone();
            std::thread::spawn(move || {
                let mut results = Vec::with_capacity(pending_targets.len());
                for (p, key, base) in pending_targets {
                    let res = probe_provider_models_for_cfg(&probe_cfg, p, &key, &base);
                    results.push((p, res));
                }
                let _ = tx.send_blocking(results);
            });

            let cache_done = cache_rc.clone();
            let pop_fill_done = pop_fill.clone();
            let pop_weak = pop.downgrade();
            let refresh_done = refresh_c.clone();
            let sync_done = sync_g.clone();
            glib::spawn_future_local(async move {
                if let Ok(results) = rx.recv().await {
                    let cur_cfg = SolarConfig::load();
                    let mut model_upgraded = false;
                    {
                        let mut cache = cache_done.borrow_mut();
                        for (p, res) in results {
                            if p == cur_cfg.omnibar.ai_provider {
                                if let Ok(ref models) = res {
                                    if let Some(chosen) = pick_preferred_live_model(
                                        p,
                                        &cur_cfg.omnibar.effective_ai_model(),
                                        models,
                                    ) {
                                        if chosen != cur_cfg.omnibar.ai_model {
                                            let _ = SolarConfig::update(|c| {
                                                if c.omnibar.ai_provider == p {
                                                    c.omnibar.ai_model = chosen.clone();
                                                }
                                            });
                                            model_upgraded = true;
                                        }
                                    }
                                }
                            }
                            cache.insert(p, res);
                        }
                    }
                    if model_upgraded {
                        sync_done();
                        refresh_done();
                    }
                    if pop_weak.upgrade().is_some_and(|p| p.is_visible()) {
                        pop_fill_done(false);
                    }
                }
            });
        });
    }

    // Quietly warm up live supported models on startup ONLY when consent & scope permit the probe
    if crate::ai_privacy::ensure_provider_probe_allowed(
        &initial_cfg.omnibar,
        initial_cfg.omnibar.ai_provider,
        &initial_cfg.omnibar.effective_ai_base_url(),
    )
    .is_ok()
        && (!initial_cfg.omnibar.ai_provider.requires_api_key()
            || initial_secrets.has_key_for(initial_cfg.omnibar.ai_provider))
    {
        schedule_active_provider_probe(150);
    }

    // =========================================================================
    // SEND PROMPT TO BLAZEAI (slash commands, multi-image, agent loop, fallback)
    // =========================================================================
    let dispatch_blazeai_prompt: Rc<dyn Fn(String)> = {
        let st_rc = store_rc.clone();
        let sending_rc = is_sending.clone();
        let send_b = send_btn.clone();
        let av = avatar.clone();
        let av_dock = docked_chat_avatar.clone();
        let refresh_c = refresh_ui_state.clone();
        let reb_sb = rebuild_studio_sidebar.clone();
        let rebuild_mem = rebuild_gear_memory_list.clone();
        let cloud_c = fluid_cloud.clone();
        let canvas_d = studio_canvas_frame.clone();
        let win_vbox_d = window_vbox.clone();
        let win_w = window.downgrade();
        let spk_d = voice_speaker.clone();
        let stop_b_d = stop_speak_btn.clone();
        let imgs_d = staged_images.clone();
        let files_d = staged_files.clone();
        let reb_strip_d = rebuild_attachment_strip.clone();
        let web_t_d = web_toggle.clone();
        let sug_pop_d = suggest_popover.clone();
        let speaking_d = speaking_participant.clone();
        let vs_d = voice_stage.clone();
        let live_p_d = live_panel.clone();
        let diff_dr_d = diff_drawer.clone();
        let bg_dr_d = bg_drawer.clone();
        let stack_d = studio_stack.clone();
        let reb_gate_d = rebuild_consent_gate.clone();
        let studio_flag_d = is_studio_mode.clone();
        let open_set_d = open_settings_slot.clone();

        Rc::new(move |raw_prompt: String| {
            sug_pop_d.popdown();
            if sending_rc.get() {
                return;
            }
            let has_staged = !imgs_d.borrow().is_empty() || !files_d.borrow().is_empty();
            let prompt = if raw_prompt.trim().is_empty() {
                if has_staged {
                    t(
                        "Eklediğim görsel ve dosyaları inceleyip açıkla.",
                        "Inspect and explain the attached images and files.",
                    )
                    .to_string()
                } else {
                    return;
                }
            } else {
                raw_prompt.trim().to_string()
            };

            // Instant barge-in: stop ongoing speech whenever user sends a new prompt
            spk_d.stop();
            stop_b_d.set_visible(false);

            // Ensure left AI pane (`studio_canvas_frame`) is open if triggered from right pane AiQuery
            if !canvas_d.is_visible() {
                canvas_d.set_visible(true);
                let (w, h) = window_dimensions_for_panel_state(true);
                win_vbox_d.set_size_request(w, h);
                if let Some(win) = win_w.upgrade() {
                    win.set_default_size(w, h);
                }
                let _ = SolarConfig::update(|c| {
                    c.omnibar.companion_panel_open = true;
                });
            }

            // Enforce KVKK/Privacy consent BEFORE any AI slash command (/temizle, /use*brain) or dispatch!
            let cfg = SolarConfig::load();
            let secrets = BlazeAiSecrets::load();
            let cyber_studio_active = studio_flag_d.get() && cfg.omnibar.cyber_security.enabled;
            match crate::ai_privacy::check_ai_request_consent(&cfg.omnibar) {
                crate::ai_privacy::AiConsentVerdict::Allowed => {}
                crate::ai_privacy::AiConsentVerdict::MissingConsent
                | crate::ai_privacy::AiConsentVerdict::OutdatedConsent { .. } => {
                    reb_gate_d();
                    stack_d.set_visible_child_name("consent");
                    cloud_c.pulse(
                        t(
                            "Devam etmek için KVKK / Gizlilik onayını tamamlayın",
                            "Complete the Privacy / KVKK consent to continue",
                        ),
                        FluidCloudTone::Warning,
                        false,
                    );
                    return;
                }
                crate::ai_privacy::AiConsentVerdict::CloudConsentRequired { .. } => {
                    if cyber_studio_active {
                        cloud_c.pulse(
                            t(
                                "Siber Güvenlik Modu bulut modellere izin vermez — Ayarlar > Siber sekmesinden yerel model seçin",
                                "Cyber Security Mode forbids cloud models — choose a local model in Settings > Cyber",
                            ),
                            FluidCloudTone::Warning,
                            false,
                        );
                        if let Some(ref open_set) = *open_set_d.borrow() {
                            open_set("cyber");
                        }
                        return;
                    }
                    let ref_up = refresh_c.clone();
                    crate::ai_privacy::open_ai_privacy_notice_modal(
                        win_w.upgrade().as_ref(),
                        crate::ai_privacy::ConsentGateMode::UpgradeToCloud,
                        Some(Rc::new(move || ref_up())),
                    );
                    cloud_c.pulse(
                        t(
                            "Bulut model için açık veri aktarım onayı gerekli",
                            "Explicit cloud data transfer consent required for cloud models",
                        ),
                        FluidCloudTone::Warning,
                        false,
                    );
                    return;
                }
            }

            // Handle instant /temizle slash command locally (non-destructive archive!)
            if matches!(
                parse_slash_invocation(&prompt, &BrainStore::open_default()),
                ParsedSlashInvocation::ClearChat
            ) {
                let cfg = SolarConfig::load();
                let _ = st_rc.borrow_mut().start_new_chat(
                    &cfg.omnibar.effective_companion_name(),
                    cfg.omnibar.ai_persist_chat,
                );
                diff_dr_d.clear();
                refresh_c();
                reb_sb();
                cloud_c.pulse(
                    t(
                        "Yeni sohbet açıldı (önceki kaydedildi)",
                        "New chat opened (previous saved)",
                    ),
                    FluidCloudTone::Info,
                    false,
                );
                return;
            }

            // Handle instant arg-less /usemimobrain, /usedeepseekbrain, /usehybridbrain, etc.
            if let Some((brain_mode, force_loop, rest)) = parse_brain_slash_command(&prompt) {
                if !force_loop && rest.is_empty() {
                    let _ = SolarConfig::update(|c| {
                        c.omnibar.subagent_router.active_brain = brain_mode;
                    });
                    let cfg_now = SolarConfig::load();
                    let _ = st_rc.borrow_mut().append_message(
                        ChatMessage {
                            role: ChatRole::SystemNote,
                            content: if ui_lang().is_tr() {
                                format!("Aktif beyin modu değiştirildi: {}", brain_mode.title())
                            } else {
                                format!("Active brain mode switched to: {}", brain_mode.title())
                            },
                            timestamp: chrono::Local::now().to_rfc3339(),
                            speaker_name: cfg_now.omnibar.effective_companion_name(),
                            character_id: cfg_now.omnibar.active_character(),
                            model_tag: cfg_now.omnibar.effective_ai_model(),
                            suggested_actions: Vec::new(),
                            thinking_text: String::new(),
                            file_proposals: Vec::new(),
                            web_links: Vec::new(),
                            command_proposals: Vec::new(),
                            tool_steps: Vec::new(),
                            plan_cards: Vec::new(),
                            subagent_steps: Vec::new(),
                            generated_images: Vec::new(),
                            attached_image_count: 0,
                            changed_files: Vec::new(),
                            grill_cards: Vec::new(),
                            character_learnings: Vec::new(),
                            duration_secs: 0,
                            cyber_findings: Vec::new(),
                            cyber_audit_summary: String::new(),
                            cyber_evidence_count: 0,
                        },
                        cfg_now.omnibar.ai_persist_chat,
                    );
                    refresh_c();
                    reb_sb();
                    cloud_c.pulse(
                        &format!("{}: {}", t("Aktif beyin", "Active brain"), brain_mode.short_label()),
                        FluidCloudTone::Success,
                        false,
                    );
                    return;
                }
            }

            // 1. Check explicit local memory command ("hatırla: ...", "not al: ...")
            if let Some(fact) = extract_user_memory_command(&prompt) {
                let ts = chrono::Local::now().to_rfc3339();
                {
                    let mut st = st_rc.borrow_mut();
                    let _ = st.append_message(
                        ChatMessage {
                            role: ChatRole::User,
                            content: prompt.clone(),
                            timestamp: ts.clone(),
                            speaker_name: t("Sen", "You").to_string(),
                            character_id: None,
                            model_tag: String::new(),
                            suggested_actions: Vec::new(),
                            thinking_text: String::new(),
                            file_proposals: Vec::new(),
                            web_links: Vec::new(),
                            command_proposals: Vec::new(),
                            tool_steps: Vec::new(),
                            plan_cards: Vec::new(),
                            subagent_steps: Vec::new(),
                            generated_images: Vec::new(),
                            attached_image_count: 0,
                            changed_files: Vec::new(),
                            grill_cards: Vec::new(),
                            character_learnings: Vec::new(),
                            duration_secs: 0,
                            cyber_findings: Vec::new(),
                            cyber_audit_summary: String::new(),
                            cyber_evidence_count: 0,
                        },
                        cfg.omnibar.ai_persist_chat,
                    );
                    if cfg.omnibar.ai_local_memory_enabled {
                        let _ = st.add_memory_fact(&fact);
                        let _ = st.append_message(
                            ChatMessage {
                                role: ChatRole::Assistant,
                                content: format!(
                                    "{}: {}",
                                    t("Yerel hafızaya kaydedildi", "Saved to local memory"),
                                    fact
                                ),
                                timestamp: chrono::Local::now().to_rfc3339(),
                                speaker_name: cfg.omnibar.effective_companion_name(),
                                character_id: cfg.omnibar.active_character(),
                                model_tag: cfg.omnibar.effective_ai_model(),
                                suggested_actions: Vec::new(),
                                thinking_text: String::new(),
                                file_proposals: Vec::new(),
                                web_links: Vec::new(),
                                command_proposals: Vec::new(),
                                tool_steps: Vec::new(),
                                plan_cards: Vec::new(),
                                subagent_steps: Vec::new(),
                                generated_images: Vec::new(),
                                attached_image_count: 0,
                                changed_files: Vec::new(),
                                grill_cards: Vec::new(),
                                character_learnings: Vec::new(),
                                duration_secs: 0,
                                cyber_findings: Vec::new(),
                                cyber_audit_summary: String::new(),
                                cyber_evidence_count: 0,
                            },
                            cfg.omnibar.ai_persist_chat,
                        );
                    } else {
                        let _ = st.append_message(
                            ChatMessage {
                                role: ChatRole::SystemNote,
                                content: t(
                                    "Uzun vadeli yerel hafıza ayarlardan kapalı",
                                    "Long-term local memory is disabled in settings",
                                )
                                .to_string(),
                                timestamp: chrono::Local::now().to_rfc3339(),
                                speaker_name: cfg.omnibar.effective_companion_name(),
                                character_id: cfg.omnibar.active_character(),
                                model_tag: String::new(),
                                suggested_actions: Vec::new(),
                                thinking_text: String::new(),
                                file_proposals: Vec::new(),
                                web_links: Vec::new(),
                                command_proposals: Vec::new(),
                                tool_steps: Vec::new(),
                                plan_cards: Vec::new(),
                                subagent_steps: Vec::new(),
                                generated_images: Vec::new(),
                                attached_image_count: 0,
                                changed_files: Vec::new(),
                                grill_cards: Vec::new(),
                                character_learnings: Vec::new(),
                                duration_secs: 0,
                                cyber_findings: Vec::new(),
                                cyber_audit_summary: String::new(),
                                cyber_evidence_count: 0,
                            },
                            cfg.omnibar.ai_persist_chat,
                        );
                    }
                }
                rebuild_mem();
                refresh_c();
                reb_sb();
                av.pulse_temporary_expression(CompanionExpression::Happy, 2500);
                av_dock.pulse_temporary_expression(CompanionExpression::Happy, 2500);
                av_dock.set_idle_gaze(0.75, 0.35);
                cloud_c.pulse(
                    t("Yerel hafıza güncellendi", "Local memory updated"),
                    FluidCloudTone::Success,
                    false,
                );
                return;
            }

            // 1b. Perchance-style Hybrid Image Generation (/gorsel, /imagine, or natural visual request)
            if !cyber_studio_active
                && (parse_image_slash_command(&prompt).is_some() || wants_image_generation(&prompt))
            {
                {
                    let mut st = st_rc.borrow_mut();
                    let _ = st.append_message(
                        ChatMessage {
                            role: ChatRole::User,
                            content: prompt.clone(),
                            timestamp: chrono::Local::now().to_rfc3339(),
                            speaker_name: t("Sen", "You").to_string(),
                            character_id: None,
                            model_tag: String::new(),
                            suggested_actions: Vec::new(),
                            thinking_text: String::new(),
                            file_proposals: Vec::new(),
                            web_links: Vec::new(),
                            command_proposals: Vec::new(),
                            tool_steps: Vec::new(),
                            plan_cards: Vec::new(),
                            subagent_steps: Vec::new(),
                            generated_images: Vec::new(),
                            attached_image_count: 0,
                            changed_files: Vec::new(),
                            grill_cards: Vec::new(),
                            character_learnings: Vec::new(),
                            duration_secs: 0,
                            cyber_findings: Vec::new(),
                            cyber_audit_summary: String::new(),
                            cyber_evidence_count: 0,
                        },
                        cfg.omnibar.ai_persist_chat,
                    );
                }
                sending_rc.set(true);
                send_b.set_sensitive(false);
                av.set_waiting(true);
                av_dock.set_waiting(true);
                refresh_c();
                reb_sb();
                cloud_c.pulse(
                    t(
                        "Sanat Yönetmeni görseli oluşturuyor...",
                        "Art Director is generating image...",
                    ),
                    FluidCloudTone::Info,
                    false,
                );

                let (itx, irx) = async_channel::bounded::<Result<GeneratedImageItem, String>>(1);
                let img_cfg = cfg.omnibar.clone();
                let img_secrets = secrets.clone();
                let img_prompt = prompt.clone();
                std::thread::spawn(move || {
                    let res = generate_studio_image(
                        &img_cfg,
                        &img_secrets,
                        &img_prompt,
                        img_cfg.ai_image_style,
                        None,
                    );
                    let _ = itx.send_blocking(res);
                });

                let st_img = st_rc.clone();
                let send_flag_img = sending_rc.clone();
                let send_btn_img = send_b.clone();
                let av_img = av.clone();
                let av_dock_img = av_dock.clone();
                let refresh_img = refresh_c.clone();
                let reb_sb_img = reb_sb.clone();
                let cloud_img = cloud_c.clone();
                let vs_img = vs_d.clone();
                glib::spawn_future_local(async move {
                    let res = irx.recv().await;
                    send_flag_img.set(false);
                    send_btn_img.set_sensitive(true);
                    av_img.set_waiting(false);
                    av_dock_img.set_waiting(false);
                    let latest_cfg = SolarConfig::load();
                    match res {
                        Ok(Ok(item)) => {
                            let caption = if ui_lang().is_tr() {
                                format!(
                                    "Görsel oluşturuldu ({} · {}).",
                                    item.style_label, item.backend_used
                                )
                            } else {
                                format!(
                                    "Image generated ({} · {}).",
                                    item.style_label, item.backend_used
                                )
                            };
                            let backend_tag = item.backend_used.clone();
                            let _ = st_img.borrow_mut().append_message(
                                ChatMessage {
                                    role: ChatRole::Assistant,
                                    content: caption,
                                    timestamp: chrono::Local::now().to_rfc3339(),
                                    speaker_name: format!(
                                        "{} · {}",
                                        latest_cfg.omnibar.effective_companion_name(),
                                        backend_tag
                                    ),
                                    character_id: latest_cfg.omnibar.active_character(),
                                    model_tag: backend_tag,
                                    suggested_actions: Vec::new(),
                                    thinking_text: String::new(),
                                    file_proposals: Vec::new(),
                                    web_links: Vec::new(),
                                    command_proposals: Vec::new(),
                                    tool_steps: Vec::new(),
                                    plan_cards: Vec::new(),
                                    subagent_steps: Vec::new(),
                                    generated_images: vec![item],
                                    attached_image_count: 0,
                                    changed_files: Vec::new(),
                                    grill_cards: Vec::new(),
                                    character_learnings: Vec::new(),
                                    duration_secs: 0,
                                    cyber_findings: Vec::new(),
                                    cyber_audit_summary: String::new(),
                                    cyber_evidence_count: 0,
                                },
                                latest_cfg.omnibar.ai_persist_chat,
                            );
                            av_img.pulse_temporary_expression(CompanionExpression::Happy, 2500);
                            av_dock_img
                                .pulse_temporary_expression(CompanionExpression::Happy, 2500);
                            cloud_img.pulse(
                                t("Görsel hazır", "Image ready"),
                                FluidCloudTone::Success,
                                false,
                            );
                            vs_img.notify_handoff_ready(Some(t(
                                "Sohbette görüntüle (görsel hazır)",
                                "View in Chat (image ready)",
                            )));
                            let _ = vs_img.on_assistant_reply_ready(
                                &latest_cfg.omnibar.effective_companion_name(),
                                t("Görsel hazır, sohbet penceresinde görüntüleyebilirsin.", "Image ready, you can view it in the chat window."),
                                true,
                            );
                        }
                        Ok(Err(err)) => {
                            let _ = st_img.borrow_mut().append_message(
                                ChatMessage {
                                    role: ChatRole::SystemNote,
                                    content: format!("{}: {}", t("Görsel hatası", "Image error"), err),
                                    timestamp: chrono::Local::now().to_rfc3339(),
                                    speaker_name: latest_cfg.omnibar.effective_companion_name(),
                                    character_id: latest_cfg.omnibar.active_character(),
                                    model_tag: String::new(),
                                    suggested_actions: Vec::new(),
                                    thinking_text: String::new(),
                                    file_proposals: Vec::new(),
                                    web_links: Vec::new(),
                                    command_proposals: Vec::new(),
                                    tool_steps: Vec::new(),
                                    plan_cards: Vec::new(),
                                    subagent_steps: Vec::new(),
                                    generated_images: Vec::new(),
                                    attached_image_count: 0,
                                    changed_files: Vec::new(),
                                    grill_cards: Vec::new(),
                                    character_learnings: Vec::new(),
                                    duration_secs: 0,
                                    cyber_findings: Vec::new(),
                                    cyber_audit_summary: String::new(),
                                    cyber_evidence_count: 0,
                                },
                                latest_cfg.omnibar.ai_persist_chat,
                            );
                            av_img.pulse_temporary_expression(CompanionExpression::Confused, 2500);
                            av_dock_img
                                .pulse_temporary_expression(CompanionExpression::Confused, 2500);
                            cloud_img.pulse(
                                t("Görsel üretilemedi", "Image generation failed"),
                                FluidCloudTone::Warning,
                                false,
                            );
                        }
                        Err(_) => {}
                    }
                    refresh_img();
                    reb_sb_img();
                });
                return;
            }

            let dispatch_cyber_async = |cyber_cfg: OmnibarConfig,
                                        cyber_secrets: BlazeAiSecrets,
                                        mem_snap: Vec<MemoryFact>,
                                        hist_snap: Vec<ChatMessage>,
                                        prompt_for_model: String,
                                        session_id: String,
                                        is_squad: bool,
                                        speaker_title: String,
                                        lead_char: Option<CompanionCharacter>| {
                sending_rc.set(true);
                send_b.set_sensitive(false);
                av.set_waiting(true);
                av_dock.set_waiting(true);
                av_dock.set_idle_gaze(0.86, 0.20);
                let initial_phase = if is_squad {
                    t(
                        "Siber Güvenlik Takımı kanıt topluyor...",
                        "Cyber Security Squad collecting evidence...",
                    )
                } else {
                    t(
                        "Siber Güvenlik Denetim Motoru çalışıyor...",
                        "Cyber Security Audit Engine running...",
                    )
                };
                live_p_d.start_turn(&speaker_title, initial_phase);
                refresh_c();
                reb_sb();
                cloud_c.pulse(initial_phase, FluidCloudTone::Info, false);

                let (live_tx, live_rx) = async_channel::unbounded::<LiveTurnEvent>();
                let (done_tx, done_rx) =
                    async_channel::bounded::<Result<CyberTurnOutcome, String>>(1);
                std::thread::spawn(move || {
                    let res = dispatch_cyber_studio_turn(
                        &cyber_cfg,
                        &cyber_secrets,
                        &mem_snap,
                        &hist_snap,
                        &prompt_for_model,
                        &session_id,
                        is_squad,
                        None,
                        Some(&live_tx),
                    );
                    drop(live_tx);
                    let _ = done_tx.send_blocking(res);
                });

                let st_done = st_rc.clone();
                let sending_done = sending_rc.clone();
                let send_b_done = send_b.clone();
                let av_done = av.clone();
                let av_dock_done = av_dock.clone();
                let refresh_done = refresh_c.clone();
                let reb_sb_done = reb_sb.clone();
                let rebuild_mem_done = rebuild_mem.clone();
                let cloud_done = cloud_c.clone();
                let spk_done = spk_d.clone();
                let stop_b_done = stop_b_d.clone();
                let vs_done = vs_d.clone();
                let live_p_done = live_p_d.clone();
                let diff_dr_done = diff_dr_d.clone();
                let bg_dr_done = bg_dr_d.clone();

                glib::spawn_future_local(async move {
                    while let Ok(ev) = live_rx.recv().await {
                        match ev {
                            LiveTurnEvent::FileChanged(ref diff) => {
                                diff_dr_done.record_diff(diff.clone());
                            }
                            LiveTurnEvent::BgTaskUpdated(ref snap) => {
                                bg_dr_done.on_task_snapshot(snap);
                            }
                            LiveTurnEvent::Completed(_) => {}
                            other => live_p_done.apply_event(&other),
                        }
                    }
                    let outcome = done_rx.recv().await.map_err(|_| ());
                    live_p_done.finish_turn();
                    sending_done.set(false);
                    send_b_done.set_sensitive(true);
                    av_done.set_waiting(false);
                    av_dock_done.set_waiting(false);

                    let latest_cfg = SolarConfig::load();
                    match outcome {
                        Ok(Ok(cyber_out)) => {
                            let (cleaned_reply, grill_cards) =
                                extract_grill_cards_from_reply(&cyber_out.reply);
                            let final_reply = if cleaned_reply.trim().is_empty() {
                                cyber_out.audit_summary.clone()
                            } else {
                                cleaned_reply
                            };
                            let findings_len = cyber_out.findings.len();
                            let poc_len = cyber_out.proposed_pocs.len();
                            let has_rich =
                                findings_len > 0 || poc_len > 0 || !grill_cards.is_empty();
                            let speak_copy = final_reply.clone();
                            let speaker_for_voice = speaker_title.clone();
                            {
                                let _ = st_done.borrow_mut().append_message(
                                    ChatMessage {
                                        role: ChatRole::Assistant,
                                        content: final_reply,
                                        timestamp: chrono::Local::now().to_rfc3339(),
                                        speaker_name: speaker_title,
                                        character_id: lead_char
                                            .or_else(|| latest_cfg.omnibar.active_character()),
                                        model_tag: latest_cfg.omnibar.effective_ai_model(),
                                        grill_cards,
                                        cyber_findings: cyber_out.findings,
                                        cyber_audit_summary: cyber_out.audit_summary,
                                        cyber_evidence_count: cyber_out.evidence_count,
                                        ..ChatMessage::default()
                                    },
                                    latest_cfg.omnibar.ai_persist_chat,
                                );
                            }
                            rebuild_mem_done();
                            av_done.pulse_temporary_expression(CompanionExpression::Happy, 2500);
                            av_dock_done
                                .pulse_temporary_expression(CompanionExpression::Happy, 2500);
                            av_dock_done.set_idle_gaze(0.75, 0.42);
                            let status_txt = if ui_lang().is_tr() {
                                if poc_len > 0 {
                                    format!(
                                        "Siber denetim hazır · {} bulgu · {} VM PoC onayı",
                                        findings_len, poc_len
                                    )
                                } else {
                                    format!("Siber denetim hazır · {} bulgu", findings_len)
                                }
                            } else if poc_len > 0 {
                                format!(
                                    "Cyber audit ready · {} findings · {} VM PoC approvals",
                                    findings_len, poc_len
                                )
                            } else {
                                format!("Cyber audit ready · {} findings", findings_len)
                            };
                            cloud_done.pulse(&status_txt, FluidCloudTone::Success, false);

                            let voice_handled = vs_done.on_assistant_reply_ready(
                                &speaker_for_voice,
                                &speak_copy,
                                has_rich,
                            );
                            if !voice_handled
                                && latest_cfg.omnibar.ai_voice_tts_auto
                                && !speak_copy.trim().is_empty()
                            {
                                let (stx, srx) = async_channel::bounded::<()>(1);
                                if spk_done
                                    .speak_async(
                                        speak_copy,
                                        latest_cfg.omnibar.effective_tts_voice(),
                                        move || {
                                            let _ = stx.send_blocking(());
                                        },
                                    )
                                    .is_ok()
                                {
                                    stop_b_done.set_visible(true);
                                    let sb_c = stop_b_done.clone();
                                    glib::spawn_future_local(async move {
                                        let _ = srx.recv().await;
                                        sb_c.set_visible(false);
                                    });
                                }
                            }
                        }
                        Ok(Err(err_msg)) => {
                            vs_done.on_error(&err_msg);
                            let _ = st_done.borrow_mut().append_message(
                                ChatMessage {
                                    role: ChatRole::SystemNote,
                                    content: format!("{}: {}", t("Hata", "Error"), err_msg),
                                    timestamp: chrono::Local::now().to_rfc3339(),
                                    speaker_name: speaker_title,
                                    character_id: lead_char
                                        .or_else(|| latest_cfg.omnibar.active_character()),
                                    ..ChatMessage::default()
                                },
                                latest_cfg.omnibar.ai_persist_chat,
                            );
                            av_done
                                .pulse_temporary_expression(CompanionExpression::Confused, 2500);
                            av_dock_done
                                .pulse_temporary_expression(CompanionExpression::Confused, 2500);
                            av_dock_done.set_idle_gaze(0.70, 0.35);
                            cloud_done.pulse(
                                t("Siber denetim hatası", "Cyber audit error"),
                                FluidCloudTone::Danger,
                                false,
                            );
                        }
                        Err(_) => {
                            av_done
                                .pulse_temporary_expression(CompanionExpression::Confused, 2500);
                            av_dock_done
                                .pulse_temporary_expression(CompanionExpression::Confused, 2500);
                        }
                    }
                    refresh_done();
                    reb_sb_done();
                });
            };

            // 2. Multi-Character / Multi-Model Group Chat Room dispatch (round-table + @mentions + Debate)
            let is_group_debate = prompt == "__BLAZE_GROUP_DEBATE__";
            let group_participants_now = st_rc.borrow().active_participants.clone();
            if group_participants_now.len() >= 2 {
                if cyber_studio_active {
                    let raw_chars: Vec<CompanionCharacter> =
                        group_participants_now.iter().map(|p| p.character).collect();
                    let eligible_chars = filter_cyber_group_characters(&raw_chars);
                    if eligible_chars.is_empty() {
                        cloud_c.pulse(
                            t(
                                "Siber Güvenlik Modunda yalnızca Persephone, Stolas ve Köz katılabilir",
                                "Only Persephone, Stolas, and Köz may participate in Cyber Security Mode",
                            ),
                            FluidCloudTone::Warning,
                            false,
                        );
                        return;
                    }
                }
                let attached_imgs: Vec<StagedImage> = imgs_d.borrow_mut().drain(..).collect();
                let attached_files: Vec<StagedTextFile> = files_d.borrow_mut().drain(..).collect();
                reb_strip_d();
                let vision_batch: Vec<VisionAttachment> =
                    attached_imgs.iter().map(|i| i.attachment.clone()).collect();
                let img_count = vision_batch.len();

                let effective_prompt = if is_group_debate {
                    t(
                        "Az önceki yanıtları birbirinizle tartışın ve eksik/güçlü yönleri değerlendirin.",
                        "Discuss and cross-critique each other's previous answers concisely.",
                    )
                    .to_string()
                } else {
                    prompt.clone()
                };
                let mut model_prompt = effective_prompt.clone();
                for tf in &attached_files {
                    model_prompt.push_str(&format!(
                        "\n\n[{}: {}]\n{}",
                        t("Ekli Dosya", "Attached File"),
                        tf.display_name,
                        tf.content
                    ));
                }

                let (mut history_snapshot, mem_snapshot, cyber_session_id) = {
                    let mut st = st_rc.borrow_mut();
                    if !is_group_debate {
                        if cfg.omnibar.ai_local_memory_enabled {
                            for auto_fact in extract_implicit_personal_facts(&prompt) {
                                let _ = st.add_memory_fact(&auto_fact);
                            }
                        }
                        let _ = st.append_message(
                            ChatMessage {
                                role: ChatRole::User,
                                content: effective_prompt.clone(),
                                timestamp: chrono::Local::now().to_rfc3339(),
                                speaker_name: t("Sen", "You").to_string(),
                                character_id: None,
                                model_tag: String::new(),
                                suggested_actions: Vec::new(),
                                thinking_text: String::new(),
                                file_proposals: Vec::new(),
                                web_links: Vec::new(),
                                command_proposals: Vec::new(),
                                tool_steps: Vec::new(),
                                plan_cards: Vec::new(),
                                subagent_steps: Vec::new(),
                                generated_images: Vec::new(),
                                attached_image_count: if cyber_studio_active { 0 } else { img_count },
                                changed_files: Vec::new(),
                                grill_cards: Vec::new(),
                                character_learnings: Vec::new(),
                                duration_secs: 0,
                                cyber_findings: Vec::new(),
                                cyber_audit_summary: String::new(),
                                cyber_evidence_count: 0,
                            },
                            cfg.omnibar.ai_persist_chat,
                        );
                    }
                    (
                        st.messages.clone(),
                        st.memory_facts.clone(),
                        st.active_session_id.clone(),
                    )
                };
                if !attached_files.is_empty() {
                    if let Some(last_u) = history_snapshot.last_mut() {
                        last_u.content = model_prompt.clone();
                    }
                }

                if cyber_studio_active {
                    if img_count > 0 {
                        let _ = st_rc.borrow_mut().append_message(
                            ChatMessage {
                                role: ChatRole::SystemNote,
                                content: cyber_image_attachments_ignored_notice().to_string(),
                                timestamp: chrono::Local::now().to_rfc3339(),
                                speaker_name: cfg.omnibar.effective_companion_name(),
                                character_id: cfg.omnibar.active_character(),
                                ..ChatMessage::default()
                            },
                            cfg.omnibar.ai_persist_chat,
                        );
                    }
                    let raw_chars: Vec<CompanionCharacter> =
                        group_participants_now.iter().map(|p| p.character).collect();
                    if let Some(cyber_plan) =
                        resolve_cyber_group_dispatch_plan(&cfg.omnibar, &raw_chars)
                    {
                        dispatch_cyber_async(
                            cyber_plan.cfg,
                            secrets.clone(),
                            mem_snapshot,
                            history_snapshot,
                            model_prompt,
                            cyber_session_id,
                            cyber_plan.is_squad,
                            cyber_plan.speaker_title,
                            Some(cyber_plan.lead_char),
                        );
                        if img_count > 0 {
                            cloud_c.pulse(
                                cyber_image_attachments_ignored_notice(),
                                FluidCloudTone::Info,
                                false,
                            );
                        }
                    }
                    return;
                }

                let targets = if is_group_debate {
                    group_participants_now.clone()
                } else {
                    resolve_group_turn_targets(&effective_prompt, &group_participants_now)
                };

                enum GroupTurnEvent {
                    Started(ChatParticipant),
                    Replied(ChatMessage, Vec<String>),
                    Failed(String, String),
                    Finished,
                }

                sending_rc.set(true);
                send_b.set_sensitive(false);
                av.set_waiting(true);
                av_dock.set_waiting(true);
                refresh_c();
                reb_sb();

                let (tx, rx) = async_channel::unbounded::<GroupTurnEvent>();
                let base_omnibar = cfg.omnibar.clone();
                let all_p_bg = group_participants_now.clone();
                let prompt_bg = effective_prompt.clone();
                std::thread::spawn(move || {
                    // Check if local Ollama models differ between participants so VRAM guard applies
                    let local_models: Vec<String> = targets
                        .iter()
                        .filter(|p| p.provider.unwrap_or(base_omnibar.ai_provider) == BlazeAiProvider::Ollama)
                        .map(|p| {
                            if p.model.trim().is_empty() {
                                base_omnibar.effective_ai_model()
                            } else {
                                p.model.trim().to_string()
                            }
                        })
                        .collect();
                    let swaps_local = local_models.len() >= 2
                        && local_models.iter().any(|m| m != &local_models[0]);

                    let mut rolling_history = history_snapshot;
                    for p in &targets {
                        let _ = tx.send_blocking(GroupTurnEvent::Started(p.clone()));
                        match send_group_participant_turn(
                            &base_omnibar,
                            &secrets,
                            &mem_snapshot,
                            &rolling_history,
                            &prompt_bg,
                            &vision_batch,
                            p,
                            &all_p_bg,
                            swaps_local,
                            is_group_debate,
                        ) {
                            Ok((msg, facts)) => {
                                rolling_history.push(msg.clone());
                                let _ = tx.send_blocking(GroupTurnEvent::Replied(msg, facts));
                            }
                            Err(err) => {
                                let _ = tx.send_blocking(GroupTurnEvent::Failed(p.display_name(), err));
                            }
                        }
                    }
                    let _ = tx.send_blocking(GroupTurnEvent::Finished);
                });

                let st_done = st_rc.clone();
                let sending_done = sending_rc.clone();
                let send_b_done = send_b.clone();
                let av_done = av.clone();
                let av_dock_done = av_dock.clone();
                let spk_rc_done = speaking_d.clone();
                let refresh_done = refresh_c.clone();
                let reb_sb_done = reb_sb.clone();
                let rebuild_mem_done = rebuild_mem.clone();
                let cloud_done = cloud_c.clone();

                glib::spawn_future_local(async move {
                    while let Ok(ev) = rx.recv().await {
                        let latest_cfg = SolarConfig::load();
                        match ev {
                            GroupTurnEvent::Started(p) => {
                                let pname = p.display_name();
                                *spk_rc_done.borrow_mut() = Some(p);
                                av_dock_done.set_waiting(true);
                                cloud_done.pulse(
                                    &if ui_lang().is_tr() {
                                        format!("{} yanıt hazırlıyor", pname)
                                    } else {
                                        format!("{} is responding", pname)
                                    },
                                    FluidCloudTone::Info,
                                    false,
                                );
                                refresh_done();
                            }
                            GroupTurnEvent::Replied(msg, facts) => {
                                {
                                    let mut st = st_done.borrow_mut();
                                    if latest_cfg.omnibar.ai_local_memory_enabled {
                                        for f in facts {
                                            let _ = st.add_memory_fact(&f);
                                        }
                                    }
                                    let _ = st.append_message(msg, latest_cfg.omnibar.ai_persist_chat);
                                }
                                rebuild_mem_done();
                                av_dock_done.pulse_temporary_expression(CompanionExpression::Happy, 1200);
                                refresh_done();
                                reb_sb_done();
                            }
                            GroupTurnEvent::Failed(name, err) => {
                                let _ = st_done.borrow_mut().append_message(
                                    ChatMessage {
                                        role: ChatRole::SystemNote,
                                        content: format!("{} · {}: {}", name, t("Hata", "Error"), err),
                                        timestamp: chrono::Local::now().to_rfc3339(),
                                        speaker_name: name,
                                        character_id: None,
                                        model_tag: String::new(),
                                        suggested_actions: Vec::new(),
                                        thinking_text: String::new(),
                                        file_proposals: Vec::new(),
                                        web_links: Vec::new(),
                                        command_proposals: Vec::new(),
                                        tool_steps: Vec::new(),
                                        plan_cards: Vec::new(),
                                        subagent_steps: Vec::new(),
                                        generated_images: Vec::new(),
                                        attached_image_count: 0,
                                        changed_files: Vec::new(),
                                        grill_cards: Vec::new(),
                                        character_learnings: Vec::new(),
                                        duration_secs: 0,
                                        cyber_findings: Vec::new(),
                                        cyber_audit_summary: String::new(),
                                        cyber_evidence_count: 0,
                                    },
                                    latest_cfg.omnibar.ai_persist_chat,
                                );
                                refresh_done();
                            }
                            GroupTurnEvent::Finished => {
                                *spk_rc_done.borrow_mut() = None;
                                sending_done.set(false);
                                send_b_done.set_sensitive(true);
                                av_done.set_waiting(false);
                                av_dock_done.set_waiting(false);
                                cloud_done.pulse(
                                    t("Grup turu tamamlandı", "Group round completed"),
                                    FluidCloudTone::Success,
                                    false,
                                );
                                refresh_done();
                                reb_sb_done();
                                break;
                            }
                        }
                    }
                });
                return;
            }
            if is_group_debate {
                return;
            }

            if cyber_studio_active {
                let attached_imgs: Vec<StagedImage> = imgs_d.borrow_mut().drain(..).collect();
                let attached_files: Vec<StagedTextFile> = files_d.borrow_mut().drain(..).collect();
                reb_strip_d();
                let img_count = attached_imgs.len();
                web_t_d.set_active(false);

                let mut model_prompt = prompt.clone();
                if !attached_files.is_empty() {
                    for tf in &attached_files {
                        model_prompt.push_str(&format!(
                            "\n\n[{}: {}]\n{}",
                            t("Ekli Dosya", "Attached File"),
                            tf.display_name,
                            tf.content
                        ));
                    }
                }
                let display_prompt = if !attached_files.is_empty() {
                    let names: Vec<&str> = attached_files
                        .iter()
                        .map(|f| f.display_name.as_str())
                        .collect();
                    format!(
                        "[{}: {}] {}",
                        t("Ekli dosya", "Attached file"),
                        names.join(", "),
                        prompt
                    )
                } else {
                    prompt.clone()
                };

                let (mut history_snapshot, mem_snapshot, active_session_id) = {
                    let mut st = st_rc.borrow_mut();
                    if cfg.omnibar.ai_local_memory_enabled {
                        for auto_fact in extract_implicit_personal_facts(&prompt) {
                            let _ = st.add_memory_fact(&auto_fact);
                        }
                    }
                    let _ = st.append_message(
                        ChatMessage {
                            role: ChatRole::User,
                            content: display_prompt,
                            timestamp: chrono::Local::now().to_rfc3339(),
                            speaker_name: t("Sen", "You").to_string(),
                            attached_image_count: 0,
                            ..ChatMessage::default()
                        },
                        cfg.omnibar.ai_persist_chat,
                    );
                    let hist_snap = st.messages.clone();
                    if img_count > 0 {
                        let _ = st.append_message(
                            ChatMessage {
                                role: ChatRole::SystemNote,
                                content: cyber_image_attachments_ignored_notice().to_string(),
                                timestamp: chrono::Local::now().to_rfc3339(),
                                speaker_name: cfg.omnibar.effective_companion_name(),
                                character_id: cfg.omnibar.active_character(),
                                ..ChatMessage::default()
                            },
                            cfg.omnibar.ai_persist_chat,
                        );
                    }
                    (
                        hist_snap,
                        st.memory_facts.clone(),
                        st.active_session_id.clone(),
                    )
                };
                if !attached_files.is_empty() {
                    if let Some(last_u) = history_snapshot.last_mut() {
                        last_u.content = model_prompt.clone();
                    }
                }

                let active_char = cfg.omnibar.active_character();
                let speaker_title = cfg.omnibar.effective_companion_name();
                dispatch_cyber_async(
                    cfg.omnibar.clone(),
                    secrets.clone(),
                    mem_snapshot,
                    history_snapshot,
                    model_prompt,
                    active_session_id,
                    false,
                    speaker_title,
                    active_char,
                );
                if img_count > 0 {
                    cloud_c.pulse(
                        cyber_image_attachments_ignored_notice(),
                        FluidCloudTone::Info,
                        false,
                    );
                }
                return;
            }

            // 3. Check automatic web search fallback immediately for non-Ollama empty keys
            if let AiDispatchMode::FallbackToWebSearch { url, engine } =
                resolve_dispatch_mode(&cfg.omnibar, &secrets, &prompt)
            {
                let _ = Command::new("xdg-open").arg(&url).spawn();
                let _ = st_rc.borrow_mut().append_message(
                    ChatMessage {
                        role: ChatRole::SystemNote,
                        content: if ui_lang().is_tr() {
                            format!(
                                "{} ile web'de arandı (API anahtarı tanımlı değil): {}",
                                engine, prompt
                            )
                        } else {
                            format!(
                                "Searched the web with {} (no API key configured): {}",
                                engine, prompt
                            )
                        },
                        timestamp: chrono::Local::now().to_rfc3339(),
                        speaker_name: cfg.omnibar.effective_companion_name(),
                        character_id: cfg.omnibar.active_character(),
                        model_tag: String::new(),
                        suggested_actions: Vec::new(),
                        thinking_text: String::new(),
                        file_proposals: Vec::new(),
                        web_links: Vec::new(),
                        command_proposals: Vec::new(),
                        tool_steps: Vec::new(),
                        plan_cards: Vec::new(),
                        subagent_steps: Vec::new(),
                        generated_images: Vec::new(),
                        attached_image_count: 0,
                        changed_files: Vec::new(),
                        grill_cards: Vec::new(),
                        character_learnings: Vec::new(),
                        duration_secs: 0,
                        cyber_findings: Vec::new(),
                        cyber_audit_summary: String::new(),
                        cyber_evidence_count: 0,
                    },
                    cfg.omnibar.ai_persist_chat,
                );
                refresh_c();
                reb_sb();
                cloud_c.pulse(
                    &if ui_lang().is_tr() {
                        format!("{} ile açıldı", engine)
                    } else {
                        format!("Opened with {}", engine)
                    },
                    FluidCloudTone::Info,
                    false,
                );
                return;
            }

            let attached_imgs: Vec<StagedImage> = imgs_d.borrow_mut().drain(..).collect();
            let attached_files: Vec<StagedTextFile> = files_d.borrow_mut().drain(..).collect();
            reb_strip_d();
            let vision_batch: Vec<VisionAttachment> =
                attached_imgs.iter().map(|i| i.attachment.clone()).collect();
            let img_count = vision_batch.len();

            let force_web = web_t_d.is_active();
            web_t_d.set_active(false);

            let mut model_prompt = prompt.clone();
            if !attached_files.is_empty() {
                for tf in &attached_files {
                    model_prompt.push_str(&format!(
                        "\n\n[{}: {}]\n{}",
                        t("Ekli Dosya", "Attached File"),
                        tf.display_name,
                        tf.content
                    ));
                }
            }

            let display_prompt = if !attached_files.is_empty() {
                let names: Vec<&str> = attached_files
                    .iter()
                    .map(|f| f.display_name.as_str())
                    .collect();
                format!(
                    "[{}: {}] {}",
                    t("Ekli dosya", "Attached file"),
                    names.join(", "),
                    prompt
                )
            } else {
                prompt.clone()
            };

            // 3. Append user turn, capture implicit personal facts, & execute request off the GTK main thread
            let (mut history_snapshot, mem_snapshot, active_session_id) = {
                let mut st = st_rc.borrow_mut();
                if cfg.omnibar.ai_local_memory_enabled {
                    for auto_fact in extract_implicit_personal_facts(&prompt) {
                        let _ = st.add_memory_fact(&auto_fact);
                    }
                }
                let _ = st.append_message(
                    ChatMessage {
                        role: ChatRole::User,
                        content: display_prompt,
                        timestamp: chrono::Local::now().to_rfc3339(),
                        speaker_name: t("Sen", "You").to_string(),
                        character_id: None,
                        model_tag: String::new(),
                        suggested_actions: Vec::new(),
                        thinking_text: String::new(),
                        file_proposals: Vec::new(),
                        web_links: Vec::new(),
                        command_proposals: Vec::new(),
                        tool_steps: Vec::new(),
                        plan_cards: Vec::new(),
                        subagent_steps: Vec::new(),
                        generated_images: Vec::new(),
                        attached_image_count: img_count,
                        changed_files: Vec::new(),
                        grill_cards: Vec::new(),
                        character_learnings: Vec::new(),
                        duration_secs: 0,
                        cyber_findings: Vec::new(),
                        cyber_audit_summary: String::new(),
                        cyber_evidence_count: 0,
                    },
                    cfg.omnibar.ai_persist_chat,
                );
                (
                    st.messages.clone(),
                    st.memory_facts.clone(),
                    st.active_session_id.clone(),
                )
            };
            // Ensure full attached file content reaches the LLM on the latest user turn
            if !attached_files.is_empty() {
                if let Some(last_u) = history_snapshot.last_mut() {
                    last_u.content = model_prompt.clone();
                }
            }

            sending_rc.set(true);
            send_b.set_sensitive(false);
            av.set_waiting(true);
            av_dock.set_waiting(true);
            av_dock.set_idle_gaze(0.86, 0.20);
            let initial_phase = if prompt.starts_with("/browser") {
                t("Chrome CDP ile inceleniyor...", "Inspecting with Chrome CDP...")
            } else if prompt.starts_with("/plan") {
                t(
                    "Salt-okunur uygulama planı hazırlanıyor...",
                    "Preparing read-only implementation plan...",
                )
            } else if prompt.starts_with("/grill-me") {
                t(
                    "Netleştirme soruları hazırlanıyor...",
                    "Preparing clarification questions...",
                )
            } else if force_web {
                t(
                    "Web araştırılıyor ve yanıt hazırlanıyor...",
                    "Searching the web and preparing reply...",
                )
            } else {
                t("Çalışıyor...", "Working...")
            };
            live_p_d.start_turn(&cfg.omnibar.effective_companion_name(), initial_phase);
            refresh_c();
            reb_sb();
            cloud_c.pulse(initial_phase, FluidCloudTone::Info, false);

            let (tx, rx) = async_channel::unbounded::<LiveTurnEvent>();
            let omnibar_cfg = cfg.omnibar.clone();
            let prompt_clone = prompt.clone();
            std::thread::spawn(move || {
                let res = send_chat_completion_with_session_streaming(
                    &omnibar_cfg,
                    &secrets,
                    &mem_snapshot,
                    &history_snapshot,
                    &prompt_clone,
                    &vision_batch,
                    force_web,
                    &active_session_id,
                    None,
                    Some(tx.clone()),
                );
                let _ = tx.send_blocking(LiveTurnEvent::Completed(res));
            });

            let st_done = st_rc.clone();
            let sending_done = sending_rc.clone();
            let send_b_done = send_b.clone();
            let av_done = av.clone();
            let av_dock_done = av_dock.clone();
            let refresh_done = refresh_c.clone();
            let reb_sb_done = reb_sb.clone();
            let rebuild_mem_done = rebuild_mem.clone();
            let cloud_done = cloud_c.clone();
            let spk_done = spk_d.clone();
            let stop_b_done = stop_b_d.clone();
            let vs_done = vs_d.clone();
            let live_p_done = live_p_d.clone();
            let diff_dr_done = diff_dr_d.clone();
            let bg_dr_done = bg_dr_d.clone();

            glib::spawn_future_local(async move {
                let mut final_outcome: Option<Result<ChatCompletionOutcome, String>> = None;
                while let Ok(ev) = rx.recv().await {
                    match ev {
                        LiveTurnEvent::Completed(res) => {
                            final_outcome = Some(res);
                            break;
                        }
                        LiveTurnEvent::FileChanged(ref diff) => {
                            diff_dr_done.record_diff(diff.clone());
                        }
                        LiveTurnEvent::BgTaskUpdated(ref snap) => {
                            bg_dr_done.on_task_snapshot(snap);
                        }
                        other => {
                            live_p_done.apply_event(&other);
                        }
                    }
                }
                live_p_done.finish_turn();
                sending_done.set(false);
                send_b_done.set_sensitive(true);
                av_done.set_waiting(false);
                av_dock_done.set_waiting(false);

                let latest_cfg = SolarConfig::load();
                let outcome = final_outcome.ok_or(());
                match outcome {
                    Ok(Ok(ChatCompletionOutcome::FallbackToWebSearch { url, engine })) => {
                        let _ = Command::new("xdg-open").arg(&url).spawn();
                        let _ = st_done.borrow_mut().append_message(
                            ChatMessage {
                                role: ChatRole::SystemNote,
                                content: if ui_lang().is_tr() {
                                    format!(
                                        "Yerel Ollama kapalı; {} ile web araması açıldı",
                                        engine
                                    )
                                } else {
                                    format!(
                                        "Local Ollama is offline; opened web search with {}",
                                        engine
                                    )
                                },
                                timestamp: chrono::Local::now().to_rfc3339(),
                                speaker_name: latest_cfg.omnibar.effective_companion_name(),
                                character_id: latest_cfg.omnibar.active_character(),
                                model_tag: String::new(),
                                suggested_actions: Vec::new(),
                                thinking_text: String::new(),
                                file_proposals: Vec::new(),
                                web_links: Vec::new(),
                                command_proposals: Vec::new(),
                                tool_steps: Vec::new(),
                                plan_cards: Vec::new(),
                                subagent_steps: Vec::new(),
                                generated_images: Vec::new(),
                                attached_image_count: 0,
                                changed_files: Vec::new(),
                                grill_cards: Vec::new(),
                                character_learnings: Vec::new(),
                                duration_secs: 0,
                                cyber_findings: Vec::new(),
                                cyber_audit_summary: String::new(),
                                cyber_evidence_count: 0,
                            },
                            latest_cfg.omnibar.ai_persist_chat,
                        );
                        av_done.pulse_temporary_expression(CompanionExpression::Confused, 2500);
                        cloud_done.pulse(
                            &if ui_lang().is_tr() {
                                format!("{} ile açıldı", engine)
                            } else {
                                format!("Opened with {}", engine)
                            },
                            FluidCloudTone::Warning,
                            false,
                        );
                    }
                    Ok(Ok(ChatCompletionOutcome::Reply {
                        cleaned_text,
                        thinking_text,
                        extracted_facts,
                        suggested_actions,
                        file_proposals,
                        web_links,
                        command_proposals,
                        tool_steps,
                        plan_cards,
                        subagent_steps,
                        changed_files,
                        grill_cards,
                        character_learnings,
                        duration_secs,
                        brain_badge,
                        upgraded_model,
                        fallback_model_used,
                        ..
                    })) => {
                        if let Some(new_model) = upgraded_model {
                            let _ = SolarConfig::update(|c| {
                                if c.omnibar.ai_provider == BlazeAiProvider::Gemini {
                                    c.omnibar.ai_model = new_model.clone();
                                }
                            });
                        }
                        for d in &changed_files {
                            diff_dr_done.record_diff(d.clone());
                        }
                        bg_dr_done.refresh_from_registry();
                        let speaker_badge = if let Some(ref fb) = fallback_model_used {
                            format!(
                                "{} · {} ({})",
                                latest_cfg.omnibar.effective_companion_name(),
                                fb,
                                t("yoğunluk yedeği", "load fallback")
                            )
                        } else if !brain_badge.trim().is_empty() {
                            format!(
                                "{} · {}",
                                latest_cfg.omnibar.effective_companion_name(),
                                brain_badge
                            )
                        } else {
                            latest_cfg.omnibar.effective_companion_name()
                        };
                        let has_rich_artifacts = !file_proposals.is_empty()
                            || !command_proposals.is_empty()
                            || !plan_cards.is_empty()
                            || !grill_cards.is_empty()
                            || !changed_files.is_empty();
                        let speaker_for_voice = latest_cfg.omnibar.effective_companion_name();
                        let speak_copy = cleaned_text.clone();
                        {
                            let mut st = st_done.borrow_mut();
                            if latest_cfg.omnibar.ai_local_memory_enabled {
                                for f in extracted_facts {
                                    let _ = st.add_memory_fact(&f);
                                }
                            }
                            let _ = st.append_message(
                                ChatMessage {
                                    role: ChatRole::Assistant,
                                    content: cleaned_text,
                                    timestamp: chrono::Local::now().to_rfc3339(),
                                    speaker_name: speaker_badge,
                                    character_id: latest_cfg.omnibar.active_character(),
                                    model_tag: latest_cfg.omnibar.effective_ai_model(),
                                    suggested_actions,
                                    thinking_text,
                                    file_proposals,
                                    web_links,
                                    command_proposals,
                                    tool_steps,
                                    plan_cards,
                                    subagent_steps,
                                    generated_images: Vec::new(),
                                    attached_image_count: 0,
                                    changed_files,
                                    grill_cards,
                                    character_learnings,
                                    duration_secs,
                                    cyber_findings: Vec::new(),
                                    cyber_audit_summary: String::new(),
                                    cyber_evidence_count: 0,
                                },
                                latest_cfg.omnibar.ai_persist_chat,
                            );
                        }
                        rebuild_mem_done();
                        av_done.pulse_temporary_expression(CompanionExpression::Happy, 2500);
                        av_dock_done.pulse_temporary_expression(CompanionExpression::Happy, 2500);
                        av_dock_done.set_idle_gaze(0.75, 0.42);
                        cloud_done.pulse(
                            t("Yanıt hazır", "Reply ready"),
                            FluidCloudTone::Success,
                            false,
                        );

                        let voice_stage_handled = vs_done.on_assistant_reply_ready(
                            &speaker_for_voice,
                            &speak_copy,
                            has_rich_artifacts,
                        );

                        if !voice_stage_handled
                            && latest_cfg.omnibar.ai_voice_tts_auto
                            && !speak_copy.trim().is_empty()
                        {
                            let (stx, srx) = async_channel::bounded::<()>(1);
                            if spk_done
                                .speak_async(
                                    speak_copy,
                                    latest_cfg.omnibar.effective_tts_voice(),
                                    move || {
                                        let _ = stx.send_blocking(());
                                    },
                                )
                                .is_ok()
                            {
                                stop_b_done.set_visible(true);
                                let sb_c = stop_b_done.clone();
                                glib::spawn_future_local(async move {
                                    let _ = srx.recv().await;
                                    sb_c.set_visible(false);
                                });
                            }
                        }
                    }
                    Ok(Err(err_msg)) => {
                        vs_done.on_error(&err_msg);
                        let _ = st_done.borrow_mut().append_message(
                            ChatMessage {
                                role: ChatRole::SystemNote,
                                content: format!("{}: {}", t("Hata", "Error"), err_msg),
                                timestamp: chrono::Local::now().to_rfc3339(),
                                speaker_name: latest_cfg.omnibar.effective_companion_name(),
                                character_id: latest_cfg.omnibar.active_character(),
                                model_tag: String::new(),
                                suggested_actions: Vec::new(),
                                thinking_text: String::new(),
                                file_proposals: Vec::new(),
                                web_links: Vec::new(),
                                command_proposals: Vec::new(),
                                tool_steps: Vec::new(),
                                plan_cards: Vec::new(),
                                subagent_steps: Vec::new(),
                                generated_images: Vec::new(),
                                attached_image_count: 0,
                                changed_files: Vec::new(),
                                grill_cards: Vec::new(),
                                character_learnings: Vec::new(),
                                duration_secs: 0,
                                cyber_findings: Vec::new(),
                                cyber_audit_summary: String::new(),
                                cyber_evidence_count: 0,
                            },
                            latest_cfg.omnibar.ai_persist_chat,
                        );
                        av_done.pulse_temporary_expression(CompanionExpression::Confused, 2500);
                        av_dock_done.pulse_temporary_expression(CompanionExpression::Confused, 2500);
                        av_dock_done.set_idle_gaze(0.70, 0.35);
                        cloud_done.pulse(
                            t("Bağlantı hatası", "Connection error"),
                            FluidCloudTone::Danger,
                            false,
                        );
                    }
                    Err(_) => {
                        av_done.pulse_temporary_expression(CompanionExpression::Confused, 2500);
                        av_dock_done.pulse_temporary_expression(CompanionExpression::Confused, 2500);
                    }
                }
                refresh_done();
                reb_sb_done();
            });
        })
    };
    *dispatch_slot.borrow_mut() = Some(dispatch_blazeai_prompt.clone());

    // Push-to-talk / click-to-talk microphone handler (PipeWire pw-record -> whisper-cli + Barge-in)
    {
        let rec_rc = active_recording.clone();
        let spk_m = voice_speaker.clone();
        let stop_b_m = stop_speak_btn.clone();
        let dispatch_m = dispatch_blazeai_prompt.clone();
        let cloud_m = fluid_cloud.clone();
        let av_m = avatar.clone();
        mic_btn.connect_clicked(move |btn| {
            // Barge-in: halt active TTS immediately when microphone is pressed
            spk_m.stop();
            stop_b_m.set_visible(false);

            let maybe_rec = rec_rc.borrow_mut().take();
            if let Some(rec) = maybe_rec {
                btn.remove_css_class("blazeai-mic-active");
                btn.set_sensitive(false);
                btn.set_child(Some(&build_symbolic_icon(
                    &["audio-input-microphone-symbolic"],
                    "omnibar-header-icon",
                )));
                cloud_m.pulse(
                    t("Ses çözülüyor...", "Transcribing audio..."),
                    FluidCloudTone::Info,
                    false,
                );
                let omnibar_cfg = SolarConfig::load().omnibar;
                let secrets = BlazeAiSecrets::load();
                let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
                std::thread::spawn(move || {
                    let _ = tx.send_blocking(rec.stop_and_transcribe_for_cfg(&omnibar_cfg, &secrets));
                });
                let btn_u = btn.clone();
                let disp_u = dispatch_m.clone();
                let cl_u = cloud_m.clone();
                glib::spawn_future_local(async move {
                    btn_u.set_sensitive(true);
                    match rx.recv().await {
                        Ok(Ok(transcript)) => {
                            cl_u.pulse(
                                t("Ses anlaşıldı", "Speech recognized"),
                                FluidCloudTone::Success,
                                false,
                            );
                            disp_u(transcript);
                        }
                        Ok(Err(err)) => {
                            cl_u.pulse(&truncate_chars(&err, 44), FluidCloudTone::Warning, false);
                        }
                        Err(_) => {}
                    }
                });
            } else {
                let cfg_check = SolarConfig::load().omnibar;
                if let Err(err) = crate::ai_privacy::ensure_ai_request_allowed(&cfg_check) {
                    cloud_m.pulse(&truncate_chars(&err, 52), FluidCloudTone::Warning, false);
                    return;
                }
                match ActiveRecording::start() {
                    Ok(rec) => {
                        *rec_rc.borrow_mut() = Some(rec);
                        btn.add_css_class("blazeai-mic-active");
                        btn.set_child(Some(&build_symbolic_icon(
                            &["media-playback-stop-symbolic"],
                            "omnibar-header-icon",
                        )));
                        av_m.pulse_temporary_expression(CompanionExpression::Curious, 3500);
                        cloud_m.pulse(
                            t(
                                "Dinliyorum (bitirmek için tekrar bas)",
                                "Listening (press again to finish)",
                            ),
                            FluidCloudTone::Info,
                            false,
                        );
                    }
                    Err(err) => {
                        cloud_m.pulse(&truncate_chars(&err, 44), FluidCloudTone::Danger, false);
                    }
                }
            }
        });
    }

    {
        let b_entry = blazeai_entry.clone();
        let dispatch = dispatch_blazeai_prompt.clone();
        let imgs_s = staged_images.clone();
        let files_s = staged_files.clone();
        send_btn.connect_clicked(move |_| {
            let txt = b_entry.text().to_string();
            let has_att = !imgs_s.borrow().is_empty() || !files_s.borrow().is_empty();
            if !txt.trim().is_empty() || has_att {
                b_entry.set_text("");
                dispatch(txt);
            }
        });
    }
    {
        let dispatch = dispatch_blazeai_prompt.clone();
        let imgs_s = staged_images.clone();
        let files_s = staged_files.clone();
        blazeai_entry.connect_activate(move |e| {
            if SolarConfig::load().omnibar.ai_send_with_ctrl_enter {
                return;
            }
            let txt = e.text().to_string();
            let has_att = !imgs_s.borrow().is_empty() || !files_s.borrow().is_empty();
            if !txt.trim().is_empty() || has_att {
                e.set_text("");
                dispatch(txt);
            }
        });
    }
    {
        let ctrl_enter_ctrl = EventControllerKey::new();
        ctrl_enter_ctrl.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let b_entry = blazeai_entry.clone();
        let dispatch = dispatch_blazeai_prompt.clone();
        let imgs_s = staged_images.clone();
        let files_s = staged_files.clone();
        ctrl_enter_ctrl.connect_key_pressed(move |_ctrl, key, _code, modifier| {
            let is_ctrl_enter = modifier.contains(gdk::ModifierType::CONTROL_MASK)
                && matches!(key, gdk::Key::Return | gdk::Key::KP_Enter);
            if is_ctrl_enter {
                let txt = b_entry.text().to_string();
                let has_att = !imgs_s.borrow().is_empty() || !files_s.borrow().is_empty();
                if !txt.trim().is_empty() || has_att {
                    b_entry.set_text("");
                    dispatch(txt);
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        blazeai_entry.add_controller(ctrl_enter_ctrl);
    }

    // Sidebar toggle button (expand/collapse left panel 1040x520 <-> 680x492)
    {
        let frame_t = studio_canvas_frame.clone();
        let root_t = window_vbox.clone();
        let win_t = window.downgrade();
        let ent_focus = entry.clone();
        toggle_panel_btn.connect_clicked(move |_| {
            let next_open = !frame_t.is_visible();
            frame_t.set_visible(next_open);
            let (w, h) = window_dimensions_for_panel_state(next_open);
            root_t.set_size_request(w, h);
            if let Some(win) = win_t.upgrade() {
                win.set_default_size(w, h);
            }
            let _ = SolarConfig::update(|c| {
                c.omnibar.companion_panel_open = next_open;
            });
            if !next_open {
                ent_focus.grab_focus();
            }
        });
    }

    // Window-wide mouse motion tracking for companion eye gaze (Classic + TopBar + Hero + Docked Chat Avatar)
    let motion_ctrl = EventControllerMotion::new();
    {
        let av = avatar.clone();
        let av_top = top_mini_avatar.clone();
        let av_dock = docked_chat_avatar.clone();
        let av_hero = hero_avatar_slot.clone();
        motion_ctrl.connect_motion(move |_, x, y| {
            av.update_pointer(x, y);
            av_top.update_pointer(x, y);
            av_dock.update_pointer(x, y);
            if let Some(ref hero) = *av_hero.borrow() {
                hero.update_pointer(x, y);
            }
        });
    }
    {
        let av = avatar.clone();
        let av_top = top_mini_avatar.clone();
        let av_dock = docked_chat_avatar.clone();
        let av_hero = hero_avatar_slot.clone();
        motion_ctrl.connect_leave(move |_| {
            av.clear_pointer();
            av_top.clear_pointer();
            av_dock.clear_pointer();
            if let Some(ref hero) = *av_hero.borrow() {
                hero.clear_pointer();
            }
        });
    }
    window.add_controller(motion_ctrl);

    // =========================================================================
    // RIGHT LAUNCHER LOGIC + CAPTURE KEY CONTROLLER
    // =========================================================================
    let cached_apps = Arc::new(scan_desktop_applications());
    let current_items: Arc<Mutex<Vec<OmnibarItem>>> = Arc::new(Mutex::new(Vec::new()));

    let activate_omnibar_item = {
        let win_act = window.downgrade();
        let loop_act = main_loop.clone();
        let dispatch_ai = dispatch_blazeai_prompt.clone();
        Rc::new(move |item: &OmnibarItem| {
            if let OmnibarItemType::AiQuery(q) = &item.item_type {
                let _ = crate::delight::play_acoustic_feedback("click");
                dispatch_ai(q.clone());
                return;
            }
            execute_omnibar_item(item);
            let _ = std::fs::remove_file(omnibar_pid_file());
            if let Some(win) = win_act.upgrade() {
                win.close();
            }
            loop_act.quit();
        })
    };

    let key_controller = EventControllerKey::new();
    key_controller.set_propagation_phase(gtk4::PropagationPhase::Capture);
    {
        let list_weak = list_box.downgrade();
        let win_weak = window.downgrade();
        let items_ref = current_items.clone();
        let loop_action = main_loop.clone();
        let pop_cust = customizer_popover.clone();
        let pop_st_cust = studio_customizer_popover.clone();
        let pop_st_char = studio_character_popover.clone();
        let pop_st_mod = studio_model_popover.clone();
        let pop_mod = model_popover.clone();
        let pop_gear = gear_popover.clone();
        let pop_chats = chats_popover.clone();
        let pop_perm = perm_popover.clone();
        let pop_proj = project_popover.clone();
        let pop_att = attach_popover.clone();
        let pop_sug = suggest_popover.clone();
        let left_ref = studio_canvas_frame.clone();
        let right_entry = entry.clone();
        let left_entry = blazeai_entry.clone();
        let act_fn = activate_omnibar_item.clone();
        let spk_on_esc = voice_speaker.clone();
        let studio_flag = is_studio_mode.clone();
        let fs_flag_k = studio_fullscreen.clone();
        let tog_fs_k = toggle_studio_fullscreen.clone();
        let sw_studio = apply_studio_mode.clone();
        let open_pal = open_studio_palette.clone();
        let open_set = open_studio_settings_tab.clone();
        let sb_rev_k = studio_sidebar_revealer.clone();
        let sb_open_flag = studio_sidebar_open.clone();
        let reb_sb_k = rebuild_studio_sidebar.clone();
        let nav_k = navigate_studio_view.clone();
        let vs_k = voice_stage.clone();

        key_controller.connect_key_pressed(move |_ctrl, key, _code, modifier| {
            let has_ctrl = modifier.contains(gdk::ModifierType::CONTROL_MASK);
            let has_shift = modifier.contains(gdk::ModifierType::SHIFT_MASK);

            if key == gdk::Key::F11 && studio_flag.get() {
                tog_fs_k();
                return glib::Propagation::Stop;
            }

            if has_ctrl && has_shift && matches!(key, gdk::Key::e | gdk::Key::E) {
                sw_studio(!studio_flag.get());
                return glib::Propagation::Stop;
            }

            if has_ctrl && has_shift && matches!(key, gdk::Key::v | gdk::Key::V) {
                if !studio_flag.get() {
                    sw_studio(true);
                }
                nav_k(StudioViewId::Voice, true);
                return glib::Propagation::Stop;
            }

            // Spacebar in Voice Chat Stage triggers Start / Send / Barge-in directly
            if studio_flag.get()
                && !has_ctrl
                && !has_shift
                && key == gdk::Key::space
                && vs_k.is_stage_visible()
            {
                vs_k.trigger_primary_action();
                return glib::Propagation::Stop;
            }

            if studio_flag.get() && has_ctrl && !has_shift {
                match key {
                    gdk::Key::k | gdk::Key::K => {
                        open_pal();
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::comma => {
                        open_set("general");
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::b | gdk::Key::B => {
                        let next = !sb_open_flag.get();
                        sb_open_flag.set(next);
                        if next {
                            reb_sb_k();
                        }
                        sb_rev_k.set_reveal_child(next);
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::_1 => {
                        nav_k(StudioViewId::Workspace, true);
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::_2 => {
                        nav_k(StudioViewId::Voice, true);
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::_3 => {
                        nav_k(StudioViewId::Models, true);
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::_4 => {
                        nav_k(StudioViewId::Providers, true);
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::_5 => {
                        nav_k(StudioViewId::Usage, true);
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::_6 => {
                        nav_k(StudioViewId::Theme, true);
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::_7 => {
                        nav_k(StudioViewId::Agents, true);
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::_8 => {
                        nav_k(StudioViewId::Plugins, true);
                        return glib::Propagation::Stop;
                    }
                    _ => {}
                }
            }

            if key == gdk::Key::Escape {
                for pop in [
                    &pop_sug,
                    &pop_perm,
                    &pop_proj,
                    &pop_att,
                    &pop_chats,
                    &pop_cust,
                    &pop_st_cust,
                    &pop_st_char,
                    &pop_st_mod,
                    &pop_mod,
                    &pop_gear,
                ] {
                    if pop.is_visible() {
                        pop.popdown();
                        return glib::Propagation::Stop;
                    }
                }
                if studio_flag.get()
                    && (fs_flag_k.get()
                        || win_weak
                            .upgrade()
                            .is_some_and(|w| w.is_fullscreen()))
                {
                    tog_fs_k();
                    return glib::Propagation::Stop;
                }
                spk_on_esc.stop();
                let _ = std::fs::remove_file(omnibar_pid_file());
                if let Some(win) = win_weak.upgrade() {
                    win.close();
                }
                loop_action.quit();
                return glib::Propagation::Stop;
            }

            let any_popover_open = pop_cust.is_visible()
                || pop_st_cust.is_visible()
                || pop_st_char.is_visible()
                || pop_st_mod.is_visible()
                || pop_mod.is_visible()
                || pop_gear.is_visible()
                || pop_chats.is_visible()
                || pop_perm.is_visible()
                || pop_proj.is_visible()
                || pop_att.is_visible();
            if any_popover_open {
                return glib::Propagation::Proceed;
            }

            if key == gdk::Key::Tab || key == gdk::Key::ISO_Left_Tab {
                if !studio_flag.get() && left_ref.is_visible() {
                    if let Some(win) = win_weak.upgrade() {
                        if is_focus_within(&win, &left_entry) {
                            right_entry.grab_focus();
                        } else {
                            left_entry.grab_focus();
                        }
                        return glib::Propagation::Stop;
                    }
                }
                return glib::Propagation::Proceed;
            }

            // Do not hijack Up/Down/Return when user focus is inside the left BlazeAI pane or Studio mode
            if studio_flag.get() {
                return glib::Propagation::Proceed;
            }
            if let Some(win) = win_weak.upgrade() {
                if is_focus_within(&win, &left_ref) {
                    return glib::Propagation::Proceed;
                }
            }

            if key == gdk::Key::Down {
                if let Some(list) = list_weak.upgrade() {
                    let cur = list.selected_row().map(|r| r.index()).unwrap_or(-1);
                    if let Some(next_row) = list.row_at_index(cur + 1) {
                        list.select_row(Some(&next_row));
                    }
                }
                return glib::Propagation::Stop;
            }

            if key == gdk::Key::Up {
                if let Some(list) = list_weak.upgrade() {
                    let cur = list.selected_row().map(|r| r.index()).unwrap_or(0);
                    if cur > 0 {
                        if let Some(prev_row) = list.row_at_index(cur - 1) {
                            list.select_row(Some(&prev_row));
                        }
                    }
                }
                return glib::Propagation::Stop;
            }

            if key == gdk::Key::Return || key == gdk::Key::KP_Enter {
                let selected_idx = list_weak
                    .upgrade()
                    .and_then(|l| l.selected_row().map(|r| r.index()))
                    .unwrap_or(0);

                let item_opt = items_ref
                    .lock()
                    .ok()
                    .and_then(|items| items.get(selected_idx as usize).cloned());

                if let Some(item) = item_opt {
                    act_fn(&item);
                }
                return glib::Propagation::Stop;
            }

            glib::Propagation::Proceed
        });
    }
    window.add_controller(key_controller);

    // Right search entry activate handler
    {
        let items_act = current_items.clone();
        let list_act = list_box.downgrade();
        let act_fn = activate_omnibar_item.clone();
        entry.connect_activate(move |_| {
            let selected_idx = list_act
                .upgrade()
                .and_then(|l| l.selected_row().map(|r| r.index()))
                .unwrap_or(0);

            let item_opt = items_act
                .lock()
                .ok()
                .and_then(|items| items.get(selected_idx as usize).cloned());

            if let Some(item) = item_opt {
                act_fn(&item);
            }
        });
    }

    // ListBox row click handler
    {
        let items_row = current_items.clone();
        let act_fn = activate_omnibar_item.clone();
        list_box.connect_row_activated(move |_list, row| {
            let idx = row.index();
            let item_opt = items_row
                .lock()
                .ok()
                .and_then(|items| items.get(idx as usize).cloned());

            if let Some(item) = item_opt {
                act_fn(&item);
            }
        });
    }

    let list_clone = list_box.clone();
    let apps_clone = cached_apps.clone();
    let items_store = current_items.clone();
    let cloud_search = fluid_cloud.clone();

    let update_results = move |query: &str| {
        while let Some(child) = list_clone.first_child() {
            list_clone.remove(&child);
        }

        let new_items = generate_omnibar_items(query, &apps_clone);
        let count = new_items.len();
        if query.trim().is_empty() {
            let msg = if ui_lang().is_tr() {
                format!("{} öneri", count)
            } else if count == 1 {
                "1 suggestion".to_string()
            } else {
                format!("{} suggestions", count)
            };
            cloud_search.pulse(&msg, FluidCloudTone::Info, false);
        } else {
            let msg = if ui_lang().is_tr() {
                format!("{} eşleşme", count)
            } else if count == 1 {
                "1 match".to_string()
            } else {
                format!("{} matches", count)
            };
            cloud_search.pulse(
                &msg,
                if count > 0 {
                    FluidCloudTone::Success
                } else {
                    FluidCloudTone::Warning
                },
                false,
            );
        }

        if let Ok(mut lock) = items_store.lock() {
            *lock = new_items.clone();
        }

        for (idx, item) in new_items.iter().enumerate() {
            let row = ListBoxRow::new();
            row.add_css_class("result-row");

            let row_box = GtkBox::new(Orientation::Horizontal, 12);
            row_box.set_hexpand(true);
            row_box.set_valign(gtk4::Align::Center);

            let icon_slot = GtkBox::new(Orientation::Horizontal, 0);
            icon_slot.add_css_class("result-icon-slot");
            icon_slot.set_halign(gtk4::Align::Center);
            icon_slot.set_valign(gtk4::Align::Center);
            let icon = resolve_omnibar_item_icon(item);
            icon_slot.append(&icon);
            row_box.append(&icon_slot);

            let text_box = GtkBox::new(Orientation::Vertical, 2);
            text_box.set_hexpand(true);

            let title_lbl = Label::new(Some(&item.title));
            title_lbl.add_css_class("result-title");
            title_lbl.set_halign(gtk4::Align::Start);
            title_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            text_box.append(&title_lbl);

            let subtitle_lbl = Label::new(Some(&item.subtitle));
            subtitle_lbl.add_css_class("result-subtitle");
            subtitle_lbl.set_halign(gtk4::Align::Start);
            subtitle_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            text_box.append(&subtitle_lbl);

            row_box.append(&text_box);

            let badge_lbl = Label::new(Some(&item.badge));
            badge_lbl.add_css_class("result-badge");
            badge_lbl.set_valign(gtk4::Align::Center);
            row_box.append(&badge_lbl);

            row.set_child(Some(&row_box));
            list_clone.append(&row);

            if idx == 0 {
                list_clone.select_row(Some(&row));
            }
        }
    };

    update_results("");

    let update_box = update_results.clone();
    entry.connect_changed(move |e| {
        update_box(&e.text());
    });

    if start_in_studio {
        apply_studio_mode(true);
        if let Some(target_view) = initial_view {
            if let Some(ref nav) = *studio_nav_slot.borrow() {
                nav(target_view, true);
            }
        }
    } else {
        refresh_ui_state();
    }
    window.present();
    if open_privacy_on_start {
        let open_priv_slot = open_settings_slot.clone();
        glib::idle_add_local_once(move || {
            if let Some(ref open_tab) = *open_priv_slot.borrow() {
                open_tab("privacy");
            }
        });
    }
    if start_in_studio {
        blazeai_entry.grab_focus();
    } else {
        entry.grab_focus();
    }
}

fn resolve_omnibar_item_icon(item: &OmnibarItem) -> Image {
    match &item.item_type {
        OmnibarItemType::App(_) => resolve_app_icon(item.icon_name.as_deref(), 20),
        OmnibarItemType::Calculation(_, _) | OmnibarItemType::Conversion(_, _) => {
            build_symbolic_icon(
                &["accessories-calculator-symbolic", "system-run-symbolic"],
                "result-symbolic-icon",
            )
        }
        OmnibarItemType::Clipboard(_, _) => {
            build_symbolic_icon(&["edit-paste-symbolic"], "result-symbolic-icon")
        }
        OmnibarItemType::ProcessKill(_, _) => build_symbolic_icon(
            &["process-stop-symbolic", "media-playback-stop-symbolic"],
            "result-symbolic-icon",
        ),
        OmnibarItemType::WebSearch(_, _) => build_symbolic_icon(
            &[
                "web-browser-symbolic",
                "network-server-symbolic",
                "system-search-symbolic",
            ],
            "result-symbolic-icon",
        ),
        OmnibarItemType::AiQuery(_) => build_symbolic_icon(
            &["system-help-symbolic", "dialog-information-symbolic"],
            "result-symbolic-icon",
        ),
        OmnibarItemType::SystemAction(_, _, _) => {
            let icon_name = item
                .icon_name
                .as_deref()
                .unwrap_or("application-x-executable-symbolic");
            build_symbolic_icon(
                &[
                    icon_name,
                    "emblem-system-symbolic",
                    "application-x-executable-symbolic",
                ],
                "result-symbolic-icon",
            )
        }
    }
}

fn resolve_app_icon(icon_opt: Option<&str>, size: i32) -> Image {
    if let Some(icon_str) = icon_opt {
        let mut candidates = Vec::new();
        if icon_str.starts_with('/') {
            candidates.push(std::path::PathBuf::from(icon_str));
        } else {
            for base in [
                "/usr/share/icons/hicolor/128x128/apps",
                "/usr/share/icons/hicolor/256x256/apps",
                "/usr/share/icons/hicolor/64x64/apps",
                "/usr/share/icons/hicolor/48x48/apps",
                "/usr/share/pixmaps",
            ] {
                candidates.push(std::path::Path::new(base).join(format!("{}.png", icon_str)));
            }
        }
        for cand in candidates {
            if cand.exists() {
                if let Ok(bytes) = std::fs::read(&cand) {
                    let gbytes = glib::Bytes::from(&bytes);
                    if let Ok(texture) = gdk::Texture::from_bytes(&gbytes) {
                        let img = Image::from_paintable(Some(&texture));
                        img.set_pixel_size(size);
                        img.set_size_request(size, size);
                        img.set_halign(gtk4::Align::Center);
                        img.set_valign(gtk4::Align::Center);
                        return img;
                    }
                }
            }
        }
        if let Some(display) = gdk::Display::default() {
            let theme = IconTheme::for_display(&display);
            if theme.has_icon(icon_str) {
                let img = Image::from_icon_name(icon_str);
                img.set_pixel_size(size);
                img.set_halign(gtk4::Align::Center);
                img.set_valign(gtk4::Align::Center);
                return img;
            }
        }
    }
    build_symbolic_icon(&["application-x-executable-symbolic"], "result-symbolic-icon")
}

fn execute_omnibar_item(item: &OmnibarItem) {
    let _ = crate::delight::play_acoustic_feedback("click");
    match &item.item_type {
        OmnibarItemType::App(app) => {
            println!("Launching application: {} ({})", app.name, app.exec);
            let mut parts = app.exec.split_whitespace();
            if let Some(cmd) = parts.next() {
                let args: Vec<&str> = parts.filter(|a| !a.starts_with('%')).collect();
                let _ = Command::new(cmd).args(&args).spawn();
            }
        }
        OmnibarItemType::Calculation(_, val) => {
            let res_str = format!("{}", val);
            println!("Calculation copied: {}", res_str);
            let _ = Command::new("wl-copy").arg(&res_str).spawn();
            let _ = Command::new("notify-send")
                .args([
                    "-a",
                    "Solar Omnibar",
                    t("Sonuç panoya kopyalandı", "Result copied to clipboard"),
                    &res_str,
                ])
                .spawn();
        }
        OmnibarItemType::Conversion(_, val) => {
            println!("Conversion copied: {}", val);
            let _ = Command::new("wl-copy").arg(val).spawn();
            let _ = Command::new("notify-send")
                .args([
                    "-a",
                    "Solar Omnibar",
                    t("Çeviri panoya kopyalandı", "Conversion copied to clipboard"),
                    val,
                ])
                .spawn();
        }
        OmnibarItemType::Clipboard(raw_entry, text) => {
            println!("Copying to clipboard: {}", text);
            let is_cliphist = raw_entry
                .split('\t')
                .next()
                .map(|s| s.chars().all(|c| c.is_ascii_digit()))
                .unwrap_or(false);
            let mut copied = false;
            if is_cliphist {
                if let Ok(mut child) = Command::new("cliphist")
                    .arg("decode")
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::piped())
                    .spawn()
                {
                    use std::io::Write;
                    if let Some(mut stdin) = child.stdin.take() {
                        let _ = stdin.write_all(raw_entry.as_bytes());
                    }
                    if let Ok(output) = child.wait_with_output() {
                        if output.status.success() && !output.stdout.is_empty() {
                            if let Ok(mut copy_proc) = Command::new("wl-copy")
                                .stdin(std::process::Stdio::piped())
                                .spawn()
                            {
                                if let Some(mut cp_in) = copy_proc.stdin.take() {
                                    let _ = cp_in.write_all(&output.stdout);
                                }
                                let _ = copy_proc.wait();
                                copied = true;
                            }
                        }
                    }
                }
            }

            if !copied {
                if let Ok(mut copy_proc) = Command::new("wl-copy")
                    .stdin(std::process::Stdio::piped())
                    .spawn()
                {
                    use std::io::Write;
                    if let Some(mut cp_in) = copy_proc.stdin.take() {
                        let _ = cp_in.write_all(text.as_bytes());
                    }
                    let _ = copy_proc.wait();
                }
            }

            let preview_short = truncate_chars(text, 50);
            let _ = Command::new("notify-send")
                .args([
                    "-a",
                    "Solar Omnibar",
                    t("Panoya kopyalandı", "Copied to clipboard"),
                    &preview_short,
                ])
                .spawn();
        }
        OmnibarItemType::ProcessKill(pid, name) => {
            println!("Killing process: {} (PID: {})", name, pid);
            let _ = Command::new("kill").arg("-9").arg(pid.to_string()).status();
            let _ = Command::new("notify-send")
                .args([
                    "-a",
                    "Solar Omnibar",
                    t("Süreç sonlandırıldı", "Process terminated"),
                    &format!("{} (PID {})", name, pid),
                ])
                .spawn();
        }
        OmnibarItemType::SystemAction(_, _, cmd) => {
            println!("Executing system action: {}", cmd);
            let cmd_str = cmd.clone();
            if Command::new("setsid")
                .args(["-f", "sh", "-c", &cmd_str])
                .spawn()
                .is_err()
            {
                let _ = Command::new("sh").args(["-c", &cmd_str]).spawn();
            }
        }
        OmnibarItemType::WebSearch(query, url) => {
            println!("Opening web search for '{}': {}", query, url);
            let _ = Command::new("xdg-open").arg(url).spawn();
        }
        OmnibarItemType::AiQuery(query) => {
            let url = build_web_search_url("DuckDuckGo", query);
            let _ = Command::new("xdg-open").arg(&url).spawn();
        }
    }
}

fn format_category_badge(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "game" => t("Oyun", "Game").to_string(),
        "network" => t("Ağ", "Network").to_string(),
        "utility" => t("Araç", "Utility").to_string(),
        "system" => t("Sistem", "System").to_string(),
        "development" => t("Geliştirme", "Development").to_string(),
        "graphics" => t("Grafik", "Graphics").to_string(),
        "audiovideo" | "audio" | "video" => t("Medya", "Media").to_string(),
        "office" => t("Ofis", "Office").to_string(),
        "settings" => t("Ayarlar", "Settings").to_string(),
        "education" | "science" => t("Eğitim", "Education").to_string(),
        "" => t("Uygulama", "App").to_string(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => t("Uygulama", "App").to_string(),
            }
        }
    }
}

fn scan_clipboard_items(filter: &str, limit: usize) -> Vec<OmnibarItem> {
    let mut items = Vec::new();
    let q_lower = filter.trim().to_lowercase();

    if let Ok(out) = Command::new("cliphist").arg("list").output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout);
            for line in s.lines() {
                if line.trim().is_empty() {
                    continue;
                }
                let parts: Vec<&str> = line.splitn(2, '\t').collect();
                let (id_str, preview) = if parts.len() == 2 {
                    (parts[0], parts[1])
                } else {
                    ("", line)
                };

                if q_lower.is_empty() || preview.to_lowercase().contains(&q_lower) {
                    let title = truncate_chars(preview, 65);
                    let subtitle = if !id_str.is_empty() {
                        format!("{} #{}", t("Pano kaydı", "Clipboard item"), id_str)
                    } else {
                        t("Pano kaydı", "Clipboard item").to_string()
                    };

                    items.push(OmnibarItem {
                        title,
                        subtitle,
                        badge: t("Pano", "Clipboard").to_string(),
                        icon_name: Some("edit-paste-symbolic".to_string()),
                        item_type: OmnibarItemType::Clipboard(
                            line.to_string(),
                            preview.to_string(),
                        ),
                    });

                    if items.len() >= limit {
                        break;
                    }
                }
            }
        }
    }

    if items.is_empty() {
        if let Ok(out) = Command::new("wl-paste").output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !text.is_empty()
                    && (q_lower.is_empty() || text.to_lowercase().contains(&q_lower))
                {
                    let title = truncate_chars(&text, 65);
                    items.push(OmnibarItem {
                        title,
                        subtitle: t("Mevcut pano içeriği", "Current clipboard content").to_string(),
                        badge: t("Pano", "Clipboard").to_string(),
                        icon_name: Some("edit-paste-symbolic".to_string()),
                        item_type: OmnibarItemType::Clipboard(text.clone(), text),
                    });
                }
            }
        }
    }

    items
}

fn generate_omnibar_items(raw_query: &str, apps: &[AppInfo]) -> Vec<OmnibarItem> {
    let cfg = solar_common::SolarConfig::load();
    let secrets = BlazeAiSecrets::load();
    generate_omnibar_items_with_cfg(raw_query, apps, &cfg, &secrets)
}

fn generate_omnibar_items_with_cfg(
    raw_query: &str,
    apps: &[AppInfo],
    cfg: &SolarConfig,
    secrets: &BlazeAiSecrets,
) -> Vec<OmnibarItem> {
    let query = raw_query.trim();
    let mut items = Vec::new();
    let q_lower = query.to_lowercase();

    // 0. Clipboard history
    let is_clipboard_prefix =
        q_lower.starts_with("cb") || q_lower.starts_with("pano") || q_lower.starts_with("clip");
    if is_clipboard_prefix {
        let skip_chars = if q_lower.starts_with("cb ") {
            3
        } else if q_lower.starts_with("cb") {
            2
        } else if q_lower.starts_with("pano ") || q_lower.starts_with("clip ") {
            5
        } else if q_lower.starts_with("pano") || q_lower.starts_with("clip") {
            4
        } else {
            0
        };
        let filter: String = query.chars().skip(skip_chars).collect();

        let clip_items = scan_clipboard_items(&filter, 20);
        items.extend(clip_items);
    }

    // 1. Math calculation check
    if query.starts_with('=')
        || query.chars().any(|c| "+-*/^%".contains(c)) && query.chars().any(|c| c.is_ascii_digit())
    {
        let clean = query.trim_start_matches('=').trim();
        if let Some(result) = evaluate_simple_math(clean) {
            items.push(OmnibarItem {
                title: format!("= {}", result),
                subtitle: format!("{}: {}", t("Hesaplama", "Calculation"), clean),
                badge: t("Hesaplama", "Math").to_string(),
                icon_name: Some("accessories-calculator-symbolic".to_string()),
                item_type: OmnibarItemType::Calculation(clean.to_string(), result),
            });
        }
    }

    // 2. Unit, Currency & Crypto converter check
    if query.contains(" to ")
        || query.contains(" in ")
        || query.contains("->")
        || query.chars().any(|c| "$€₺£".contains(c))
        || query.split_whitespace().count() == 3
    {
        if let Some((title, res_str)) = evaluate_units(query) {
            items.push(OmnibarItem {
                title,
                subtitle: format!(
                    "{}: {}",
                    t("Çevrimdışı yaklaşık çeviri", "Offline approximate conversion"),
                    query
                ),
                badge: t("Çeviri", "Convert").to_string(),
                icon_name: Some("accessories-calculator-symbolic".to_string()),
                item_type: OmnibarItemType::Conversion(query.to_string(), res_str),
            });
        }
    }

    // 3. Process killer check
    if query.starts_with("kill ") || query.starts_with("/kill ") {
        let proc_query = query
            .trim_start_matches("/kill ")
            .trim_start_matches("kill ")
            .trim()
            .to_lowercase();
        let running_procs = scan_running_processes(&proc_query);
        for (pid, name) in running_procs.into_iter().take(5) {
            items.push(OmnibarItem {
                title: format!(
                    "{}: {} (PID {})",
                    t("Süreci sonlandır", "Kill process"),
                    name,
                    pid
                ),
                subtitle: t("Seçilen süreci kapat", "Terminate selected process").to_string(),
                badge: t("Süreç", "Process").to_string(),
                icon_name: Some("process-stop-symbolic".to_string()),
                item_type: OmnibarItemType::ProcessKill(pid, name),
            });
        }
    }

    // 4. System quick actions
    let toggle_shell_cmd = match cfg.shell.engine {
        solar_common::ShellEngine::Noctalia => "solar-shell switch caelestia",
        solar_common::ShellEngine::Caelestia
        | solar_common::ShellEngine::End4Pc
        | solar_common::ShellEngine::IiP3drovfx
        | solar_common::ShellEngine::We10x
        | solar_common::ShellEngine::SolarNative => "solar-shell switch noctalia",
    };
    let toggle_shell_desc = match cfg.shell.engine {
        solar_common::ShellEngine::Noctalia => t(
            "Etkin: Noctalia · Caelestia kabuğuna geç",
            "Active: Noctalia · Switch to Caelestia shell",
        ),
        solar_common::ShellEngine::Caelestia => t(
            "Etkin: Caelestia · Noctalia kabuğuna geç",
            "Active: Caelestia · Switch to Noctalia shell",
        ),
        solar_common::ShellEngine::End4Pc => t(
            "Etkin: end4-pC · Noctalia kabuğuna geç",
            "Active: end4-pC · Switch to Noctalia shell",
        ),
        solar_common::ShellEngine::IiP3drovfx => t(
            "Etkin: ii-p3drovfx · Noctalia kabuğuna geç",
            "Active: ii-p3drovfx · Switch to Noctalia shell",
        ),
        solar_common::ShellEngine::We10x => t(
            "Etkin: We10X · Noctalia kabuğuna geç",
            "Active: We10X · Switch to Noctalia shell",
        ),
        solar_common::ShellEngine::SolarNative => t(
            "Etkin: SolarUI Native (Beta) · Noctalia kabuğuna geç",
            "Active: SolarUI Native (Beta) · Switch to Noctalia shell",
        ),
    };

    let sys_commands = [
        ("game", t("Blaze GameZone", "Blaze GameZone"), t("Tam ekran oyun kabuğunu aç", "Open fullscreen gaming shell"), "solar-shell gamezone", "input-gaming-symbolic"),
        ("portadora", t("Portadora AUR Köprüsü", "Portadora AUR Bridge"), t("AUR paketlerini güvenli izolasyonla denetle ve kur", "Audit and install AUR packages in rootless isolation"), "solar-shell portadora", "system-software-install-symbolic"),
        ("store", t("FireHub yazılım mağazası", "FireHub Software Store"), t("Flathub ve sistem uygulamalarını aç", "Browse Flathub and system apps"), "firehub", "system-software-install-symbolic"),
        ("welcome", t("SolarUI kısayol rehberi", "SolarUI Shortcut Guide"), t("Masaüstü ve pencere kısayollarını aç", "View desktop and window shortcuts"), "solar-shell welcome", "preferences-desktop-keyboard-shortcuts-symbolic"),
        ("oobe", t("BlazeOS kurulum asistanı", "BlazeOS Setup Assistant"), t("Dil, bölge, kullanıcı ve masaüstü ilk kurulumu", "Language, region, user, and initial desktop setup"), "/usr/bin/blaze-setup", "system-software-install-symbolic"),
        ("setup", t("İlk kurulum asistanı", "First-Time Setup Assistant"), t("Sistem ayarlarını ve kullanıcı tercihlerini yapılandır", "Configure system settings and user preferences"), "/usr/bin/blaze-setup", "system-software-install-symbolic"),
        ("berp", t("Blaze Acil Kurtarma (BERP)", "Blaze Emergency Recovery (BERP)"), t("Kurtarma ve anlık görüntü konsolunu aç", "Open recovery and snapshot console"), "ptyxis -- blaze-recovery", "dialog-warning-symbolic"),
        ("kurtarma", t("Acil kurtarma ve geri yükleme", "Emergency Recovery & Restore"), t("Sistem geri yükleme ve donanım denetim konsolu", "System restore and hardware audit console"), "ptyxis -- blaze-recovery", "dialog-warning-symbolic"),
        ("akrep", t("Akrep güvenlik merkezi", "Akrep Security Center"), t("SELinux, güvenlik duvarı, Flatpak ve cihaz güvenliği", "SELinux, firewall, Flatpak, and device security"), "akrep-ui", "security-high-symbolic"),
        ("security", t("Akrep güvenlik durumu", "Akrep Security Status"), t("Sistem güvenlik duruşu ve bütünlük görünümü", "System security posture and integrity view"), "akrep-ui", "security-high-symbolic"),
        ("konami", t("SolarEvolution retro modu", "SolarEvolution Retro Mode"), t("CRT ve terminal görünümünü aç", "Open CRT and retro terminal mode"), "solar-shell konami", "input-gaming-symbolic"),
        ("season", t("Mevsimsel tema", "Seasonal Theme"), t("Gündönümü ve ekinoks renk tonunu göster", "Show solstice and equinox accent palette"), "solar-shell season", "preferences-desktop-wallpaper-symbolic"),
        ("theme", t("Masaüstü kabuğunu değiştir", "Switch Desktop Shell"), toggle_shell_desc, toggle_shell_cmd, "preferences-desktop-appearance-symbolic"),
        ("noctalia", t("Noctalia kabuğuna geç", "Switch to Noctalia Shell"), t("Noctalia masaüstü kabuğunu etkinleştir", "Activate the Noctalia desktop shell"), "solar-shell switch noctalia", "preferences-desktop-appearance-symbolic"),
        ("caelestia", t("Caelestia kabuğuna geç", "Switch to Caelestia Shell"), t("Caelestia masaüstü kabuğunu etkinleştir", "Activate the Caelestia desktop shell"), "solar-shell switch caelestia", "preferences-desktop-appearance-symbolic"),
        ("end4", t("end4-pC kabuğuna geç", "Switch to end4-pC Shell"), t("end4-pC masaüstü kabuğunu etkinleştir", "Activate the end4-pC desktop shell"), "solar-shell switch end4-pc", "preferences-desktop-appearance-symbolic"),
        ("we10x", t("We10X kabuğuna geç", "Switch to We10X Shell"), t("Klasik başlat menüsü, görev çubuğu ve masaüstü simgeleri", "Classic start menu, taskbar, and desktop icons"), "solar-shell switch we10x", "preferences-desktop-appearance-symbolic"),
        ("launcher", t("Kabuk uygulama menüsünü aç", "Open Shell App Launcher"), t("Etkin kabuğun yerel uygulama başlatıcısını aç", "Open the active shell's native app launcher"), "solar-shell route launcher", "view-app-grid-symbolic"),
        ("settings", t("SolarUI masaüstü ayarları", "SolarUI Desktop Settings"), t("Görev çubuğu, tema, ekran ve sistem tercihleri", "Taskbar, theme, display, and system preferences"), "solar-shell settings", "preferences-system-symbolic"),
        ("ekran", t("Ekran ve ölçekleme ayarları", "Display & Scaling Settings"), t("Çoklu monitör çözünürlüğü ve arayüz ölçeği", "Multi-monitor resolution and UI scaling"), "solar-shell settings", "video-display-symbolic"),
        ("pano", t("Pano geçmişi", "Clipboard History"), t("Kopyalanan metinleri filtrele (cb)", "Filter copied items (cb)"), "fuzzel-clipboard", "edit-paste-symbolic"),
        ("lock", t("Ekranı kilitle", "Lock Screen"), t("Oturumu kilitle", "Lock the current session"), "solar-lock", "system-lock-screen-symbolic"),
        ("reboot", t("Sistemi yeniden başlat", "Restart System"), t("Bilgisayarı yeniden başlat", "Reboot the computer"), "systemctl reboot", "system-reboot-symbolic"),
        ("power", t("Bilgisayarı kapat", "Shut Down"), t("Sistemi kapat", "Power off the computer"), "systemctl poweroff", "system-shutdown-symbolic"),
    ];

    for (cmd_id, title, desc, action, icon) in sys_commands {
        if query.is_empty() || cmd_id.contains(&q_lower) || title.to_lowercase().contains(&q_lower) {
            items.push(OmnibarItem {
                title: title.to_string(),
                subtitle: desc.to_string(),
                badge: t("Sistem", "System").to_string(),
                icon_name: Some(icon.to_string()),
                item_type: OmnibarItemType::SystemAction(
                    cmd_id.to_string(),
                    title.to_string(),
                    action.to_string(),
                ),
            });
        }
    }

    // 5. Desktop Application Search (Fuzzy)
    let q_lower = query.to_lowercase();
    for app in apps {
        let name_match = app.name.to_lowercase().contains(&q_lower);
        let comment_match = app
            .comment
            .as_deref()
            .unwrap_or("")
            .to_lowercase()
            .contains(&q_lower);
        let exec_match = app.exec.to_lowercase().contains(&q_lower);

        if query.is_empty() || name_match || comment_match || exec_match {
            let cat = app
                .categories
                .first()
                .map(|c| format_category_badge(c))
                .unwrap_or_else(|| t("Uygulama", "App").to_string());
            items.push(OmnibarItem {
                title: app.name.clone(),
                subtitle: app.comment.clone().unwrap_or_else(|| app.exec.clone()),
                badge: cat,
                icon_name: app
                    .icon
                    .clone()
                    .or_else(|| Some("application-x-executable-symbolic".to_string())),
                item_type: OmnibarItemType::App(app.clone()),
            });
        }

        if items.len() >= 30 {
            break;
        }
    }

    // 5.5. Clipboard matches without prefix
    if !is_clipboard_prefix && query.len() >= 3 {
        let clip_matches = scan_clipboard_items(query, 3);
        items.extend(clip_matches);
    }

    // 6. Web and BlazeAI Integration
    if !query.is_empty() {
        if cfg.omnibar.enable_web_search {
            let search_url = build_web_search_url(&cfg.omnibar.search_engine, query);
            items.push(OmnibarItem {
                title: format!(
                    "{} ({}): {}",
                    t("Web'de ara", "Search web"),
                    cfg.omnibar.search_engine,
                    query
                ),
                subtitle: if ui_lang().is_tr() {
                    format!("{} ile varsayılan tarayıcıda aç", cfg.omnibar.search_engine)
                } else {
                    format!("Open in default browser with {}", cfg.omnibar.search_engine)
                },
                badge: "Web".to_string(),
                icon_name: Some("web-browser-symbolic".to_string()),
                item_type: OmnibarItemType::WebSearch(query.to_string(), search_url),
            });
        }

        if secrets.has_key_for(cfg.omnibar.ai_provider) {
            items.push(OmnibarItem {
                title: format!("{}: {}", t("BlazeAI'a sor", "Ask BlazeAI"), query),
                subtitle: if ui_lang().is_tr() {
                    format!(
                        "{} ile sol panelde yanıtla",
                        cfg.omnibar.effective_companion_name()
                    )
                } else {
                    format!(
                        "Answer in left pane with {}",
                        cfg.omnibar.effective_companion_name()
                    )
                },
                badge: "BlazeAI".to_string(),
                icon_name: Some("system-help-symbolic".to_string()),
                item_type: OmnibarItemType::AiQuery(query.to_string()),
            });
        }
    }

    items
}

fn evaluate_simple_math(expr: &str) -> Option<f64> {
    let clean = expr.replace(' ', "");
    if clean.is_empty() {
        return None;
    }

    if clean.starts_with("sqrt(") && clean.ends_with(')') {
        let inner = &clean[5..clean.len() - 1];
        let val = inner.parse::<f64>().ok().or_else(|| evaluate_simple_math(inner))?;
        let res = val.sqrt();
        return if res.is_finite() { Some(res) } else { None };
    }

    let bytes = clean.as_bytes();
    for ops in [&['+', '-'][..], &['*', '/', '%'][..], &['^'][..]] {
        let mut paren_depth: i32 = 0;
        for pos in (0..bytes.len()).rev() {
            let b = bytes[pos];
            if b == b')' {
                paren_depth += 1;
                continue;
            }
            if b == b'(' {
                paren_depth -= 1;
                continue;
            }
            if paren_depth != 0 {
                continue;
            }
            let ch = b as char;
            if !ops.contains(&ch) {
                continue;
            }
            if (ch == '+' || ch == '-')
                && (pos == 0 || matches!(bytes[pos - 1], b'+' | b'-' | b'*' | b'/' | b'%' | b'^' | b'('))
            {
                continue;
            }
            if pos == 0 || pos + 1 >= bytes.len() {
                continue;
            }
            let left_str = &clean[..pos];
            let right_str = &clean[pos + 1..];
            let left = left_str.parse::<f64>().ok().or_else(|| evaluate_simple_math(left_str))?;
            let right = right_str.parse::<f64>().ok().or_else(|| evaluate_simple_math(right_str))?;

            let res = match ch {
                '+' => left + right,
                '-' => left - right,
                '*' => left * right,
                '/' => if right != 0.0 { left / right } else { return None; },
                '^' => left.powf(right),
                '%' => if right != 0.0 { left % right } else { return None; },
                _ => return None,
            };
            return if res.is_finite() { Some(res) } else { None };
        }
    }

    clean.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn evaluate_units(query: &str) -> Option<(String, String)> {
    let mut q = query.to_lowercase();
    q = q.replace('$', " usd ");
    q = q.replace('€', " eur ");
    q = q.replace('₺', " try ");
    q = q.replace('£', " gbp ");

    let parts: Vec<&str> = q.split_whitespace().collect();
    if parts.len() < 3 {
        return None;
    }

    let val = parts[0].parse::<f64>().ok()?;
    let from_unit = parts[1];
    let to_unit = if parts.len() >= 4
        && (parts[2] == "to" || parts[2] == "in" || parts[2] == "->" || parts[2] == "=")
    {
        parts[3]
    } else if parts.len() == 3 {
        parts[2]
    } else {
        parts[parts.len() - 1]
    };

    if from_unit == "usd" && to_unit == "try" {
        let res = val * 38.50;
        return Some((format!("{:.2} TRY (TL)", res), format!("{:.2}", res)));
    }
    if from_unit == "try" && to_unit == "usd" {
        let res = val / 38.50;
        return Some((format!("{:.2} USD ($)", res), format!("{:.2}", res)));
    }
    if from_unit == "eur" && to_unit == "try" {
        let res = val * 42.20;
        return Some((format!("{:.2} TRY (TL)", res), format!("{:.2}", res)));
    }
    if from_unit == "try" && to_unit == "eur" {
        let res = val / 42.20;
        return Some((format!("{:.2} EUR", res), format!("{:.2}", res)));
    }
    if from_unit == "gbp" && to_unit == "try" {
        let res = val * 49.80;
        return Some((format!("{:.2} TRY (TL)", res), format!("{:.2}", res)));
    }
    if from_unit == "try" && to_unit == "gbp" {
        let res = val / 49.80;
        return Some((format!("{:.2} GBP", res), format!("{:.2}", res)));
    }
    if from_unit == "eur" && to_unit == "usd" {
        let res = val * 1.096;
        return Some((format!("{:.2} USD ($)", res), format!("{:.2}", res)));
    }
    if from_unit == "usd" && to_unit == "eur" {
        let res = val / 1.096;
        return Some((format!("{:.2} EUR", res), format!("{:.2}", res)));
    }

    if (from_unit == "btc" || from_unit == "bitcoin") && to_unit == "usd" {
        let res = val * 95000.0;
        return Some((format!("{:.2} USD ($)", res), format!("{:.2}", res)));
    }
    if from_unit == "usd" && (to_unit == "btc" || to_unit == "bitcoin") {
        let res = val / 95000.0;
        return Some((format!("{:.6} BTC", res), format!("{:.6}", res)));
    }
    if (from_unit == "btc" || from_unit == "bitcoin") && to_unit == "try" {
        let res = val * 95000.0 * 38.50;
        return Some((format!("{:.2} TRY (TL)", res), format!("{:.2}", res)));
    }
    if (from_unit == "eth" || from_unit == "ethereum") && to_unit == "usd" {
        let res = val * 2750.0;
        return Some((format!("{:.2} USD ($)", res), format!("{:.2}", res)));
    }
    if from_unit == "usd" && (to_unit == "eth" || to_unit == "ethereum") {
        let res = val / 2750.0;
        return Some((format!("{:.5} ETH", res), format!("{:.5}", res)));
    }
    if (from_unit == "eth" || from_unit == "ethereum") && to_unit == "try" {
        let res = val * 2750.0 * 38.50;
        return Some((format!("{:.2} TRY (TL)", res), format!("{:.2}", res)));
    }
    if (from_unit == "sol" || from_unit == "solana") && to_unit == "usd" {
        let res = val * 190.0;
        return Some((format!("{:.2} USD ($)", res), format!("{:.2}", res)));
    }
    if (from_unit == "sol" || from_unit == "solana") && to_unit == "try" {
        let res = val * 190.0 * 38.50;
        return Some((format!("{:.2} TRY (TL)", res), format!("{:.2}", res)));
    }

    if (from_unit == "gold" || from_unit == "xau" || from_unit == "ons") && to_unit == "usd" {
        let res = val * 2700.0;
        return Some((format!("{:.2} USD ($)", res), format!("{:.2}", res)));
    }
    if (from_unit == "gold" || from_unit == "altin" || from_unit == "gram") && to_unit == "try" {
        let res = val * 3350.0;
        return Some((format!("{:.2} TRY (TL)", res), format!("{:.2}", res)));
    }

    if from_unit == "km" && (to_unit == "mi" || to_unit == "miles") {
        let res = val * 0.621371;
        return Some((format!("{:.2} {}", res, t("Mil", "Miles")), format!("{:.2}", res)));
    }
    if (from_unit == "mi" || from_unit == "miles") && to_unit == "km" {
        let res = val * 1.60934;
        return Some((format!("{:.2} km", res), format!("{:.2}", res)));
    }

    if from_unit == "c" && to_unit == "f" {
        let res = (val * 9.0 / 5.0) + 32.0;
        return Some((format!("{:.1} °F", res), format!("{:.1}", res)));
    }
    if from_unit == "f" && to_unit == "c" {
        let res = (val - 32.0) * 5.0 / 9.0;
        return Some((format!("{:.1} °C", res), format!("{:.1}", res)));
    }

    if from_unit == "gb" && to_unit == "mb" {
        let res = val * 1024.0;
        return Some((format!("{:.0} MB", res), format!("{:.0}", res)));
    }
    if from_unit == "mb" && to_unit == "gb" {
        let res = val / 1024.0;
        return Some((format!("{:.2} GB", res), format!("{:.2}", res)));
    }
    if from_unit == "tb" && to_unit == "gb" {
        let res = val * 1024.0;
        return Some((format!("{:.0} GB", res), format!("{:.0}", res)));
    }

    None
}

fn scan_running_processes(filter: &str) -> Vec<(u32, String)> {
    let mut procs = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(pid_str) = path.file_name().and_then(|n| n.to_str()) {
                if let Ok(pid) = pid_str.parse::<u32>() {
                    let comm_path = path.join("comm");
                    if let Ok(comm) = std::fs::read_to_string(comm_path) {
                        let name = comm.trim().to_string();
                        if filter.is_empty() || name.to_lowercase().contains(filter) {
                            procs.push((pid, name));
                        }
                    }
                }
            }
        }
    }
    procs.sort_by(|a, b| a.1.cmp(&b.1));
    procs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_evaluate_simple_math() {
        assert_eq!(evaluate_simple_math("25 * 1024"), Some(25600.0));
        assert_eq!(evaluate_simple_math("sqrt(144)"), Some(12.0));
        assert_eq!(evaluate_simple_math("100 / 4 + 15"), Some(40.0));
        assert_eq!(evaluate_simple_math("2 ^ 8"), Some(256.0));
        assert_eq!(evaluate_simple_math("10 * 3 % 2"), Some(0.0));
        assert_eq!(evaluate_simple_math("sqrt(-4)"), None);
        assert_eq!(evaluate_simple_math("100 % 0"), None);
        assert_eq!(evaluate_simple_math("100 / 0"), None);
    }

    #[test]
    fn test_evaluate_units() {
        let (title, res) = evaluate_units("100 usd in try").unwrap();
        assert!(title.contains("TRY"));
        assert_eq!(res, "3850.00");

        let (title_btc, res_btc) = evaluate_units("1 btc to usd").unwrap();
        assert!(title_btc.contains("USD"));
        assert_eq!(res_btc, "95000.00");

        let (title_eth, res_eth) = evaluate_units("2 eth to usd").unwrap();
        assert!(title_eth.contains("USD"));
        assert_eq!(res_eth, "5500.00");

        let (title_km, _) = evaluate_units("50 km in miles").unwrap();
        assert!(title_km.contains("Mil"));

        let (title_gb, _) = evaluate_units("16 gb in mb").unwrap();
        assert!(title_gb.contains("16384 MB"));
    }

    #[test]
    fn test_truncate_chars_utf8_turkish_safety() {
        let turkish =
            "Çağdaş güneş ışığı altında özgürce çalışan işlemci çekirdeği güç tüketimi ölçümü";
        for max_len in [0, 1, 2, 5, 10, 15, 25, 50, 65, 100] {
            let out = truncate_chars(turkish, max_len);
            assert!(out.chars().count() <= max_len + 3);
        }
        let exact = truncate_chars("ğüşıöçĞÜŞİÖÇ", 6);
        assert_eq!(exact, "ğüşıöç...");

        let items = generate_omnibar_items("pano ğüşıöç", &[]);
        let _ = items.len();
    }

    #[test]
    fn test_omnibar_window_dimensions_and_akrep_action_preserved() {
        assert_eq!(window_dimensions_for_panel_state(true), (1040, 520));
        assert_eq!(window_dimensions_for_panel_state(false), (680, 492));

        let mut cfg = SolarConfig::default();
        let secrets = BlazeAiSecrets::default();
        let akrep_items = generate_omnibar_items_with_cfg("akrep", &[], &cfg, &secrets);
        assert!(akrep_items.iter().any(|it| matches!(
            &it.item_type,
            OmnibarItemType::SystemAction(_, _, cmd) if cmd == "akrep-ui"
        )));

        // Without API key on Gemini, web search shows up, model chip prompts for key, and AiQuery does not
        assert_eq!(
            format_model_chip_for_state(&cfg.omnibar, &secrets),
            t("API anahtarı ekle", "Add API key")
        );
        let mut with_key = BlazeAiSecrets::default();
        with_key.set_key_for(BlazeAiProvider::Gemini, "AIza-test-key");
        assert_eq!(
            format_model_chip_for_state(&cfg.omnibar, &with_key),
            "gemini-3.8-flash"
        );
        let no_key_items = generate_omnibar_items_with_cfg("niri klavye", &[], &cfg, &secrets);
        assert!(no_key_items
            .iter()
            .any(|it| matches!(&it.item_type, OmnibarItemType::WebSearch(_, _))));
        assert!(!no_key_items
            .iter()
            .any(|it| matches!(&it.item_type, OmnibarItemType::AiQuery(_))));

        // With Ollama (no API key required) or configured key, AiQuery appears with companion name
        cfg.omnibar.ai_provider = BlazeAiProvider::Ollama;
        cfg.omnibar.ai_model = "llama3.2".to_string();
        assert_eq!(format_model_chip_label(&cfg.omnibar), "Ollama · llama3.2");
        let ollama_items = generate_omnibar_items_with_cfg("niri klavye", &[], &cfg, &secrets);
        assert!(ollama_items.iter().any(|it| matches!(
            &it.item_type,
            OmnibarItemType::AiQuery(q) if q == "niri klavye"
        )));
    }

    #[test]
    fn studio_resize_edge_detection_covers_all_edges_and_corners() {
        let (w, h) = (1000.0, 700.0);
        assert_eq!(
            studio_resize_edge_at(3.0, 3.0, w, h),
            Some((gdk::SurfaceEdge::NorthWest, "nwse-resize"))
        );
        assert_eq!(
            studio_resize_edge_at(996.0, 4.0, w, h),
            Some((gdk::SurfaceEdge::NorthEast, "nesw-resize"))
        );
        assert_eq!(
            studio_resize_edge_at(4.0, 696.0, w, h),
            Some((gdk::SurfaceEdge::SouthWest, "nesw-resize"))
        );
        assert_eq!(
            studio_resize_edge_at(996.0, 696.0, w, h),
            Some((gdk::SurfaceEdge::SouthEast, "nwse-resize"))
        );
        assert_eq!(
            studio_resize_edge_at(500.0, 2.0, w, h),
            Some((gdk::SurfaceEdge::North, "ns-resize"))
        );
        assert_eq!(
            studio_resize_edge_at(500.0, 698.0, w, h),
            Some((gdk::SurfaceEdge::South, "ns-resize"))
        );
        assert_eq!(
            studio_resize_edge_at(2.0, 350.0, w, h),
            Some((gdk::SurfaceEdge::West, "ew-resize"))
        );
        assert_eq!(studio_resize_edge_at(997.0, 350.0, w, h), Some((gdk::SurfaceEdge::East, "ew-resize")));
        assert_eq!(studio_resize_edge_at(500.0, 350.0, w, h), None);
    }

    #[test]
    fn resolve_cyber_group_dispatch_plan_aligns_single_eligible_mixed_group_persona() {
        let mut base_cfg = OmnibarConfig::default();
        base_cfg.apply_character_preset(CompanionCharacter::Persephone);

        let single_plan = resolve_cyber_group_dispatch_plan(
            &base_cfg,
            &[CompanionCharacter::Solar, CompanionCharacter::Stolas],
        )
        .expect("mixed group with Stolas produces cyber dispatch plan");
        assert!(!single_plan.is_squad);
        assert_eq!(single_plan.lead_char, CompanionCharacter::Stolas);
        assert_eq!(single_plan.speaker_title, "Stolas");
        assert_eq!(
            single_plan.cfg.active_character(),
            Some(CompanionCharacter::Stolas)
        );
        assert_eq!(
            base_cfg.active_character(),
            Some(CompanionCharacter::Persephone)
        );

        let squad_plan = resolve_cyber_group_dispatch_plan(
            &base_cfg,
            &[
                CompanionCharacter::Solar,
                CompanionCharacter::Persephone,
                CompanionCharacter::Stolas,
            ],
        )
        .expect("2 eligible characters form Cyber Squad");
        assert!(squad_plan.is_squad);
        assert_eq!(squad_plan.lead_char, CompanionCharacter::Persephone);
        assert!(squad_plan.speaker_title.contains("Persephone + Stolas"));
    }

    #[test]
    fn cyber_mode_composer_blocks_cloud_providers_and_provides_image_drop_notice() {
        assert!(is_cloud_provider_blocked_in_cyber_mode(true, BlazeAiProvider::Gemini));
        assert!(is_cloud_provider_blocked_in_cyber_mode(true, BlazeAiProvider::OpenAi));
        assert!(is_cloud_provider_blocked_in_cyber_mode(true, BlazeAiProvider::Anthropic));
        assert!(!is_cloud_provider_blocked_in_cyber_mode(true, BlazeAiProvider::Ollama));
        assert!(!is_cloud_provider_blocked_in_cyber_mode(true, BlazeAiProvider::OpenAiCompatible));
        assert!(!is_cloud_provider_blocked_in_cyber_mode(false, BlazeAiProvider::Gemini));

        for lang in [solar_common::UiLang::Tr, solar_common::UiLang::En] {
            let _g = crate::blazeai::UiLangTestGuard::set(lang);
            let msg = cyber_image_attachments_ignored_notice();
            assert!(!msg.is_empty());
            assert!(!msg.contains("/home/"));
        }
    }
}

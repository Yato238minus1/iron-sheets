use super::abi::{
    CodeBlockFxSpec, ColorGlowSpec, CrtBootSpec, CrtScreenSpec, EffectsPatch, FocusSpotlightSpec,
    GalaxyPaneSpec, color,
};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSpotlight {
    pub enabled: bool,
    pub column_width: f32,
    pub typewriter_font: bool,
    pub ligatures: Option<bool>,
    pub tint: Option<[u8; 3]>,
    pub sparkles: bool,
    pub exit_cmd: Option<String>,
    pub hide_chrome: bool,
    pub center_height: f32,
}

impl Default for ResolvedSpotlight {
    fn default() -> Self {
        Self {
            enabled: false,
            column_width: 680.0,
            typewriter_font: false,
            ligatures: None,
            tint: None,
            sparkles: true,
            exit_cmd: None,
            hide_chrome: true,
            center_height: 0.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedCrtBoot {
    pub trigger_seq: u64,
    pub duration_ms: u32,
    pub tint: Option<[u8; 3]>,
}

impl Default for ResolvedCrtBoot {
    fn default() -> Self {
        Self {
            trigger_seq: 0,
            duration_ms: 1400,
            tint: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedCrtScreen {
    pub enabled: bool,
    pub scanlines: f32,
    pub vignette: f32,
    pub curvature: f32,
    pub flicker: f32,
    pub chromatic: f32,
    pub tint: Option<[u8; 3]>,
}

impl Default for ResolvedCrtScreen {
    fn default() -> Self {
        Self {
            enabled: false,
            scanlines: 0.35,
            vignette: 0.35,
            curvature: 0.25,
            flicker: 0.15,
            chromatic: 0.20,
            tint: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CodeBlockStyle {
    #[default]
    Holo,
    Ember,
    Cyberpunk,
    Theme,
}

impl CodeBlockStyle {
    pub fn from_str_name(s: &str) -> Self {
        match s {
            "ember" => Self::Ember,
            "cyberpunk" => Self::Cyberpunk,
            "theme" => Self::Theme,
            _ => Self::Holo,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedCodeBlockFx {
    pub enabled: bool,
    pub style: CodeBlockStyle,
    pub flicker: bool,
    pub hover_scan: bool,
    pub border_glow: bool,
    pub lang_badge: bool,
    pub copy_button: bool,
}

impl Default for ResolvedCodeBlockFx {
    fn default() -> Self {
        Self {
            enabled: false,
            style: CodeBlockStyle::Holo,
            flicker: true,
            hover_scan: true,
            border_glow: true,
            lang_badge: true,
            copy_button: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedColorGlow {
    pub enabled: bool,
    pub intensity: f32,
    pub include_ui: bool,
}

impl Default for ResolvedColorGlow {
    fn default() -> Self {
        Self {
            enabled: false,
            intensity: 1.0,
            include_ui: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedGalaxyPane {
    pub solar_systems: bool,
    pub glow: f32,
    pub show_labels: bool,
    pub paused: bool,
    pub filter: String,
    pub solar_toggle_cmd: Option<String>,
}

impl Default for ResolvedGalaxyPane {
    fn default() -> Self {
        Self {
            solar_systems: false,
            glow: 1.0,
            show_labels: true,
            paused: false,
            filter: String::new(),
            solar_toggle_cmd: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResolvedEffectsPatch {
    pub focus_spotlight: Option<ResolvedSpotlight>,
    pub crt_boot: Option<ResolvedCrtBoot>,
    pub crt_screen: Option<ResolvedCrtScreen>,
    pub code_blocks: Option<ResolvedCodeBlockFx>,
    pub color_glow: Option<ResolvedColorGlow>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ActiveVisualEffects {
    pub focus_spotlight: ResolvedSpotlight,
    pub crt_boot: Option<ResolvedCrtBoot>,
    pub crt_screen: ResolvedCrtScreen,
    pub code_blocks: ResolvedCodeBlockFx,
    pub color_glow: ResolvedColorGlow,
}

impl ActiveVisualEffects {
    pub fn any_active(&self) -> bool {
        self.focus_spotlight.enabled
            || self.crt_boot.is_some()
            || self.crt_screen.enabled
            || self.code_blocks.enabled
            || self.color_glow.enabled
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct PluginVisualState {
    pub spotlight: Option<ResolvedSpotlight>,
    pub crt_boot: Option<ResolvedCrtBoot>,
    pub last_boot_seen: u64,
    pub crt_screen: Option<ResolvedCrtScreen>,
    pub code_blocks: Option<ResolvedCodeBlockFx>,
    pub color_glow: Option<ResolvedColorGlow>,
}

pub(super) fn resolve_command(
    plugin: &str,
    cmd: Option<&str>,
    declared: &[String],
) -> (Option<String>, bool) {
    let Some(c) = cmd.filter(|s| !s.is_empty()) else {
        return (None, false);
    };
    if declared.iter().any(|d| d == c) {
        (Some(format!("{plugin}/{c}")), false)
    } else {
        (None, true)
    }
}

pub(super) fn resolve_patch(
    plugin: &str,
    patch: EffectsPatch,
    declared: &[String],
) -> (ResolvedEffectsPatch, Vec<String>) {
    let mut bad_cmds = Vec::new();
    let focus_spotlight = patch.focus_spotlight.map(|s: FocusSpotlightSpec| {
        let (exit_cmd, bad) = resolve_command(plugin, s.exit_cmd.as_deref(), declared);
        if bad && let Some(c) = s.exit_cmd {
            bad_cmds.push(c);
        }
        ResolvedSpotlight {
            enabled: s.enabled,
            column_width: s.column_width.clamp(200.0, 2000.0),
            typewriter_font: s.font.as_deref() == Some("typewriter"),
            ligatures: s.ligatures,
            tint: s.tint.as_deref().and_then(color),
            sparkles: s.sparkles,
            exit_cmd,
            hide_chrome: s.hide_chrome,
            center_height: if s.center_height.is_finite() {
                s.center_height.clamp(0.2, 0.8)
            } else {
                0.5
            },
        }
    });
    let crt_boot = patch.crt_boot.map(|b: CrtBootSpec| ResolvedCrtBoot {
        trigger_seq: b.trigger_seq,
        duration_ms: b.duration_ms.clamp(200, 10_000),
        tint: b.tint.as_deref().and_then(color),
    });
    let crt_screen = patch.crt_screen.map(|c: CrtScreenSpec| ResolvedCrtScreen {
        enabled: c.enabled,
        scanlines: c.scanlines.clamp(0.0, 1.0),
        vignette: c.vignette.clamp(0.0, 1.0),
        curvature: c.curvature.clamp(0.0, 1.0),
        flicker: c.flicker.clamp(0.0, 1.0),
        chromatic: c.chromatic.clamp(0.0, 1.0),
        tint: c.tint.as_deref().and_then(color),
    });
    let code_blocks = patch.code_blocks.map(|cb: CodeBlockFxSpec| ResolvedCodeBlockFx {
        enabled: cb.enabled,
        style: CodeBlockStyle::from_str_name(&cb.style),
        flicker: cb.flicker,
        hover_scan: cb.hover_scan,
        border_glow: cb.border_glow,
        lang_badge: cb.lang_badge,
        copy_button: cb.copy_button,
    });
    let color_glow = patch.color_glow.map(|g: ColorGlowSpec| ResolvedColorGlow {
        enabled: g.enabled,
        intensity: g.intensity.clamp(0.0, 2.0),
        include_ui: g.include_ui,
    });
    (
        ResolvedEffectsPatch {
            focus_spotlight,
            crt_boot,
            crt_screen,
            code_blocks,
            color_glow,
        },
        bad_cmds,
    )
}

pub(super) fn resolve_galaxy(
    plugin: &str,
    g: GalaxyPaneSpec,
    declared: &[String],
    filter_cap: String,
) -> (ResolvedGalaxyPane, bool) {
    let (solar_toggle_cmd, bad) = resolve_command(plugin, g.solar_toggle_cmd.as_deref(), declared);
    (
        ResolvedGalaxyPane {
            solar_systems: g.solar_systems,
            glow: g.glow.clamp(0.0, 2.0),
            show_labels: g.show_labels,
            paused: g.paused,
            filter: filter_cap,
            solar_toggle_cmd,
        },
        bad,
    )
}

pub(super) fn merge_effects(
    by_plugin: &mut BTreeMap<String, PluginVisualState>,
    global_boot_seq: &mut u64,
    last_boot: &mut Option<ResolvedCrtBoot>,
) -> ActiveVisualEffects {
    let mut out = ActiveVisualEffects::default();
    if by_plugin.is_empty() {
        *last_boot = None;
        return out;
    }
    for st in by_plugin.values_mut() {
        if let Some(sp) = &st.spotlight
            && sp.enabled
        {
            out.focus_spotlight = sp.clone();
        }
        if let Some(boot) = &st.crt_boot
            && boot.trigger_seq > st.last_boot_seen
        {
            st.last_boot_seen = boot.trigger_seq;
            *global_boot_seq = global_boot_seq.wrapping_add(1).max(1);
            *last_boot = Some(ResolvedCrtBoot {
                trigger_seq: *global_boot_seq,
                duration_ms: boot.duration_ms,
                tint: boot.tint,
            });
        }
        if let Some(crt) = st.crt_screen
            && crt.enabled
        {
            out.crt_screen = crt;
        }
        if let Some(cb) = st.code_blocks
            && cb.enabled
        {
            out.code_blocks = cb;
        }
        if let Some(cg) = st.color_glow
            && cg.enabled
        {
            out.color_glow = cg;
        }
    }
    out.crt_boot = *last_boot;
    out
}

mod common;

#[path = "it/alt_keys.rs"]
mod alt_keys;
#[path = "it/anim2.rs"]
mod anim2;
#[path = "it/app.rs"]
mod app;
#[path = "it/big_folder_ux.rs"]
mod big_folder_ux;
#[path = "it/bigcost.rs"]
mod bigcost;
#[path = "it/bignote_prefetch.rs"]
mod bignote_prefetch;
#[path = "it/bignote_screens.rs"]
mod bignote_screens;
#[path = "it/bignote_stale.rs"]
mod bignote_stale;
#[path = "it/bugs3.rs"]
mod bugs3;
#[path = "it/buttons.rs"]
mod buttons;
#[cfg(feature = "calendar")]
#[path = "it/calendar.rs"]
mod calendar;
#[path = "it/caret_anim.rs"]
mod caret_anim;
#[cfg(feature = "codehl")]
#[path = "it/codehl.rs"]
mod codehl;
#[path = "it/compact.rs"]
mod compact;
#[path = "it/dead_links.rs"]
mod dead_links;
#[path = "it/deleted_open.rs"]
mod deleted_open;
#[path = "it/dock.rs"]
mod dock;
#[path = "it/editor.rs"]
mod editor;
#[path = "it/editor_easy.rs"]
mod editor_easy;
#[path = "it/editor_engine.rs"]
mod editor_engine;
#[path = "it/editor_tree.rs"]
mod editor_tree;
#[path = "it/editor_ux.rs"]
mod editor_ux;
#[path = "it/editor_zoom.rs"]
mod editor_zoom;
#[path = "it/embeds.rs"]
mod embeds;
#[cfg(feature = "excalidraw")]
#[path = "it/excalidraw.rs"]
mod excalidraw;
#[cfg(all(feature = "excalidraw", feature = "typst"))]
#[path = "it/to_math.rs"]
mod to_math;
#[path = "it/find_regex.rs"]
mod find_regex;
#[path = "it/find_preview.rs"]
mod find_preview;
#[path = "it/drag_cursor.rs"]
mod drag_cursor;
#[path = "it/find_keep.rs"]
mod find_keep;
#[path = "it/fixes.rs"]
mod fixes;
#[path = "it/folder_notes.rs"]
mod folder_notes;
#[cfg(feature = "git")]
#[path = "it/git.rs"]
mod git;
#[cfg(feature = "git")]
#[path = "it/git_hunks.rs"]
mod git_hunks;
#[cfg(feature = "git")]
#[path = "it/git_v2.rs"]
mod git_v2;
#[path = "it/heading_fold.rs"]
mod heading_fold;
#[path = "it/hl_screens.rs"]
mod hl_screens;
#[cfg(feature = "graph")]
#[path = "it/graph.rs"]
mod graph;
#[path = "it/history.rs"]
mod history;
#[path = "it/hover.rs"]
mod hover;
#[cfg(feature = "i18n")]
#[path = "it/i18n.rs"]
mod i18n;
#[path = "it/icons.rs"]
mod icons;
#[path = "it/images.rs"]
mod images;
#[path = "it/indent_guides.rs"]
mod indent_guides;
#[cfg(feature = "kanban")]
#[path = "it/kanban.rs"]
mod kanban;
#[path = "it/larp.rs"]
mod larp;
#[path = "it/layout.rs"]
mod layout;
#[cfg(feature = "font-lilex")]
#[path = "it/ligatures.rs"]
mod ligatures;
#[path = "it/ligatures_preview.rs"]
mod ligatures_preview;
#[path = "it/link_names.rs"]
mod link_names;
#[path = "it/links_dnd.rs"]
mod links_dnd;
#[path = "it/lists_big.rs"]
mod lists_big;
#[path = "it/tables_batch.rs"]
mod tables_batch;
#[path = "it/tabs_dock.rs"]
mod tabs_dock;
#[path = "it/live.rs"]
mod live;
#[cfg(feature = "typst")]
#[path = "it/math_auto.rs"]
mod math_auto;
#[cfg(feature = "typst")]
#[path = "it/math_complete.rs"]
mod math_complete;
#[cfg(feature = "typst")]
#[path = "it/math_hold.rs"]
mod math_hold;
#[cfg(feature = "typst")]
#[path = "it/math_select.rs"]
mod math_select;
#[cfg(feature = "typst")]
#[path = "it/math_syntax.rs"]
mod math_syntax;
#[path = "it/md_fixes.rs"]
mod md_fixes;
#[path = "it/md_preview.rs"]
mod md_preview;
#[path = "it/menus_ctx.rs"]
mod menus_ctx;
#[cfg(feature = "mermaid")]
#[path = "it/merfix.rs"]
mod merfix;
#[cfg(feature = "mermaid")]
#[path = "it/mermaid.rs"]
mod mermaid;
#[cfg(not(feature = "mermaid"))]
#[path = "it/mermaid_off.rs"]
mod mermaid_off;
#[cfg(feature = "mermaid")]
#[path = "it/mermaid_ux.rs"]
mod mermaid_ux;
#[path = "it/middle_click.rs"]
mod middle_click;
#[path = "it/newnote.rs"]
mod newnote;
#[path = "it/newtab.rs"]
mod newtab;
#[path = "it/open_big.rs"]
mod open_big;
#[path = "it/open_failed.rs"]
mod open_failed;
#[path = "it/open_lazy.rs"]
mod open_lazy;
#[path = "it/own_editor.rs"]
mod own_editor;
#[path = "it/own_editor_big.rs"]
mod own_editor_big;
#[path = "it/own_editor_edit.rs"]
mod own_editor_edit;
#[path = "it/own_editor_keys.rs"]
mod own_editor_keys;
#[path = "it/own_integration.rs"]
mod own_integration;
#[path = "it/panels.rs"]
mod panels;
#[path = "it/pasted_images.rs"]
mod pasted_images;
#[cfg(feature = "pdf-view")]
#[path = "it/pdf.rs"]
mod pdf;
#[cfg(feature = "plugins")]
#[path = "it/plugins.rs"]
mod plugins;
#[path = "it/preview_bugs.rs"]
mod preview_bugs;
#[path = "it/preview_c2.rs"]
mod preview_c2;
#[cfg(feature = "typst")]
#[path = "it/preview_look.rs"]
mod preview_look;
#[cfg(feature = "typst")]
#[path = "it/preview_stable.rs"]
mod preview_stable;
#[path = "it/professional.rs"]
mod professional;
#[path = "it/readable_width.rs"]
mod readable_width;
#[path = "it/render.rs"]
mod render;
#[path = "it/restore_prefetch.rs"]
mod restore_prefetch;
#[path = "it/scroll_align.rs"]
mod scroll_align;
#[path = "it/scroll_jump.rs"]
mod scroll_jump;
#[path = "it/scroll_memory.rs"]
mod scroll_memory;
#[path = "it/scroll_up.rs"]
mod scroll_up;
#[path = "it/settings.rs"]
mod settings;
#[path = "it/settings_inputs.rs"]
mod settings_inputs;
#[path = "it/settings_tree.rs"]
mod settings_tree;
#[path = "it/settings_window.rs"]
mod settings_window;
#[path = "it/sidebar_width.rs"]
mod sidebar_width;
#[path = "it/small_ux.rs"]
mod small_ux;
#[cfg(all(feature = "calendar", feature = "git", feature = "typst"))]
#[path = "it/sidecollapse.rs"]
mod sidecollapse;
#[path = "it/sidepane_dock.rs"]
mod sidepane_dock;
#[cfg(feature = "spell")]
#[path = "it/spell.rs"]
mod spell;
#[cfg(feature = "spell")]
#[path = "it/spell_ui.rs"]
mod spell_ui;
#[cfg(feature = "updater")]
#[path = "it/updater.rs"]
mod updater;
#[path = "it/startup_ux.rs"]
mod startup_ux;
#[path = "it/sync_enable.rs"]
mod sync_enable;
#[cfg(all(feature = "terminal", unix))]
#[path = "it/terminal.rs"]
mod terminal;
#[path = "it/themes.rs"]
mod themes;
#[path = "it/title_bar.rs"]
mod title_bar;
#[path = "it/trash.rs"]
mod trash;
#[path = "it/tree_dnd.rs"]
mod tree_dnd;
#[path = "it/tree_os_drop.rs"]
mod tree_os_drop;
#[path = "it/tree_link.rs"]
mod tree_link;
#[path = "it/tree_menu.rs"]
mod tree_menu;
#[path = "it/tree_states.rs"]
mod tree_states;
#[path = "it/tree_ux.rs"]
mod tree_ux;
#[path = "it/typewriter.rs"]
mod typewriter;
#[cfg(feature = "typst")]
#[path = "it/typst_ui.rs"]
mod typst_ui;
#[cfg(feature = "typst")]
#[path = "it/typst_wait.rs"]
mod typst_wait;
#[path = "it/untitled.rs"]
mod untitled;
#[path = "it/viewmode_newtab.rs"]
mod viewmode_newtab;
#[path = "it/ux.rs"]
mod ux;
#[path = "it/ux_m2_dialogs_find.rs"]
mod ux_m2_dialogs_find;
#[path = "it/ux_m2_polish_a11y.rs"]
mod ux_m2_polish_a11y;
#[path = "it/ux_m2_sidebar.rs"]
mod ux_m2_sidebar;
#[path = "it/ux_w1.rs"]
mod ux_w1;
#[path = "it/ux_w3.rs"]
mod ux_w3;
#[cfg(feature = "typst")]
#[path = "it/ux_w3_symbols.rs"]
mod ux_w3_symbols;
#[path = "it/uxfix.rs"]
mod uxfix;
#[path = "it/uxpolish.rs"]
mod uxpolish;
#[path = "it/viewmenu.rs"]
mod viewmenu;
#[path = "it/viewports.rs"]
mod viewports;
#[path = "it/vlinks.rs"]
mod vlinks;
#[path = "it/watch_limit.rs"]
mod watch_limit;
#[path = "it/wiki_nonblock.rs"]
mod wiki_nonblock;

#[path = "e2e/driver.rs"]
mod driver;
#[path = "e2e/tier1_core.rs"]
mod tier1_core;
#[path = "e2e/tier1_excalidraw_m3.rs"]
mod tier1_excalidraw_m3;
#[path = "e2e/tier1_git_m4.rs"]
mod tier1_git_m4;
#[path = "e2e/tier1_ux_m2.rs"]
mod tier1_ux_m2;

use gpui_kit::{App, KeyBinding};

gpui_kit::actions!(
    eparna,
    [
        BookInfo,
        ShowXRay,
        ValidateBook,
        ShowCitations,
        OpenExport,
        OptimizeEpub,
        ExportNotes,
        CopySelection,
        ToggleRtl,
        OpenFile,
        ToggleFullscreen,
        NewWindow,
        ExportSync,
        ImportSync,
        ExportKoreader,
        ImportKoreader,
        ShowShortcuts,
        ToggleFindBar,
        ToggleBookmark,
        ToggleCommandPalette,
        ToggleZenMode,
        ToggleSidebar,
        ToggleSplitPane,
    ]
);

/// Display label for the primary platform modifier key (`Cmd` on macOS, `Ctrl` elsewhere).
pub const fn mod_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    }
}

pub fn bind_default_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("secondary-o", OpenFile, Some("ReaderView")),
        KeyBinding::new("secondary-f", ToggleFindBar, Some("ReaderView")),
        KeyBinding::new("secondary-b", ToggleBookmark, Some("ReaderView")),
        KeyBinding::new("secondary-c", CopySelection, Some("ReaderView")),
        KeyBinding::new("secondary-k", ToggleCommandPalette, Some("ReaderView")),
        KeyBinding::new("secondary-\\", ToggleSidebar, Some("ReaderView")),
        KeyBinding::new("secondary-shift-s", ToggleSplitPane, Some("ReaderView")),
        KeyBinding::new("f11", ToggleFullscreen, Some("ReaderView")),
        KeyBinding::new("f1", ShowShortcuts, Some("ReaderView")),
        KeyBinding::new("r", ToggleRtl, Some("ReaderView")),
        KeyBinding::new("z", ToggleZenMode, Some("ReaderView")),
    ]);
}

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

pub fn bind_default_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-o", OpenFile, Some("ReaderView")),
        KeyBinding::new("ctrl-f", ToggleFindBar, Some("ReaderView")),
        KeyBinding::new("ctrl-b", ToggleBookmark, Some("ReaderView")),
        KeyBinding::new("ctrl-c", CopySelection, Some("ReaderView")),
        KeyBinding::new("ctrl-k", ToggleCommandPalette, Some("ReaderView")),
        KeyBinding::new("ctrl-\\", ToggleSidebar, Some("ReaderView")),
        KeyBinding::new("ctrl-shift-s", ToggleSplitPane, Some("ReaderView")),
        KeyBinding::new("f11", ToggleFullscreen, Some("ReaderView")),
        KeyBinding::new("f1", ShowShortcuts, Some("ReaderView")),
        KeyBinding::new("r", ToggleRtl, Some("ReaderView")),
        KeyBinding::new("z", ToggleZenMode, Some("ReaderView")),
    ]);
}

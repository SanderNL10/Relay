//! What happens when something in the window is clicked or changed, one file per screen.

pub(crate) mod backup;
pub(crate) mod clicker;
pub(crate) mod floating_bar;
pub(crate) mod macro_editor;
pub(crate) mod macro_library;
pub(crate) mod plugins;
pub(crate) mod scheduler;
pub(crate) mod settings;
pub(crate) mod themes;
pub(crate) mod trigger;
pub(crate) mod updates;
pub(crate) mod welcome;
pub(crate) mod window;

use crate::app::*;

pub(crate) fn wire_all(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>, tray: &Rc<TrayHandle>) {
    window::wire_window(ui, eng, state, tray);
    clicker::wire_clicker(ui, eng, state);
    trigger::wire_trigger(ui, eng, state);
    macro_editor::wire_macro_editor(ui, eng, state);
    macro_library::wire_macro_library(ui, eng, state);
    floating_bar::wire_floating_bar(ui, eng, state);
    settings::wire_settings(ui, eng, state);
    updates::wire_updates(ui, eng, state);
    plugins::wire_plugins(ui, eng, state);
    backup::wire_backup(ui, eng, state);
    welcome::wire_welcome(ui, eng, state);
    themes::wire_themes(ui, eng, state);
    scheduler::wire_scheduler(ui, eng, state);
    plugins::refresh_plugin_flags_and_nav(ui, eng);
}

//! Everything the window remembers between callbacks.

use crate::app::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickMode {
    None,
    FixedClick,
    MultiClick,
    MacroClick,
    EditStepClick,
    TriggerArea,
    TriggerImage,
}

pub(crate) struct UiState {
    pub(crate) selected_step: Option<usize>,
    pub(crate) capture_keys: bool,
    pub(crate) rebind_step_key: bool,
    pub(crate) rebinding_slot: Option<u8>,
    pub(crate) pick_mode: PickMode,
    pub(crate) pick_armed: bool,
    pub(crate) pick_r_armed: bool,
    /// Right button went down to finish; the picker closes when it is released.
    pub(crate) pick_r_closing: bool,
    /// Where and when the last macro click was added, for the ring pulse.
    pub(crate) pick_pulse: Option<((i32, i32), Instant)>,
    pub(crate) pick_placed: usize,
    pub(crate) last_live_state: std::cell::Cell<u8>,
    pub(crate) prev_keys: [bool; 256],
    pub(crate) saved_macros: Vec<(String, usize, Option<String>)>,
    pub(crate) toast_until: Option<Instant>,
    pub(crate) clear_confirm_until: Option<Instant>,
    pub(crate) delete_preset_confirm: Option<(usize, Instant)>,
    pub(crate) undo: RefCell<undo::UndoHistory>,
    pub(crate) macro_baseline: Option<String>,
    pub(crate) pending_macro_load: Option<(i32, Instant)>,
    pub(crate) pick_minimized: bool,
    pub(crate) pick_hid_main: bool,
    pub(crate) pick_hid_hud: bool,
    pub(crate) pick_overlay: Option<pick_overlay::PickOverlay>,
    pub(crate) capture_gen: u64,
    pub(crate) color_snapshot: Option<screen_trigger::ScreenSnapshot>,
    pub(crate) color_area_first: Option<(i32, i32)>,
    pub(crate) color_drag_cur: Option<(i32, i32)>,
    pub(crate) color_hover_pt: Option<(i32, i32)>,
    pub(crate) color_hover_rect: Option<(i32, i32, i32, i32)>,
    pub(crate) preview_tmpl: RefCell<Option<Arc<screen_trigger::ImageTemplate>>>,
    pub(crate) hud: Option<floating_bar::FloatingBar>,
    pub(crate) spot_gear: Option<SpotGearWindow>,
    pub(crate) copied_spot: Option<types::MultiSpot>,
    pub(crate) selected_spot: Option<usize>,
    pub(crate) dragging_spot: Option<usize>,
    pub(crate) scheduler: Option<scheduler::SchedulerHandle>,
    pub(crate) live_bg: Option<themes::LiveBgRenderer>,
    /// The "Moving themes" switch, and how fast this PC can move them.
    pub(crate) theme_moving: bool,
    pub(crate) frame_governor: themes::FrameGovernor,
    pub(crate) live_bg_next_at: Option<Instant>,
    pub(crate) media_frames: Vec<(Vec<u8>, u32, u32, u32)>,
    pub(crate) media_frame_idx: usize,
    pub(crate) media_next_at: Option<Instant>,
    /// Backdrop pictures were freed while the window sat in the tray.
    pub(crate) bg_released: bool,
    pub(crate) relay_previews: Vec<relay_file::RelayImportPreview>,
    pub(crate) relay_conflicts: Vec<relay_file::ConflictAction>,
    pub(crate) last_synced_clicks: u64,
    pub(crate) last_synced_cps_x10: u32,
    pub(crate) last_synced_state: u8,
    pub(crate) update_available: Option<ReleaseInfo>,
    pub(crate) update_checking: bool,
    pub(crate) update_downloading: bool,
    pub(crate) update_confirm_until: Option<Instant>,
    pub(crate) update_status: Option<String>,
    pub(crate) update_tx: Sender<UpdateEvent>,
    pub(crate) update_rx: Receiver<UpdateEvent>,
    pub(crate) plugin_host: host::PluginHost,
    pub(crate) cloud_catalog: Vec<catalog::CloudPluginEntry>,
    pub(crate) cloud_installed: Vec<catalog::InstalledPluginMeta>,
    pub(crate) cloud_loading: bool,
    pub(crate) cloud_offline: bool,
    pub(crate) cloud_downloading_id: Option<String>,
    pub(crate) cloud_queue: std::collections::VecDeque<String>,
    /// The running download is no longer wanted.
    pub(crate) cloud_cancelled: bool,
    pub(crate) cloud_tx: Sender<callbacks::plugins::CloudPluginEvent>,
    pub(crate) cloud_rx: Receiver<callbacks::plugins::CloudPluginEvent>,
}

impl UiState {
    pub(crate) fn new() -> Self {
        let (update_tx, update_rx) = mpsc::channel();
        let (cloud_tx, cloud_rx) = mpsc::channel();
        Self {
            selected_step: None,
            capture_keys: false,
            rebind_step_key: false,
            rebinding_slot: None,
            pick_mode: PickMode::None,
            pick_armed: false,
            pick_r_armed: false,
            pick_r_closing: false,
            pick_pulse: None,
            pick_placed: 0,
            last_live_state: std::cell::Cell::new(STATE_IDLE),
            prev_keys: [false; 256],
            saved_macros: load_saved_macro_summaries(),
            toast_until: None,
            clear_confirm_until: None,
            delete_preset_confirm: None,
            undo: RefCell::default(),
            macro_baseline: None,
            pending_macro_load: None,
            pick_minimized: false,
            pick_hid_main: false,
            pick_hid_hud: false,
            pick_overlay: None,
            capture_gen: 0,
            color_snapshot: None,
            color_area_first: None,
            color_drag_cur: None,
            color_hover_pt: None,
            color_hover_rect: None,
            preview_tmpl: RefCell::new(None),
            hud: None,
            spot_gear: None,
            copied_spot: None,
            selected_spot: None,
            dragging_spot: None,
            scheduler: None,
            live_bg: None,
            theme_moving: true,
            frame_governor: Default::default(),
            live_bg_next_at: None,
            media_frames: Vec::new(),
            media_frame_idx: 0,
            media_next_at: None,
            bg_released: false,
            relay_previews: Vec::new(),
            relay_conflicts: Vec::new(),
            last_synced_clicks: u64::MAX,
            last_synced_cps_x10: u32::MAX,
            last_synced_state: u8::MAX,
            update_available: None,
            update_checking: false,
            update_downloading: false,
            update_confirm_until: None,
            update_status: None,
            update_tx,
            update_rx,
            plugin_host: host::PluginHost::new(),
            cloud_catalog: Vec::new(),
            cloud_installed: Vec::new(),
            cloud_loading: false,
            cloud_offline: false,
            cloud_downloading_id: None,
            cloud_queue: Default::default(),
            cloud_cancelled: false,
            cloud_tx,
            cloud_rx,
        }
    }

    pub(crate) fn refresh_saved_macros(&mut self) {
        self.saved_macros = load_saved_macro_summaries();
    }


    pub(crate) fn snapshot_keys(&mut self) {
        for (vk, key) in self.prev_keys.iter_mut().enumerate().take(255).skip(1) {
            *key = is_vk_down(vk as i32);
        }
    }

    pub(crate) fn is_capturing_any_key(&self) -> bool {
        self.capture_keys || self.rebind_step_key || self.rebinding_slot.is_some()
    }
}

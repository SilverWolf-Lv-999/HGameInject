use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use parking_lot::RwLock;

use crate::hooks::HookId;
use crate::inject_log::{Level, write_line};
use crate::modules::bus::EventKind;
use crate::modules::context::ModuleContext;
use crate::modules::harness::Harness;
use crate::modules::info::{ModuleCategory, ModuleInfo};
use crate::modules::runtime::Module;
use crate::modules::schema::ConfigSchema;
use crate::platform::godot::{GodotHandler, GodotTargets};

const NAME: &str = "ForceBullet";
const FLAGS: u32 = EventKind::Update.flag()
    | EventKind::Open.flag()
    | EventKind::Close.flag()
    | EventKind::Config.flag();
const DEFAULT_AMMO: &str = "live";
const PUMP_INTERVAL: u64 = 12;
const EMPTY_REFRESH_PUMPS: u64 = 600;
const LOST_TARGET_LIMIT: u64 = 3;
const SCHEMA: &[ConfigSchema] = &[ConfigSchema::select(
    "ammo",
    "强制弹药",
    DEFAULT_AMMO,
    &["live", "blank"],
)];

static CALL_STATE: RwLock<Option<Weak<ForceBulletState>>> = RwLock::new(None);
static ORIGINAL_CALL: AtomicUsize = AtomicUsize::new(0);
static PUMP_COUNTER: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static PUMPING: Cell<bool> = const { Cell::new(false) };
}

pub fn harness() -> Harness {
    Harness::new(
        ModuleInfo::new(
            NAME,
            "让打出的弹药固定为红色实弹或蓝色空包弹",
            ModuleCategory::Combat,
            0,
            FLAGS,
        ),
        |context| Box::new(ForceBulletModule::new(context)),
    )
}

struct ForceBulletState {
    handler: RwLock<Option<Arc<GodotHandler>>>,
    targets: RwLock<GodotTargets>,
    live: AtomicBool,
    enabled: AtomicBool,
    refreshRequested: AtomicBool,
    pumps: AtomicU64,
    nextRefresh: AtomicU64,
    lostTargets: AtomicU64,
    signature: RwLock<String>,
}

impl ForceBulletState {
    fn new() -> ForceBulletState {
        ForceBulletState {
            handler: RwLock::new(None),
            targets: RwLock::new(emptyTargets()),
            live: AtomicBool::new(true),
            enabled: AtomicBool::new(false),
            refreshRequested: AtomicBool::new(false),
            pumps: AtomicU64::new(0),
            nextRefresh: AtomicU64::new(0),
            lostTargets: AtomicU64::new(0),
            signature: RwLock::new(String::new()),
        }
    }

    fn setHandler(&self, handler: Option<Arc<GodotHandler>>) {
        *self.handler.write() = handler;
    }

    fn setLive(&self, live: bool) {
        self.live.store(live, Ordering::Release);
    }

    fn requestRefresh(&self) {
        self.refreshRequested.store(true, Ordering::Release);
    }

    fn activate(&self) {
        self.enabled.store(true, Ordering::Release);
        self.requestRefresh();
    }

    fn deactivate(&self) {
        self.enabled.store(false, Ordering::Release);
        self.setHandler(None);
        *self.targets.write() = emptyTargets();
        self.signature.write().clear();
    }

    fn pump(&self) {
        if !self.enabled.load(Ordering::Acquire) {
            return;
        }
        let handler = self.handler.read().clone();
        let Some(handler) = handler else {
            return;
        };
        let pumps = self.pumps.fetch_add(1, Ordering::AcqRel) + 1;
        let needsRefresh = self.refreshRequested.swap(false, Ordering::AcqRel)
            || pumps >= self.nextRefresh.load(Ordering::Acquire);
        if needsRefresh {
            self.refresh(&handler, pumps);
        }
        let targets = *self.targets.read();
        if targets.singlePlayer.is_none() && targets.multiplayer.is_none() {
            return;
        }
        let hits = handler.force(&targets, self.live.load(Ordering::Acquire));
        if hits == 0 {
            let lost = self.lostTargets.fetch_add(1, Ordering::AcqRel) + 1;
            if lost >= LOST_TARGET_LIMIT {
                *self.targets.write() = emptyTargets();
                self.requestRefresh();
            }
        } else {
            self.lostTargets.store(0, Ordering::Release);
        }
    }

    fn refresh(&self, handler: &GodotHandler, pumps: u64) {
        match handler.findTargets() {
            Ok(found) => {
                *self.targets.write() = found;
                self.lostTargets.store(0, Ordering::Release);
                let delay = if found.singlePlayer.is_some() || found.multiplayer.is_some() {
                    u64::MAX
                } else {
                    pumps.saturating_add(EMPTY_REFRESH_PUMPS)
                };
                self.nextRefresh.store(delay, Ordering::Release);
                let signature = format!(
                    "{}:{}:{}:{}:{}",
                    found.singlePlayer.is_some(),
                    found.multiplayer.is_some(),
                    found.scanned,
                    found.rootChildren,
                    found.failedCalls
                );
                if *self.signature.read() != signature {
                    *self.signature.write() = signature;
                    write_line(
                        Level::Info,
                        &format!(
                            "force bullet targets single={} multiplayer={} scanned={} rootChildren={} failed={}",
                            found.singlePlayer.is_some(),
                            found.multiplayer.is_some(),
                            found.scanned,
                            found.rootChildren,
                            found.failedCalls
                        ),
                    );
                }
            }
            Err(error) => {
                self.nextRefresh
                    .store(pumps.saturating_add(EMPTY_REFRESH_PUMPS), Ordering::Release);
                let message = format!("force bullet scan failed: {error}");
                if *self.signature.read() != message {
                    *self.signature.write() = message.clone();
                    write_line(Level::Warn, &message);
                }
            }
        }
    }
}

pub struct ForceBulletModule {
    context: RwLock<ModuleContext>,
    state: Arc<ForceBulletState>,
    hook: RwLock<Option<HookId>>,
}

impl ForceBulletModule {
    fn new(context: &ModuleContext) -> ForceBulletModule {
        ForceBulletModule {
            context: RwLock::new(context.clone()),
            state: Arc::new(ForceBulletState::new()),
            hook: RwLock::new(None),
        }
    }

    fn apply(&self, context: &ModuleContext) {
        let Some(state) = context.state() else {
            return;
        };
        let ammo: String = state.read("ammo", DEFAULT_AMMO.to_owned());
        self.state.setLive(!ammo.eq_ignore_ascii_case("blank"));
    }

    fn installHooks(&self, context: &ModuleContext) -> Result<(), String> {
        let handler = Arc::new(GodotHandler::create()?);
        let target = handler.callAddress();
        self.state.setHandler(Some(Arc::clone(&handler)));
        *CALL_STATE.write() = Some(Arc::downgrade(&self.state));
        PUMP_COUNTER.store(0, Ordering::Release);
        let Some(host) = crate::bootstrap::host() else {
            self.state.setHandler(None);
            *CALL_STATE.write() = None;
            return Err("host unavailable".to_owned());
        };
        let id = {
            let mut hooks = host.hooks().write();
            let id = match hooks.install_raw(target, variantCallHook as *const ()) {
                Ok(id) => id,
                Err(error) => {
                    *CALL_STATE.write() = None;
                    self.state.setHandler(None);
                    return Err(format!("force bullet hook failed: {error}"));
                }
            };
            ORIGINAL_CALL.store(hooks.trampoline(id) as usize, Ordering::Release);
            id
        };
        *self.hook.write() = Some(id);
        if let Some(logger) = context.logger() {
            logger.info("force bullet main thread hook installed");
        }
        Ok(())
    }

    fn removeHooks(&self) {
        *CALL_STATE.write() = None;
        ORIGINAL_CALL.store(0, Ordering::Release);
        let Some(id) = self.hook.write().take() else {
            return;
        };
        if let Some(host) = crate::bootstrap::host() {
            host.hooks().write().uninstall(id);
        }
    }
}

impl Module for ForceBulletModule {
    fn names(&self) -> &'static str {
        NAME
    }

    fn context(&self) -> &RwLock<ModuleContext> {
        &self.context
    }

    fn schema(&self) -> &'static [ConfigSchema] {
        SCHEMA
    }

    fn on_enable(&self, context: &ModuleContext) {
        self.apply(context);
        self.state.activate();
        match self.installHooks(context) {
            Ok(()) => {
                if let Some(logger) = context.logger() {
                    logger.info("force bullet enabled");
                }
            }
            Err(error) => {
                self.state.deactivate();
                if let Some(logger) = context.logger() {
                    logger.warn(&format!("force bullet unavailable: {error}"));
                }
            }
        }
    }

    fn on_disable(&self, context: &ModuleContext) {
        self.state.deactivate();
        self.removeHooks();
        if let Some(logger) = context.logger() {
            logger.info("force bullet disabled");
        }
    }

    fn on_config(&self, context: &ModuleContext, key: &str) {
        if key == "ammo" {
            self.apply(context);
            self.state.requestRefresh();
            if let Some(logger) = context.logger() {
                logger.info(&format!(
                    "force bullet ammo {}",
                    if self.state.live.load(Ordering::Acquire) {
                        "live"
                    } else {
                        "blank"
                    }
                ));
            }
        }
    }

    fn on_event(&self, _context: &mut ModuleContext, _kind: EventKind) {}
}

unsafe extern "system" fn variantCallHook(
    instance: *mut u8,
    method: *const u8,
    arguments: *const *const u8,
    argumentCount: i64,
    result: *mut u8,
    error: *mut u8,
) {
    let original = ORIGINAL_CALL.load(Ordering::Acquire);
    if original == 0 {
        return;
    }
    let original: unsafe extern "system" fn(
        *mut u8,
        *const u8,
        *const *const u8,
        i64,
        *mut u8,
        *mut u8,
    ) = unsafe { std::mem::transmute(original) };
    unsafe {
        original(instance, method, arguments, argumentCount, result, error);
    }
    if PUMP_COUNTER.fetch_add(1, Ordering::AcqRel) % PUMP_INTERVAL != 0 {
        return;
    }
    if PUMPING.with(Cell::get) {
        return;
    }
    let state = CALL_STATE.read().clone().and_then(|weak| weak.upgrade());
    let Some(state) = state else {
        return;
    };
    PUMPING.with(|flag| flag.set(true));
    state.pump();
    PUMPING.with(|flag| flag.set(false));
}

fn emptyTargets() -> GodotTargets {
    GodotTargets {
        singlePlayer: None,
        multiplayer: None,
        scanned: 0,
        rootChildren: 0,
        failedCalls: 0,
    }
}

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use parking_lot::RwLock;

use crate::hooks::{HookId, HookManager};
use crate::modules::bus::EventKind;
use crate::modules::context::ModuleContext;
use crate::modules::harness::Harness;
use crate::modules::info::{ModuleCategory, ModuleInfo};
use crate::modules::runtime::Module;
use crate::modules::schema::ConfigSchema;
use crate::platform::invector::InvectorHandler;

const NAME: &str = "InfiniteAmmo";
const FLAGS: u32 = EventKind::Update.flag() | EventKind::Open.flag() | EventKind::Close.flag();
const RETRY_TICKS: u64 = 120;
const SCHEMA: &[ConfigSchema] = &[];

static ACTIVE: AtomicBool = AtomicBool::new(false);
static TRIGGER_SHOT_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static HAS_AMMO_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static USE_AMMO_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static SHOT_HITS: AtomicU64 = AtomicU64::new(0);
static AMMO_HITS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static BYPASS_DEPTH: Cell<u32> = const { Cell::new(0) };
}

pub fn harness() -> Harness {
    Harness::new(
        ModuleInfo::new(
            NAME,
            "玩家开火不消耗弹匣与备用弹药",
            ModuleCategory::Combat,
            0,
            FLAGS,
        ),
        |context| Box::new(InfiniteAmmoModule::new(context)),
    )
}

struct BypassGuard {
    previousDepth: u32,
}

impl BypassGuard {
    fn enter() -> BypassGuard {
        let previousDepth = BYPASS_DEPTH.get();
        BYPASS_DEPTH.set(previousDepth.saturating_add(1));
        BypassGuard { previousDepth }
    }
}

impl Drop for BypassGuard {
    fn drop(&mut self) {
        BYPASS_DEPTH.set(self.previousDepth);
    }
}

struct HookIds {
    triggerShot: Option<HookId>,
    hasAmmo: Option<HookId>,
    useAmmo: Option<HookId>,
}

impl HookIds {
    const fn new() -> HookIds {
        HookIds {
            triggerShot: None,
            hasAmmo: None,
            useAmmo: None,
        }
    }
}

pub struct InfiniteAmmoModule {
    context: RwLock<ModuleContext>,
    hooks: RwLock<HookIds>,
    ticks: AtomicU64,
    nextRetry: AtomicU64,
    signature: RwLock<String>,
}

impl InfiniteAmmoModule {
    fn new(context: &ModuleContext) -> InfiniteAmmoModule {
        InfiniteAmmoModule {
            context: RwLock::new(context.clone()),
            hooks: RwLock::new(HookIds::new()),
            ticks: AtomicU64::new(0),
            nextRetry: AtomicU64::new(0),
            signature: RwLock::new(String::new()),
        }
    }

    fn install(&self, context: &ModuleContext) -> Result<(), String> {
        if self.hooks.read().triggerShot.is_some() {
            return Ok(());
        }
        let handler = InvectorHandler::create()?;
        let host = crate::bootstrap::host().ok_or_else(|| "host unavailable".to_owned())?;
        let mut hooks = host.hooks().write();
        let mut ids = HookIds::new();
        let installed = (|| -> Result<(), String> {
            let id = hooks
                .install_raw(
                    handler.triggerShot().address(),
                    triggerShotHook as *const (),
                )
                .map_err(|error| format!("TriggerShot hook failed: {error}"))?;
            TRIGGER_SHOT_ORIGINAL.store(hooks.trampoline(id) as usize, Ordering::Release);
            ids.triggerShot = Some(id);
            let id = hooks
                .install_raw(handler.hasAmmo().address(), hasAmmoHook as *const ())
                .map_err(|error| format!("HasAmmo hook failed: {error}"))?;
            HAS_AMMO_ORIGINAL.store(hooks.trampoline(id) as usize, Ordering::Release);
            ids.hasAmmo = Some(id);
            let id = hooks
                .install_raw(handler.useAmmo().address(), useAmmoHook as *const ())
                .map_err(|error| format!("UseAmmo hook failed: {error}"))?;
            USE_AMMO_ORIGINAL.store(hooks.trampoline(id) as usize, Ordering::Release);
            ids.useAmmo = Some(id);
            Ok(())
        })();
        if let Err(error) = installed {
            uninstall(&mut hooks, &mut ids);
            return Err(error);
        }
        SHOT_HITS.store(0, Ordering::Release);
        AMMO_HITS.store(0, Ordering::Release);
        *self.hooks.write() = ids;
        ACTIVE.store(true, Ordering::Release);
        if let Some(logger) = context.logger() {
            logger.info("infinite ammo hooks installed");
        }
        Ok(())
    }

    fn remove(&self) {
        ACTIVE.store(false, Ordering::Release);
        let mut ids = std::mem::replace(&mut *self.hooks.write(), HookIds::new());
        if let Some(host) = crate::bootstrap::host() {
            let mut hooks = host.hooks().write();
            uninstall(&mut hooks, &mut ids);
        } else {
            TRIGGER_SHOT_ORIGINAL.store(0, Ordering::Release);
            HAS_AMMO_ORIGINAL.store(0, Ordering::Release);
            USE_AMMO_ORIGINAL.store(0, Ordering::Release);
        }
    }

    fn retry(&self, context: &ModuleContext) {
        if self.hooks.read().triggerShot.is_some() {
            return;
        }
        match self.install(context) {
            Ok(()) => self.signature.write().clear(),
            Err(error) => {
                if *self.signature.read() == error {
                    return;
                }
                *self.signature.write() = error.clone();
                if let Some(logger) = context.logger() {
                    logger.warn(&format!("infinite ammo unavailable: {error}"));
                }
            }
        }
    }
}

impl Module for InfiniteAmmoModule {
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
        self.ticks.store(0, Ordering::Release);
        self.nextRetry.store(0, Ordering::Release);
        self.signature.write().clear();
        self.retry(context);
    }

    fn on_disable(&self, context: &ModuleContext) {
        self.remove();
        if let Some(logger) = context.logger() {
            logger.info("infinite ammo disabled");
        }
    }

    fn on_event(&self, context: &mut ModuleContext, kind: EventKind) {
        if kind != EventKind::Update {
            return;
        }
        let ticks = self.ticks.fetch_add(1, Ordering::AcqRel) + 1;
        if ticks < self.nextRetry.load(Ordering::Acquire) {
            return;
        }
        self.nextRetry
            .store(ticks.saturating_add(RETRY_TICKS), Ordering::Release);
        self.retry(context);
        if self.hooks.read().triggerShot.is_some() {
            if let Some(logger) = context.logger() {
                logger.debug(&format!(
                    "infinite ammo shots={} checks={}",
                    SHOT_HITS.load(Ordering::Relaxed),
                    AMMO_HITS.load(Ordering::Relaxed)
                ));
            }
        }
    }
}

fn uninstall(hooks: &mut HookManager, ids: &mut HookIds) {
    TRIGGER_SHOT_ORIGINAL.store(0, Ordering::Release);
    HAS_AMMO_ORIGINAL.store(0, Ordering::Release);
    USE_AMMO_ORIGINAL.store(0, Ordering::Release);
    if let Some(id) = ids.triggerShot.take() {
        hooks.uninstall(id);
    }
    if let Some(id) = ids.hasAmmo.take() {
        hooks.uninstall(id);
    }
    if let Some(id) = ids.useAmmo.take() {
        hooks.uninstall(id);
    }
}

unsafe extern "system" fn triggerShotHook(instance: usize) {
    let original = TRIGGER_SHOT_ORIGINAL.load(Ordering::Acquire);
    if original == 0 {
        return;
    }
    let original: unsafe extern "system" fn(usize) = unsafe { std::mem::transmute(original) };
    if !ACTIVE.load(Ordering::Acquire) {
        unsafe {
            original(instance);
        }
        return;
    }
    SHOT_HITS.fetch_add(1, Ordering::Relaxed);
    let _guard = BypassGuard::enter();
    unsafe {
        original(instance);
    }
}

unsafe extern "system" fn hasAmmoHook(instance: usize) -> u8 {
    if ACTIVE.load(Ordering::Acquire) && BYPASS_DEPTH.get() > 0 {
        AMMO_HITS.fetch_add(1, Ordering::Relaxed);
        return 1;
    }
    let original = HAS_AMMO_ORIGINAL.load(Ordering::Acquire);
    if original == 0 {
        return 0;
    }
    let original: unsafe extern "system" fn(usize) -> u8 = unsafe { std::mem::transmute(original) };
    unsafe { original(instance) }
}

unsafe extern "system" fn useAmmoHook(instance: usize, count: i32) {
    if ACTIVE.load(Ordering::Acquire) && BYPASS_DEPTH.get() > 0 {
        AMMO_HITS.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let original = USE_AMMO_ORIGINAL.load(Ordering::Acquire);
    if original == 0 {
        return;
    }
    let original: unsafe extern "system" fn(usize, i32) = unsafe { std::mem::transmute(original) };
    unsafe {
        original(instance, count);
    }
}

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use parking_lot::RwLock;

use crate::hooks::HookId;
use crate::modules::bus::EventKind;
use crate::modules::context::ModuleContext;
use crate::modules::harness::Harness;
use crate::modules::info::{ModuleCategory, ModuleInfo};
use crate::modules::runtime::Module;
use crate::modules::schema::ConfigSchema;
use crate::platform::invector::InvectorHandler;
use crate::platform::playmaker::{self, FsmVariable, PlayMakerHandler};
use crate::utility::math::MathUtility;

const NAME: &str = "DamageBoost";
const FLAGS: u32 = EventKind::Update.flag()
    | EventKind::Open.flag()
    | EventKind::Close.flag()
    | EventKind::Config.flag();
const DEFAULT_NAMES: &str = "HP,Health,Life,Lives,Vital,Heart";
const DEFAULT_MULTIPLIER: f64 = 2.0;
const REFRESH_TICKS: u64 = 120;
const SCHEMA: &[ConfigSchema] = &[
    ConfigSchema::text("variableNames", "PlayMaker生命变量", DEFAULT_NAMES),
    ConfigSchema::range(
        "multiplier",
        "伤害倍率",
        DEFAULT_MULTIPLIER,
        1.0,
        100.0,
        0.5,
    ),
    ConfigSchema::toggle("sceneOnly", "PlayMaker仅场景对象", true),
];

static DAMAGE_MULTIPLIER: AtomicU64 = AtomicU64::new(DEFAULT_MULTIPLIER.to_bits());
static DAMAGE_ACTIVE: AtomicBool = AtomicBool::new(false);
static DAMAGE_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static DAMAGE_VALUE_OFFSET: AtomicUsize = AtomicUsize::new(0);
static DAMAGE_APPLIED_OFFSET: AtomicUsize = AtomicUsize::new(0);
static DAMAGE_HITS: AtomicU64 = AtomicU64::new(0);

pub fn harness() -> Harness {
    Harness::new(
        ModuleInfo::new(
            NAME,
            "按倍率放大玩家对目标造成的最终伤害",
            ModuleCategory::Combat,
            0,
            FLAGS,
        ),
        |context| Box::new(DamageBoostModule::new(context)),
    )
}

pub struct DamageBoostModule {
    context: RwLock<ModuleContext>,
    handler: RwLock<Option<PlayMakerHandler>>,
    targets: RwLock<Vec<FsmVariable>>,
    patterns: RwLock<Vec<String>>,
    multiplier: RwLock<f64>,
    sceneOnly: AtomicBool,
    hooked: AtomicBool,
    invectorHook: RwLock<Option<HookId>>,
    ticks: AtomicU64,
    nextRefresh: AtomicU64,
    signature: RwLock<String>,
}

impl DamageBoostModule {
    fn new(context: &ModuleContext) -> DamageBoostModule {
        DamageBoostModule {
            context: RwLock::new(context.clone()),
            handler: RwLock::new(None),
            targets: RwLock::new(Vec::new()),
            patterns: RwLock::new(default_patterns()),
            multiplier: RwLock::new(DEFAULT_MULTIPLIER),
            sceneOnly: AtomicBool::new(true),
            hooked: AtomicBool::new(false),
            invectorHook: RwLock::new(None),
            ticks: AtomicU64::new(0),
            nextRefresh: AtomicU64::new(0),
            signature: RwLock::new("init".to_owned()),
        }
    }

    fn apply(&self, context: &ModuleContext) {
        let Some(state) = context.state() else {
            return;
        };
        let names: String = state.read("variableNames", DEFAULT_NAMES.to_owned());
        let multiplier: f64 = state.read("multiplier", DEFAULT_MULTIPLIER);
        let sceneOnly: bool = state.read("sceneOnly", true);
        let patterns: Vec<String> = names
            .split(|symbol: char| symbol == ',' || symbol == ';' || symbol == '|')
            .map(|entry| entry.trim().to_ascii_lowercase())
            .filter(|entry| !entry.is_empty())
            .collect();
        *self.patterns.write() = if patterns.is_empty() {
            default_patterns()
        } else {
            patterns
        };
        let clamped = MathUtility::clamp(multiplier as f32, 1.0, 100.0) as f64;
        *self.multiplier.write() = clamped;
        DAMAGE_MULTIPLIER.store(clamped.to_bits(), Ordering::Release);
        self.sceneOnly.store(sceneOnly, Ordering::Release);
        *self.signature.write() = "reset".to_owned();
    }

    fn refresh(&self, context: &ModuleContext) {
        if self.invectorHook.read().is_some() {
            return;
        }
        if let Err(error) = self.installInvector(context) {
            if crate::platform::host_runtime() == crate::platform::HostRuntime::Unknown {
                if *self.signature.read() != error {
                    *self.signature.write() = error.clone();
                    if let Some(logger) = context.logger() {
                        logger.warn(&format!("damage boost unavailable: {error}"));
                    }
                }
                return;
            }
            self.refreshPlayMaker(context);
        }
    }

    fn refreshPlayMaker(&self, context: &ModuleContext) {
        let mut handler = self.handler.write();
        if handler.is_none() {
            match PlayMakerHandler::create() {
                Ok(created) => *handler = Some(created),
                Err(error) => {
                    let message = format!("damage boost unavailable: {error}");
                    if *self.signature.read() != message {
                        *self.signature.write() = message.clone();
                        if let Some(logger) = context.logger() {
                            logger.warn(&message);
                        }
                    }
                    return;
                }
            }
        }
        let Some(handler) = handler.as_ref() else {
            return;
        };
        handler.attach();
        let patterns = self.patterns.read().clone();
        let multiplier = *self.multiplier.read();
        let sceneOnly = self.sceneOnly.load(Ordering::Acquire);
        let discovered = handler.variables();
        let mut selected = Vec::new();
        for variable in &discovered {
            let name = variable.name.to_ascii_lowercase();
            if name.contains("max") {
                continue;
            }
            if sceneOnly && variable.isGlobal {
                continue;
            }
            if !patterns
                .iter()
                .any(|pattern| name.contains(pattern.as_str()))
            {
                continue;
            }
            selected.push(variable.clone());
        }
        *self.targets.write() = selected.clone();
        playmaker::boostValues(&selected, multiplier);
        self.installHooks(context, handler);
        let Some(logger) = context.logger() else {
            return;
        };
        let (intHits, floatHits) = playmaker::boostHits();
        logger.debug(&format!(
            "damage boost hits int={intHits} float={floatHits}"
        ));
        let signature = selected
            .iter()
            .map(|entry| format!("{}@{}", entry.name, entry.fsm))
            .collect::<Vec<String>>()
            .join(",");
        if *self.signature.read() != signature {
            *self.signature.write() = signature;
            if selected.is_empty() {
                logger.warn(&format!(
                    "damage boost: no target matched, {} variables",
                    discovered.len()
                ));
                return;
            }
            let rendered = selected
                .iter()
                .take(12)
                .map(|entry| format!("{}@{}", entry.name, entry.fsm))
                .collect::<Vec<String>>()
                .join(", ");
            logger.info(&format!("damage boost x{multiplier:.2} on {rendered}"));
        }
    }

    fn installInvector(&self, context: &ModuleContext) -> Result<(), String> {
        if self.invectorHook.read().is_some() {
            return Ok(());
        }
        let handler = InvectorHandler::create()?;
        let host = crate::bootstrap::host().ok_or_else(|| "host unavailable".to_owned())?;
        let id = host
            .hooks()
            .write()
            .install_raw(handler.modifyDamage().address(), damageHook as *const ())
            .map_err(|error| format!("ModifyDamage hook failed: {error}"))?;
        let trampoline = host.hooks().read().trampoline(id) as usize;
        DAMAGE_VALUE_OFFSET.store(handler.damageValue().offset() as usize, Ordering::Release);
        DAMAGE_APPLIED_OFFSET.store(
            handler.vibeCoreDamageApplied().offset() as usize,
            Ordering::Release,
        );
        DAMAGE_ORIGINAL.store(trampoline, Ordering::Release);
        DAMAGE_HITS.store(0, Ordering::Release);
        *self.invectorHook.write() = Some(id);
        DAMAGE_ACTIVE.store(true, Ordering::Release);
        if let Some(logger) = context.logger() {
            logger.info(&format!(
                "invector damage hook at {:#x}, multiplier {:.2}, damage offset {:#x}",
                handler.modifyDamage().address(),
                f64::from_bits(DAMAGE_MULTIPLIER.load(Ordering::Acquire)),
                handler.damageValue().offset()
            ));
        }
        Ok(())
    }

    fn installHooks(&self, context: &ModuleContext, handler: &PlayMakerHandler) {
        if self.hooked.load(Ordering::Acquire) {
            return;
        }
        let Some(host) = crate::bootstrap::host() else {
            return;
        };
        let mut manager = host.hooks().write();
        match playmaker::requireHooks(handler, &mut manager) {
            Ok(()) => {
                self.hooked.store(true, Ordering::Release);
                if let Some(logger) = context.logger() {
                    logger.info("damage boost hooks installed");
                }
            }
            Err(error) => {
                if let Some(logger) = context.logger() {
                    logger.warn(&format!("damage boost hooks unavailable: {error}"));
                }
            }
        }
    }

    fn removeHooks(&self) {
        DAMAGE_ACTIVE.store(false, Ordering::Release);
        DAMAGE_ORIGINAL.store(0, Ordering::Release);
        DAMAGE_VALUE_OFFSET.store(0, Ordering::Release);
        DAMAGE_APPLIED_OFFSET.store(0, Ordering::Release);
        if let Some(id) = self.invectorHook.write().take() {
            if let Some(host) = crate::bootstrap::host() {
                host.hooks().write().uninstall(id);
            }
        }
        playmaker::clearBoosts();
        if !self.hooked.swap(false, Ordering::AcqRel) {
            return;
        }
        if let Some(host) = crate::bootstrap::host() {
            let mut manager = host.hooks().write();
            playmaker::releaseHooks(&mut manager);
        }
    }
}

impl Module for DamageBoostModule {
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
        self.ticks.store(0, Ordering::Release);
        self.nextRefresh.store(0, Ordering::Release);
        *self.handler.write() = None;
        *self.invectorHook.write() = None;
        self.targets.write().clear();
        self.refresh(context);
    }

    fn on_disable(&self, context: &ModuleContext) {
        self.removeHooks();
        if let Some(logger) = context.logger() {
            logger.info("damage boost disabled");
        }
    }

    fn on_config(&self, context: &ModuleContext, key: &str) {
        if matches!(key, "variableNames" | "multiplier" | "sceneOnly") {
            self.apply(context);
            self.refresh(context);
            if let Some(logger) = context.logger() {
                logger.debug(&format!("damage boost config applied: {key}"));
            }
        }
    }

    fn on_event(&self, context: &mut ModuleContext, kind: EventKind) {
        if kind != EventKind::Update {
            return;
        }
        let ticks = self.ticks.fetch_add(1, Ordering::AcqRel) + 1;
        if ticks >= self.nextRefresh.load(Ordering::Acquire) {
            self.nextRefresh
                .store(ticks + REFRESH_TICKS, Ordering::Release);
            self.refresh(context);
            if self.invectorHook.read().is_some() {
                if let Some(logger) = context.logger() {
                    logger.debug(&format!(
                        "damage boost hits={}",
                        DAMAGE_HITS.load(Ordering::Relaxed)
                    ));
                }
            }
        }
    }
}

fn default_patterns() -> Vec<String> {
    DEFAULT_NAMES
        .split(',')
        .map(|entry| entry.trim().to_ascii_lowercase())
        .collect()
}

unsafe extern "system" fn damageHook(instance: usize, damage: usize) {
    let original = DAMAGE_ORIGINAL.load(Ordering::Acquire);
    if original == 0 {
        return;
    }
    let original: unsafe extern "system" fn(usize, usize) =
        unsafe { std::mem::transmute(original) };
    unsafe {
        original(instance, damage);
    }
    if !DAMAGE_ACTIVE.load(Ordering::Acquire) || damage == 0 {
        return;
    }
    let appliedOffset = DAMAGE_APPLIED_OFFSET.load(Ordering::Acquire);
    if appliedOffset == 0 || unsafe { *((damage + appliedOffset) as *const u8) } == 0 {
        return;
    }
    let valueOffset = DAMAGE_VALUE_OFFSET.load(Ordering::Acquire);
    if valueOffset == 0 {
        return;
    }
    let address = (damage + valueOffset) as *mut f32;
    let value = unsafe { std::ptr::read(address) };
    if value <= 0.0 || !value.is_finite() {
        return;
    }
    let factor = f64::from_bits(DAMAGE_MULTIPLIER.load(Ordering::Acquire)) as f32;
    if factor == 1.0 {
        return;
    }
    unsafe {
        std::ptr::write(address, value * factor);
    }
    DAMAGE_HITS.fetch_add(1, Ordering::Relaxed);
}

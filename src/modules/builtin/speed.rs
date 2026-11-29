use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use parking_lot::RwLock;

use crate::hooks::HookId;
use crate::modules::bus::EventKind;
use crate::modules::context::ModuleContext;
use crate::modules::harness::Harness;
use crate::modules::info::{ModuleCategory, ModuleInfo};
use crate::modules::runtime::Module;
use crate::modules::schema::ConfigSchema;
use crate::platform::il2cpp::Il2CppHandler;
use crate::platform::invector::InvectorHandler;
use crate::platform::runtime::HostRuntime;
use crate::utility::math::MathUtility;

const NAME: &str = "Speed";
const FLAGS: u32 = EventKind::Update.flag()
    | EventKind::Open.flag()
    | EventKind::Close.flag()
    | EventKind::Config.flag();
const DEFAULT_MULTIPLIER: f64 = 2.0;
const REPORT_TICKS: u64 = 120;
const IMAGE_NAME: &str = "Assembly-CSharp.dll";
const CLASS_NAMESPACE: &str = "ProjectTarkovH";
const CLASS_NAME: &str = "CharacterController";
const METHOD_NAME: &str = "UpdateVelocity";
const METHOD_PARAMETERS: i32 = 2;
const ROOT_MOTION_FIELD: &str = "_pendingRootMotionLocalDelta";
const ROOT_MOTION_AXES: usize = 3;
const TARGET_VELOCITY_AXES: [usize; 2] = [0, 2];
const SCHEMA: &[ConfigSchema] = &[ConfigSchema::range(
    "multiplier",
    "速度倍率",
    DEFAULT_MULTIPLIER,
    1.0,
    5.0,
    0.1,
)];

static MULTIPLIER: AtomicU64 = AtomicU64::new(DEFAULT_MULTIPLIER.to_bits());
static ACTIVE: AtomicBool = AtomicBool::new(false);
static IL2CPP_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static LOCOMOTION_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static ROOT_MOTION_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static IL2CPP_ROOT_MOTION_OFFSET: AtomicUsize = AtomicUsize::new(0);
static MOVE_CHARACTER_CONDITIONS: AtomicUsize = AtomicUsize::new(0);
static SPEED_MULTIPLIER_OFFSET: AtomicUsize = AtomicUsize::new(0);
static TARGET_VELOCITY_OFFSET: AtomicUsize = AtomicUsize::new(0);
static USE_ROOT_MOTION_OFFSET: AtomicUsize = AtomicUsize::new(0);
static HOOK_HITS: AtomicU64 = AtomicU64::new(0);
static SPEED_SAMPLE: AtomicU64 = AtomicU64::new(0);

pub fn harness() -> Harness {
    Harness::new(
        ModuleInfo::new(
            NAME,
            "放大角色根位移，提高玩家行走、奔跑与空中移动速度",
            ModuleCategory::Movement,
            0,
            FLAGS,
        ),
        |context| Box::new(SpeedModule::new(context)),
    )
}

pub struct SpeedModule {
    context: RwLock<ModuleContext>,
    hooks: RwLock<HookIds>,
    ticks: AtomicU64,
    signature: RwLock<String>,
}

struct HookIds {
    il2cpp: Option<HookId>,
    locomotion: Option<HookId>,
    rootMotion: Option<HookId>,
}

impl HookIds {
    const fn new() -> HookIds {
        HookIds {
            il2cpp: None,
            locomotion: None,
            rootMotion: None,
        }
    }

    fn installed(&self) -> bool {
        self.il2cpp.is_some() || self.locomotion.is_some()
    }
}

impl SpeedModule {
    fn new(context: &ModuleContext) -> SpeedModule {
        SpeedModule {
            context: RwLock::new(context.clone()),
            hooks: RwLock::new(HookIds::new()),
            ticks: AtomicU64::new(0),
            signature: RwLock::new(String::new()),
        }
    }

    fn apply(&self, context: &ModuleContext) {
        let Some(state) = context.state() else {
            return;
        };
        let value: f64 = state.read("multiplier", DEFAULT_MULTIPLIER);
        let clamped = MathUtility::clamp(value as f32, 1.0, 5.0) as f64;
        MULTIPLIER.store(clamped.to_bits(), Ordering::Release);
    }

    fn install(&self, context: &ModuleContext) -> Result<(), String> {
        if self.hooks.read().installed() {
            return Ok(());
        }
        if crate::platform::host_runtime() == HostRuntime::Mono {
            return self.installInvector(context);
        }
        self.installIl2Cpp(context)
    }

    fn installIl2Cpp(&self, context: &ModuleContext) -> Result<(), String> {
        let handler = Il2CppHandler::create()?;
        handler.attach();
        let image = handler
            .image(IMAGE_NAME)
            .ok_or_else(|| format!("{IMAGE_NAME} image missing"))?;
        let class = handler
            .class(image, CLASS_NAMESPACE, CLASS_NAME)
            .ok_or_else(|| format!("{CLASS_NAME} class missing"))?;
        let field = handler
            .field(class, ROOT_MOTION_FIELD)
            .ok_or_else(|| format!("{ROOT_MOTION_FIELD} field missing"))?;
        let method = handler
            .method(class, METHOD_NAME, METHOD_PARAMETERS)
            .ok_or_else(|| format!("{METHOD_NAME} method missing"))?;
        let host = crate::bootstrap::host().ok_or_else(|| "host unavailable".to_owned())?;
        let hooks = host.hooks();
        let id = hooks
            .write()
            .install_raw(method.address, speedHook as *const ())
            .map_err(|error| format!("speed hook failed: {error}"))?;
        let trampoline = hooks.read().trampoline(id) as usize;
        HOOK_HITS.store(0, Ordering::Release);
        SPEED_SAMPLE.store(0, Ordering::Release);
        IL2CPP_ROOT_MOTION_OFFSET.store(field.offset as usize, Ordering::Release);
        IL2CPP_ORIGINAL.store(trampoline, Ordering::Release);
        *self.hooks.write() = HookIds {
            il2cpp: Some(id),
            locomotion: None,
            rootMotion: None,
        };
        ACTIVE.store(true, Ordering::Release);
        if let Some(logger) = context.logger() {
            logger.info(&format!(
                "speed hook at {:#x}, multiplier {:.2}, root motion offset {:#x}",
                method.address,
                multiplier(),
                field.offset
            ));
        }
        Ok(())
    }

    fn installInvector(&self, context: &ModuleContext) -> Result<(), String> {
        let handler = InvectorHandler::create()?;
        let host = crate::bootstrap::host().ok_or_else(|| "host unavailable".to_owned())?;
        let mut hooks = host.hooks().write();
        let mut ids = HookIds::new();
        let installed = (|| -> Result<(), String> {
            let id = hooks
                .install_raw(
                    handler.controlLocomotionType().address(),
                    locomotionHook as *const (),
                )
                .map_err(|error| format!("ControlLocomotionType hook failed: {error}"))?;
            LOCOMOTION_ORIGINAL.store(hooks.trampoline(id) as usize, Ordering::Release);
            ids.locomotion = Some(id);
            let id = hooks
                .install_raw(
                    handler.controlAnimatorRootMotion().address(),
                    rootMotionHook as *const (),
                )
                .map_err(|error| format!("ControlAnimatorRootMotion hook failed: {error}"))?;
            ROOT_MOTION_ORIGINAL.store(hooks.trampoline(id) as usize, Ordering::Release);
            ids.rootMotion = Some(id);
            Ok(())
        })();
        if let Err(error) = installed {
            clearHooks(&mut hooks, &mut ids);
            return Err(error);
        }
        MOVE_CHARACTER_CONDITIONS.store(
            handler.moveCharacterConditions().address(),
            Ordering::Release,
        );
        SPEED_MULTIPLIER_OFFSET.store(
            handler.speedMultiplier().offset() as usize,
            Ordering::Release,
        );
        TARGET_VELOCITY_OFFSET.store(
            handler.targetVelocity().offset() as usize,
            Ordering::Release,
        );
        USE_ROOT_MOTION_OFFSET.store(handler.useRootMotion().offset() as usize, Ordering::Release);
        HOOK_HITS.store(0, Ordering::Release);
        SPEED_SAMPLE.store(0, Ordering::Release);
        *self.hooks.write() = ids;
        ACTIVE.store(true, Ordering::Release);
        if let Some(logger) = context.logger() {
            logger.info(&format!(
                "invector speed hooks at {:#x}/{:#x}, multiplier {:.2}, speed offset {:#x}",
                handler.controlLocomotionType().address(),
                handler.controlAnimatorRootMotion().address(),
                multiplier(),
                handler.speedMultiplier().offset()
            ));
        }
        Ok(())
    }

    fn removeHooks(&self) {
        ACTIVE.store(false, Ordering::Release);
        let mut ids = std::mem::replace(&mut *self.hooks.write(), HookIds::new());
        if let Some(host) = crate::bootstrap::host() {
            clearHooks(&mut host.hooks().write(), &mut ids);
        } else {
            resetOriginals();
        }
    }

    fn refresh(&self, context: &ModuleContext) {
        if self.hooks.read().installed() {
            return;
        }
        match self.install(context) {
            Ok(()) => {}
            Err(error) => {
                if *self.signature.read() == error {
                    return;
                }
                *self.signature.write() = error.clone();
                if let Some(logger) = context.logger() {
                    logger.warn(&format!("speed unavailable: {error}"));
                }
            }
        }
    }
}

impl Module for SpeedModule {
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
        self.signature.write().clear();
        self.refresh(context);
    }

    fn on_disable(&self, context: &ModuleContext) {
        self.removeHooks();
        if let Some(logger) = context.logger() {
            logger.info("speed disabled");
        }
    }

    fn on_config(&self, context: &ModuleContext, key: &str) {
        if key == "multiplier" {
            self.apply(context);
            if let Some(logger) = context.logger() {
                logger.info(&format!("speed multiplier {:.2}", multiplier()));
            }
        }
    }

    fn on_event(&self, context: &mut ModuleContext, kind: EventKind) {
        if kind != EventKind::Update {
            return;
        }
        let ticks = self.ticks.fetch_add(1, Ordering::AcqRel) + 1;
        if ticks % REPORT_TICKS != 0 {
            return;
        }
        self.refresh(context);
        if !self.hooks.read().installed() {
            return;
        }
        if let Some(logger) = context.logger() {
            logger.debug(&format!(
                "speed hook hits={} sample={:.2}",
                HOOK_HITS.load(Ordering::Relaxed),
                f64::from_bits(SPEED_SAMPLE.load(Ordering::Relaxed))
            ));
        }
    }
}

fn multiplier() -> f64 {
    f64::from_bits(MULTIPLIER.load(Ordering::Acquire))
}

unsafe extern "system" fn speedHook(instance: usize, currentVelocity: *mut f32, deltaTime: f32) {
    let original = IL2CPP_ORIGINAL.load(Ordering::Acquire);
    if original == 0 {
        return;
    }
    let original: unsafe extern "system" fn(usize, *mut f32, f32) =
        unsafe { std::mem::transmute(original) };
    HOOK_HITS.fetch_add(1, Ordering::Relaxed);
    if !currentVelocity.is_null() {
        let horizontal = unsafe {
            let x = std::ptr::read(currentVelocity);
            let z = std::ptr::read(currentVelocity.add(2));
            (x * x + z * z).sqrt()
        };
        SPEED_SAMPLE.store((horizontal as f64).to_bits(), Ordering::Relaxed);
    }
    let rootMotion = IL2CPP_ROOT_MOTION_OFFSET.load(Ordering::Acquire);
    let factor = multiplier() as f32;
    if !ACTIVE.load(Ordering::Acquire) || instance == 0 || rootMotion == 0 || factor == 1.0 {
        unsafe {
            original(instance, currentVelocity, deltaTime);
        }
        return;
    }
    for axis in 0..ROOT_MOTION_AXES {
        let address = (instance + rootMotion + axis * 4) as *mut f32;
        let value = unsafe { std::ptr::read(address) };
        unsafe {
            std::ptr::write(address, value * factor);
        }
    }
    unsafe {
        original(instance, currentVelocity, deltaTime);
    }
}

unsafe extern "system" fn locomotionHook(instance: usize) {
    let original = LOCOMOTION_ORIGINAL.load(Ordering::Acquire);
    if original == 0 {
        return;
    }
    let original: unsafe extern "system" fn(usize) = unsafe { std::mem::transmute(original) };
    let factor = multiplier() as f32;
    let speedOffset = SPEED_MULTIPLIER_OFFSET.load(Ordering::Acquire);
    let scaleSpeed =
        ACTIVE.load(Ordering::Acquire) && instance != 0 && speedOffset != 0 && factor != 1.0;
    let originalSpeed = if scaleSpeed {
        let address = (instance + speedOffset) as *mut f32;
        let originalSpeed = unsafe { std::ptr::read(address) };
        unsafe {
            std::ptr::write(address, originalSpeed * factor);
        }
        originalSpeed
    } else {
        0f32
    };
    unsafe {
        original(instance);
    }
    if scaleSpeed {
        unsafe {
            std::ptr::write((instance + speedOffset) as *mut f32, originalSpeed);
        }
    }
}

unsafe extern "system" fn rootMotionHook(instance: usize) {
    let original = ROOT_MOTION_ORIGINAL.load(Ordering::Acquire);
    if original == 0 {
        return;
    }
    let original: unsafe extern "system" fn(usize) = unsafe { std::mem::transmute(original) };
    unsafe {
        original(instance);
    }
    if ACTIVE.load(Ordering::Acquire) && usesRootMotion(instance) && canMoveCharacter(instance) {
        scaleTargetVelocity(instance);
    }
}

fn canMoveCharacter(instance: usize) -> bool {
    let address = MOVE_CHARACTER_CONDITIONS.load(Ordering::Acquire);
    if instance == 0 || address == 0 {
        return false;
    }
    let conditions: unsafe extern "system" fn(usize) -> u8 =
        unsafe { std::mem::transmute(address) };
    unsafe { conditions(instance) != 0 }
}

fn usesRootMotion(instance: usize) -> bool {
    let offset = USE_ROOT_MOTION_OFFSET.load(Ordering::Acquire);
    instance != 0 && offset != 0 && unsafe { *((instance + offset) as *const u8) != 0 }
}

fn scaleTargetVelocity(instance: usize) {
    let offset = TARGET_VELOCITY_OFFSET.load(Ordering::Acquire);
    let factor = multiplier() as f32;
    if instance == 0 || offset == 0 || factor == 1.0 {
        return;
    }
    HOOK_HITS.fetch_add(1, Ordering::Relaxed);
    let mut sample = 0f32;
    for axis in TARGET_VELOCITY_AXES {
        let address = (instance + offset + axis * 4) as *mut f32;
        let value = unsafe { std::ptr::read(address) * factor };
        unsafe {
            std::ptr::write(address, value);
        }
        sample += value * value;
    }
    SPEED_SAMPLE.store((sample.sqrt() as f64).to_bits(), Ordering::Relaxed);
}

fn clearHooks(hooks: &mut crate::hooks::HookManager, ids: &mut HookIds) {
    resetOriginals();
    if let Some(id) = ids.il2cpp.take() {
        hooks.uninstall(id);
    }
    if let Some(id) = ids.locomotion.take() {
        hooks.uninstall(id);
    }
    if let Some(id) = ids.rootMotion.take() {
        hooks.uninstall(id);
    }
}

fn resetOriginals() {
    IL2CPP_ORIGINAL.store(0, Ordering::Release);
    LOCOMOTION_ORIGINAL.store(0, Ordering::Release);
    ROOT_MOTION_ORIGINAL.store(0, Ordering::Release);
    IL2CPP_ROOT_MOTION_OFFSET.store(0, Ordering::Release);
    MOVE_CHARACTER_CONDITIONS.store(0, Ordering::Release);
    SPEED_MULTIPLIER_OFFSET.store(0, Ordering::Release);
    TARGET_VELOCITY_OFFSET.store(0, Ordering::Release);
    USE_ROOT_MOTION_OFFSET.store(0, Ordering::Release);
}

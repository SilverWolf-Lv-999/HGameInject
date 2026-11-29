use crate::platform::mono::{MethodHandler, MonoHandler, VarHandler};

const IMAGE: &str = "Assembly-CSharp.dll";
const GAME_NAMESPACE: &str = "BondageJourney.Training";
const GAME_CLASS: &str = "HomeBaseCombatPolicy";
const INPUT_NAMESPACE: &str = "Invector.vCharacterController";
const INPUT_CLASS: &str = "vShooterMeleeInput";
const CONTROLLER_CLASS: &str = "vThirdPersonController";
const MOTOR_CLASS: &str = "vThirdPersonMotor";
const WEAPON_NAMESPACE: &str = "Invector.vShooter";
const WEAPON_CLASS: &str = "vShooterWeapon";
const DAMAGE_NAMESPACE: &str = "BondageJourney.Combat";
const DAMAGE_CLASS: &str = "PlayerDamageCalculator";
const VALUE_NAMESPACE: &str = "Invector";
const VALUE_CLASS: &str = "vDamage";

pub struct InvectorHandler {
    triggerShot: MethodHandler,
    hasAmmo: MethodHandler,
    useAmmo: MethodHandler,
    controlLocomotionType: MethodHandler,
    controlAnimatorRootMotion: MethodHandler,
    moveCharacterConditions: MethodHandler,
    speedMultiplier: VarHandler,
    targetVelocity: VarHandler,
    useRootMotion: VarHandler,
    modifyDamage: MethodHandler,
    damageValue: VarHandler,
    vibeCoreDamageApplied: VarHandler,
}

impl InvectorHandler {
    pub fn create() -> Result<InvectorHandler, String> {
        let mono = MonoHandler::create()?;
        mono.attach();
        let image = mono
            .image(IMAGE)
            .ok_or_else(|| format!("{IMAGE} image missing"))?;
        mono.class(image, GAME_NAMESPACE, GAME_CLASS)
            .ok_or_else(|| format!("{GAME_CLASS} class missing"))?;
        let input = mono
            .class(image, INPUT_NAMESPACE, INPUT_CLASS)
            .ok_or_else(|| format!("{INPUT_CLASS} class missing"))?;
        let controller = mono
            .class(image, INPUT_NAMESPACE, CONTROLLER_CLASS)
            .ok_or_else(|| format!("{CONTROLLER_CLASS} class missing"))?;
        let motor = mono
            .class(image, INPUT_NAMESPACE, MOTOR_CLASS)
            .ok_or_else(|| format!("{MOTOR_CLASS} class missing"))?;
        let weapon = mono
            .class(image, WEAPON_NAMESPACE, WEAPON_CLASS)
            .ok_or_else(|| format!("{WEAPON_CLASS} class missing"))?;
        let damageCalculator = mono
            .class(image, DAMAGE_NAMESPACE, DAMAGE_CLASS)
            .ok_or_else(|| format!("{DAMAGE_CLASS} class missing"))?;
        let damageType = mono
            .class(image, VALUE_NAMESPACE, VALUE_CLASS)
            .ok_or_else(|| format!("{VALUE_CLASS} class missing"))?;
        let triggerShot = mono
            .compiledHandler(input, "TriggerShot", 0)
            .ok_or_else(|| "vShooterMeleeInput.TriggerShot missing".to_owned())?;
        let hasAmmo = mono
            .compiledHandler(weapon, "HasAmmo", 0)
            .ok_or_else(|| "vShooterWeapon.HasAmmo missing".to_owned())?;
        let useAmmo = mono
            .compiledHandler(weapon, "UseAmmo", 1)
            .ok_or_else(|| "vShooterWeapon.UseAmmo missing".to_owned())?;
        let controlLocomotionType = mono
            .compiledHandler(controller, "ControlLocomotionType", 0)
            .ok_or_else(|| "vThirdPersonController.ControlLocomotionType missing".to_owned())?;
        let controlAnimatorRootMotion = mono
            .compiledHandler(controller, "ControlAnimatorRootMotion", 0)
            .ok_or_else(|| "vThirdPersonController.ControlAnimatorRootMotion missing".to_owned())?;
        let moveCharacterConditions = mono
            .compiledHandler(motor, "MoveCharacterConditions", 0)
            .ok_or_else(|| "vThirdPersonMotor.MoveCharacterConditions missing".to_owned())?;
        let speedMultiplier = mono
            .fieldHandler(motor, "_speedMultiplier")
            .ok_or_else(|| "vThirdPersonMotor._speedMultiplier missing".to_owned())?;
        let targetVelocity = mono
            .fieldHandler(motor, "<targetVelocity>k__BackingField")
            .ok_or_else(|| "vThirdPersonMotor.targetVelocity missing".to_owned())?;
        let useRootMotion = mono
            .fieldHandler(motor, "useRootMotion")
            .ok_or_else(|| "vThirdPersonMotor.useRootMotion missing".to_owned())?;
        let modifyDamage = mono
            .compiledHandler(damageCalculator, "ModifyDamage", 1)
            .ok_or_else(|| "PlayerDamageCalculator.ModifyDamage missing".to_owned())?;
        let damageValue = mono
            .fieldHandler(damageType, "damageValue")
            .ok_or_else(|| "vDamage.damageValue missing".to_owned())?;
        let vibeCoreDamageApplied = mono
            .fieldHandler(damageType, "vibeCoreDamageApplied")
            .ok_or_else(|| "vDamage.vibeCoreDamageApplied missing".to_owned())?;
        Ok(InvectorHandler {
            triggerShot,
            hasAmmo,
            useAmmo,
            controlLocomotionType,
            controlAnimatorRootMotion,
            moveCharacterConditions,
            speedMultiplier,
            targetVelocity,
            useRootMotion,
            modifyDamage,
            damageValue,
            vibeCoreDamageApplied,
        })
    }

    pub const fn triggerShot(&self) -> MethodHandler {
        self.triggerShot
    }

    pub const fn hasAmmo(&self) -> MethodHandler {
        self.hasAmmo
    }

    pub const fn useAmmo(&self) -> MethodHandler {
        self.useAmmo
    }

    pub const fn controlLocomotionType(&self) -> MethodHandler {
        self.controlLocomotionType
    }

    pub const fn controlAnimatorRootMotion(&self) -> MethodHandler {
        self.controlAnimatorRootMotion
    }

    pub const fn moveCharacterConditions(&self) -> MethodHandler {
        self.moveCharacterConditions
    }

    pub const fn speedMultiplier(&self) -> VarHandler {
        self.speedMultiplier
    }

    pub const fn targetVelocity(&self) -> VarHandler {
        self.targetVelocity
    }

    pub const fn useRootMotion(&self) -> VarHandler {
        self.useRootMotion
    }

    pub const fn modifyDamage(&self) -> MethodHandler {
        self.modifyDamage
    }

    pub const fn damageValue(&self) -> VarHandler {
        self.damageValue
    }

    pub const fn vibeCoreDamageApplied(&self) -> VarHandler {
        self.vibeCoreDamageApplied
    }
}

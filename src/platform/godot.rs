use std::collections::BTreeSet;
use std::ffi::{CString, c_void};

use crate::platform::process::main_module;

const EXPECTED_IMAGE_SIZE: usize = 0x5B91000;
const MAX_TRAVERSE_DEPTH: usize = 64;
const MAX_TRAVERSE_NODES: usize = 8192;

const GET_VARIANT_FROM_TYPE_CONSTRUCTOR: usize = 0x28D6030;
const VARIANT_CALL: usize = 0x28D7690;
const VARIANT_CALL_INTERNAL: usize = 0x26D5940;
const VARIANT_GET_NAMED: usize = 0x28D7460;
const VARIANT_GET_KEYED: usize = 0x28D7430;
const VARIANT_GET_INDEXED: usize = 0x28D73E0;
const VARIANT_SET_INDEXED: usize = 0x28D74D0;
const VARIANT_GET_TYPE: usize = 0x28D5390;
const VARIANT_DESTROY: usize = 0x28D58F0;
const VARIANT_GET_OBJECT_INSTANCE_ID: usize = 0x28D7280;
const STRING_NEW_WITH_UTF8_CHARS: usize = 0x28D6DD0;
const STRING_NAME_NEW_WITH_UTF8_CHARS: usize = 0x28DA7A0;
const GLOBAL_GET_SINGLETON: usize = 0x28D6CF0;
const OBJECT_GET_INSTANCE_FROM_ID: usize = 0x28D6BB0;

const VARIANT_TYPE_STRING: i32 = 4;
const VARIANT_TYPE_OBJECT: i32 = 24;
const VARIANT_TYPE_DICTIONARY: i32 = 27;
const VARIANT_TYPE_ARRAY: i32 = 28;

type VariantFromTypeConstructor = unsafe extern "system" fn(*mut u8, *const u8);
type GetVariantFromTypeConstructor = unsafe extern "system" fn(i32) -> *const c_void;
type VariantCall = unsafe extern "system" fn(
    *mut u8,
    *const u8,
    *const *const u8,
    i64,
    *mut u8,
    *mut VariantCallError,
);
type VariantGetNamed = unsafe extern "system" fn(*const u8, *const u8, *mut u8, *mut u8);
type VariantGetKeyed = unsafe extern "system" fn(*const u8, *const u8, *mut u8, *mut u8);
type VariantGetIndexed = unsafe extern "system" fn(*const u8, i64, *mut u8, *mut u8, *mut u8);
type VariantSetIndexed = unsafe extern "system" fn(*mut u8, i64, *const u8, *mut u8, *mut u8);
type VariantGetType = unsafe extern "system" fn(*const u8) -> i32;
type VariantDestroy = unsafe extern "system" fn(*mut u8);
type VariantGetObjectInstanceId = unsafe extern "system" fn(*const u8) -> u64;
type StringNewWithUtf8Chars = unsafe extern "system" fn(*mut u8, *const i8);
type StringNameNewWithUtf8Chars = unsafe extern "system" fn(*mut u8, *const i8);
type GlobalGetSingleton = unsafe extern "system" fn(*const u8) -> *mut c_void;
type ObjectGetInstanceFromId = unsafe extern "system" fn(u64) -> *mut c_void;

#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct GodotValue {
    words: [u64; 3],
}

impl GodotValue {
    const fn empty() -> GodotValue {
        GodotValue { words: [0; 3] }
    }

    fn asPtr(&mut self) -> *mut u8 {
        self.words.as_mut_ptr() as *mut u8
    }

    fn asConstPtr(&self) -> *const u8 {
        self.words.as_ptr() as *const u8
    }
}

#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct GodotString {
    words: [u64; 1],
}

impl GodotString {
    const fn empty() -> GodotString {
        GodotString { words: [0; 1] }
    }

    fn asPtr(&mut self) -> *mut u8 {
        self.words.as_mut_ptr() as *mut u8
    }

    fn asConstPtr(&self) -> *const u8 {
        self.words.as_ptr() as *const u8
    }
}

#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct GodotName {
    words: [u64; 1],
}

impl GodotName {
    const fn empty() -> GodotName {
        GodotName { words: [0; 1] }
    }

    fn asPtr(&mut self) -> *mut u8 {
        self.words.as_mut_ptr() as *mut u8
    }

    fn asConstPtr(&self) -> *const u8 {
        self.words.as_ptr() as *const u8
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VariantCallError {
    error: i32,
    argument: i32,
    expected: i32,
}

impl VariantCallError {
    const fn new() -> VariantCallError {
        VariantCallError {
            error: 0,
            argument: 0,
            expected: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct GodotTargets {
    pub singlePlayer: Option<u64>,
    pub multiplayer: Option<u64>,
    pub scanned: usize,
    pub rootChildren: usize,
    pub failedCalls: usize,
}

pub struct GodotHandler {
    callInternal: usize,
    variantFromType: GetVariantFromTypeConstructor,
    call: VariantCall,
    getNamed: VariantGetNamed,
    getKeyed: VariantGetKeyed,
    getIndexed: VariantGetIndexed,
    setIndexed: VariantSetIndexed,
    getType: VariantGetType,
    destroy: VariantDestroy,
    getObjectInstanceId: VariantGetObjectInstanceId,
    stringNew: StringNewWithUtf8Chars,
    stringNameNew: StringNameNewWithUtf8Chars,
    globalGetSingleton: GlobalGetSingleton,
    objectFromId: ObjectGetInstanceFromId,
    engineName: GodotName,
    mainLoopName: GodotName,
    rootName: GodotName,
    currentSceneName: GodotName,
    getRootName: GodotName,
    getChildrenName: GodotName,
    sequenceArrayName: GodotName,
    activeSequenceName: GodotName,
    sequenceInShotgunValue: GodotValue,
    liveValue: GodotValue,
    blankValue: GodotValue,
}

impl GodotHandler {
    pub fn create() -> Result<GodotHandler, String> {
        let module = main_module().map_err(|error| error.to_string())?;
        let size = module.size().map_err(|error| error.to_string())?;
        if size != EXPECTED_IMAGE_SIZE {
            return Err(format!(
                "unsupported Buckshot Roulette image size {size:#x}"
            ));
        }
        let base = module.base();
        let mut handler = GodotHandler {
            callInternal: base + VARIANT_CALL_INTERNAL,
            variantFromType: unsafe { resolve(base + GET_VARIANT_FROM_TYPE_CONSTRUCTOR)? },
            call: unsafe { resolve(base + VARIANT_CALL)? },
            getNamed: unsafe { resolve(base + VARIANT_GET_NAMED)? },
            getKeyed: unsafe { resolve(base + VARIANT_GET_KEYED)? },
            getIndexed: unsafe { resolve(base + VARIANT_GET_INDEXED)? },
            setIndexed: unsafe { resolve(base + VARIANT_SET_INDEXED)? },
            getType: unsafe { resolve(base + VARIANT_GET_TYPE)? },
            destroy: unsafe { resolve(base + VARIANT_DESTROY)? },
            getObjectInstanceId: unsafe { resolve(base + VARIANT_GET_OBJECT_INSTANCE_ID)? },
            stringNew: unsafe { resolve(base + STRING_NEW_WITH_UTF8_CHARS)? },
            stringNameNew: unsafe { resolve(base + STRING_NAME_NEW_WITH_UTF8_CHARS)? },
            globalGetSingleton: unsafe { resolve(base + GLOBAL_GET_SINGLETON)? },
            objectFromId: unsafe { resolve(base + OBJECT_GET_INSTANCE_FROM_ID)? },
            engineName: GodotName::empty(),
            mainLoopName: GodotName::empty(),
            rootName: GodotName::empty(),
            currentSceneName: GodotName::empty(),
            getRootName: GodotName::empty(),
            getChildrenName: GodotName::empty(),
            sequenceArrayName: GodotName::empty(),
            activeSequenceName: GodotName::empty(),
            sequenceInShotgunValue: GodotValue::empty(),
            liveValue: GodotValue::empty(),
            blankValue: GodotValue::empty(),
        };
        handler.engineName = handler.name("Engine")?;
        handler.mainLoopName = handler.name("get_main_loop")?;
        handler.rootName = handler.name("root")?;
        handler.currentSceneName = handler.name("current_scene")?;
        handler.getRootName = handler.name("get_root")?;
        handler.getChildrenName = handler.name("get_children")?;
        handler.sequenceArrayName = handler.name("sequenceArray")?;
        handler.activeSequenceName = handler.name("MAIN_active_sequence_dict")?;
        handler.sequenceInShotgunValue = handler.string("sequence_in_shotgun")?;
        handler.liveValue = handler.string("live")?;
        handler.blankValue = handler.string("blank")?;
        Ok(handler)
    }

    pub fn findTargets(&self) -> Result<GodotTargets, String> {
        let engine = unsafe { (self.globalGetSingleton)(self.engineName.asConstPtr()) };
        if engine.is_null() {
            return Err("Godot Engine singleton unavailable".to_owned());
        }
        let mut engineValue = self.object(engine);
        let mut mainLoop = self
            .callValue(&engineValue, &self.mainLoopName, &[])
            .ok_or_else(|| "Godot main loop unavailable".to_owned())?;
        self.destroyValue(&mut engineValue);
        let mut root = self.getNamedValue(&mainLoop, &self.rootName);
        if root.is_none() {
            root = self.callValue(&mainLoop, &self.getRootName, &[]);
        }
        let currentScene = self.getNamedValue(&mainLoop, &self.currentSceneName);
        self.destroyValue(&mut mainLoop);
        let mut startIds = Vec::new();
        let rootId = if let Some(mut rootValue) = root {
            let id = self.objectId(&rootValue);
            self.destroyValue(&mut rootValue);
            id
        } else {
            0
        };
        if rootId != 0 {
            startIds.push(rootId);
        }
        if let Some(mut currentSceneValue) = currentScene {
            let id = self.objectId(&currentSceneValue);
            self.destroyValue(&mut currentSceneValue);
            if id != 0 && id != rootId {
                startIds.push(id);
            }
        }
        if startIds.is_empty() {
            return Err("Godot scene root id unavailable".to_owned());
        }
        let mut targets = GodotTargets {
            singlePlayer: None,
            multiplayer: None,
            scanned: 0,
            rootChildren: 0,
            failedCalls: 0,
        };
        let mut stack = startIds
            .into_iter()
            .map(|objectId| (objectId, 0usize))
            .collect::<Vec<(u64, usize)>>();
        let mut visited = BTreeSet::new();
        while let Some((objectId, depth)) = stack.pop() {
            if depth > MAX_TRAVERSE_DEPTH || targets.scanned >= MAX_TRAVERSE_NODES {
                continue;
            }
            if !visited.insert(objectId) {
                continue;
            }
            let object = unsafe { (self.objectFromId)(objectId) };
            if object.is_null() {
                continue;
            }
            let mut objectValue = self.object(object);
            targets.scanned += 1;
            if targets.singlePlayer.is_none() {
                if let Some(mut array) = self.getNamedValue(&objectValue, &self.sequenceArrayName) {
                    if self.valueType(&array) == VARIANT_TYPE_ARRAY {
                        targets.singlePlayer = Some(objectId);
                    }
                    self.destroyValue(&mut array);
                }
            }
            if targets.multiplayer.is_none() {
                if let Some(mut dictionary) =
                    self.getNamedValue(&objectValue, &self.activeSequenceName)
                {
                    if self.valueType(&dictionary) == VARIANT_TYPE_DICTIONARY {
                        targets.multiplayer = Some(objectId);
                    }
                    self.destroyValue(&mut dictionary);
                }
            }
            let Some(mut children) = self.callValue(&objectValue, &self.getChildrenName, &[])
            else {
                targets.failedCalls += 1;
                self.destroyValue(&mut objectValue);
                continue;
            };
            if self.valueType(&children) != VARIANT_TYPE_ARRAY {
                targets.failedCalls += 1;
                self.destroyValue(&mut children);
                self.destroyValue(&mut objectValue);
                continue;
            }
            let mut childCount = 0usize;
            for index in 0..4096i64 {
                let Some(mut child) = self.getIndexedValue(&children, index) else {
                    break;
                };
                let childId = self.objectId(&child);
                self.destroyValue(&mut child);
                if childId != 0 {
                    stack.push((childId, depth + 1));
                    childCount += 1;
                }
            }
            if objectId == rootId {
                targets.rootChildren = childCount;
            }
            self.destroyValue(&mut children);
            self.destroyValue(&mut objectValue);
        }
        Ok(targets)
    }

    pub const fn callAddress(&self) -> usize {
        self.callInternal
    }

    pub fn force(&self, targets: &GodotTargets, live: bool) -> usize {
        let value = if live {
            &self.liveValue
        } else {
            &self.blankValue
        };
        let mut hits = 0usize;
        if let Some(objectId) = targets.singlePlayer {
            if self.forceSinglePlayer(objectId, value) {
                hits += 1;
            }
        }
        if let Some(objectId) = targets.multiplayer {
            if self.forceMultiplayer(objectId, value) {
                hits += 1;
            }
        }
        hits
    }

    fn forceSinglePlayer(&self, objectId: u64, value: &GodotValue) -> bool {
        let object = unsafe { (self.objectFromId)(objectId) };
        if object.is_null() {
            return false;
        }
        let mut objectValue = self.object(object);
        let Some(mut array) = self.getNamedValue(&objectValue, &self.sequenceArrayName) else {
            self.destroyValue(&mut objectValue);
            return false;
        };
        let result = self.setFirst(&mut array, value);
        self.destroyValue(&mut array);
        self.destroyValue(&mut objectValue);
        result
    }

    fn forceMultiplayer(&self, objectId: u64, value: &GodotValue) -> bool {
        let object = unsafe { (self.objectFromId)(objectId) };
        if object.is_null() {
            return false;
        }
        let mut objectValue = self.object(object);
        let Some(mut dictionary) = self.getNamedValue(&objectValue, &self.activeSequenceName)
        else {
            self.destroyValue(&mut objectValue);
            return false;
        };
        let Some(mut array) = self.getKeyedValue(&dictionary, &self.sequenceInShotgunValue) else {
            self.destroyValue(&mut dictionary);
            self.destroyValue(&mut objectValue);
            return false;
        };
        let result = self.setFirst(&mut array, value);
        self.destroyValue(&mut array);
        self.destroyValue(&mut dictionary);
        self.destroyValue(&mut objectValue);
        result
    }

    fn setFirst(&self, array: &mut GodotValue, value: &GodotValue) -> bool {
        if self.valueType(array) != VARIANT_TYPE_ARRAY {
            return false;
        }
        let mut valid = 0u8;
        let mut outOfBounds = 0u8;
        unsafe {
            (self.setIndexed)(
                array.asPtr(),
                0,
                value.asConstPtr(),
                &mut valid,
                &mut outOfBounds,
            );
        }
        valid != 0 && outOfBounds == 0
    }

    fn callValue(
        &self,
        instance: &GodotValue,
        method: &GodotName,
        arguments: &[*const u8],
    ) -> Option<GodotValue> {
        let mut result = GodotValue::empty();
        let mut error = VariantCallError::new();
        unsafe {
            (self.call)(
                instance.asConstPtr() as *mut u8,
                method.asConstPtr(),
                arguments.as_ptr(),
                arguments.len() as i64,
                result.asPtr(),
                &mut error,
            );
        }
        if error.error != 0 {
            return None;
        }
        Some(result)
    }

    fn getNamedValue(&self, instance: &GodotValue, name: &GodotName) -> Option<GodotValue> {
        let mut result = GodotValue::empty();
        let mut valid = 0u8;
        unsafe {
            (self.getNamed)(
                instance.asConstPtr(),
                name.asConstPtr(),
                result.asPtr(),
                &mut valid,
            );
        }
        (valid != 0).then_some(result)
    }

    fn getKeyedValue(&self, instance: &GodotValue, key: &GodotValue) -> Option<GodotValue> {
        let mut result = GodotValue::empty();
        let mut valid = 0u8;
        unsafe {
            (self.getKeyed)(
                instance.asConstPtr(),
                key.asConstPtr(),
                result.asPtr(),
                &mut valid,
            );
        }
        (valid != 0).then_some(result)
    }

    fn getIndexedValue(&self, instance: &GodotValue, index: i64) -> Option<GodotValue> {
        let mut result = GodotValue::empty();
        let mut valid = 0u8;
        let mut outOfBounds = 0u8;
        unsafe {
            (self.getIndexed)(
                instance.asConstPtr(),
                index,
                result.asPtr(),
                &mut valid,
                &mut outOfBounds,
            );
        }
        (valid != 0 && outOfBounds == 0).then_some(result)
    }

    fn valueType(&self, value: &GodotValue) -> i32 {
        unsafe { (self.getType)(value.asConstPtr()) }
    }

    fn objectId(&self, value: &GodotValue) -> u64 {
        if self.valueType(value) != VARIANT_TYPE_OBJECT {
            return 0;
        }
        unsafe { (self.getObjectInstanceId)(value.asConstPtr()) }
    }

    fn object(&self, object: *mut c_void) -> GodotValue {
        let mut value = GodotValue::empty();
        let pointer = object;
        unsafe {
            self.fromType(VARIANT_TYPE_OBJECT)(
                value.asPtr(),
                &pointer as *const *mut c_void as *const u8,
            );
        }
        value
    }

    fn string(&self, text: &str) -> Result<GodotValue, String> {
        let text = CString::new(text).map_err(|_| "Godot string contains nul".to_owned())?;
        let mut native = GodotString::empty();
        unsafe {
            (self.stringNew)(native.asPtr(), text.as_ptr());
        }
        let mut value = GodotValue::empty();
        unsafe {
            self.fromType(VARIANT_TYPE_STRING)(value.asPtr(), native.asConstPtr());
        }
        Ok(value)
    }

    fn name(&self, text: &str) -> Result<GodotName, String> {
        let text = CString::new(text).map_err(|_| "Godot name contains nul".to_owned())?;
        let mut name = GodotName::empty();
        unsafe {
            (self.stringNameNew)(name.asPtr(), text.as_ptr());
        }
        Ok(name)
    }

    fn fromType(&self, valueType: i32) -> VariantFromTypeConstructor {
        let address = unsafe { (self.variantFromType)(valueType) };
        unsafe { std::mem::transmute(address) }
    }

    fn destroyValue(&self, value: &mut GodotValue) {
        unsafe {
            (self.destroy)(value.asPtr());
        }
        *value = GodotValue::empty();
    }
}

impl Drop for GodotHandler {
    fn drop(&mut self) {
        let destroy = self.destroy;
        unsafe {
            destroy(self.sequenceInShotgunValue.asPtr());
            destroy(self.liveValue.asPtr());
            destroy(self.blankValue.asPtr());
        }
    }
}

unsafe fn resolve<T>(address: usize) -> Result<T, String> {
    if address <= 0x10000 {
        return Err(format!(
            "Godot interface address out of range: {address:#x}"
        ));
    }
    Ok(unsafe { std::mem::transmute_copy(&address) })
}

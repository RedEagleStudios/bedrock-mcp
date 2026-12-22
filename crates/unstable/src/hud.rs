// https://github.com/LiteLDev/LeviLamina/blob/f77f0159e1b104022b2ccdc8b6143557149fe412/src/client/common/mc/client/social/ToastMessageType.h
// https://github.com/LiteLDev/LeviLamina/blob/f77f0159e1b104022b2ccdc8b6143557149fe412/src/client/common/mc/client/gui/GuiData.h
// https://github.com/LiteLDev/LeviLamina/blob/f77f0159e1b104022b2ccdc8b6143557149fe412/src/client/common/mc/client/gui/GuiMessage.h
// https://github.com/LiteLDev/LeviLamina/blob/f77f0159e1b104022b2ccdc8b6143557149fe412/src/client/common/mc/client/gui/TitleMessage.h

use std::{
    collections::VecDeque,
    ffi::c_void,
    sync::{
        Condvar, LazyLock, Mutex, OnceLock,
        atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use endpoint::log;
use protocol::unstable::{CapabilityState, ChatLine, HudState, HudText, Toast};

use crate::{camera, capability, memory::Memory, vtable::Resolver};

const NAME: &str = "hud_text";

const TOAST_CLASS: &str = "ToastManager";
const TOAST_SLOTS: usize = 5;
const PUSH_TOAST: usize = 1;
const PUSH_PERSISTENT_TOAST: usize = 2;
const TOAST_TYPE: usize = 16;
const TOAST_TITLE: usize = 24;
const TOAST_SUBTITLE: usize = 56;
const TOAST_MESSAGE_ID: usize = 88;
const MAX_TOAST_TYPE: u32 = 64;
const MAX_TOASTS: usize = 32;

const GUI_CLASS: &str = "GuiData";
const GUI_PRIMARY_SLOTS: usize = 2;
const GUI_LISTENER_OFFSET: u32 = 8;
const GUI_LISTENER_SLOTS: usize = 21;

const GUI_CLIENT_SCAN: std::ops::Range<usize> = 64..512;
const CLIENT_SCAN: usize = 0x4000;
const POPUP: usize = 40;
const TITLE_SCAN: std::ops::Range<usize> = 200..1200;
const MESSAGES_BEFORE_TITLE: [usize; 2] = [136, 136 + 376];
const TICK_COUNT_BEFORE_MESSAGES: usize = 16;
const MAX_DEV_CONSOLE_AFTER_MESSAGES: usize = 72;
const TIP_AFTER_TITLE: usize = 352;
const SUBTITLE: usize = 72;
const TITLE_TICKS: usize = 144;
const ACTIONBAR: usize = 160;
const OPTIONAL_ENGAGED: usize = 64;
const STRING_SIZE: usize = 32;
const MESSAGE_SIZES: [usize; 2] = [272, 280];
const MESSAGE_TEXT: usize = 8;
const MESSAGE_USERNAME: usize = 112;
const MESSAGE_FULL: usize = 144;
const MESSAGE_DURATION: usize = 252;
const MESSAGE_SEEN: usize = 256;
const MAX_MESSAGE_TYPE: u32 = 9;
const MAX_MESSAGES: usize = 4096;
const MAX_TEXT: usize = 1024;
const DEFAULT_CHAT: usize = 20;
const MAX_CHAT: usize = 100;
const MAX_TITLE_TICKS: i32 = 1_000_000;

const POLL_FRAMES: u64 = 2;
const SEARCH_FRAMES: u64 = 300;
const WAIT: Duration = Duration::from_secs(1);

const CAMERA_API: &str = "VanillaCameraAPI";
const CAMERA_API_SLOTS: usize = 8;
const TRY_GET_DAMAGE_BOB: usize = 1;
const DEATH_FRESH_MS: u64 = 1000;
const MAX_DEATH_TICKS: f32 = 1.0e7;

type PushToast = unsafe extern "system" fn(*mut c_void, *mut c_void);
type TryGetDamageBob =
    unsafe extern "system" fn(*mut c_void, *mut DamageBob, *mut c_void, f32) -> *mut DamageBob;

#[repr(C)]
struct DamageBob {
    ticks_since_death: f32,
    damage_yaw: f32,
    damage_countdown: f32,
    strength: f32,
    engaged: u8,
}

static ORIGINAL_PUSH: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_PERSISTENT: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_DAMAGE_BOB: AtomicUsize = AtomicUsize::new(0);
static TOAST_SEQ: AtomicU64 = AtomicU64::new(0);
static TOASTS: Mutex<VecDeque<Toast>> = Mutex::new(VecDeque::new());
static DEATH_TICKS: AtomicU32 = AtomicU32::new(0);
static DEATH_AT: AtomicU64 = AtomicU64::new(0);
static START: LazyLock<Instant> = LazyLock::new(Instant::now);

fn since_start() -> u64 {
    START.elapsed().as_millis() as u64 + 1
}

// https://github.com/LiteLDev/LeviLamina/blob/f77f0159e1b104022b2ccdc8b6143557149fe412/src/client/common/mc/deps/vanilla_camera/IVanillaCameraAPI.h
unsafe extern "system" fn damage_bob_hook(
    this: *mut c_void,
    out: *mut DamageBob,
    actor: *mut c_void,
    alpha: f32,
) -> *mut DamageBob {
    // SAFETY: stored from the slot this hook replaced.
    let original: TryGetDamageBob =
        unsafe { std::mem::transmute(ORIGINAL_DAMAGE_BOB.load(Ordering::Acquire)) };
    let result = unsafe { original(this, out, actor, alpha) };
    if !result.is_null() {
        // SAFETY: the game just filled the optional it was given and returned it.
        let bob = unsafe { std::ptr::read(result) };
        if bob.engaged == 1
            && bob.ticks_since_death.is_finite()
            && (0.0..MAX_DEATH_TICKS).contains(&bob.ticks_since_death)
        {
            DEATH_TICKS.store(bob.ticks_since_death.to_bits(), Ordering::Release);
            DEATH_AT.store(since_start(), Ordering::Release);
        }
    }
    result
}

fn death_ticks() -> Option<f32> {
    let at = DEATH_AT.load(Ordering::Acquire);
    (at != 0 && since_start().saturating_sub(at) <= DEATH_FRESH_MS)
        .then(|| f32::from_bits(DEATH_TICKS.load(Ordering::Acquire)))
}

struct Tables {
    primary: usize,
    listener: usize,
}

static TABLES: OnceLock<Tables> = OnceLock::new();

#[derive(Default)]
struct Parts {
    toasts: Option<Result<(), String>>,
    texts: Option<Result<(), String>>,
}

static PARTS: Mutex<Parts> = Mutex::new(Parts {
    toasts: None,
    texts: None,
});

#[derive(Clone, Copy)]
struct Gui {
    address: usize,
    client: usize,
    title: usize,
    messages: usize,
}

#[derive(Default)]
struct Texts {
    gui: Option<Gui>,
    last_search: Option<u64>,
    title: Option<HudText>,
    subtitle: Option<HudText>,
    actionbar: Option<HudText>,
    popup: Option<HudText>,
    tip: Option<HudText>,
    title_ticks: Option<[i32; 3]>,
    chat: Vec<ChatLine>,
    answered: u64,
    detail: Option<String>,
}

static FRAME: AtomicU64 = AtomicU64::new(0);
static TEXTS: Mutex<Option<Texts>> = Mutex::new(None);
static TEXTS_DONE: Condvar = Condvar::new();
static WANTED: AtomicU64 = AtomicU64::new(0);
static CHAT_LIMIT: AtomicUsize = AtomicUsize::new(DEFAULT_CHAT);

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

fn report(update: impl FnOnce(&mut Parts)) {
    let mut parts = PARTS.lock().unwrap_or_else(|poison| poison.into_inner());
    update(&mut parts);
    let describe = |part: &Option<Result<(), String>>, ok: &str, waiting: &str| match part {
        Some(Ok(())) => ok.to_owned(),
        Some(Err(reason)) => reason.clone(),
        None => waiting.to_owned(),
    };
    let detail = format!(
        "toasts: {}; texts: {}",
        describe(&parts.toasts, "pushToast confirmed", "waiting for a toast"),
        describe(
            &parts.texts,
            "GuiData found and read",
            "waiting for GuiData"
        ),
    );
    let state = match (&parts.toasts, &parts.texts) {
        (Some(Ok(())), _) | (_, Some(Ok(()))) => CapabilityState::Active,
        (Some(Err(_)), _) | (_, Some(Err(_))) => CapabilityState::Failed,
        _ => CapabilityState::Pending,
    };
    capability::set(NAME, state, detail);
}

fn record_toast(message: usize, persistent: bool) -> bool {
    let mut memory = Memory::default();
    if !memory.object(message, TOAST_MESSAGE_ID + 32) {
        return false;
    }
    let Some(kind) = memory
        .read::<u32>(message + TOAST_TYPE)
        .filter(|kind| *kind < MAX_TOAST_TYPE)
    else {
        return false;
    };
    let (Some(title), Some(subtitle), Some(message_id)) = (
        memory.string(message + TOAST_TITLE, MAX_TEXT),
        memory.string(message + TOAST_SUBTITLE, MAX_TEXT),
        memory.string(message + TOAST_MESSAGE_ID, MAX_TEXT),
    ) else {
        return false;
    };
    let toast = Toast {
        seq: TOAST_SEQ.fetch_add(1, Ordering::AcqRel) + 1,
        at_ms: unix_ms(),
        kind,
        title,
        subtitle,
        message_id,
        persistent,
    };
    let mut toasts = TOASTS.lock().unwrap_or_else(|poison| poison.into_inner());
    toasts.push_back(toast);
    if toasts.len() > MAX_TOASTS {
        toasts.pop_front();
    }
    true
}

fn toast_seen(ok: bool) {
    let result = if ok {
        Ok(())
    } else {
        Err("layout: a pushed ToastMessage failed its checks".to_owned())
    };
    let changed = PARTS
        .lock()
        .map(|parts| parts.toasts.as_ref() != Some(&result))
        .unwrap_or(false);
    if changed {
        report(|parts| parts.toasts = Some(result));
    }
}

unsafe extern "system" fn push_hook(this: *mut c_void, message: *mut c_void) {
    toast_seen(record_toast(message as usize, false));
    // SAFETY: stored from the slot this hook replaced.
    let original: PushToast = unsafe { std::mem::transmute(ORIGINAL_PUSH.load(Ordering::Acquire)) };
    unsafe { original(this, message) };
}

unsafe extern "system" fn persistent_hook(this: *mut c_void, message: *mut c_void) {
    toast_seen(record_toast(message as usize, true));
    // SAFETY: stored from the slot this hook replaced.
    let original: PushToast =
        unsafe { std::mem::transmute(ORIGINAL_PERSISTENT.load(Ordering::Acquire)) };
    unsafe { original(this, message) };
}

pub fn install(resolver: &Resolver<'_>, hooked: &Result<(), String>) {
    let mut found = Vec::new();
    let toasts = resolver
        .table(TOAST_CLASS, 0, TOAST_SLOTS)
        .and_then(|table| {
            found.push((TOAST_CLASS, table.found));
            table.hook(PUSH_TOAST, push_hook as PushToast as usize, &ORIGINAL_PUSH)?;
            table.hook(
                PUSH_PERSISTENT_TOAST,
                persistent_hook as PushToast as usize,
                &ORIGINAL_PERSISTENT,
            )
        });
    LazyLock::force(&START);
    if let Err(reason) = resolver
        .table(CAMERA_API, 0, CAMERA_API_SLOTS)
        .and_then(|table| {
            found.push((CAMERA_API, table.found));
            table.hook(
                TRY_GET_DAMAGE_BOB,
                damage_bob_hook as TryGetDamageBob as usize,
                &ORIGINAL_DAMAGE_BOB,
            )
        })
    {
        log!("hud_text: no death state: {reason}");
    }
    let texts = hooked
        .clone()
        .map_err(|reason| format!("needs the SceneStack::update hook: {reason}"))
        .and_then(|()| {
            let primary = resolver.table(GUI_CLASS, 0, GUI_PRIMARY_SLOTS)?;
            found.push((GUI_CLASS, primary.found));
            let primary = primary.address;
            let listener = resolver
                .table(GUI_CLASS, GUI_LISTENER_OFFSET, GUI_LISTENER_SLOTS)?
                .address;
            TABLES
                .set(Tables { primary, listener })
                .map_err(|_| "installed twice".to_owned())
        });
    if let Ok(mut slot) = TEXTS.lock() {
        *slot = Some(Texts::default());
    }
    capability::found(NAME, &found);
    match (&toasts, &texts) {
        (Err(toasts), Err(texts)) => capability::set(
            NAME,
            CapabilityState::Unavailable,
            format!("toasts: {toasts}; texts: {texts}"),
        ),
        _ => report(|parts| {
            parts.toasts = toasts.err().map(Err);
            parts.texts = texts.err().map(Err);
        }),
    }
}

fn find_gui(memory: &mut Memory, tables: &Tables) -> Result<Gui, String> {
    let client = camera::client();
    if client == 0 {
        return Err("waiting for the camera capability to name the ClientInstance".into());
    }
    for offset in (0..CLIENT_SCAN).step_by(8) {
        let Some(candidate) = memory.read::<usize>(client + offset) else {
            break;
        };
        if candidate == 0
            || !memory.object(candidate, GUI_CLIENT_SCAN.end)
            || memory.read::<usize>(candidate) != Some(tables.primary)
            || memory.read::<usize>(candidate + 8) != Some(tables.listener)
        {
            continue;
        }
        let back = GUI_CLIENT_SCAN
            .step_by(8)
            .find(|at| memory.read::<usize>(candidate + at) == Some(client));
        let Some(at) = back else {
            return Err("layout: GuiData::mClient does not point at the ClientInstance".into());
        };
        let base = candidate + at;
        if !memory.object(base, TITLE_SCAN.end + TIP_AFTER_TITLE + 32) {
            return Err("layout: GuiData is not readable past mClient".into());
        }
        let mut titles = TITLE_SCAN
            .step_by(8)
            .filter(|&offset| title_at(memory, base + offset));
        let title = match (titles.next(), titles.next()) {
            (Some(title), None) => title,
            (None, _) => return Err("layout: no TitleMessage after GuiData::mClient".into()),
            (Some(_), Some(_)) => {
                return Err(
                    "layout: several places after GuiData::mClient look like a TitleMessage".into(),
                );
            }
        };
        let messages = MESSAGES_BEFORE_TITLE
            .iter()
            .filter_map(|before| title.checked_sub(*before))
            .find(|&messages| messages_at(memory, base + messages))
            .ok_or("layout: no GuiData::mGuiMessages before the TitleMessage")?;
        log!("hud_text: GuiData::mTitleMessage at mClient+{title}, mGuiMessages at +{messages}");
        return Ok(Gui {
            address: candidate,
            client: base,
            title,
            messages,
        });
    }
    Err(format!(
        "no GuiData within {CLIENT_SCAN:#x} bytes of the ClientInstance"
    ))
}

fn title_at(memory: &mut Memory, at: usize) -> bool {
    [0, SUBTITLE, ACTIONBAR].iter().all(|&offset| {
        memory.string(at + offset, MAX_TEXT).is_some()
            && memory
                .read::<u8>(at + offset + OPTIONAL_ENGAGED)
                .is_some_and(|flag| flag <= 1)
    }) && memory
        .read::<[i32; 3]>(at + TITLE_TICKS)
        .is_some_and(|ticks| {
            ticks
                .iter()
                .all(|tick| (-1..MAX_TITLE_TICKS).contains(tick))
        })
}

fn messages_at(memory: &mut Memory, at: usize) -> bool {
    gui_messages(memory, at).is_some()
        && gui_messages(memory, at + 24).is_some()
        && memory.vector(at + 48, STRING_SIZE, MAX_MESSAGES).is_some()
        && memory
            .read::<i32>(at + MAX_DEV_CONSOLE_AFTER_MESSAGES)
            .is_some_and(|max| (1..=MAX_MESSAGES as i32).contains(&max))
        && memory
            .read::<i32>(at - TICK_COUNT_BEFORE_MESSAGES)
            .is_some_and(|ticks| ticks >= 0)
}

fn text(memory: &mut Memory, address: usize) -> Result<String, String> {
    memory
        .string(address, MAX_TEXT)
        .ok_or_else(|| format!("layout: no string at GuiData+{address:#x}"))
}

fn track(slot: &mut Option<HudText>, text: String, first: bool) {
    if slot.as_ref().is_some_and(|known| known.text == text) {
        return;
    }
    *slot = Some(HudText {
        changed_ms: (!first).then(unix_ms),
        text,
    });
}

fn read_texts(texts: &mut Texts, gui: Gui, chat: Option<usize>) -> Result<(), String> {
    let mut memory = Memory::default();
    let tables = TABLES.get().ok_or("not installed")?;
    if !memory.object(gui.address, 16)
        || memory.read::<usize>(gui.address) != Some(tables.primary)
        || memory.read::<usize>(gui.client) != Some(camera::client())
    {
        return Err("GuiData moved".into());
    }
    let base = gui.client;
    let title_at = base + gui.title;
    let messages = base + gui.messages;
    if memory
        .read::<i32>(messages - TICK_COUNT_BEFORE_MESSAGES)
        .is_none_or(|ticks| ticks < 0)
    {
        return Err("layout: GuiData::mTickCount is not plausible".into());
    }
    let title_ticks = memory
        .read::<[i32; 3]>(title_at + TITLE_TICKS)
        .filter(|ticks| {
            ticks
                .iter()
                .all(|tick| (-1..MAX_TITLE_TICKS).contains(tick))
        })
        .ok_or("layout: TitleMessage fade times are not plausible")?;
    let title = text(&mut memory, title_at)?;
    let subtitle = text(&mut memory, title_at + SUBTITLE)?;
    let actionbar = text(&mut memory, title_at + ACTIONBAR)?;
    let popup = text(&mut memory, base + POPUP)?;
    let tip = text(&mut memory, title_at + TIP_AFTER_TITLE)?;
    let (first, count, size) = gui_messages(&mut memory, messages)
        .ok_or("layout: GuiData::mGuiMessages is not a vector of GuiMessage")?;
    let fresh = texts.title.is_none();
    track(&mut texts.title, title, fresh);
    track(&mut texts.subtitle, subtitle, fresh);
    track(&mut texts.actionbar, actionbar, fresh);
    track(&mut texts.popup, popup, fresh);
    track(&mut texts.tip, tip, fresh);
    texts.title_ticks = Some(title_ticks);
    let Some(limit) = chat else {
        return Ok(());
    };
    let mut lines = Vec::new();
    for index in count.saturating_sub(limit)..count {
        let message = first + index * size;
        let kind = memory
            .read::<u32>(message)
            .filter(|kind| *kind <= MAX_MESSAGE_TYPE)
            .ok_or("layout: a GuiMessage has no valid type")?;
        let duration = memory
            .read::<f32>(message + MESSAGE_DURATION)
            .filter(|duration| duration.is_finite())
            .ok_or("layout: a GuiMessage has no valid duration")?;
        lines.push(ChatLine {
            kind,
            username: text(&mut memory, message + MESSAGE_USERNAME)?,
            message: text(&mut memory, message + MESSAGE_TEXT)?,
            full: text(&mut memory, message + MESSAGE_FULL)?,
            duration,
            seen: memory.read::<u8>(message + MESSAGE_SEEN) == Some(1),
        });
    }
    texts.chat = lines;
    Ok(())
}

fn gui_messages(memory: &mut Memory, address: usize) -> Option<(usize, usize, usize)> {
    MESSAGE_SIZES.iter().find_map(|&size| {
        let (first, count) = memory.vector(address, size, MAX_MESSAGES)?;
        (0..count)
            .all(|index| {
                let message = first + index * size;
                memory
                    .read::<u32>(message)
                    .is_some_and(|kind| kind <= MAX_MESSAGE_TYPE)
                    && memory
                        .read::<f32>(message + MESSAGE_DURATION)
                        .is_some_and(f32::is_finite)
            })
            .then_some((first, count, size))
    })
}

pub fn frame() {
    let frame = FRAME.fetch_add(1, Ordering::AcqRel);
    let wanted = WANTED.load(Ordering::Acquire);
    let Some(tables) = TABLES.get() else {
        return;
    };
    let Ok(mut slot) = TEXTS.lock() else {
        return;
    };
    let Some(texts) = slot.as_mut() else {
        return;
    };
    let requested = wanted > texts.answered;
    if !requested && !frame.is_multiple_of(POLL_FRAMES) {
        return;
    }
    let gui = match texts.gui {
        Some(gui) => Ok(gui),
        None if !requested
            && texts
                .last_search
                .is_some_and(|last| frame < last + SEARCH_FRAMES) =>
        {
            return;
        }
        None => {
            texts.last_search = Some(frame);
            find_gui(&mut Memory::default(), tables)
        }
    };
    let chat = requested.then(|| CHAT_LIMIT.load(Ordering::Acquire).min(MAX_CHAT));
    let result = gui.and_then(|gui| {
        texts.gui = Some(gui);
        read_texts(texts, gui, chat)
    });
    if requested {
        texts.answered = wanted;
    }
    let previous = texts.detail.clone();
    match &result {
        Ok(()) => texts.detail = None,
        Err(reason) => {
            texts.detail = Some(reason.clone());
            if reason == "GuiData moved" {
                texts.gui = None;
                texts.last_search = None;
            }
        }
    }
    let changed = previous != texts.detail || requested;
    drop(slot);
    if requested {
        TEXTS_DONE.notify_all();
    }
    if changed {
        match result {
            Ok(()) => report(|parts| parts.texts = Some(Ok(()))),
            Err(reason) if reason.starts_with("layout") => {
                report(|parts| parts.texts = Some(Err(reason)));
            }
            Err(_) => {}
        }
    }
}

pub fn read(chat_limit: Option<u32>) -> HudState {
    CHAT_LIMIT.store(
        chat_limit.map_or(DEFAULT_CHAT, |limit| limit as usize),
        Ordering::Release,
    );
    let generation = WANTED.fetch_add(1, Ordering::AcqRel) + 1;
    let toasts: Vec<Toast> = TOASTS
        .lock()
        .map(|toasts| toasts.iter().cloned().collect())
        .unwrap_or_default();
    let deadline = Instant::now() + WAIT;
    let Ok(mut slot) = TEXTS.lock() else {
        return empty(toasts, "the HUD state is unavailable");
    };
    loop {
        let answered = slot
            .as_ref()
            .is_some_and(|texts| texts.answered >= generation);
        let now = Instant::now();
        if answered || now >= deadline {
            break;
        }
        slot = match TEXTS_DONE.wait_timeout(slot, deadline - now) {
            Ok((slot, _)) => slot,
            Err(_) => return empty(toasts, "the HUD state is unavailable"),
        };
    }
    let Some(texts) = slot.as_ref() else {
        return empty(toasts, "not installed");
    };
    HudState {
        toasts,
        title: texts.title.clone(),
        subtitle: texts.subtitle.clone(),
        actionbar: texts.actionbar.clone(),
        title_ticks: texts.title_ticks,
        popup: texts.popup.clone(),
        tip: texts.tip.clone(),
        chat: texts.chat.clone(),
        dead: death_ticks().map(|ticks| ticks > 0.0),
        death_ticks: death_ticks(),
        detail: texts.detail.clone(),
        fresh: texts.answered >= generation,
    }
}

fn empty(toasts: Vec<Toast>, detail: &str) -> HudState {
    HudState {
        toasts,
        title: None,
        subtitle: None,
        actionbar: None,
        title_ticks: None,
        popup: None,
        tip: None,
        chat: Vec::new(),
        dead: death_ticks().map(|ticks| ticks > 0.0),
        death_ticks: death_ticks(),
        detail: Some(detail.into()),
        fresh: false,
    }
}

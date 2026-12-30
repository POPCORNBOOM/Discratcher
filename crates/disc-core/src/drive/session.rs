//! The one way to a drive. Whether a drive can be worked with is judged here and nowhere else:
//! work of any kind takes its turn, waits until the drive has settled with its disc, and only
//! then starts, on the disc that is really in it. The page's poll goes through here too, so it
//! never talks to a drive that is being worked with, and sees what the work sees.
//!
//! Waiting ends where the work begins. Nothing here repeats a write or an erase once asked for.

use super::{burner, image_fits, native_list, DiscUse, OpticalDriveInfo, TimedDrive};
use crate::calib::disc_check::{self, DiscKind};
use crate::media::Media;
use serde::Serialize;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

/// How long between two looks at a drive that is not ready. Each makes it read the disc again.
const STEP: Duration = Duration::from_secs(2);
/// The system or the drive reading a disc: a worn one takes minutes.
const READING: Duration = Duration::from_secs(300);
/// The system losing sight of a drive, as when a disc is erased or the drive let go.
const GONE: Duration = Duration::from_secs(30);
const STUCK: Duration = Duration::from_secs(60);
/// The system reading a disc anew once it is erased, before which it lists none.
const REREAD: Duration = Duration::from_secs(90);
/// How long after the app let go of a drive the system may still be taking its disc up again: less
/// than it takes to put in another and have it read.
const REGISTER: Duration = Duration::from_secs(20);
/// A disc just burned that still does not read after this was not burned right.
const MISREAD: Duration = Duration::from_secs(90);
/// Answers in a row without a drive before the page is told it is gone.
const MISSES: u32 = 3;

pub const STUCK_MESSAGE: &str = "系统的光驱服务没有响应。重新插拔光驱，还不行就重启电脑";

/// Where a drive is on the way to being usable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Seen {
    Gone,
    /// The system no longer answers about drives.
    Stuck,
    /// Not answering while it reads its disc.
    Busy,
    /// The system is still finding out what the disc is.
    Settling,
    Empty,
    /// A disc is in, and known.
    Ready,
}

/// The drives as the page shows them.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drives {
    pub drives: Vec<OpticalDriveInfo>,
    /// `Stuck` or `Busy`, when that is why they are not up to date.
    pub trouble: Option<Seen>,
}

struct Known {
    drives: Vec<OpticalDriveInfo>,
    misses: u32,
}

static KNOWN: Mutex<Known> = Mutex::new(Known { drives: Vec::new(), misses: 0 });

/// What the app did to a drive that makes the system take its disc for a new one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Did {
    /// Read it with the drive taken from the system.
    Held,
    Erased,
    Burned,
}

/// A disc by the id the system gives it now and the one it is known by here, which stays through
/// whatever the app itself does to it.
struct Named {
    key: String,
    system: String,
    id: String,
    disc: OpticalDriveInfo,
    /// What the app did to the drive last, and until when the system may answer with a new id for it.
    did: Option<(Did, Option<Instant>)>,
}

static NAMES: Mutex<Vec<Named>> = Mutex::new(Vec::new());

/// Gives each disc the id it is known by.
fn name(names: &mut Vec<Named>, found: &mut [OpticalDriveInfo], now: Instant) {
    for d in found {
        // One still being read is not known well enough to say which it is.
        let Some(system) = d.disc_id.take().filter(|_| d.media_present && !d.probing) else { continue };
        let before = names.iter().position(|n| n.key == d.key).map(|i| names.remove(i));
        let same = before.as_ref().is_some_and(|n| n.system == system || n.did.is_some_and(|(did, until)| until.is_none_or(|t| now < t) && still(&n.disc, d, did, until.is_none())));
        let (id, did) = before.filter(|_| same).map_or_else(|| (system.clone(), None), |n| (n.id, n.did));
        d.disc_id = Some(id.clone());
        names.push(Named { key: d.key.clone(), system, id, disc: d.clone(), did });
    }
}

/// Whether `now` can be the disc `was` after the app did `did` to it, or is still at it (`during`).
fn still(was: &OpticalDriveInfo, now: &OpticalDriveInfo, did: Did, during: bool) -> bool {
    was.media_type == now.media_type
        && same_mid(was, now)
        && match did {
            Did::Held => was.disc == now.disc,
            // Windows leaves a DVD+RW as it is, for the burn to write over. Later on, one that holds
            // something may be another, and that would be lost.
            Did::Erased => now.disc == DiscUse::Blank || (during && now.disc == DiscUse::Erasable),
            Did::Burned => true,
        }
}

/// One that is not told is no other: a disc just erased may name none at first.
fn same_mid(a: &OpticalDriveInfo, b: &OpticalDriveInfo) -> bool {
    a.media_id.is_empty() || b.media_id.is_empty() || a.media_id == b.media_id
}

/// Lists the drives and their discs, each disc by the id it is known by.
fn list(fresh: bool) -> Vec<OpticalDriveInfo> {
    let mut found = super::decorate(native_list(fresh));
    name(&mut held(&NAMES), &mut found, Instant::now());
    found
}

fn did(key: &str, what: Did, until: Option<Instant>) {
    if let Some(n) = held(&NAMES).iter_mut().find(|n| n.key == key) {
        n.did = Some((what, until));
    }
}
/// Held by whoever is talking to a drive.
static TURN: Mutex<()> = Mutex::new(());
static WORKING: AtomicUsize = AtomicUsize::new(0);

fn held<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether some work has a drive, or waits for one.
pub fn working() -> bool {
    WORKING.load(Ordering::SeqCst) > 0
}

/// The drives for the page. `fresh` asks them about their discs even if nothing seems to have
/// changed. While one is being worked with, this is what the work last saw.
pub fn look(fresh: bool) -> Drives {
    let Some(_turn) = turn(&working) else { return known() };
    let found = list(fresh);
    note(&mut held(&KNOWN), found, super::stuck(), super::busy())
}

/// The drives as last seen, asking them nothing.
pub fn known() -> Drives {
    Drives { drives: held(&KNOWN).drives.clone(), trouble: None }
}

/// Waits its turn at the drives, or until `give_up`.
fn turn(give_up: &dyn Fn() -> bool) -> Option<MutexGuard<'static, ()>> {
    while !give_up() {
        match TURN.try_lock() {
            Ok(t) => return Some(t),
            Err(TryLockError::Poisoned(e)) => return Some(e.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    None
}

/// Takes up an answer. One without a drive is only believed when it stays so: a drive busy with a
/// bad sector, or just let go, misses an answer or two without being gone.
fn note(known: &mut Known, found: Vec<OpticalDriveInfo>, stuck: bool, busy: bool) -> Drives {
    if !found.is_empty() {
        *known = Known { drives: found, misses: 0 };
        return Drives { drives: known.drives.clone(), trouble: None };
    }
    if busy && !stuck {
        return Drives { drives: known.drives.clone(), trouble: Some(Seen::Busy) };
    }
    known.misses += 1;
    if known.misses >= MISSES {
        known.drives.clear();
    }
    let trouble = (stuck && known.drives.is_empty()).then_some(Seen::Stuck);
    Drives { drives: known.drives.clone(), trouble }
}

/// The drive of a session in a new answer. Some systems name the only drive anew after a burn: one
/// of the same model in its place is still the same drive.
fn resolve<'a>(was: &OpticalDriveInfo, alone: bool, found: &'a [OpticalDriveInfo]) -> Option<&'a OpticalDriveInfo> {
    let renamed = || match found {
        [only] if alone && !was.product.is_empty() && (&only.vendor, &only.product) == (&was.vendor, &was.product) => Some(only),
        _ => None,
    };
    found.iter().find(|d| d.key == was.key).or_else(renamed)
}

/// A drive and the turn to work with it, for as long as this lives.
pub struct Session {
    /// The drive and its disc when it last settled.
    pub drive: OpticalDriveInfo,
    /// It is the only drive there is.
    alone: bool,
    did: Cell<Option<Did>>,
    // Let go in this order: the next in turn starts once nothing here works any more.
    _working: Working,
    _turn: MutexGuard<'static, ()>,
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(what) = self.did.get() {
            did(&self.drive.key, what, Some(Instant::now() + REGISTER));
        }
    }
}

struct Working;

impl Working {
    fn new() -> Self {
        WORKING.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for Working {
    fn drop(&mut self) {
        WORKING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Told what a wait is for, and for how long it has been that; `Ready` when it is over.
pub type OnWait<'a> = &'a mut dyn FnMut(Seen, Duration);

impl Session {
    /// Waits its turn at the drive `key`, asking the drive nothing yet.
    pub fn claim(key: &str, cancel: &AtomicBool) -> Result<Self, String> {
        let working = Working::new();
        let turn = turn(&|| cancel.load(Ordering::Relaxed)).ok_or("已取消")?;
        let known = held(&KNOWN);
        let drive = known.drives.iter().find(|d| d.key == key).cloned();
        let alone = known.drives.len() == 1;
        Ok(Self { drive: drive.unwrap_or_else(|| OpticalDriveInfo { key: key.into(), ..Default::default() }), alone, did: Cell::new(None), _working: working, _turn: turn })
    }

    /// Its turn at the drive, settled with its disc, or without one. A disc that was there is not
    /// gone at the first word: macOS lists none for some seconds after a drive was held.
    pub fn begin(key: &str, cancel: &AtomicBool, on_wait: OnWait) -> Result<Self, String> {
        let mut s = Self::claim(key, cancel)?;
        s.settle(if s.drive.media_present { GONE } else { Duration::ZERO }, cancel, on_wait)?;
        Ok(s)
    }

    /// Waits until the drive knows its disc, however the last command left it. An empty tray is
    /// an answer once it has stayed empty for `empty`: a drive lists itself so for a while after
    /// a burn.
    pub fn settle(&mut self, empty: Duration, cancel: &AtomicBool, on_wait: OnWait) -> Result<(), String> {
        let (mut was, alone) = (self.drive.clone(), self.alone);
        let mut ask = || {
            let found = list(true);
            let (stuck, busy) = (super::stuck(), super::busy());
            let drive = resolve(&was, alone, &found).cloned();
            if let Some(d) = &drive {
                was = d.clone();
            }
            note(&mut held(&KNOWN), found, stuck, busy);
            (seen(drive.as_ref(), stuck, busy), drive)
        };
        let began = Instant::now();
        self.drive = settled(&mut ask, empty, cancel, on_wait, &mut std::thread::sleep, &|| began.elapsed())?;
        Ok(())
    }

    /// Waits for a disc just burned to be read again, put back by hand if the drive let it out,
    /// and says what it holds. One that reads as blank, or not at all, is given time: the drive
    /// says so too while it has not got to it.
    pub fn burned(&mut self, cancel: &AtomicBool, on_wait: OnWait) -> Result<DiscKind, String> {
        let mut misread = Duration::ZERO;
        loop {
            self.settle(Duration::MAX, cancel, on_wait)?;
            let kind = disc_check::inspect(self);
            if !matches!(kind, DiscKind::Unreadable | DiscKind::Blank) || misread >= MISREAD {
                return Ok(kind);
            }
            let began = Instant::now();
            on_wait(Seen::Settling, misread);
            std::thread::sleep(STEP);
            misread += began.elapsed();
        }
    }

    /// Said before it is done: the disc may be back under a new id before this is over.
    fn doing(&self, what: Did) {
        self.did.set(Some(what));
        did(&self.drive.key, what, None);
    }

    /// The drive for timing reads, taken from the system where the platform does that.
    pub fn open_timed(&self) -> Result<Box<dyn TimedDrive>, String> {
        self.doing(Did::Held);
        super::open_timed(&self.drive.id)
    }

    /// The drive for reading one disc, left to the system where it can be.
    pub fn open_reader(&self) -> Result<Box<dyn TimedDrive>, String> {
        super::open_reader(&self.drive.id).or_else(|_| self.open_timed())
    }

    pub fn eject(&self) -> Result<(), String> {
        super::eject(&self.drive.id)
    }

    /// Quick-erases the disc `disc_id`, only ever a written rewritable one, and waits until the
    /// drive knows it as it is now. The erase cannot be stopped
    /// once started; `cancel` only stops waiting for it.
    pub fn erase(&mut self, disc_id: Option<&str>, cancel: &AtomicBool, on_wait: OnWait) -> Result<(), String> {
        check_disc(&self.drive, disc_id)?;
        if !self.drive.erase_first {
            return Err(if self.drive.disc == DiscUse::Blank { "这张光盘是空白的，不需要擦除" } else { "这个平台不能单独擦除光盘，刻录时会直接覆盖" }.into());
        }
        let was = self.drive.clone();
        self.doing(Did::Erased);
        super::erase(&self.drive.id, cancel)?;
        self.settle(REREAD, cancel, on_wait)?;
        match self.drive.disc {
            DiscUse::None => Err("擦除后光驱里没有光盘，可能已被弹出。请放回光盘再试".into()),
            _ if !still(&was, &self.drive, Did::Erased, true) => Err(REPLACED.into()),
            _ => Ok(()),
        }
    }

    /// Writes the image at `iso` to the disc `disc_id`. Refuses anything but a disc the app can
    /// burn, whatever the page allowed, and an image that was not made for it.
    pub fn burn(
        &self,
        disc_id: Option<&str>,
        iso: &str,
        speed: u8,
        verify: bool,
        cancel: Arc<AtomicBool>,
        on_progress: impl Fn(burner::BurnProgress) + Send + Sync + 'static,
    ) -> Result<(), String> {
        let d = &self.drive;
        check_disc(d, disc_id)?;
        let image = std::fs::metadata(iso).map_err(|e| format!("读不到镜像：{e}"))?.len().div_ceil(2048);
        let room = Media::of_type(&d.media_type).map_or(0, |m| d.total_sectors.saturating_sub(super::burner_overhead(m)));
        image_fits(image, room as u64)?;
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消".into());
        }
        self.doing(Did::Burned);
        #[cfg(target_os = "windows")]
        return super::windows::burn(&d.id, iso, speed, verify, cancel, move |percent, phase| {
            on_progress(burner::BurnProgress { percent: Some(percent), message: phase.to_string() })
        });
        #[cfg(not(target_os = "windows"))]
        burner::burn(&burner::burn_command(&d.id, iso, speed, verify, d.disc)?, &cancel, &mut |p| on_progress(p))
    }
}

const REPLACED: &str = "光驱里的光盘已更换，请重新确认要刻录的光盘";

fn seen(drive: Option<&OpticalDriveInfo>, stuck: bool, busy: bool) -> Seen {
    match drive {
        _ if stuck => Seen::Stuck,
        _ if busy => Seen::Busy,
        None => Seen::Gone,
        Some(d) if d.probing => Seen::Settling,
        Some(d) if !d.media_present => Seen::Empty,
        Some(_) => Seen::Ready,
    }
}

fn settled(
    ask: &mut dyn FnMut() -> (Seen, Option<OpticalDriveInfo>),
    empty: Duration,
    cancel: &AtomicBool,
    on_wait: OnWait,
    pause: &mut dyn FnMut(Duration),
    clock: &dyn Fn() -> Duration,
) -> Result<OpticalDriveInfo, String> {
    let mut spoken = false;
    // Kept for each state, so a drive going back and forth between two does not wait for good.
    let mut waited = [Duration::ZERO; 6];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消".into());
        }
        let asked = clock();
        let (now, drive) = ask();
        let (patience, over) = match (now, drive) {
            (Seen::Ready, Some(d)) => {
                if spoken {
                    on_wait(Seen::Ready, Duration::ZERO);
                }
                return Ok(d);
            }
            (Seen::Empty, Some(d)) => (empty, Ok(d)),
            (Seen::Stuck, _) => (STUCK, Err(STUCK_MESSAGE)),
            (Seen::Busy, _) => (READING, Err("光驱一直没有响应，可能读不动这张光盘。请取出光盘，或重新插拔光驱")),
            (Seen::Settling, _) => (READING, Err("系统一直没有读出这张光盘。请重新放入，或换一张盘")),
            _ => (GONE, Err("找不到光驱，连接可能已断开。请重新插拔光驱")),
        };
        let so_far = &mut waited[now as usize];
        if *so_far >= patience {
            return over.map_err(String::from);
        }
        on_wait(now, *so_far);
        spoken = true;
        pause(STEP);
        *so_far += clock().saturating_sub(asked);
    }
}

/// `disc_id` is the disc the user agreed to; another one needs their word first.
fn check_disc(d: &OpticalDriveInfo, disc_id: Option<&str>) -> Result<(), String> {
    match d.disc {
        DiscUse::None => return Err("光驱里没有光盘".into()),
        DiscUse::Unsupported => return Err(format!("目前只支持 DVD 和 CD 光盘，这张是 {}", d.media_type)),
        DiscUse::Written => return Err("这张盘已经刻过，不能再写。请换一张空白光盘".into()),
        DiscUse::Blank | DiscUse::Erasable => {}
    }
    if cfg!(target_os = "linux") && Media::of_type(&d.media_type) == Some(Media::Cd) {
        return Err("Linux 暂不支持刻录 CD 光盘，目前仅支持 DVD".into());
    }
    // What is written on a disc is only given up when that very disc was agreed to.
    if d.disc == DiscUse::Erasable && !d.erase_first && d.disc_id.is_none() {
        return Err("无法取得光盘的换盘序号，不能安全地覆盖这张光盘".into());
    }
    let another = match (d.disc_id.as_deref(), disc_id) {
        (Some(now), Some(agreed)) => now != agreed,
        (Some(_), None) => d.disc == DiscUse::Erasable,
        (None, _) => false,
    };
    if another {
        return Err(REPLACED.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(key: &str, disc: DiscUse) -> OpticalDriveInfo {
        OpticalDriveInfo { key: key.into(), vendor: "V".into(), product: "P".into(), media_present: disc != DiscUse::None, media_type: "DVD-R".into(), disc, ..Default::default() }
    }

    /// Settles over `answers`, the last one repeated; gives the result and the seconds waited.
    fn run(answers: &[(Seen, Option<OpticalDriveInfo>)], empty: u64, stop_after: Option<u64>) -> (Result<OpticalDriveInfo, String>, u64) {
        let (cancel, mut at, slept) = (AtomicBool::new(false), 0, Cell::new(0));
        let mut ask = || {
            at += 1;
            answers[(at - 1).min(answers.len() - 1)].clone()
        };
        let mut pause = |d: Duration| {
            slept.set(slept.get() + d.as_secs());
            cancel.store(stop_after.is_some_and(|s| slept.get() >= s), Ordering::Relaxed);
        };
        let r = settled(&mut ask, Duration::from_secs(empty), &cancel, &mut |_, _| {}, &mut pause, &|| Duration::from_secs(slept.get()));
        (r, slept.get())
    }

    #[test]
    fn work_starts_once_the_drive_knows_its_disc() {
        let blank = drive("a", DiscUse::Blank);
        let ready = (Seen::Ready, Some(blank.clone()));
        assert_eq!(run(&[ready.clone()], 0, None).1, 0);
        // A drive that is missed once, then reads its disc, then is there.
        let (got, waited) = run(&[(Seen::Gone, None), (Seen::Busy, None), (Seen::Settling, Some(blank)), ready], 0, None);
        assert_eq!((got.unwrap().disc, waited), (DiscUse::Blank, 6));
    }

    #[test]
    fn waiting_ends() {
        let none = drive("a", DiscUse::None);
        // An empty tray is an answer, at once or after the time a drive needs to find its disc again.
        assert_eq!(run(&[(Seen::Empty, Some(none.clone()))], 0, None), (Ok(none.clone()), 0));
        assert_eq!(run(&[(Seen::Empty, Some(none.clone()))], 20, None), (Ok(none.clone()), 20));
        for (state, limit) in [(Seen::Gone, 30), (Seen::Stuck, 60), (Seen::Busy, 300), (Seen::Settling, 300)] {
            let (got, waited) = run(&[(state, None)], 0, None);
            assert_eq!((got.is_err(), waited), (true, limit), "{state:?}");
        }
        let (back_and_forth, _) = run(&(0..400).map(|i| (if i % 2 == 0 { Seen::Gone } else { Seen::Settling }, None)).collect::<Vec<_>>(), 0, None);
        assert!(back_and_forth.is_err());
        assert_eq!(run(&[(Seen::Settling, None)], 0, Some(4)), (Err("已取消".into()), 4));
    }

    #[test]
    fn a_drive_is_only_gone_when_it_stays_so() {
        let mut known = Known { drives: vec![drive("a", DiscUse::Blank)], misses: 0 };
        for left in [1, 1, 0] {
            assert_eq!(note(&mut known, vec![], false, false).drives.len(), left);
        }
        let mut known = Known { drives: vec![drive("a", DiscUse::Blank)], misses: 0 };
        for _ in 0..9 {
            let d = note(&mut known, vec![], false, true);
            assert_eq!((d.drives.len(), d.trouble), (1, Some(Seen::Busy)));
        }
        let told: Vec<_> = (0..3).map(|_| note(&mut known, vec![], true, false).trouble).collect();
        assert_eq!(told, [None, None, Some(Seen::Stuck)]);
    }

    #[test]
    fn the_only_drive_named_anew_is_still_the_same_drive() {
        let (was, now, other) = (drive("a", DiscUse::Blank), drive("b", DiscUse::Blank), OpticalDriveInfo { product: "Q".into(), ..drive("c", DiscUse::Blank) });
        let key = |alone, found: &[OpticalDriveInfo]| resolve(&was, alone, found).map(|d| d.key.clone());
        assert_eq!(key(true, &[now.clone()]), Some("b".into()));
        assert_eq!(key(true, &[other.clone()]), None);
        assert_eq!(key(false, &[now.clone()]), None);
        assert_eq!(key(true, &[now.clone(), other]), None);
        assert_eq!(key(true, &[now, was.clone()]), Some("a".into()));
    }

    #[test]
    fn a_disc_keeps_its_id_through_what_the_app_does_to_it() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let disc = |system: &str, mid: &str, disc| OpticalDriveInfo { disc_id: Some(system.into()), media_id: mid.into(), ..drive("a", disc) };
        // What the second of two discs is known by, `did` done to the first and let go of at 10 s.
        let after = |what: Option<Did>, first: OpticalDriveInfo, second: OpticalDriveInfo, seen_at| {
            let mut names = Vec::new();
            name(&mut names, &mut [first], at(0));
            names[0].did = what.map(|w| (w, Some(at(10) + REGISTER)));
            // The drive lists itself empty in between.
            name(&mut names, &mut [drive("a", DiscUse::None)], at(11));
            let mut found = [second];
            name(&mut names, &mut found, at(seen_at));
            found[0].disc_id.clone().unwrap()
        };
        let (written, again) = (disc("0x1", "M", DiscUse::Written), disc("0x2", "M", DiscUse::Written));
        assert_eq!(after(Some(Did::Held), written.clone(), again.clone(), 15), "0x1");
        // Nothing of ours happened, or long ago: another disc, however alike.
        assert_eq!(after(None, written.clone(), again.clone(), 15), "0x2");
        assert_eq!(after(Some(Did::Held), written.clone(), again, 100), "0x2");
        assert_eq!(after(Some(Did::Held), written.clone(), disc("0x2", "N", DiscUse::Written), 15), "0x2");
        assert_eq!(after(Some(Did::Held), written, disc("0x2", "M", DiscUse::Blank), 15), "0x2");
        // Erased, a disc may not name its maker at first.
        let rw = disc("0x1", "M", DiscUse::Erasable);
        assert_eq!(after(Some(Did::Erased), rw.clone(), disc("0x2", "", DiscUse::Blank), 15), "0x1");
        assert_eq!(after(Some(Did::Erased), rw, disc("0x2", "M", DiscUse::Erasable), 15), "0x2");
        assert_eq!(after(Some(Did::Burned), disc("0x1", "M", DiscUse::Blank), disc("0x2", "M", DiscUse::Written), 15), "0x1");
    }

    #[test]
    fn only_the_disc_agreed_to_is_written() {
        let id = |mut d: OpticalDriveInfo, id: Option<&str>| {
            d.disc_id = id.map(String::from);
            d
        };
        let blank = drive("a", DiscUse::Blank);
        assert!(check_disc(&id(blank.clone(), Some("1")), Some("1")).is_ok());
        // Of the same size and kind, and still another disc.
        assert!(check_disc(&id(blank.clone(), Some("2")), Some("1")).unwrap_err().contains("更换"));
        // A system that gives discs no names still burns blank ones.
        assert!(check_disc(&id(blank, None), None).is_ok());
        let written = OpticalDriveInfo { erase_first: true, ..drive("a", DiscUse::Erasable) };
        assert!(check_disc(&id(written.clone(), Some("1")), Some("1")).is_ok());
        assert!(check_disc(&id(written, Some("1")), None).unwrap_err().contains("更换"));
        let in_place = drive("a", DiscUse::Erasable);
        assert!(check_disc(&id(in_place, None), None).unwrap_err().contains("换盘序号"));
        assert!(check_disc(&drive("a", DiscUse::None), None).unwrap_err().contains("没有光盘"));
        assert!(check_disc(&drive("a", DiscUse::Written), None).unwrap_err().contains("已经刻过"));
        assert!(check_disc(&OpticalDriveInfo { media_type: "BD-R".into(), ..drive("a", DiscUse::Unsupported) }, None).unwrap_err().contains("BD-R"));
    }
}

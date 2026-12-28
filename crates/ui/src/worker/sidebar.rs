//! One bounded request queue per probe. A sleeping drive cannot
//! delay unrelated shortcuts, or create a backlog of polling jobs.
use super::TaskEvent;
use std::sync::mpsc::{self, RecvTimeoutError, Sender, SyncSender};
use std::time::Duration;

fn periodic(
    interval: Duration,
    mut poll: impl FnMut(bool) -> bool + Send + 'static,
) -> SyncSender<()> {
    let (refresh, requests) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut requested = true;
        while poll(requested) {
            requested = match requests.recv_timeout(interval) {
                Ok(()) => true,
                Err(RecvTimeoutError::Timeout) => false,
                Err(RecvTimeoutError::Disconnected) => break,
            };
        }
    });
    refresh
}

pub fn spawn_place_probe(tx: Sender<TaskEvent>, place: aperture_core::Place) -> SyncSender<()> {
    place_probe(tx, place, Duration::from_secs(5))
}

fn place_probe(
    tx: Sender<TaskEvent>,
    place: aperture_core::Place,
    interval: Duration,
) -> SyncSender<()> {
    let mut last = None;
    periodic(interval, move |_| {
        let visible = aperture_core::places::show_place(&place.path);
        last.replace(visible) == Some(visible)
            || tx
                .send(TaskEvent::PlaceVisibility(place.id.clone(), visible))
                .is_ok()
    })
}

pub fn spawn_sidebar(tx: Sender<TaskEvent>) -> Vec<SyncSender<()>> {
    let trash_tx = tx.clone();
    let mut last = None;
    let trash = periodic(Duration::from_secs(10), move |_| {
        let empty = aperture_core::ops::trash_is_empty();
        last.replace(empty) == Some(empty) || trash_tx.send(TaskEvent::TrashEmpty(empty)).is_ok()
    });
    let mut mounts = Mounts::default();
    let devices = periodic(Duration::from_secs(2), move |requested| {
        let Ok(current) = std::fs::read_to_string("/proc/self/mountinfo") else {
            return true;
        };
        mounts.update(current, requested, &tx)
    });
    vec![trash, devices]
}

#[derive(Default)]
struct Mounts(Option<String>);
impl Mounts {
    fn update(&mut self, current: String, requested: bool, tx: &Sender<TaskEvent>) -> bool {
        if !requested && self.0.as_ref() == Some(&current) {
            return true;
        }
        let devices = aperture_core::devices::devices_from_mountinfo(&current);
        self.0 = Some(current);
        tx.send(TaskEvent::Devices(devices)).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mount_and_unmount_trigger_only_one_refresh_each() {
        let mut mounts = Mounts::default();
        let (tx, rx) = mpsc::channel();
        let dir = tempfile::tempdir().unwrap();
        let mounted = format!(
            "40 36 8:2 / {} rw - exfat /dev/sdb1 rw",
            dir.path().display()
        );
        for (snapshot, expected) in [(String::new(), 0), (mounted, 1), (String::new(), 0)] {
            assert!(mounts.update(snapshot.clone(), false, &tx));
            let TaskEvent::Devices(devices) = rx.recv().unwrap() else {
                panic!()
            };
            assert_eq!(devices.len(), expected);
            if expected == 1 {
                assert_eq!(devices[0].path, dir.path());
            }
            assert!(mounts.update(snapshot, false, &tx));
            assert!(rx.try_recv().is_err());
        }
    }

    #[test]
    fn idle_place_probe_tracks_disappearance_and_return() {
        let root = tempfile::tempdir().unwrap();
        let mut place = aperture_core::places::places_for(&Default::default()).remove(0);
        place.path = root.path().join("place");
        let (tx, rx) = mpsc::channel();
        let _probe = place_probe(tx, place.clone(), Duration::from_millis(5));
        let expect = |wanted| {
            assert!(
                matches!(rx.recv_timeout(Duration::from_secs(3)),Ok(TaskEvent::PlaceVisibility(id,v)) if id==place.id && v==wanted)
            )
        };
        expect(false);
        std::fs::create_dir(&place.path).unwrap();
        for _ in 0..2 {
            let file = place.path.join("file");
            std::fs::write(&file, []).unwrap();
            expect(true);
            std::fs::remove_file(file).unwrap();
            expect(false);
        }
    }
}

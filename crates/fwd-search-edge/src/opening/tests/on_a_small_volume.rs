//! What a disk that is really full makes the database say, each time in words of its own, and that the folder is
//! emptied on one.
//!
//! No other test has the database meet one: they stage its error, or hold its words as they were once read.

use super::*;
use crate::made_up::{a_vector, LONG_ENOUGH};
use fwd_core::search_contract::bounds::SearchedKind;
use fwd_core::search_contract::modules::vector::Vector;
use fwd_core::search_contract::modules::vector_index::{RecordVector, VectorIndexError};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Names a folder on a volume of about 160 MB whose room nobody else needs meanwhile. What stands there is left alone.
const SMALL_VOLUME: &str = "FWD_TEST_SMALL_VOLUME";

const MEGABYTE: usize = 1 << 20;

/// The size of the largest volume that is ever filled up. A larger one is somebody's disk.
const LARGEST_SMALL_VOLUME: u64 = 512 * MEGABYTE as u64;

/// As many as a model gives, so that few records fill much.
const MANY_NUMBERS: usize = 1_024;

fn refuse_if_large(volume: &Path) -> io::Result<()> {
    let holds = fs4::total_space(volume)?;
    if holds <= LARGEST_SMALL_VOLUME {
        return Ok(());
    }
    Err(io::Error::other(format!("{} is on a volume of {holds} bytes, which is not filled up", volume.display())))
}

/// Files that take up the room of a volume, in a folder that is made for them and goes with them.
struct Ballast(PathBuf);

impl Ballast {
    /// None yet. A folder that stands there already is not its own, and is left alone.
    fn none_in(volume: &Path) -> io::Result<Ballast> {
        let folder = volume.join("ballast");
        fs::create_dir(&folder)?;
        Ok(Ballast(folder))
    }

    /// Takes up all the room there is but for about `megabytes`.
    fn all_but(volume: &Path, megabytes: usize) -> io::Result<Ballast> {
        refuse_if_large(volume)?;
        let ballast = Ballast::none_in(volume)?;
        let set_aside = ballast.0.join("set-aside");
        fs::write(&set_aside, vec![1; megabytes * MEGABYTE])?;
        File::open(&set_aside)?.sync_all()?;
        ballast.take_up_the_rest()?;
        fs::remove_file(set_aside)?;
        Ok(ballast)
    }

    /// Takes up whatever room there is by now.
    fn take_up_the_rest(&self) -> io::Result<()> {
        let mut file = File::options().create(true).append(true).open(self.0.join("rest"))?;
        // A volume gives the room of a file that was removed back bit by bit, so what it has now is asked for again.
        for _ in 0..5 {
            for size in [MEGABYTE, 4096] {
                while file.write_all(&vec![1; size]).and_then(|()| file.sync_all()).is_ok() {}
            }
            // The room for a new file is not that for what stands in one.
            let there_are = fs::read_dir(&self.0)?.count();
            let small = (there_are..).map(|number| fs::write(self.0.join(format!("small-{number}")), [1; 64]));
            small.take_while(Result::is_ok).for_each(drop);
            std::thread::sleep(Duration::from_millis(200));
        }
        Ok(())
    }
}

impl Drop for Ballast {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("the ballast can be taken away again");
    }
}

/// Whether a file of so many `megabytes` can be written, for which a volume has room only a little after as much was
/// removed.
fn is_written_in_time(file: &Path, megabytes: usize) -> bool {
    let began = Instant::now();
    while fs::write(file, vec![1; megabytes * MEGABYTE]).is_err() {
        if began.elapsed() > LONG_ENOUGH {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    true
}

fn many_numbers(which: std::ops::Range<usize>) -> Vec<RecordVector> {
    let vector = |place| -> Option<Vector> { a_vector(MANY_NUMBERS, place) };
    let rows = tasks(which.clone()).into_iter().zip(which);
    rows.map(|(row, number)| RecordVector { vector: vector(number % 1_000), ..row }).collect()
}

/// What the database said with the error, which has to be one for want of room.
fn said_for_want_of_room(came_to: Result<(), VectorIndexError>) -> String {
    match came_to {
        Err(VectorIndexError::NoRoom { cause, .. }) => cause.to_string(),
        other => panic!("there was no room, and it came to {other:?}"),
    }
}

#[test]
#[ignore = "fills up a small volume, on which FWD_TEST_SMALL_VOLUME names a folder"]
fn each_call_that_finds_the_disk_full_says_that_there_is_no_room_and_the_folder_is_emptied_without_any(
) -> Result<(), Box<dyn Error>> {
    // All that is written stands in a folder that is made for it, and goes with it.
    let made_here = tempfile::tempdir_in(std::env::var(SMALL_VOLUME)?)?;
    let place = made_here.path();
    let (folder, holds) = (place.join("index"), Fingerprint::of_model("made-up", "1", MANY_NUMBERS));
    let filled_with = |records: usize| -> Result<FilledIndex, Box<dyn Error>> {
        let mut filled = open_anew(&folder, &holds)?.filled;
        filled.put(&many_numbers(0..records))?;
        Ok(filled)
    };
    let ballast = Ballast::all_but(place, 0)?;
    let refused = open_anew(&folder, &holds).err().ok_or("a store was made without room")?;
    println!("an opening: {}", said_for_want_of_room(Err(refused.into())));
    drop(ballast);

    let mut filled = filled_with(1_000)?;
    let ballast = Ballast::all_but(place, 2)?;
    let building = said_for_want_of_room(filled.prepare());
    assert!(building.contains("Not enough space available for optimization"), "{building}");
    drop(ballast);
    assert!(matches!(filled.prepare(), Err(VectorIndexError::Failed { cause: None, .. })), "it is closed");
    drop(filled);

    // Made anew, it is built once there is room.
    let mut filled = filled_with(700)?;
    filled.prepare()?;
    let ballast = Ballast::all_but(place, 0)?;
    // The first change brings a vector out of the graph into a file that the store does not have yet.
    let mut changes =
        (0..50).map(|record| filled.change_facts(&format!("task-{record:04}"), "project-b", SearchedKind::Task));
    let change = said_for_want_of_room(changes.find(Result::is_err).ok_or("every change found room")?);
    drop(changes);
    drop(filled);
    drop(ballast);

    // So many that the store takes more room than is asked for at the end.
    let mut filled = filled_with(1_000)?;
    let ballast = Ballast::all_but(place, 0)?;
    // The disk takes some of the first, in room that the store had set aside.
    let mut puts = (0..200).map(|round| filled.put(&many_numbers(1_000 + round * 64..1_064 + round * 64)));
    let put = said_for_want_of_room(puts.find(Result::is_err).ok_or("every put found room")?);
    assert!(put.contains("(os error 28)"), "{put}");
    println!("a building: {building}\na change: {change}\na put: {put}");

    // To empty the folder takes no room, and gives back what the store had.
    drop(puts);
    drop(filled);
    ballast.take_up_the_rest()?;
    empty_folder(&folder)?;
    assert!(is_written_in_time(&place.join("a file"), 4), "the room of the store is not given back");
    Ok(())
}

/// It asks for the refusal alone, since a mistake in that would otherwise fill the disk that this test runs on.
#[test]
fn a_volume_that_is_not_small_is_refused() -> Result<(), Box<dyn Error>> {
    let place = tempfile::tempdir()?;
    let refused = refuse_if_large(place.path()).err().ok_or("it would be filled up")?;
    assert!(refused.to_string().contains("is not filled up"), "{refused}");
    Ok(())
}

#[test]
fn a_folder_that_was_there_before_the_ballast_is_left_alone() -> Result<(), Box<dyn Error>> {
    let place = tempfile::tempdir()?;
    let theirs = place.path().join("ballast/theirs");
    fs::create_dir(place.path().join("ballast"))?;
    fs::write(&theirs, "kept")?;
    assert!(Ballast::none_in(place.path()).is_err());
    assert_eq!(fs::read_to_string(theirs)?, "kept");
    Ok(())
}

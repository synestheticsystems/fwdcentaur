use super::*;

/// How far a thing of `kind` has faded that the session last worked on `age` active hours ago.
fn faded(kind: HeldKind, age: usize) -> Fading {
    let hours = worked(age);
    let uses = LastUses { work: at(FRIDAY, 0, 30), touch: None, mention: None };
    let aged = Age::of(kind, &uses, &hours);
    assert_eq!(aged, Age { active_hours: age, given_by: UseKind::Work });
    Fading::of(kind, Some(aged))
}

/// The midnight of Friday and the `count` hours after it, each worked.
fn worked(count: usize) -> BTreeSet<i64> {
    (0..=count as i64).map(|hour| at(FRIDAY, hour, 0)).collect()
}

/// How far a thing of `kind` has faded at each age up to 200, as each answer that differs from the one before it,
/// with the first age at which it is given.
fn passes(kind: HeldKind) -> Vec<(usize, Fading)> {
    let mut passes: Vec<_> = (0..200).map(|age| (age, faded(kind, age))).collect();
    passes.dedup_by_key(|(_, fading)| *fading);
    passes
}

#[test]
fn a_thing_stands_up_to_its_first_line_fades_up_to_its_second_and_a_memory_is_forgotten_past_it() {
    assert_eq!(passes(HeldKind::Memory), [(0, Fading::Stands), (9, Fading::Fades), (25, Fading::Forgotten)]);
}

#[test]
fn a_question_a_task_and_an_intention_fade_and_are_never_forgotten() {
    for (kind, fades_at) in [(HeldKind::Question, 9), (HeldKind::Intention, 9), (HeldKind::ActiveTask, 5)] {
        assert_eq!(passes(kind), [(0, Fading::Stands), (fades_at, Fading::Fades)], "{kind:?}");
    }
}

/// A task waits in the backlog or on hold because somebody put it there, so its age says nothing of it.
#[test]
fn a_task_that_is_next_up_or_on_hold_stands_at_every_age() {
    assert_eq!(passes(HeldKind::WaitingTask), [(0, Fading::Stands)]);
}

/// A mention is as good as a use one hour past the first line, and ages from there by the hour as a use does.
/// It gives the age only where that is less than what the last work gives and what the last touch does.
#[test]
fn a_mention_counts_as_a_use_one_hour_past_the_first_line() {
    let hours = worked(40);
    let uses =
        |work, mention| LastUses { work: at(FRIDAY, work, 30), touch: None, mention: Some(at(FRIDAY, mention, 5)) };
    let aged = |kind, work, mention| Age::of(kind, &uses(work, mention), &hours);
    let by_the_mention = |active_hours| Age { active_hours, given_by: UseKind::Mention };
    for (kind, in_its_hour) in
        [(HeldKind::Memory, 9), (HeldKind::Question, 9), (HeldKind::Intention, 9), (HeldKind::ActiveTask, 5)]
    {
        assert_eq!(aged(kind, 0, 40), by_the_mention(in_its_hour), "{kind:?}");
        assert_eq!(aged(kind, 0, 37), by_the_mention(in_its_hour + 3), "{kind:?}");
    }
    let by_work = |active_hours| Age { active_hours, given_by: UseKind::Work };
    assert_eq!(aged(HeldKind::Memory, 32, 40), by_work(8), "it stands, and the mention makes it no older");
    assert_eq!(aged(HeldKind::Memory, 31, 40), by_work(9), "as old by either");
    assert_eq!(aged(HeldKind::Memory, 30, 10), by_work(10), "the mention is before the work");

    let touched = |touch| LastUses { touch: Some(at(FRIDAY, touch, 30)), ..uses(0, 40) };
    let by_touch = Age { active_hours: 8, given_by: UseKind::Touch };
    assert_eq!(Age::of(HeldKind::Memory, &touched(32), &hours), by_touch, "the mention is after the touch");
    assert_eq!(Age::of(HeldKind::Memory, &touched(30), &hours), by_the_mention(9));
}

/// The later of the last work and the last touch gives the age, also where the session had no active hour
/// between the two, which are then as old, and the work where both are of one hour; and the hours are needed
/// from that one on, whatever was earlier.
#[test]
fn the_later_of_the_last_work_and_the_last_touch_gives_the_age() {
    let hours = worked(20);
    for (work, touch, latest, given_by) in [
        ((3, 30), (15, 10), (15, 10), UseKind::Touch),
        ((15, 10), (3, 30), (15, 10), UseKind::Work),
        ((15, 10), (15, 50), (15, 50), UseKind::Work),
    ] {
        let when = |(hour, minute)| at(FRIDAY, hour, minute);
        let uses = LastUses { work: when(work), touch: Some(when(touch)), mention: None };
        assert_eq!(uses.latest_work_or_touch(), when(latest));
        let from_the_latest = hours.iter().copied().filter(|hour| *hour >= when((15, 0))).collect();
        for hours in [&hours, &from_the_latest] {
            assert_eq!(Age::of(HeldKind::Memory, &uses, hours), Age { active_hours: 5, given_by });
        }
        let once = BTreeSet::from([when((17, 0))]);
        assert_eq!(Age::of(HeldKind::Memory, &uses, &once), Age { active_hours: 1, given_by });
    }
}

/// Nothing fades by what could not be read.
#[test]
fn a_thing_whose_age_is_not_known_has_not_faded_and_does_not_stand() {
    for kind in [HeldKind::Memory, HeldKind::Question, HeldKind::ActiveTask, HeldKind::WaitingTask, HeldKind::Intention]
    {
        assert_eq!(Fading::of(kind, None), Fading::NotKnown, "{kind:?}");
    }
}

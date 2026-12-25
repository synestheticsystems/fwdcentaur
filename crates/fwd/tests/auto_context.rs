//! The skills and the scripts of auto-context, the automatic reset of a Claude Code session's context
//! that the fwd plugin brings (integrations/claude-code; docs/design/auto-context.md): what the text
//! of one skill relies on in the other's, and the scripts by the tests they carry. The tests of its
//! module run in Claude Code's engine (`claude plugin test integrations/claude-code`).

use std::path::{Path, PathBuf};
use std::process::Command;

fn skills() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../integrations/claude-code/skills")
}

/// The steps of a record review stand once, in the auto-context skill, and the handoff skill has its
/// agent read them there. A file that is read is not filled in as a loaded skill is, so the handoff
/// skill gives the values of the placeholders in the steps. It names the other skill by the paths of
/// its files alone, so that its agent does not load it: that would bring the steps and the review's
/// inputs a second time, with a last heading that does not hold for a handoff.
#[test]
fn the_handoff_skill_sends_its_reader_to_the_steps_and_loads_no_other_skill() {
    let read = |skill: &str| std::fs::read_to_string(skills().join(skill).join("SKILL.md")).expect("the skill's text");
    let (handoff, review) = (read("handoff"), read("auto-context"));
    // What stands between backticks in a text, on one line.
    let quoted = |text: &str| -> Vec<String> {
        text.lines()
            .flat_map(|line| line.split('`').skip(1).step_by(2).map(str::to_owned).collect::<Vec<_>>())
            .collect()
    };
    let beside = "${CLAUDE_SKILL_DIR}/../auto-context";

    let steps_file = format!("`{beside}/SKILL.md`");
    assert!(
        handoff.lines().any(|line| line.contains("with the Read tool") && line.contains(&steps_file)),
        "it has the steps read as a file, by their path beside its own folder"
    );
    let named_files: Vec<String> = handoff
        .split(&format!("{beside}/"))
        .skip(1)
        .map(|rest| rest.chars().take_while(|c| !matches!(c, '`' | '"' | ' ')).collect())
        .collect();
    for script in ["scripts/review-inputs.sh", "scripts/user-messages.sh", "scripts/hand-over.sh"] {
        assert!(named_files.iter().any(|file| file == script), "{script}: {named_files:?}");
    }
    for file in &named_files {
        assert!(skills().join("handoff/../auto-context").join(file).is_file(), "{file}");
    }

    let headings: Vec<&str> = review.lines().filter(|line| line.starts_with("## ")).collect();
    let named_headings: Vec<String> = quoted(&handoff).into_iter().filter(|text| text.starts_with("## ")).collect();
    for heading in &named_headings {
        assert!(
            headings.contains(&heading.as_str()),
            "the auto-context skill has no heading {heading:?}: {headings:?}"
        );
    }
    let (after_the_reset, steps) = headings.split_last().expect("headings");
    assert!(steps.iter().zip(1..).all(|(step, n)| step.starts_with(&format!("## {n}. "))), "{steps:?}");
    for named in [steps.last().expect("steps"), after_the_reset] {
        assert!(named_headings.iter().any(|heading| heading == named), "it says where the steps end: {named:?}");
    }
    let gathered = "Gathered for this review";
    for text in [&handoff, &review] {
        assert!(quoted(text).iter().any(|heading| heading == gathered), "the heading of the gathered inputs");
    }

    // The session's id is the same in both skills; the folder is the other's, and not the reader's own.
    let values = [
        ("CLAUDE_SESSION_ID", "- `CLAUDE_SESSION_ID` is `${CLAUDE_SESSION_ID}`.".to_owned()),
        ("CLAUDE_SKILL_DIR", format!("- `CLAUDE_SKILL_DIR` is `{beside}`.")),
    ];
    for (name, given) in &values {
        assert!(handoff.lines().any(|line| line == given), "the handoff skill gives {name} its value: {given}");
    }
    let first_step = review.find("\n## 1. ").expect("the first step");
    let end_of_steps = review.find(after_the_reset).expect("the last heading");
    for rest in review[first_step..end_of_steps].split("${").skip(1) {
        let name = rest.split('}').next().expect("a closing brace");
        assert!(
            values.iter().any(|(valued, _)| *valued == name),
            "the steps hold the placeholder {name}, and the handoff skill gives no value for it"
        );
    }

    let without_paths = handoff.replace(beside, "");
    for loading in ["auto-context", "Skill tool"] {
        assert!(
            !without_paths.contains(loading),
            "it names {loading:?}, by which its agent could load the other skill"
        );
    }
}

/// Nothing is gathered for a review while the reset is off, nor where the script did not finish, and
/// the first step gives the intentions as gathered. So what to do then stands ahead of it.
#[test]
fn a_review_for_which_nothing_was_gathered_is_told_so_before_its_first_step() {
    let review = std::fs::read_to_string(skills().join("auto-context/SKILL.md")).expect("the skill's text");
    let (before_the_steps, steps) = review.split_once("\n## 1. ").expect("the first step");
    assert!(before_the_steps.contains("`Gathered for this review`"), "the heading that shows whether it was gathered");
    assert!(before_the_steps.contains("run the command of step 2 first"), "what the review does where it was not");
    let step_2 = steps.split("\n## ").find(|step| step.starts_with("2. ")).expect("step 2");
    assert!(step_2.contains("\n`\"${CLAUDE_SKILL_DIR}/scripts/review-inputs.sh\" ${CLAUDE_SESSION_ID}`\n"), "{step_2}");
}

/// The scripts of the auto-context skill carry their own tests, against made-up transcripts and a
/// made-up fwd.
#[test]
fn the_reset_scripts_pass_their_own_checks() {
    for test in [
        "test-after-compaction.sh",
        "test-hand-over.sh",
        "test-review-inputs.sh",
        "test-transcript.sh",
        "test-user-messages.sh",
    ] {
        let out = Command::new(skills().join("auto-context/scripts").join(test))
            .output()
            .unwrap_or_else(|e| panic!("{test}: {e}"));
        let said = String::from_utf8_lossy(&out.stdout);
        let failed: Vec<&str> = said.lines().filter(|line| !line.starts_with("pass")).collect();
        assert!(out.status.success(), "{test}: {}\n{}", failed.join("\n"), String::from_utf8_lossy(&out.stderr));
    }
}

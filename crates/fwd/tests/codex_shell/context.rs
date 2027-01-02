//! `fwd context` typed in a thread's shell with no name to act as: what each principal at work bound to the
//! thread holds, in every project and from any folder, as a Claude Code agent's shows; and, where none is,
//! one line that says so and what the thread does about it, each command of which is typed as printed.

use super::bare::{filled, A_PERSON, ROLES};
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const STAMP: [(&str, &str); 2] = [("FWD_CLAUDE_SESSION", "c-1"), ("FWD_CLAUDE_AGENT", "main")];

impl Scratch {
    /// The text `fwd <options> context` prints in `dir` with `env`, which must succeed.
    fn context(&self, dir: &Path, env: &[(&str, &str)], options: &[&str]) -> Result<String> {
        let ended = self.ended(dir, "text", env, &[options, &["context"]].concat())?;
        assert_eq!(ended.status, Some(0), "{ended:?}");
        Ok(ended.out)
    }

    /// Adds the agent whose command has `env` to the project of `dir` as `name`, and gives it what
    /// [`Scratch::holds`] does, asked by the person.
    pub(super) fn works(&self, dir: &Path, env: &[(&str, &str)], name: &str) -> Result<BTreeSet<String>> {
        self.json(dir, env, &["principal", "add", name, "--role", "implementer"])?;
        self.holds(dir, env, name, &[])
    }

    /// Gives `name`, whose command has `env`, a task in progress in the project of `dir`, whose title is its
    /// name, and a question that `asker` asks it, with the unread notification of that one. Their ids.
    fn holds(&self, dir: &Path, env: &[(&str, &str)], name: &str, asker: &[(&str, &str)]) -> Result<BTreeSet<String>> {
        let id = |made: &Value| made["id"].as_str().map(str::to_string).ok_or_else(|| anyhow!("no id in {made}"));
        let task = id(&self.json(dir, env, &["task", "create", &format!("Held by {name}")])?["record"])?;
        self.json(dir, env, &["task", "start", &task])?;
        let question = self.json(dir, asker, &["ask", &format!("Asked of {name}"), "--to", name])?;
        let unread = self.json(dir, &[], &["inbox", "--unread", "--for", name])?;
        assert_eq!(unread.as_array().map(Vec::len), Some(1), "{unread}");
        Ok([task, id(&question["record"])?, id(&unread[0])?].into())
    }

    /// The ids of the records `fwd context` shows in `dir` with `env`, by the name of the principal it says
    /// holds them.
    pub(super) fn shown(&self, dir: &Path, env: &[(&str, &str)]) -> Result<BTreeMap<String, BTreeSet<String>>> {
        let list = |of: &Value| of.as_array().cloned().ok_or_else(|| anyhow!("no list: {of}"));
        let text = |of: &Value| of.as_str().map(str::to_string).ok_or_else(|| anyhow!("no text: {of}"));
        let mut shown = BTreeMap::new();
        for principal in list(&self.json(dir, env, &["context"])?["principals"])? {
            let mut records = BTreeSet::new();
            for section in list(&principal["sections"])? {
                for record in list(&section["records"])? {
                    records.insert(text(&record["id"])?);
                }
            }
            shown.insert(text(&principal["name"])?, records);
        }
        Ok(shown)
    }
}

/// An agent is shown what it holds in the one project it is bound in from there, from a project it is not
/// bound in and from a folder that is no project's; and bound in two, what it holds in both, from each: its
/// own, and nothing of what the person or another agent holds there. A thread is, and so is an agent of
/// Claude Code's.
#[test]
fn a_thread_is_shown_what_it_holds_in_every_project_from_any_folder_as_a_claude_code_agent_is() -> Result<()> {
    let s = Scratch::new()?;
    let folders = [s.alpha.as_path(), s.beta.as_path(), s.dir.path()];
    let another = shell(OTHER, OTHER);
    for dir in [&s.alpha, &s.beta] {
        s.works(dir, &another, "impl-another")?;
        s.holds(dir, &[], "tester", &another)?;
    }
    for (env, name) in [(shell(ROOT, ROOT), "impl-zed"), (STAMP, "impl-claude")] {
        let mut held = BTreeMap::new();
        for (project, of) in [("alpha", &s.alpha), ("beta", &s.beta)] {
            let here = format!("{name}-{project}");
            held.insert(here.clone(), s.works(of, &env, &here)?);
            for dir in folders {
                assert_eq!(s.shown(dir, &env)?, held, "{name} in {}", dir.display());
                let text = s.context(dir, &env, &[])?;
                assert!(held.keys().all(|name| text.contains(&format!("Held by {name}"))), "{text}");
                for theirs in ["impl-another", "tester"] {
                    assert!(!text.contains(&format!("Held by {theirs}")), "{text}");
                    assert!(!text.contains(&format!("Asked of {theirs}")), "{text}");
                }
            }
        }
    }
    Ok(())
}

/// A thread nobody is bound to in any project is told so, and the command that names it: for the project its
/// command runs in, and from a folder that is no project's with the project left to it.
#[test]
fn a_thread_bound_nowhere_is_told_the_command_that_names_it() -> Result<()> {
    let s = Scratch::new()?;
    let told = |thread: &str, place: &str, flag: &str| {
        format!("fwd: nothing to show: no principal is bound to the agent {} in any project; name yourself and select your role{place}, `fwd {flag}principal add <name> --role {ROLES}`, with a name no other principal of this project has{A_PERSON}", subject(thread, thread))
    };
    for (thread, dir, options, place, flag, name) in [
        (ROOT, s.alpha.as_path(), &[][..], "", "", "impl-one"),
        (SPAWNED, s.beta.as_path(), &["--project", "alpha"][..], "", "--project 'alpha' ", "impl-two"),
        (OTHER, s.dir.path(), &[][..], " in the project you work in", "--project <project> ", "impl-three"),
    ] {
        let env = shell(thread, thread);
        let said = s.context(dir, &env, options)?;
        assert_eq!(said, told(thread, place, flag));
        let names = filled(printed(&said, "principal add")?, name, "implementer").replace("<project>", "alpha");
        s.types(dir, &env, &names)?;
        assert!(s.context(dir, &env, options)?.contains(name));
        assert_eq!(s.principal(name)?["subject"], subject(thread, thread));
    }
    assert!(s.context(&s.alpha, &shell(ROOT, SPAWNED), &["--as", "tester"])?.contains("tester"));
    Ok(())
}

/// How an agent is told that it names itself in the project its command runs in, whose flag is `flag`, or
/// where it runs in none, in one it chooses: an agent of Claude Code's (`claude`), and a thread.
fn naming_itself(claude: bool, flag: Option<&str>) -> String {
    let add = format!("`fwd {}principal add <name>", flag.unwrap_or("--project <project> "));
    match (claude, flag) {
        (true, None) => format!("in a project where you have none, {}", naming_itself(true, Some("--project <project> "))),
        (true, Some(_)) => format!("name yourself with {add} --role <role>`, or {add} --succeeds <old name>` when this session carries on another's work"),
        (false, _) => {
            let place = if flag.is_none() { " in a project where you have none" } else { "" };
            format!("name yourself and select your role{place}, {add} --role {ROLES}`, with a name no other principal of this project has")
        }
    }
}

/// An agent whose own principal has retired in alpha is told that it is retired, never that it has none, and
/// the command that brings it back, which does from whichever folder it is told in: alone where its command
/// runs in alpha, and elsewhere beside how it names itself there. A thread is, in the words of its
/// recognizer, and an agent of Claude Code's.
#[test]
fn a_thread_and_a_claude_code_agent_whose_principal_retired_are_told_how_it_comes_back() -> Result<()> {
    let s = Scratch::new()?;
    let (thread, claude) = (subject(ROOT, ROOT), "claude-code:c-1/main".to_string());
    for (env, agent, name, ends) in
        [(shell(ROOT, ROOT), thread, "impl-zed", A_PERSON), (STAMP, claude, "impl-claude", "\n")]
    {
        s.works(&s.alpha, &env, name)?;
        let back = |flag: &str| {
            format!("@{name} in alpha is retired, and comes back with `fwd {flag}principal add {name} --role implementer`, run as it")
        };
        let (elsewhere, itself) = (back("--project 'alpha' "), |flag| naming_itself(env == STAMP, flag));
        for (dir, options, between, fix) in [
            (s.alpha.as_path(), &[][..], ": ", back("")),
            (s.beta.as_path(), &["--project", "alpha"][..], ": ", elsewhere.clone()),
            (s.beta.as_path(), &[][..], "; ", format!("{}; {elsewhere}", itself(Some("")))),
            (
                s.alpha.as_path(),
                &["--project", "beta"],
                "; ",
                format!("{}; {}", itself(Some("--project 'beta' ")), back("")),
            ),
            (s.dir.path(), &[][..], ": ", format!("{elsewhere}; {}", itself(None))),
        ] {
            s.json(&s.alpha, &env, &["principal", "retire", name])?;
            let said = s.context(dir, &env, options)?;
            let line =
                format!("fwd: nothing to show: no principal at work is bound to the agent {agent} in any project");
            assert_eq!(said, format!("{line}{between}{fix}{ends}"));
            let json = s.json(dir, &env, &[options, &["context"]].concat())?;
            assert_eq!((&json["state"], &json["fix"]), (&json!("unbound"), &json!(format!("{fix}{ends}").trim_end())));
            s.types(dir, &env, printed(&said, &format!("principal add {name}"))?)?;
            assert!(s.context(dir, &env, options)?.contains(&format!("Held by {name}")));
        }
    }
    Ok(())
}

/// An agent whose own principal has retired in alpha, and that works in beta now, where it has none, names
/// itself there by the command it is told first, or from no project's folder last, and its principal of
/// alpha stays retired.
#[test]
fn an_agent_retired_in_one_project_is_told_how_it_names_itself_in_another() -> Result<()> {
    let s = Scratch::new()?;
    for (at, (dir, options)) in
        [(s.beta.as_path(), &[][..]), (s.alpha.as_path(), &["--project", "beta"][..]), (s.dir.path(), &[][..])]
            .into_iter()
            .enumerate()
    {
        let id = format!("s-{at}");
        let stamp = [("FWD_CLAUDE_SESSION", id.as_str()), ("FWD_CLAUDE_AGENT", "main")];
        for (env, name) in [(shell(&id, &id), format!("impl-codex-{at}")), (stamp, format!("impl-claude-{at}"))] {
            s.json(&s.alpha, &env, &["principal", "add", &name, "--role", "implementer"])?;
            s.json(&s.alpha, &env, &["principal", "retire", &name])?;
            let said = s.context(dir, &env, options)?;
            let new = format!("{name}-new");
            let add = filled(printed(&said, "principal add <name> --role")?, &new, "implementer");
            let add = add.replace("<role>", "implementer").replace("<project>", "beta");
            s.types(dir, &env, &add)?;
            assert_eq!(s.whoami(&s.beta, &env)?.0, new, "{said}");
            assert_eq!(s.principal(&name)?["active"], false);
        }
    }
    Ok(())
}

/// An agent of Claude Code's retired in alpha, whose session may be another's relaunched, is told of beta,
/// where it has none, how it carries on another's work there too: the command, typed as it is printed but for
/// the names it leaves to the agent, names it there and succeeds the other.
#[test]
fn an_agent_retired_in_one_project_is_told_how_it_succeeds_another_in_a_second() -> Result<()> {
    let s = Scratch::new()?;
    for (at, dir) in [s.beta.as_path(), s.dir.path()].into_iter().enumerate() {
        let (session, gone) = (format!("c-{at}"), format!("impl-gone-{at}"));
        let (old, new) = (format!("impl-old-{at}"), format!("impl-new-{at}"));
        let env = [("FWD_CLAUDE_SESSION", session.as_str()), ("FWD_CLAUDE_AGENT", "main")];
        s.json(&s.alpha, &env, &["principal", "add", &gone, "--role", "implementer"])?;
        s.json(&s.alpha, &env, &["principal", "retire", &gone])?;
        s.json(&s.beta, &[], &["--as", &old, "principal", "add", &old, "--role", "implementer"])?;
        let said = s.context(dir, &env, &[])?;
        let succeeds = printed(&said, "--succeeds <old name>")?;
        s.types(dir, &env, &succeeds.replace("<project>", "beta").replace("<name>", &new).replace("<old name>", &old))?;
        assert_eq!(s.whoami(&s.beta, &env)?.0, new, "{said}");
        let all = s.json(&s.beta, &[], &["principal", "list", "--all"])?;
        let old = all.as_array().into_iter().flatten().find(|p| p["handle"] == old.as_str());
        assert_eq!(old.map(|old| &old["active"]), Some(&json!(false)), "{all}");
    }
    Ok(())
}

/// A retired lead whose session has another lead, and a retired triage agent of a project that another
/// serves whole by now, are told what keeps them from coming back, beside the command that brings them back:
/// a thread, and an agent of Claude Code's. The command is refused while the other holds the role, and does
/// so once that one has retired.
#[test]
fn a_retired_agent_whose_role_is_held_is_told_what_keeps_it_from_coming_back_whichever_its_harness() -> Result<()> {
    let s = Scratch::new()?;
    let stamp = |agent| [("FWD_CLAUDE_SESSION", "c-1"), ("FWD_CLAUDE_AGENT", agent)];
    let (lead, triage) = (&["lead"][..], &["triage", "--project-wide"][..]);
    for (gone, other, name, role) in [
        (shell(ROOT, SPAWNED), shell(ROOT, ROOT), "lead-codex", lead),
        (stamp("a1"), stamp("main"), "lead-claude", lead),
        (shell("s-1", "t-1"), shell("s-1", "t-2"), "triage-codex", triage),
        (stamp("a2"), stamp("a3"), "triage-claude", triage),
    ] {
        let at_work = format!("{name}-now");
        s.json(&s.alpha, &gone, &[&["principal", "add", name, "--role"], role].concat())?;
        s.json(&s.alpha, &gone, &["principal", "retire", name])?;
        s.json(&s.alpha, &other, &[&["principal", "add", &at_work, "--role"], role].concat())?;
        let said = s.context(&s.alpha, &gone, &[])?;
        let told = format!("@{name} in alpha is retired, and comes back with `fwd principal add {name} --role {}`, run as it, unless another holds its role (the lead of its session, or the triage agent of what it serves)", role[0]);
        assert!(said.contains(&told), "{said}");
        let come_back = printed(&said, "principal add")?;
        let held = s.typed(&s.alpha, &gone, come_back)?;
        let why = match role[0] {
            "lead" => format!("has a lead already, @{at_work}"),
            _ => format!("@{at_work} serves the whole project already"),
        };
        assert!(held.status != Some(0) && held.err.contains(&why), "{held:?}");
        s.json(&s.alpha, &[], &["principal", "retire", &at_work])?;
        s.types(&s.alpha, &gone, come_back)?;
        assert_eq!(s.principal(name)?["active"], true);
        s.json(&s.alpha, &[], &["principal", "retire", name])?;
    }
    Ok(())
}

/// A thread whose principals of two projects have retired is told of each, the one of the project its
/// command runs in first, whether another carries on its job, and what may keep a lead from coming back.
#[test]
fn a_thread_whose_principals_retired_is_told_of_each() -> Result<()> {
    let s = Scratch::new()?;
    let env = shell(ROOT, ROOT);
    s.json(&s.alpha, &env, &["principal", "add", "impl-old", "--role", "implementer"])?;
    s.json(&s.alpha, &[], &["--as", "impl-new", "principal", "add", "impl-new", "--succeeds", "impl-old"])?;
    s.json(&s.beta, &env, &["principal", "add", "lead-zed", "--role", "lead"])?;
    s.json(&s.beta, &env, &["principal", "retire", "lead-zed"])?;
    let said = s.context(&s.beta, &env, &[])?;
    let unless = ", unless another holds its role (the lead of its session, or the triage agent of what it serves)";
    let told = format!("@lead-zed in beta is retired, and comes back with `fwd principal add lead-zed --role lead`, run as it{unless}; @impl-old in alpha is retired, succeeded by @impl-new, which carries on its job, and comes back with `fwd --project 'alpha' principal add impl-old --role {ROLES}`, run as it{unless}{A_PERSON}");
    assert!(said.ends_with(&format!(" in any project: {told}")), "{said}");
    s.types(&s.beta, &env, &filled(printed(&said, "impl-old")?, "", "implementer"))?;
    assert!(s.context(&s.beta, &env, &[])?.contains("impl-old"));
    s.json(&s.alpha, &env, &["principal", "retire", "impl-old"])?;
    s.types(&s.beta, &env, printed(&said, "lead-zed")?)?;
    assert!(s.context(&s.beta, &env, &[])?.contains("lead-zed"));
    Ok(())
}

/// A thread whose id a principal at work is bound to under another session is told what keeps it from one,
/// and the two commands that let it have one, from the project that principal is in, from another, and from
/// no project's folder. In the other project nothing keeps it from naming itself, and it is told that first.
#[test]
fn a_thread_bound_under_another_session_is_told_so_from_any_project() -> Result<()> {
    let s = Scratch::new()?;
    let (before, now) = (shell(ROOT, SPAWNED), shell(OTHER, SPAWNED));
    s.json(&s.alpha, &before, &["principal", "add", "impl-zed", "--role", "implementer"])?;
    let id = s.principal("impl-zed")?["id"].as_str().unwrap_or_default().to_string();
    let split = |place: &str, flag: &str| {
        format!(
            "{place}this thread, {SPAWNED}, is bound to @impl-zed as {}, under another session than its present one ({OTHER}): fwd refuses rather than make the thread a second principal. No command moves a principal to another session; a person can retire @impl-zed in a terminal (`fwd {flag}principal retire {id}`), and the thread then names itself, `fwd {flag}principal add <name> --role {ROLES}`, with a name no other principal of this project has, its earlier work staying with @impl-zed",
            subject(ROOT, SPAWNED)
        )
    };
    let (nothing, elsewhere) = ("fwd: nothing to show: ", split("in project alpha, ", "--project 'alpha' "));
    assert_eq!(s.context(&s.alpha, &now, &[])?, format!("{nothing}{}{A_PERSON}", split("", "")));
    let nowhere = format!("{nothing}{elsewhere}; {}{A_PERSON}", naming_itself(false, None));
    assert_eq!(s.context(s.dir.path(), &now, &[])?, nowhere);
    let said = s.context(&s.beta, &now, &[])?;
    let nobody = format!("no principal at work is bound to the agent {} in any project", subject(OTHER, SPAWNED));
    assert_eq!(said, format!("{nothing}{nobody}; {}; {elsewhere}{A_PERSON}", naming_itself(false, Some(""))));
    s.types(&s.beta, &now, &filled(printed(&said, "fwd principal add")?, "impl-beta", "implementer"))?;
    assert_eq!(s.whoami(&s.beta, &now)?.0, "impl-beta");
    s.types(&s.beta, &[], printed(&said, "principal retire")?)?;
    s.types(&s.beta, &now, &filled(printed(&said, "'alpha' principal add")?, "impl-new", "implementer"))?;
    assert!(s.context(&s.beta, &now, &[])?.contains("impl-new"));
    assert_eq!(s.principal("impl-zed")?["subject"], subject(ROOT, SPAWNED));
    Ok(())
}

/// A thread whose own principal has retired in alpha, and whose id is bound under another session in beta,
/// is told of the one its command runs in first, and from no project's folder of the second first, since
/// what the thread did before is there. Each command it is told from there, typed as it is printed, does what
/// the sentence says.
#[test]
fn a_thread_retired_in_one_project_and_bound_under_another_session_in_a_second_is_told_of_both() -> Result<()> {
    let s = Scratch::new()?;
    let now = shell(OTHER, SPAWNED);
    s.json(&s.alpha, &now, &["principal", "add", "impl-gone", "--role", "implementer"])?;
    s.json(&s.alpha, &now, &["principal", "retire", "impl-gone"])?;
    s.json(&s.beta, &shell(ROOT, SPAWNED), &["principal", "add", "impl-there", "--role", "implementer"])?;
    let (retired, split) = ("@impl-gone in alpha is retired", "is bound to @impl-there as");
    for (dir, first, second) in
        [(s.alpha.as_path(), retired, split), (s.beta.as_path(), split, retired), (s.dir.path(), split, retired)]
    {
        let said = s.context(dir, &now, &[])?;
        let (at, then) = (said.find(first), said.find(second));
        assert!(at.is_some() && at < then, "{}: {said}", dir.display());
        assert_eq!(said.contains("where you have none"), dir == s.dir.path(), "{said}");
    }
    let (dir, said) = (s.dir.path(), s.context(s.dir.path(), &now, &[])?);
    s.types(dir, &[], printed(&said, "principal retire")?)?;
    s.types(dir, &now, &filled(printed(&said, "--project 'beta' principal add")?, "impl-new", "implementer"))?;
    assert_eq!(s.whoami(&s.beta, &now)?.0, "impl-new");
    s.types(dir, &now, printed(&said, "principal add impl-gone")?)?;
    assert_eq!(s.principal("impl-gone")?["active"], true);
    Ok(())
}

/// A thread two principals at work are bound to in alpha, and one in beta, is shown nothing of any of them,
/// from either project or from no project's folder: its `fwd context` is refused, as its write in alpha is,
/// with who retires one of the two. So is an agent of Claude Code's, and each is told how it does so itself.
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_two_at_work_are_bound_to_in_one_project_is_shown_nothing_of_any() -> Result<()> {
    let s = Scratch::new()?;
    let threads = "the thread itself does from its shell, where a command given `--as` is not refused, naming the one it is (`fwd --as <its id> principal retire <the other's id>`)";
    let claudes = "the agent itself does in a command the fwd plugin does not stamp, as one that starts with `env` is not, with `--as` naming the one it is (`env fwd --as <its id> principal retire <the other's id>`)";
    for (env, agent, name, by_itself) in [
        (shell(ROOT, ROOT), subject(ROOT, ROOT), "impl-zed", threads),
        (STAMP, "claude-code:c-1/main".to_string(), "impl-claude", claudes),
    ] {
        let (one, two) = (format!("{name}-one"), format!("{name}-two"));
        s.works(&s.alpha, &env, &one)?;
        s.works(&s.beta, &env, name)?;
        s.bind_beside(&two, &agent).await?;
        let mut listed = Vec::new();
        for handle in [&one, &two] {
            let id = s.principal(handle)?["id"].as_str().unwrap_or_default().to_string();
            listed.push(format!("{} (implementer)", &id[..8]));
        }
        listed.sort();
        let refused = Ended {
            status: Some(1),
            out: String::new(),
            err: format!("Error: 2 principals of this project that are not retired are bound to the agent {agent}, and a command acts as one, so each of its commands is refused, `fwd principal retire` too, until all but one of them are retired: the person or another agent retires the ones it is not (`fwd principal retire <id>`), or {by_itself}: {}\n", listed.join(", ")),
        };
        for dir in [s.alpha.as_path(), s.beta.as_path(), s.dir.path()] {
            assert_eq!(s.ended(dir, "text", &env, &["context"])?, refused, "{}", dir.display());
        }
        assert_eq!(s.ended(&s.alpha, "text", &env, &["task", "create", "A task"])?, refused);
    }
    Ok(())
}

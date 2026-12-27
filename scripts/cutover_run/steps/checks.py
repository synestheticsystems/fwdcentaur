"""What the daemon that a run started is held to, once it answers."""

from cutover_run.words import Failure, say


def check_new_daemon(machine, status, projects, before, report):
    """Holds the daemon of the new folder to the `projects` that the old one hosted and to what it read of
    them, `before`. Sessions could write between that count and the stop, so what they do every day is a line
    to read here, and what they hardly ever do is a failure."""
    hosted = hosted_projects(status)
    if projects - hosted:
        raise Failure(
            f"the daemon it started hosts {len(hosted)} projects, the previous one {len(projects)}: missing {sorted(projects - hosted)}. "
            f"Sessions could still write when the first were counted: {machine.data / 'projects.toml'} is what it goes by"
        )
    say(f"it hosts the {len(projects)} projects of the previous one, none with an error")
    for project in sorted(hosted - projects):
        to_read(f"it hosts one project more, {project}, which entered projects.toml meanwhile")
    judged = "; the judge passed every relation before the folders were exchanged" if report else ""
    at_the_stop = f". {report / 'counts.tsv'} has both numbers as the old daemon left them, and a number below those is a fault" if report else ""
    shrank = []
    for project, then, now in count_again(machine, hosted, before):
        (tasks, relations, decisions), (had_tasks, had_relations, had_decisions) = now, then
        if relations < had_relations:
            to_read(
                f"fewer relations than before the stop in {project}, {relations} against {had_relations}. A session that checks a "
                f"step, unlinks or edits a comment meanwhile does that{judged}"
            )
        if tasks < had_tasks or decisions < had_decisions:
            shrank.append(project)
    if shrank:
        raise Failure(
            f"counts shrank in {', '.join(shrank)}: fewer tasks or decisions than before the stop. Sessions could still write when the "
            "first were counted, but only `fwd task move` makes a project's tasks fewer, and no command its decisions: look for the "
            f"task in another project's line{at_the_stop}"
        )


def check_previous_daemon(machine, status, projects, before, left):
    """Has the daemon of the folder that rested since the cutover answer for each project. That it hosts fewer
    projects and reads fewer records than the one before it is what going back means: the rest is in `left`,
    the folder that it left."""
    hosted = hosted_projects(status)
    say(f"it hosts {len(hosted)} projects, none with an error")
    fewer = [project for project, then, now in count_again(machine, hosted, before) if any(n < t for n, t in zip(now, then))]
    if projects - hosted:
        to_read(f"it does not host {', '.join(sorted(projects - hosted))}, which the daemon before it did")
    if fewer:
        to_read(f"fewer records than the daemon before it read, in {', '.join(fewer)}")
    say(f"what was written since the cutover is only in {left}")


def hosted_projects(status):
    """The projects that the daemon it started hosts, each of which it could open."""
    failed = [project["error"] for project in status.get("projects", []) if project.get("error")]
    if failed:
        raise Failure(f"the daemon it started could not open {len(failed)} project(s): {'; '.join(failed)}")
    return {project["id"] for project in status.get("projects", [])}


def count_again(machine, hosted, before):
    """Counts what the daemon it started reads, and says it; for each project that was counted `before`, both
    counts."""
    after = machine.counts(hosted)
    for project, now in after.items():
        then = before.get(project)
        said_before = f" (before the stop: {then})" if then not in (now, None) else ""
        say(f"  {project}: tasks, relations, decisions {now}{said_before}")
    return [(project, before[project], now) for project, now in after.items() if project in before]


def to_read(what):
    """Says what a person looks at after a run that ended well."""
    say(f"to read, and no fault by itself: {what}")

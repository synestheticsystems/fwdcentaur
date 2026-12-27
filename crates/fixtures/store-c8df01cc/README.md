# Data folders of the stored format of Ankurah c8df01cc

Three data folders of fwd whose stores Ankurah wrote at `c8df01cc`, the revision fwd was pinned to
before it moved to Ankurah 0.10.2, for the tests of what reads such a store and carries it over. No
build of fwd on Ankurah 0.10.2 opens or makes one, so they are kept as files.

- **`migrated`** is a folder as it is when it can be carried over: `fwd admin migrate` has run in
  both of its projects, and a second run changes nothing in either.
- **`unmigrated`** is a copy of the same folder taken before that: `fwd admin migrate` still changes
  something in its project harbor.
- **`unmarked`** is a folder that the build named below made and served from its first record on. It holds no
  record of an earlier shape, and `fwd admin migrate`, which would change nothing there, was never run on
  it. So its catalog has no component labelled `migrated`, which that command makes to mark what it writes.

Beside them stands **`converted`**, what `crates/fwd-store-convert-0-10` made of `migrated`: the same folder with a
store of Ankurah 0.10.2, for the tests of what reads or judges such a folder.

All were closed cleanly, so no write-ahead log, shared-memory file or journal stands in them. An
engine writes beside a store it opens, so a test opens a copy, or reads the file as one that does not
change. `FILES.tsv` lists every file of them with its size and SHA-256.

**Everything in them is made up**: the person, the agents, the repositories, every text, and the
sessions with their conversations. The checkouts are given at `/work/harbor`, `/work/orchard` and
`/work/lighthouse`, which were never there. git keeps no more of a file's permissions than whether it can
be run; a folder that fwd serves can be read by its owner alone.

## The build that wrote them

fwd at commit `bf9443ec0d03ef78718a725a1351c5471914faaa`, through its command wherever the command
makes the thing, and through `recipe/old_records.rs`, a program on that commit's `fwd-core`, for what
only a build before it could have written. To make them anew, on macOS, from the root of a checkout
that has that commit:

```
mkdir <old> && git archive bf9443ec | tar -x -C <old>
mkdir <old>/crates/fwd-core/examples
cp crates/fixtures/store-c8df01cc/recipe/old_records.rs <old>/crates/fwd-core/examples/
(cd <old> && cargo build -p fwd && cargo build -p fwd-core --example old_records)
python3 crates/fixtures/store-c8df01cc/recipe/make.py --fwd <target>/debug/fwd \
    --old-records <target>/debug/examples/old_records --scratch <a folder that is not there>
python3 crates/fixtures/store-c8df01cc/recipe/make_unmarked.py --fwd <target>/debug/fwd \
    --old-records <target>/debug/examples/old_records --scratch <another that is not there>
```

`<target>` is the target folder of that build. The first makes `migrated` and `unmigrated`, and the second
`unmarked`. Each runs the build in its scratch folder alone, and checks what it made on copies before it
puts it here. Every run gives other ids and times, so a test takes neither from anywhere but the folders
or the account below. `recipe/account.py` prints that account and `FILES.tsv` from the folders as they
stand; it reads the stores with plain SQLite and shares no code with what the tests here test.

`converted` is made anew with the converter, the build above and the judge, `crates/fwd-store-judge-0-10`, whenever
what the converter makes changes, by which a test in its `tests/joined` fails. Every run makes the same folder, but
that SQLite counts its own writes in eight bytes of the store:

```
fwd-store-convert-0-10 --from crates/fixtures/store-c8df01cc/migrated --to <a folder that is not there> \
    --old-fwd <target>/debug/fwd --judge <fwd-store-judge-0-10> --report <another that is not there>
rm -r crates/fixtures/store-c8df01cc/converted
mv <the first> crates/fixtures/store-c8df01cc/converted
python3 crates/fixtures/store-c8df01cc/recipe/account.py crates/fixtures/store-c8df01cc
```

## Where each case is

By the title of the record, its handle or its first words. In `migrated` and `unmigrated`, all of it is
harbor's unless it says orchard:

| Case | Where |
| --- | --- |
| Every field of a task set, and set again over several events | "Draw and hang the north pier's board" |
| A task with nothing but its title | "Sweep the pier" |
| A record written first and again last, so that its row is out of the order of creation | the task "Chart the tides at the north pier"; the message "The gauge reads low at dawn…" |
| A hold on a task in progress; on an open one that nobody has | "Nail up the south board"; "Varnish the boards" |
| A hold on a task of a status that no hold applies to, as an earlier build left it | "Paint the gauge board" (proposed), "Log the spring tides" (in review), "Oil the gauge's hinge" (done), "Move the gauge to the breakwater" (cancelled), "Print the table on cloth" (rejected) |
| A hold that was released; that a move of the task ended; that was given a second reason | "Order the brass numbers"; "Clear the slipway"; "Fit a lamp over the board" |
| A task edited after its hold; given to another after it; moved to the other project after it | "Letter the west pier's board"; "Raise the ladder"; "Carry the spare board inland" (orchard) |
| A reason that begins as an opening does; that names a record and a person; with spaces and line breaks at both ends | "Lift the old post"; "Paint the numbers"; "Fetch the spare board" |
| A string that is, whole, the id of a record | the note of the relation from "Sweep the pier" to "Draw and hang…" |
| A reference to a record that is not there, which a former id knows; an id in JSON that names nothing | a relation from "Chart the tides…"; the originator of a notification |
| A message about a task of the other project | "The pickers ask for the tide table too." (orchard) |
| A head with two tips; an event with two parents, which settles a tie between them | two notifications |
| An agent succeeded by another; one that serves two scopes | teal; redshank |
| A decision closed by a comment; superseded; rejected | "Boards are of larch"; "The gauge is read once a day"; "The gauge is read each hour" |
| An intention that stands; reworded; fulfilled; withdrawn | "A board survives a storm"; "Boards are clean enough to read"; "The steps are safe"; "The boards are lit" |
| An intention whose description is empty from the start; emptied and written again | "The rail is painted"; "The bell rings at high tide" |
| An intention of the shape before the Commons' definitions: open, reworded, fulfilled | "Every pier has a table"; "The table is read at a glance"; "The gauge is read every day" |
| A repository of fwd's own earlier model; one made on the Commons' | harbor; orchard |
| An anchor from before anchors had keys, given one by a later event | `tides.txt`, lines 2 and 3 |
| A word that only an earlier event holds, and an owner and a heartbeat that a scope no longer has | the role `supervisor` of wren and of dunlin; the scope "Tide tables" |
| A record of a conversation that was undone, and on it the latest event of the store | the first session's, in `migrated` |

`migrated` has a component labelled `migrated` in its catalog, which `fwd admin migrate` made to mark
the quotations it wrote. `unmigrated` has none.

In `unmarked`, which has the one project lighthouse and at the least one record of every kind that fwd
writes:

| Case | Where |
| --- | --- |
| A hold on an open task that nobody has; on a task in progress; on one that is done, as an earlier build left it | "Oil the lamp's gears"; "Mend the lamp room's window"; "Sweep the stairs" |
| A hold that was released | "Wind the clock" |
| A message that was resolved and made active again | "Which side does the wind come from?" |
| A former id | that of "Sweep the stairs" |

## What each folder holds

Printed by `recipe/account.py`, times in milliseconds since the epoch.

### `migrated`

729 records and 928 events.

Records by kind and by project:

| Kind | harbor | orchard | All |
| --- | --- | --- | --- |
| project | 1 | 1 | 2 |
| principal | 11 | 1 | 12 |
| scope | 3 | 0 | 3 |
| task | 21 | 1 | 22 |
| message | 22 | 5 | 27 |
| relation | 45 | 2 | 47 |
| notification | 26 | 0 | 26 |
| decision | 4 | 0 | 4 |
| codeanchor | 2 | 3 | 5 |
| sessionconversation | 3 | 0 | 3 |
| formerid | 7 | 1 | 8 |
| intention | 9 | 0 | 9 |
| quotation | 12 | 0 | 12 |
| repository | 1 | 1 | 2 |

Records by component, a record counted under each it carries. 729 creation events, of which 230 name no system root: the root itself and what the Commons minted. 526 records are definitions.

| Component | Its definition is | Records a node made | Records made outside a node |
| --- | --- | --- | --- |
| `component` |  | 19 | 33 |
| `declaration` |  | 149 | 88 |
| `property` |  | 149 | 88 |
| `system` |  | 0 | 1 |
| `cognition.intention` | minted | 9 | 0 |
| `git.repository` | minted | 2 | 0 |
| `graph.edge_kind` | minted | 0 | 20 |
| `records.attribution` | minted | 8 | 0 |
| `records.closed` | minted | 3 | 0 |
| `records.created` | minted | 21 | 0 |
| `records.edited` | minted | 3 | 0 |
| `text.quotation` | minted | 12 | 0 |
| `codeanchor` | node | 5 | 0 |
| `decision` | node | 4 | 0 |
| `formerid` | node | 8 | 0 |
| `intention-graph.intention` | node | 3 | 0 |
| `message` | node | 27 | 0 |
| `migrated` | node | 3 | 0 |
| `notification` | node | 26 | 0 |
| `placement` | node | 23 | 0 |
| `principal` | node | 12 | 0 |
| `project` | node | 2 | 0 |
| `records.attribution` | node | 2 | 0 |
| `records.closure` | node | 1 | 0 |
| `records.creation` | node | 3 | 0 |
| `records.last_edit` | node | 1 | 0 |
| `relation` | node | 47 | 0 |
| `repo` | node | 1 | 0 |
| `scope` | node | 3 | 0 |
| `sessionconversation` | node | 3 | 0 |
| `task` | node | 22 | 0 |

Tasks that hold a hold: 14. By status: 1 cancelled, 1 done, 1 in_progress, 1 in_review, 8 open, 1 proposed, 1 rejected. Entries written under `hold`, cleared ones included: 41. Where the store is carried over, the reason of each becomes a comment on its task, whose author, time and text are these:

| Task | Its id | Project | Status | Author | The author's id | Time | Reason |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Paint the gauge board | `RiykoR4SRyHNWuddI-KaUgDeKfArU_ULVw9hHWYErOM` | harbor | proposed | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798144772332 | `"Wait for the paint."` |
| Log the spring tides | `Tkckv0zDx_XlCuu7oiEUGNbEiyC2el0BN76luPEwQZ4` | harbor | in_review | heron, its assignee | `Ai4ZymHIZUArwXt96Oii_cXMSH92djk4aMC0Ywy4Zb0` | 1798144773243 | `"Wait for the new moon."` |
| Oil the gauge's hinge | `7NqAe_p8mksH37i87ro1hSX8ZF88DgShGwvCu9nJqbE` | harbor | done | heron, its assignee | `Ai4ZymHIZUArwXt96Oii_cXMSH92djk4aMC0Ywy4Zb0` | 1798144773608 | `"Wait for the oil."` |
| Move the gauge to the breakwater | `SE2AHrywiF_ff3qOSrxfThobG4QVgfe1LKkX5pMDgLw` | harbor | cancelled | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798144773708 | `"Wait for the harbour master."` |
| Print the table on cloth | `X_t-tAdNlrGRxshlpLj8zhJW1n4VGiJaHtPNw5SIJzM` | harbor | rejected | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798144774121 | `"Wait for a printer that takes cloth."` |
| Nail up the south board | `Xg3ogX3gT618RHbr5LNqcvq1BEgQbQTXxflO0lVZxJc` | harbor | in_progress | teal, its assignee | `eHEQPUbVHIdJvTlzrJ8h9Bq7ErMVWs-3acHJk4ci23M` | 1798145461628 | `"Wait for the tide to drop."` |
| Varnish the boards | `GPi2J4TdybTAC3qh_3eBRJOx2Wrm3YklWs0VPaoa9rI` | harbor | open | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798145491441 | `"Wait for two dry days."` |
| Fit a lamp over the board | `0xQPDx12jKmrRBbbZPyaNm-Q8QoLAYCrV_MeBG2LApo` | harbor | open | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798145590306 | `"Wait for the lamp's bracket."` |
| Letter the west pier's board | `oT7qNaIVDWTfCSrdzay3s-pBMrks2--3Hr08UJasRqk` | harbor | open | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798145618272 | `"Wait for the sign writer."` |
| Raise the ladder | `c_aHnLQQBIxFHbGDkR1-SO8sJpGe2cK30rwaLSV62h4` | harbor | open | dunnock, its assignee | `vF3WA_3-WSTVXDgqHtuVtIl2UqiJCgBklmZGvbwHPAo` | 1798145675614 | `"Wait for teal's rope."` |
| Lift the old post | `7tbDJkkz7PoxzbkPXRxtj4Dcn9XJKHp-AgUMyApjTBo` | harbor | open | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798145715041 | `"Held: the crane is out until Monday."` |
| Paint the numbers | `oR10lrVwaRKvsloz317nTnYkcFBiEh22go2hXsgnemo` | harbor | open | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798145731795 | `"Wait for [[5koCrEJoIkqy40Vrf-yMYjdQVKozytkVSH7lKnI8SKw]], which comes first; @dunnock has the key."` |
| Fetch the spare board | `GSltbyuTSLZJSS1762Ythe5XFr7g0FdCYyGx2w80cjU` | harbor | open | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798145748943 | `"  \n\tWait for the ferry.\n\n "` |
| Carry the spare board inland | `6tFJ3jXBBeZMs51dInThYFpD1DMDFjmJA_v9iKCGZls` | orchard | open | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798146134546 | `"Wait for the cart."` |

Reasons that stand in an entry under `hold` alone, since the hold ended or was given another: 3.

| Task | Its id | The hold was | Reason |
| --- | --- | --- | --- |
| Order the brass numbers | `pKGQJiJaoj-U7fZLSkc5kYcnsMrvC08uMSPByecbkJU` | ended | `"Wait for the price."` |
| Clear the slipway | `ExrVzk3xPJaiwpJkrurP8ytuFG4AdCQ138ePDkwhcAY` | ended | `"Wait for the boats to leave."` |
| Fit a lamp over the board | `0xQPDx12jKmrRBbbZPyaNm-Q8QoLAYCrV_MeBG2LApo` | replaced | `"Wait for the lamp."` |

Beside those:

- Records of a conversation: 3, of them undone: 1 `_n-jd0Ah1goNNkPAzMjoGh1vcGDWRanaOhq2nZT7cHs`.
- The greatest timestamp of the store is 1798146263270, on `_n-jd0Ah1goNNkPAzMjoGh1vcGDWRanaOhq2nZT7cHs`; events that bear it: 1.
- The greatest on a record that is not undone is 1798146257950.
- The relation `VLZT4bnRLK-OCUIkPHf4Tfo3avr-zS78Zeo_oy54TKM` holds in `to_id` the id `pmFSdhJ68XziKjGbt4ShcZ9VR7SxgTHLbd_f_vnO-Yk`, which a former id says `QYgW6LTwde2RK0EfB9cqQm_dne8bVC8V9Bb74Un5CM0` had.
- The head of `F_aWk-jqLQNSiNmCIjRlneiyprwRZwxwtoGYAm7Z4oE` has 2 tips.
- An event of `EwqOF3ZSsqXHRST-8ClGDiboze6s_XcOlktH7oZ_TmI` has 2 parents.
- The last row of `task` is `glQTAE2H_D2CdSMa6QeiP4LcTMZ8NmCjhEkfcREJtNI`, the first record of its kind that was made.
- The last row of `message` is `rFicAWMvJbCe19LBg1uDIfN1nlwxhIiy9qsBwR5vM4Y`, the first record of its kind that was made.
- The key of the anchor `2aUl_HJ2ANEMR8vCUKRIh11hvdFUbgW93mZTYM8NT-M` came by a later event than its creation.
- `1Rxm-PGcbzV-M8t4JUYaEXwj25aZHznOrym9wBJDaGg` (dunlin) held the role `supervisor`, which an earlier event alone says.
- `Uh28Eli3dxS9LdVjv9kSg6ADFZEQa-SXhFwzt2AyGEU` (wren) held the role `supervisor`, which an earlier event alone says.
- `eHEQPUbVHIdJvTlzrJ8h9Bq7ErMVWs-3acHJk4ci23M` (teal) held the role `implementer`, which an earlier event alone says.

### `unmigrated`

713 records and 884 events.

Records by kind and by project:

| Kind | harbor | orchard | All |
| --- | --- | --- | --- |
| project | 1 | 1 | 2 |
| principal | 10 | 1 | 11 |
| scope | 3 | 0 | 3 |
| task | 21 | 1 | 22 |
| message | 21 | 5 | 26 |
| relation | 41 | 2 | 43 |
| notification | 25 | 0 | 25 |
| decision | 4 | 0 | 4 |
| codeanchor | 1 | 3 | 4 |
| sessionconversation | 1 | 0 | 1 |
| formerid | 7 | 1 | 8 |
| intention | 6 | 0 | 6 |
| quotation | 9 | 0 | 9 |
| repository | 0 | 1 | 1 |

Records by component, a record counted under each it carries. 713 creation events, of which 230 name no system root: the root itself and what the Commons minted. 523 records are definitions.

| Component | Its definition is | Records a node made | Records made outside a node |
| --- | --- | --- | --- |
| `component` |  | 18 | 33 |
| `declaration` |  | 148 | 88 |
| `property` |  | 148 | 88 |
| `system` |  | 0 | 1 |
| `cognition.intention` | minted | 6 | 0 |
| `git.repository` | minted | 1 | 0 |
| `graph.edge_kind` | minted | 0 | 20 |
| `records.attribution` | minted | 6 | 0 |
| `records.closed` | minted | 2 | 0 |
| `records.created` | minted | 15 | 0 |
| `records.edited` | minted | 2 | 0 |
| `text.quotation` | minted | 9 | 0 |
| `codeanchor` | node | 4 | 0 |
| `decision` | node | 4 | 0 |
| `formerid` | node | 8 | 0 |
| `intention-graph.intention` | node | 3 | 0 |
| `message` | node | 26 | 0 |
| `notification` | node | 25 | 0 |
| `placement` | node | 19 | 0 |
| `principal` | node | 11 | 0 |
| `project` | node | 2 | 0 |
| `records.attribution` | node | 2 | 0 |
| `records.closure` | node | 1 | 0 |
| `records.creation` | node | 3 | 0 |
| `records.last_edit` | node | 1 | 0 |
| `relation` | node | 43 | 0 |
| `repo` | node | 1 | 0 |
| `scope` | node | 3 | 0 |
| `sessionconversation` | node | 1 | 0 |
| `task` | node | 22 | 0 |

Tasks that hold a hold: 14. By status: 1 cancelled, 1 done, 1 in_progress, 1 in_review, 8 open, 1 proposed, 1 rejected. Entries written under `hold`, cleared ones included: 41. Where the store is carried over, the reason of each becomes a comment on its task, whose author, time and text are these:

| Task | Its id | Project | Status | Author | The author's id | Time | Reason |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Paint the gauge board | `RiykoR4SRyHNWuddI-KaUgDeKfArU_ULVw9hHWYErOM` | harbor | proposed | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798144772332 | `"Wait for the paint."` |
| Log the spring tides | `Tkckv0zDx_XlCuu7oiEUGNbEiyC2el0BN76luPEwQZ4` | harbor | in_review | heron, its assignee | `Ai4ZymHIZUArwXt96Oii_cXMSH92djk4aMC0Ywy4Zb0` | 1798144773243 | `"Wait for the new moon."` |
| Oil the gauge's hinge | `7NqAe_p8mksH37i87ro1hSX8ZF88DgShGwvCu9nJqbE` | harbor | done | heron, its assignee | `Ai4ZymHIZUArwXt96Oii_cXMSH92djk4aMC0Ywy4Zb0` | 1798144773608 | `"Wait for the oil."` |
| Move the gauge to the breakwater | `SE2AHrywiF_ff3qOSrxfThobG4QVgfe1LKkX5pMDgLw` | harbor | cancelled | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798144773708 | `"Wait for the harbour master."` |
| Print the table on cloth | `X_t-tAdNlrGRxshlpLj8zhJW1n4VGiJaHtPNw5SIJzM` | harbor | rejected | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798144774121 | `"Wait for a printer that takes cloth."` |
| Nail up the south board | `Xg3ogX3gT618RHbr5LNqcvq1BEgQbQTXxflO0lVZxJc` | harbor | in_progress | teal, its assignee | `eHEQPUbVHIdJvTlzrJ8h9Bq7ErMVWs-3acHJk4ci23M` | 1798145461628 | `"Wait for the tide to drop."` |
| Varnish the boards | `GPi2J4TdybTAC3qh_3eBRJOx2Wrm3YklWs0VPaoa9rI` | harbor | open | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798145491441 | `"Wait for two dry days."` |
| Fit a lamp over the board | `0xQPDx12jKmrRBbbZPyaNm-Q8QoLAYCrV_MeBG2LApo` | harbor | open | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798145590306 | `"Wait for the lamp's bracket."` |
| Letter the west pier's board | `oT7qNaIVDWTfCSrdzay3s-pBMrks2--3Hr08UJasRqk` | harbor | open | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798145618272 | `"Wait for the sign writer."` |
| Raise the ladder | `c_aHnLQQBIxFHbGDkR1-SO8sJpGe2cK30rwaLSV62h4` | harbor | open | dunnock, its assignee | `vF3WA_3-WSTVXDgqHtuVtIl2UqiJCgBklmZGvbwHPAo` | 1798145675614 | `"Wait for teal's rope."` |
| Lift the old post | `7tbDJkkz7PoxzbkPXRxtj4Dcn9XJKHp-AgUMyApjTBo` | harbor | open | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798145715041 | `"Held: the crane is out until Monday."` |
| Paint the numbers | `oR10lrVwaRKvsloz317nTnYkcFBiEh22go2hXsgnemo` | harbor | open | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798145731795 | `"Wait for [[5koCrEJoIkqy40Vrf-yMYjdQVKozytkVSH7lKnI8SKw]], which comes first; @dunnock has the key."` |
| Fetch the spare board | `GSltbyuTSLZJSS1762Ythe5XFr7g0FdCYyGx2w80cjU` | harbor | open | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798145748943 | `"  \n\tWait for the ferry.\n\n "` |
| Carry the spare board inland | `6tFJ3jXBBeZMs51dInThYFpD1DMDFjmJA_v9iKCGZls` | orchard | open | mira, its maker | `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM` | 1798146134546 | `"Wait for the cart."` |

Reasons that stand in an entry under `hold` alone, since the hold ended or was given another: 3.

| Task | Its id | The hold was | Reason |
| --- | --- | --- | --- |
| Order the brass numbers | `pKGQJiJaoj-U7fZLSkc5kYcnsMrvC08uMSPByecbkJU` | ended | `"Wait for the price."` |
| Clear the slipway | `ExrVzk3xPJaiwpJkrurP8ytuFG4AdCQ138ePDkwhcAY` | ended | `"Wait for the boats to leave."` |
| Fit a lamp over the board | `0xQPDx12jKmrRBbbZPyaNm-Q8QoLAYCrV_MeBG2LApo` | replaced | `"Wait for the lamp."` |

Beside those:

- Records of a conversation: 1, of them undone: 0.
- The greatest timestamp of the store is 1798146149128, on `It3eSFyananFKseNNxL__CD9I2AnFocpdgrOzUfP8kM`; events that bear it: 1.
- The relation `VLZT4bnRLK-OCUIkPHf4Tfo3avr-zS78Zeo_oy54TKM` holds in `to_id` the id `pmFSdhJ68XziKjGbt4ShcZ9VR7SxgTHLbd_f_vnO-Yk`, which a former id says `QYgW6LTwde2RK0EfB9cqQm_dne8bVC8V9Bb74Un5CM0` had.
- The head of `F_aWk-jqLQNSiNmCIjRlneiyprwRZwxwtoGYAm7Z4oE` has 2 tips.
- An event of `EwqOF3ZSsqXHRST-8ClGDiboze6s_XcOlktH7oZ_TmI` has 2 parents.
- `eHEQPUbVHIdJvTlzrJ8h9Bq7ErMVWs-3acHJk4ci23M` (teal) held the role `implementer`, which an earlier event alone says.

### `unmarked`

531 records and 561 events.

Records by kind and by project:

| Kind | lighthouse | All |
| --- | --- | --- |
| project | 1 | 1 |
| principal | 3 | 3 |
| scope | 1 | 1 |
| task | 4 | 4 |
| message | 4 | 4 |
| relation | 8 | 8 |
| notification | 3 | 3 |
| decision | 1 | 1 |
| codeanchor | 1 | 1 |
| sessionconversation | 1 | 1 |
| formerid | 1 | 1 |
| intention | 1 | 1 |
| quotation | 1 | 1 |
| repository | 1 | 1 |

Records by component, a record counted under each it carries. 531 creation events, of which 230 name no system root: the root itself and what the Commons minted. 479 records are definitions.

| Component | Its definition is | Records a node made | Records made outside a node |
| --- | --- | --- | --- |
| `component` |  | 12 | 33 |
| `declaration` |  | 129 | 88 |
| `property` |  | 129 | 88 |
| `system` |  | 0 | 1 |
| `cognition.intention` | minted | 1 | 0 |
| `git.repository` | minted | 1 | 0 |
| `graph.edge_kind` | minted | 0 | 20 |
| `records.attribution` | minted | 1 | 0 |
| `records.created` | minted | 2 | 0 |
| `text.quotation` | minted | 1 | 0 |
| `codeanchor` | node | 1 | 0 |
| `decision` | node | 1 | 0 |
| `formerid` | node | 1 | 0 |
| `message` | node | 4 | 0 |
| `notification` | node | 3 | 0 |
| `placement` | node | 3 | 0 |
| `principal` | node | 3 | 0 |
| `project` | node | 1 | 0 |
| `relation` | node | 8 | 0 |
| `scope` | node | 1 | 0 |
| `sessionconversation` | node | 1 | 0 |
| `task` | node | 4 | 0 |

Tasks that hold a hold: 3. By status: 1 done, 1 in_progress, 1 open. Entries written under `hold`, cleared ones included: 9. Where the store is carried over, the reason of each becomes a comment on its task, whose author, time and text are these:

| Task | Its id | Project | Status | Author | The author's id | Time | Reason |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Sweep the stairs | `SotCfuO52helLILeNrwy5UymSoby2oqDeDi0xPuBj-Y` | lighthouse | done | mira, its maker | `Gf4sX79ftSw0g6tVdpMoz0SATFFud1fdNhZWcBj-FFI` | 1798164184745 | `"Wait for the broom."` |
| Oil the lamp's gears | `fk81_pnujLPGiycKAAZvaKvFJCbYgIaynAUl1GNsxLI` | lighthouse | open | mira, its maker | `Gf4sX79ftSw0g6tVdpMoz0SATFFud1fdNhZWcBj-FFI` | 1798164210587 | `"Wait for the new oil."` |
| Mend the lamp room's window | `LHkQKeHoX5V3o0FJbx4PZoOO1kRHZroYjok5eNGVpFU` | lighthouse | in_progress | tern, its assignee | `TKoRAuU27DNBOA6Eu1iQIPSQQfEzRxEJvn1kJoVpcnI` | 1798164232027 | `"Wait for the glazier."` |

Reasons that stand in an entry under `hold` alone, since the hold ended or was given another: 1.

| Task | Its id | The hold was | Reason |
| --- | --- | --- | --- |
| Wind the clock | `_1ftzGiiOx5ZM8EPeFWT8ntHCZGUQb0j-zcDBW_P8I8` | ended | `"Wait for the key."` |

Beside those:

- Records of a conversation: 1, of them undone: 0.
- The greatest timestamp of the store is 1798164356275, on `LL2-L8JTP_IpTFHEQHel6P8YkWg5mUXQyp-cyq4N7aw`; events that bear it: 1.

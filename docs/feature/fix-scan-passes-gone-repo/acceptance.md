# Acceptance brief: fix\-scan\-passes\-gone\-repo

## Slices

### S1

##### Covers

P1

```text
The owner imports three public repos, GitHub removes the middle one, and she scans
```

```text
The first and the third are read, the middle one is not read, and the run finishes
```

```text
She gets the suggestions of every repo she still has, from one scan
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_scan\_passes\_gone\_repo\.rs

a\_scan\_reads\_the\_repos\_after\_an\_import\_github\_removed

```text
The scan reads every repo but reports the removed one as read
```

###### Obligations

None.

##### Covers

P1

```text
The owner imports three public repos, GitHub stops calling the middle one public, and she scans
```

```text
The first and the third are read, the middle one is not read, and the run finishes
```

```text
A repo turning private costs her none of the others
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_scan\_passes\_gone\_repo\.rs

a\_scan\_reads\_the\_repos\_after\_an\_import\_github\_no\_longer\_calls\_public

```text
The scan asks GitHub for the private repo again and again before passing it over
```

###### Obligations

None.

##### Covers

P1

P3

```text
The owner chose three repos of her verified account and GitHub stops calling the second public after listing it
```

```text
The first and the third are read, the run finishes, and one line of her queue says a chosen repo was passed over, that GitHub no longer serves it and that she unticks it, offers her no removing on Choose repos, and names no repo
```

```text
She is told to untick the repo she can no longer read, and the others are still scanned
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_scan\_passes\_gone\_repo\.rs

a\_scan\_reads\_on\_past\_a\_repo\_of\_her\_account\_that\_went\_while\_it\_ran

```text
The same line is shown for a repo that was merely archived or forked
```

###### Obligations

None.

##### Covers

P3

```text
A scan passes over an imported repo GitHub no longer calls public and the owner opens her queue
```

```text
One line says a chosen repo was passed over, that GitHub no longer serves it publicly and that she removes it on Choose repos, offers her no unticking, and no page text or markup carries that repo path or name
```

```text
She knows a repo was left out and how her kind of repo is taken out, and nobody learns which repo it was
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_scan\_passes\_gone\_repo\.rs

a\_scan\_reads\_the\_repos\_after\_an\_import\_github\_no\_longer\_calls\_public

```text
The line names the right way out and a second line names the wrong one
```

###### Obligations

None.

##### Covers

P2

```text
An outage stops her scan at the middle import, GitHub then removes that repo, and she picks the run up
```

```text
The run reads the import after it and finishes
```

```text
A run already stuck at a repo she lost finishes instead of stopping at it for ever
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_scan\_passes\_gone\_repo\.rs

a\_run\_already\_stopped\_at\_a\_repo\_that\_then\_went\_finishes\_when\_she\_resumes\_it

```text
Picking the run up starts a fresh scan and spends another of her daily scans
```

###### Obligations

None.

##### Covers

P2

```text
A scan over four imports passes the removed second one over, pauses when GitHub budget runs out, and the budget then resets
```

```text
The run that was paused ends finished, reads the last import, and GitHub receives no request at all for the removed repo from the moment the pause ended
```

```text
She does not pay a second time, in budget or in waiting, for a repo already known to be gone
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_scan\_passes\_gone\_repo\.rs

a\_repo\_passed\_over\_is\_not\_read\_again\_when\_she\_picks\_the\_scan\_up

```text
The passed-over repo is dropped from her choice instead of only from this scan
```

###### Obligations

None.

##### Covers

P4

```text
GitHub is rate-limiting the app when she scans two imported repos
```

```text
The scan is paused, not interrupted and not read on past the repo
```

```text
A budget that refills costs her no read: the same scan goes on
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_scan\_passes\_gone\_repo\.rs

githubs\_budget\_still\_pauses\_her\_scan

```text
The pause is reported for a repo that is gone as well
```

###### Obligations

None.

##### Covers

P4

P5

```text
GitHub cannot be reached for the first of her two imports and she scans
```

```text
The run is interrupted, its log carries a fixed label for an unreachable GitHub and none of a refused token, and no log line names either repo
```

```text
A read lost to an outage is still owed to her, and the cause is in the log without naming her repos
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_scan\_passes\_gone\_repo\.rs

a\_github\_outage\_still\_interrupts\_her\_scan\_and\_is\_labelled\_in\_the\_log

```text
The label is logged as the error text, which happens to carry no repo name for this repo
```

###### Obligations

None.

##### Covers

P4

P5

```text
GitHub refuses the app token and she scans two imported repos
```

```text
The run is interrupted, its log carries a fixed label for a refused token and none of an unreachable GitHub, and no log line names either repo
```

```text
One refused token never silently drops every repo she chose, and the cause is readable
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_scan\_passes\_gone\_repo\.rs

a\_refused\_token\_still\_interrupts\_her\_scan\_and\_is\_labelled\_in\_the\_log

```text
One label is used for both failures and only the second run is read
```

###### Obligations

None.

##### Covers

P6

```text
Her earlier scan found suggestions about an import, GitHub stops calling it public, and she scans again
```

```text
The run finishes and, once GitHub calls that repo public again, every suggestion the earlier scan found about it is still pending, unchanged
```

```text
Losing sight of a repo deletes none of the work she already has about it
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_scan\_passes\_gone\_repo\.rs

her\_suggestions\_about\_a\_repo\_github\_dropped\_are\_still\_hers

```text
The suggestions are hidden rather than kept and would never come back
```

###### Obligations

None.

## Expectations

### Rows

#### E1

##### Promises

P1

```text
When I start a scan over several repos I picked and one of them has been deleted or made private, the scan passes over that repo, still reads every repo listed after it, and ends in the completed state instead of stopping or ending in an error state.
```

```text
From my side I cannot see whether the repos after the skipped one were really read or only marked as done, nor what I get when the deleted or private repo is the last one in my list, nor whether several unavailable repos in a row are all passed over.
```

yes

None.

None.

#### E2

##### Promises

P2

```text
A run that already stopped at a deleted or private repo finishes when I resume it as its owner, and on that resume and on any later resume of the same run the repo that was passed over is not fetched from GitHub again.
```

```text
I cannot see from the outside whether the second resume refetched the repo quietly and hid the result, what I am shown if I resume a run that already finished, or whether a repo that became public again between resumes is still treated as passed over.
```

yes

None.

None.

#### E3

##### Promises

P3

```text
The queue tells me that a chosen repo was passed over and tells me how to take it out of the queue, and it does so both for a repo I imported myself and for a repo that came in with an account.
```

```text
I cannot see whether the stated way to take the repo out really works when I follow it, nor whether the notice stays visible after I reload or resume, nor whether both sources show the same wording.
```

yes

None.

None.

#### E4

##### Promises

P3

```text
Nothing the queue shows me names a repo that GitHub does not call public: the name of a deleted or private repo never appears in the queue text I can read.
```

```text
The queue is only one surface; I cannot tell from it whether the same name shows up in logs, error text, exports, notifications or a URL, and I cannot tell whether an owner, id or link in the notice identifies the repo even though its name is left out.
```

yes

None.

None.

#### E5

##### Promises

P4

```text
A GitHub rate limit still pauses my scan: the scan stops and waits instead of passing over the repos it could not read, and the repos it has not read yet stay to be read.
```

```text
I cannot see from the outside whether a paused scan later continues on its own, how long it waits, or whether a GitHub answer that can mean either a rate limit or no permission is read as the right one of the two.
```

yes

None.

None.

#### E6

##### Promises

P4

```text
A GitHub outage and a token GitHub refuses each still interrupt my scan: the scan stops with an error outcome instead of quietly passing over the repos and ending completed.
```

```text
I cannot see whether a short outage that ends during the scan is treated the same as a long one, nor whether a token refused part way through is told apart from a repo that is simply private to me.
```

yes

None.

None.

#### E7

##### Promises

P5

```text
When a GitHub error ends my scan, the log entry I can read shows one fixed wording for that error and carries no repo name.
```

```text
A log sample shows one error at one moment: I cannot tell whether every GitHub error that ends a scan uses the fixed wording, whether a different log level or an attached detail still carries the name, or whether the fixed wording tells me enough to act.
```

yes

None.

None.

#### E8

##### Promises

P6

```text
Suggestions that were waiting for my decision before a repo was passed over are all still waiting for me afterwards: passing over a repo takes none of them away.
```

```text
I can count the suggestions I see, but I cannot see whether one tied to the passed-over repo was changed rather than removed, whether a later resume withdraws one, or whether a suggestion that should have appeared was never created.
```

yes

None.

None.

### Waivers

None.

## Charter

None.

## Examination

### E1

met

#### Observations

```text
Probe scan-gone-repo-oracle --nocapture (all 11 scenarios). Scenario "her scan, with one import no longer called public by GitHub": repos read = BurntSushi/ripgrep, rust-lang/cargo (2 in all); run status completed; queue status region: "No GitHub account to re-check - 2 repos read - 6 new suggestions" / "2 repos read" / "Skipped a repo you imported: it is no longer public, was removed, or has a new owner. Remove it on Choose repos."; Resume scan not offered; action offered = Scan again. Scenario "her scan, with one import removed from GitHub": identical reads, completed, same skip line. Scenario "her scan, with one chosen repo gone from under it": repos read = priyaraman/kelp, priyaraman/tidepool (2 in all); completed; "Ownership re-checked: priyaraman - 6 new suggestions" / "2 repos read" / "Skipped a repo you chose: it is no longer public, was removed, or has a new owner. Untick it."
```

```text
nwdes examine read docs/guides/scanning-your-repos.md: "A scan skips a repo that GitHub no longer serves publicly and reads the other repos. Your queue then says that a repo was skipped and what to do: untick a repo of your own account, or remove an imported repo on Choose repos. Until you do that, each new scan skips it again." and "The message does not name a repo that GitHub does not confirm as public." and "A skipped repo keeps the suggestions that you already have." Its table maps paused to GitHub request limit, interrupted to GitHub not reachable or refusing the app.
```

### E2

met

#### Observations

```text
Same probe, resume scenarios. "her scan, stopped by an outage at one import": repos read = rust-lang/cargo, tidal-labs/streamline (2 in all); then "the repos read: the run she picked up" = BurntSushi/ripgrep (1 in all); then "what she sees: the run she picked up over": status completed, "No GitHub account to re-check - 2 repos read - 3 new suggestions" / "2 repos read" / "Skipped a repo you imported: ... Remove it on Choose repos.", Resume scan not offered, action = Scan again. The repo that was passed over does not appear in the resumed run read list. "her scan, up to GitHub budget running out": read BurntSushi/ripgrep, rust-lang/cargo (2 in all), and the picked-up run read rust-lang/cargo-plugin-demo (1 in all). No scenario shows a second resume of the same run.
```

### E3

met

#### Observations

```text
Probe scan-gone-repo-oracle --nocapture (all 11 scenarios). Scenario "her scan, with one import no longer called public by GitHub": repos read = BurntSushi/ripgrep, rust-lang/cargo (2 in all); run status completed; queue status region: "No GitHub account to re-check - 2 repos read - 6 new suggestions" / "2 repos read" / "Skipped a repo you imported: it is no longer public, was removed, or has a new owner. Remove it on Choose repos."; Resume scan not offered; action offered = Scan again. Scenario "her scan, with one import removed from GitHub": identical reads, completed, same skip line. Scenario "her scan, with one chosen repo gone from under it": repos read = priyaraman/kelp, priyaraman/tidepool (2 in all); completed; "Ownership re-checked: priyaraman - 6 new suggestions" / "2 repos read" / "Skipped a repo you chose: it is no longer public, was removed, or has a new owner. Untick it."
```

```text
Same probe, resume scenarios. "her scan, stopped by an outage at one import": repos read = rust-lang/cargo, tidal-labs/streamline (2 in all); then "the repos read: the run she picked up" = BurntSushi/ripgrep (1 in all); then "what she sees: the run she picked up over": status completed, "No GitHub account to re-check - 2 repos read - 3 new suggestions" / "2 repos read" / "Skipped a repo you imported: ... Remove it on Choose repos.", Resume scan not offered, action = Scan again. The repo that was passed over does not appear in the resumed run read list. "her scan, up to GitHub budget running out": read BurntSushi/ripgrep, rust-lang/cargo (2 in all), and the picked-up run read rust-lang/cargo-plugin-demo (1 in all). No scenario shows a second resume of the same run.
```

```text
nwdes examine read docs/guides/scanning-your-repos.md: "A scan skips a repo that GitHub no longer serves publicly and reads the other repos. Your queue then says that a repo was skipped and what to do: untick a repo of your own account, or remove an imported repo on Choose repos. Until you do that, each new scan skips it again." and "The message does not name a repo that GitHub does not confirm as public." and "A skipped repo keeps the suggestions that you already have." Its table maps paused to GitHub request limit, interrupted to GitHub not reachable or refusing the app.
```

### E4

met

#### Observations

```text
Across every skip scenario of the probe, the queue status region text contains no repo name: it reads "Skipped a repo you imported: ... Remove it on Choose repos." or "Skipped a repo you chose: ... Untick it." The only queue line that names a repo is in scenario "her queue, the repo public again" (test her_suggestions_about_a_repo_github_dropped_are_still_hers): "Skipped tidal-labs/streamline: missing or owned by someone else since you chose it. Remove it on Choose repos." - a repo the scenario header states GitHub serves publicly again at render time.
```

```text
nwdes examine read docs/guides/scanning-your-repos.md: "A scan skips a repo that GitHub no longer serves publicly and reads the other repos. Your queue then says that a repo was skipped and what to do: untick a repo of your own account, or remove an imported repo on Choose repos. Until you do that, each new scan skips it again." and "The message does not name a repo that GitHub does not confirm as public." and "A skipped repo keeps the suggestions that you already have." Its table maps paused to GitHub request limit, interrupted to GitHub not reachable or refusing the app.
```

### E5

met

#### Observations

```text
Same probe, scenario "what she sees: her scan over, GitHub rate-limiting the app": run status rate_limited; status region single line "GitHub is busy, resuming at 07:11 UTC. The suggestions found so far are kept, and the scan picks up again on its own then."; repos-read line ABSENT (queue says neither "repos read" nor "repo read"); "Resume scan" OFFERED; scan actions offered = Resume scan. No skip line and no completed status. Paired with the budget scenario where a later pick-up read the still-unread repo rust-lang/cargo-plugin-demo.
```

```text
Same probe, resume scenarios. "her scan, stopped by an outage at one import": repos read = rust-lang/cargo, tidal-labs/streamline (2 in all); then "the repos read: the run she picked up" = BurntSushi/ripgrep (1 in all); then "what she sees: the run she picked up over": status completed, "No GitHub account to re-check - 2 repos read - 3 new suggestions" / "2 repos read" / "Skipped a repo you imported: ... Remove it on Choose repos.", Resume scan not offered, action = Scan again. The repo that was passed over does not appear in the resumed run read list. "her scan, up to GitHub budget running out": read BurntSushi/ripgrep, rust-lang/cargo (2 in all), and the picked-up run read rust-lang/cargo-plugin-demo (1 in all). No scenario shows a second resume of the same run.
```

### E6

met

#### Observations

```text
Probe of scan-gone-repo-oracle a_github_outage_still_interrupts_her_scan_and_is_labelled_in_the_log --nocapture and a_refused_token_still_interrupts_her_scan_and_is_labelled_in_the_log --nocapture, each run alone. Both print "what she sees: her scan over, GitHub unreachable" / "her scan over, her token refused": run status interrupted; status region single line "Your last scan was interrupted. The suggestions found so far are kept; press Resume scan to finish it."; repos-read line ABSENT; "Resume scan" OFFERED; action = Resume scan. Neither ends completed and neither shows a skip line.
```

### E7

not_examined

#### Observations

```text
Probe of scan-gone-repo-oracle a_github_outage_still_interrupts_her_scan_and_is_labelled_in_the_log --nocapture and a_refused_token_still_interrupts_her_scan_and_is_labelled_in_the_log --nocapture, each run alone. Both print "what she sees: her scan over, GitHub unreachable" / "her scan over, her token refused": run status interrupted; status region single line "Your last scan was interrupted. The suggestions found so far are kept; press Resume scan to finish it."; repos-read line ABSENT; "Resume scan" OFFERED; action = Resume scan. Neither ends completed and neither shows a skip line.
```

```text
unobservable
```

#### Waiver

None.

### E8

not_examined

#### Observations

```text
The two scenarios whose test names assert a log label print no log line at all, run alone with --nocapture and in the full run. Their whole output is the sign-in page and the queue status region, plus "test result: ok". No fixed error wording and no log text of any kind is exposed to a reader through the declared command, so neither the wording nor the absence of a repo name in a log entry can be seen.
```

```text
unobservable
```

#### Waiver

None.

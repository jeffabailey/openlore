# Scanning your repos

The review app at <https://openlore.space/review> reads the public GitHub repos
that you chose and suggests claims about them. You choose repos on the
**Choose repos** page: tick repos of your own GitHub account, or import any
public repo.

## How a scan ends

| Your queue says | What it means | What to do |
| --- | --- | --- |
| The number of repos read | The scan finished. | Review the suggestions. |
| The scan is paused | GitHub's request limit is low. | Wait, or resume it. The scan also continues by itself after the limit resets. |
| The scan was interrupted | GitHub could not be reached, or refused the app. | Resume it. Repos that were already read are not read again. |

## Skipped repos

A scan skips a repo that GitHub no longer serves publicly and reads the other
repos. Your queue then says that a repo was skipped and what to do: untick a
repo of your own account, or remove an imported repo on Choose repos. Until you
do that, each new scan skips it again.

The message does not name a repo that GitHub does not confirm as public. This
applies to your own queue too.

## Repos that GitHub stops serving

OpenLore asks GitHub every 15 minutes about each repo it holds something
about.

- If GitHub no longer serves a repo publicly, OpenLore deletes what it holds
  about that repo: the suggestions in your queue, your import or your tick,
  and the repo's rows from your scans. A new scan can suggest again if GitHub
  serves the repo publicly again, but your earlier decisions about it are
  gone.
- If the repo was renamed, your import or your tick carries on under the new
  name. The suggestions under the old name go, and the next scan makes them
  again under the new name.
- If GitHub does not answer, nothing is deleted. The repo name does not show
  until GitHub confirms that the repo is public.
- A claim that you published stays in your own account. OpenLore deletes only
  its own copy.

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

A skipped repo keeps the suggestions that you already have.

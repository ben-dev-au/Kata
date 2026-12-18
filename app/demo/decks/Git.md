# Git

Undo the last commit, keeping its changes staged::`git reset --soft HEAD~1`

Create a branch and switch to it::`git switch -c <name>`

Stage some of a file's changes, choosing each one::`git add -p`

Show what one commit changed::`git show <commit>`

List the branches already merged into this one::`git branch --merged`

Find the commit that brought in a bug, by halving the history each step::`git bisect`

Throw away a file's unstaged changes::`git restore <file>`

What does `git fetch` do that `git pull` doesn't?
?
It only downloads: your branches stay as they are. `git pull` fetches, then merges (or rebases) into the current branch.

Show the log as one line per commit, with branches drawn::`git log --oneline --graph`

-- The repository a Worktree was made from, as JSON `{machine, repo}`, when it is not the Project's
-- own folder; NULL for the Project's own folder.
ALTER TABLE nodes ADD COLUMN worktree_location TEXT;

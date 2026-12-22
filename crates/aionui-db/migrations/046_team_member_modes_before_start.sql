-- Migration 046: let the user pick a team member's mode before it starts.
--
-- 0 (the default, and every existing team) keeps the behaviour teams always
-- had: a member's mode can be changed only while the member runs, or through
-- the leader's mode. 1 also lets the user pick it in the member's own
-- conversation while it is idle; the choice is stored as the mode the member
-- starts with.
ALTER TABLE teams ADD COLUMN member_modes_before_start INTEGER NOT NULL DEFAULT 0;
